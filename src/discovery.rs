use std::collections::HashSet;
use std::fs::{self, Metadata};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::{Report, manifest};

const MAX_DEPTH: usize = 8;
const MAX_ENTRIES: usize = 10_000;
const MAX_MANIFESTS: usize = 1_000;

pub(crate) fn linked(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Junctions can redirect a walk even when the file type is not a symlink.
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.is_symlink()
    }
}

fn local(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        matches!(
            path.components().next(),
            Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_))
        )
    }
    #[cfg(not(windows))]
    {
        path.is_absolute()
    }
}

// Check intermediate components too. An ordinary final folder may sit below a link.
fn directory(path: &Path) -> Result<bool, &'static str> {
    if !local(path) {
        return Err("unsupported_path");
    }
    for part in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        match fs::symlink_metadata(part) {
            Ok(meta) if linked(&meta) => return Err("link_skipped"),
            Ok(meta) if !meta.is_dir() => return Err("not_directory"),
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
            Err(_) => return Err("unreadable"),
        }
    }
    Ok(true)
}

fn boundary(cwd: &Path, report: &mut Report) -> PathBuf {
    for dir in cwd.ancestors() {
        match fs::symlink_metadata(dir.join(".git")) {
            Ok(meta) if !linked(&meta) && (meta.is_dir() || meta.is_file()) => {
                report.boundary = "repo";
                return dir.to_owned();
            }
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            _ => {
                report.skip("cwd:/", "unknown_boundary");
                break;
            }
        }
    }
    report.boundary = "cwd_only";
    cwd.to_owned()
}

struct Scan<'a> {
    name: &'a str,
    report: Report,
    roots: HashSet<PathBuf>,
    entries: usize,
    manifests: usize,
}

impl Scan<'_> {
    fn root(&mut self, path: PathBuf, label: &str) {
        let state = match directory(&path) {
            Ok(false) => "absent",
            Err(reason) => {
                self.report.skip(label, reason);
                "skipped"
            }
            Ok(true) => {
                let Ok(key) = fs::canonicalize(&path) else {
                    self.report.skip(label, "unreadable");
                    return;
                };
                if !self.roots.insert(key) {
                    return;
                }
                self.walk(&path, label, 0, false);
                "read"
            }
        };
        self.report.checked.push(format!("{label} ({state})"));
    }

    fn walk(&mut self, dir: &Path, label: &str, depth: usize, nested: bool) {
        let Ok(entries) = fs::read_dir(dir) else {
            self.report.skip(label, "unreadable");
            return;
        };
        let mut children = Vec::new();
        let mut has_manifest = false;
        for entry in entries {
            if self.entries == MAX_ENTRIES {
                self.report.skip(label, "limit_reached");
                return;
            }
            self.entries += 1;
            let Ok(entry) = entry else {
                self.report.skip(label, "unreadable");
                continue;
            };
            let filename = entry.file_name();
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                self.report.skip(label, "unreadable");
                continue;
            };
            if linked(&meta) {
                self.report.skip(label, "link_skipped");
            } else if filename == "SKILL.md" {
                has_manifest = true;
                if meta.is_file() {
                    self.inspect(&path, label, nested, &meta);
                } else {
                    self.report.skip(label, "invalid_manifest");
                }
            } else if meta.is_dir() && filename != ".git" {
                children.push(path);
            }
        }

        children.sort_unstable();
        for child in children {
            if depth >= MAX_DEPTH || self.entries >= MAX_ENTRIES {
                self.report.skip(label, "limit_reached");
                return;
            }
            let Some(name) = child.file_name().and_then(|n| n.to_str()) else {
                self.report.skip(label, "invalid_path");
                continue;
            };
            if name.chars().any(char::is_control) {
                self.report.skip(label, "invalid_path");
                continue;
            }
            let next = format!("{label}/{name}");
            self.walk(&child, &next, depth + 1, nested || has_manifest);
        }
    }

    fn inspect(&mut self, path: &Path, label: &str, nested: bool, initial: &Metadata) {
        if self.manifests >= MAX_MANIFESTS {
            self.report.skip(label, "limit_reached");
            return;
        }
        self.manifests += 1;
        match manifest::read(path, initial) {
            Err(reason) => self.report.skip(label, reason),
            Ok(meta) if meta.name == self.name => {
                if nested {
                    self.report.skip(label, "nested_manifest");
                }
                if !meta.has_description {
                    self.report
                        .warnings
                        .push(format!("invalid_description {label}"));
                }
                if label.rsplit('/').next() != Some(self.name) {
                    self.report
                        .warnings
                        .push(format!("directory_mismatch {label}"));
                }
                self.report.matches.push(format!("{label}/SKILL.md"));
            }
            Ok(_) => {}
        }
    }
}

pub(crate) fn scan(
    name: &str,
    cwd: &Path,
    home: Option<&Path>,
    codex_home: Option<&Path>,
) -> Result<Report, &'static str> {
    let cwd = std::path::absolute(cwd).map_err(|_| "Invalid working directory.")?;
    if cwd.to_string_lossy().chars().any(char::is_control) {
        return Err("Unexpected control character in the working directory.");
    }
    if !matches!(directory(&cwd), Ok(true)) {
        return Err("Expected an existing local working directory without links.");
    }
    let mut scan = Scan {
        name,
        report: Report::default(),
        roots: HashSet::new(),
        entries: 0,
        manifests: 0,
    };
    let root = boundary(&cwd, &mut scan.report);
    let scope = if scan.report.boundary == "repo" {
        "repo"
    } else {
        "cwd"
    };
    for dir in cwd.ancestors() {
        let relative = dir
            .strip_prefix(&root)
            .map_err(|_| "Invalid project root.")?;
        let path = relative.to_string_lossy().replace('\\', "/");
        let label = if path.is_empty() {
            format!("{scope}:/.agents/skills")
        } else {
            format!("{scope}:/{path}/.agents/skills")
        };
        scan.root(dir.join(".agents/skills"), &label);
        if dir == root {
            break;
        }
    }
    if let Some(home) = home.filter(|dir| !dir.as_os_str().is_empty()) {
        scan.root(home.join(".agents/skills"), "user:/.agents/skills");
    } else {
        scan.report.skip("user:/", "unknown_home");
    }
    if let Some(home) = codex_home.filter(|dir| !dir.as_os_str().is_empty()) {
        scan.root(home.join("skills"), "codex:/skills");
    }
    Ok(scan.report)
}
