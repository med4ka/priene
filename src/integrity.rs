//! Inventory regular files in deterministic order and stream bytes through SHA-256.

use std::collections::HashSet;
use std::fs::{self, File, Metadata};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::{discovery, manifest};

pub(crate) type Check<T> = Result<T, &'static str>;

#[derive(Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Entry {
    pub path: String,
    pub size: u64,
    pub(crate) sha256: String,
    #[serde(deserialize_with = "serde::Deserialize::deserialize")]
    pub executable: Option<u32>,
}

pub(crate) fn staging(path: &Path) -> bool {
    path.iter().any(|part| {
        part.to_string_lossy()
            .to_ascii_lowercase()
            .starts_with(".priene-")
    })
}

pub(crate) fn io_error(err: io::Error) -> &'static str {
    match err.kind() {
        io::ErrorKind::StorageFull => "storage_full",
        io::ErrorKind::Interrupted => "interrupted",
        io::ErrorKind::PermissionDenied => "permission_denied",
        _ => "io_error",
    }
}

// A backup created on Unix may later be opened on a case-insensitive Windows volume.
pub(crate) fn component(name: &str) -> Check<()> {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let device = ["COM", "LPT"].iter().any(|prefix| {
        stem.strip_prefix(prefix)
            .is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n))
    });
    if name.is_empty()
        || name.ends_with(['.', ' '])
        || name.contains(['/', '\\', ':', '<', '>', '"', '|', '?', '*'])
        || name.chars().any(char::is_control)
        || matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        || device
        || name.eq_ignore_ascii_case(".git")
    {
        return Err("unsafe_name");
    }
    Ok(())
}

#[cfg(unix)]
fn executable(meta: &Metadata) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    Some(meta.permissions().mode() & 0o111)
}

#[cfg(not(unix))]
fn executable(_: &Metadata) -> Option<u32> {
    None
}

fn transfer(
    source: &Path,
    initial: &Metadata,
    relative: String,
    destination: Option<&Path>,
) -> Check<Entry> {
    let mut input = manifest::open_checked(source, initial)?;
    let mut output = destination
        .map(File::create_new)
        .transpose()
        .map_err(io_error)?;
    let mut digest = Sha256::new();
    let mut remaining = initial.len();
    let mut buf = [0; 32 * 1024];
    while remaining > 0 {
        let n = remaining.min(buf.len() as u64) as usize;
        input
            .read_exact(&mut buf[..n])
            .map_err(|_| "source_changed")?;
        digest.update(&buf[..n]);
        if let Some(file) = &mut output {
            file.write_all(&buf[..n]).map_err(io_error)?;
        }
        remaining -= n as u64;
    }
    let current = fs::symlink_metadata(source).map_err(io_error)?;
    let mask = executable(initial);
    if !manifest::unchanged(initial, &current) || mask != executable(&current) {
        return Err("source_changed");
    }
    if let Some(file) = output {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o600 | mask.unwrap_or_default()))
                .map_err(io_error)?;
        }
        file.sync_all().map_err(io_error)?;
    }
    Ok(Entry {
        path: relative,
        size: initial.len(),
        sha256: format!("{:x}", digest.finalize()),
        executable: mask,
    })
}

/// Optionally populate a fresh private tree while computing the inventory.
pub(crate) fn snapshot(root: &Path, copy: Option<&Path>) -> Check<Vec<Entry>> {
    if let Some(dest) = copy {
        fs::create_dir(dest).map_err(io_error)?;
    }
    snapshot_into(root, copy)
}

// The caller owns the fresh copy directory. Every file uses exclusive creation.
pub(crate) fn snapshot_into(root: &Path, copy: Option<&Path>) -> Check<Vec<Entry>> {
    snapshot_with_budget(root, copy, &mut (1024 * 1024 * 1024))
}

// A multi-package passport shares the same byte budget across the whole scan.
pub(crate) fn snapshot_with_budget(
    root: &Path,
    copy: Option<&Path>,
    available: &mut u64,
) -> Check<Vec<Entry>> {
    let mut pending = vec![PathBuf::new()];
    let mut files = Vec::new();
    let mut names = HashSet::new();
    while let Some(relative) = pending.pop() {
        let dir = root.join(&relative);
        if !discovery::directory(&dir)? {
            return Err("source_changed");
        }
        for item in fs::read_dir(&dir).map_err(io_error)? {
            if names.len() >= 10_000 {
                return Err("limit_reached");
            }
            let item = item.map_err(io_error)?;
            let name = item.file_name();
            let name = name.to_str().ok_or("unsafe_name")?;
            component(name)?;
            let path = relative.join(name);
            let label = path.to_str().ok_or("unsafe_name")?.replace('\\', "/");
            if !names.insert(label.to_lowercase()) {
                return Err("name_collision");
            }
            let meta = fs::symlink_metadata(item.path()).map_err(io_error)?;
            let dest = copy.map(|d| d.join(&path));
            if discovery::linked(&meta) {
                return Err("link_skipped");
            }
            if meta.is_dir() {
                if path.components().count() > 8 {
                    return Err("limit_reached");
                }
                if let Some(dest) = dest {
                    fs::create_dir(dest).map_err(io_error)?;
                }
                pending.push(path);
            } else if meta.is_file() {
                if !relative.as_os_str().is_empty() && name == "SKILL.md" {
                    return Err("nested_manifest");
                }
                *available = available.checked_sub(meta.len()).ok_or("limit_reached")?;
                files.push(transfer(&item.path(), &meta, label, dest.as_deref())?);
            } else {
                return Err("unsupported_file");
            }
        }
    }
    if !files.iter().any(|e| e.path == "SKILL.md") {
        return Err("missing_manifest");
    }
    files.sort_unstable_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

pub(crate) fn verify(root: &Path, expected: &[Entry]) -> Check<()> {
    if snapshot(root, None)? != expected {
        return Err("verification_failed");
    }
    Ok(())
}
