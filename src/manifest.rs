//! Read the YAML header without interpreting any of the skill's instructions.

use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

use yaml_serde::Value;

use crate::discovery::linked;

const MAX_HEADER: u64 = 64 * 1024;

pub(crate) struct Manifest {
    pub name: String,
    pub has_description: bool,
    pub compatibility: bool,
    pub tools: bool,
}

pub(crate) fn unchanged(before: &Metadata, after: &Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if before.dev() != after.dev() || before.ino() != after.ino() {
            return false;
        }
    }
    after.is_file()
        && !linked(after)
        && before.len() == after.len()
        && before.modified().ok() == after.modified().ok()
}

pub(crate) fn open_checked(path: &Path, initial: &Metadata) -> Result<File, &'static str> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // A replacement symlink or FIFO must not redirect or block the scan.
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_FLAG_OPEN_REPARSE_POINT lets us reject a replaced link before reading.
        options.custom_flags(0x0020_0000);
    }
    let file = options.open(path).map_err(|_| "unreadable")?;
    let opened = file.metadata().map_err(|_| "unreadable")?;
    if !unchanged(initial, &opened) {
        return Err("changed_during_read");
    }
    Ok(file)
}

pub(crate) fn read(path: &Path, initial: &Metadata) -> Result<Manifest, &'static str> {
    let file = open_checked(path, initial)?;
    let mut reader = BufReader::new(file.take(MAX_HEADER + 1));
    let mut bytes = Vec::new();
    let mut start = 0;
    let header = loop {
        let line_start = bytes.len();
        let n = reader
            .read_until(b'\n', &mut bytes)
            .map_err(|_| "unreadable")?;
        if bytes.len() as u64 > MAX_HEADER {
            return Err("limit_reached");
        }
        if n == 0 {
            return Err("invalid_header");
        }
        let line = std::str::from_utf8(&bytes[line_start..]).map_err(|_| "invalid_utf8")?;
        // Indented dashes can be content inside a YAML block scalar.
        if line_start == 0 {
            if line.trim_start_matches('\u{feff}').trim_end() != "---" {
                return Err("invalid_header");
            }
            start = bytes.len();
        } else if line.trim_end() == "---" {
            break &bytes[start..line_start];
        }
    };

    let final_meta = fs::symlink_metadata(path).map_err(|_| "changed_during_read")?;
    if !unchanged(initial, &final_meta) {
        return Err("changed_during_read");
    }
    let data: Value = yaml_serde::from_slice(header).map_err(|_| "invalid_yaml")?;
    let field = |key: &str| {
        data.get(key)
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
    };
    Ok(Manifest {
        name: field("name").unwrap_or_default().to_owned(),
        has_description: field("description").is_some(),
        compatibility: data.get("compatibility").is_some(),
        tools: data.get("allowed-tools").is_some(),
    })
}
