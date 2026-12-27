//! Read the YAML header without interpreting any of the skill's instructions.

use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

use yaml_serde::Value;

const MAX_HEADER: u64 = 64 * 1024;

pub(crate) struct Manifest {
    pub name: String,
    pub has_description: bool,
}

pub(crate) fn read(path: &Path) -> Result<Manifest, &'static str> {
    let file = File::open(path).map_err(|_| "unreadable")?;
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

    let data: Value = yaml_serde::from_slice(header).map_err(|_| "invalid_yaml")?;
    let field = |key: &str| {
        data.get(key)
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
    };
    Ok(Manifest {
        name: field("name").ok_or("invalid_name")?.to_owned(),
        has_description: field("description").is_some(),
    })
}
