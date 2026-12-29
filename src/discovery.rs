use std::collections::HashSet;
use std::fs::{self, Metadata};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::{Agent, Context, Report, manifest};

const MAX_DEPTH: usize = 8;
const MAX_ENTRIES: usize = 10_000;
const MAX_MANIFESTS: usize = 1_000;

pub(crate) fn git_marker(name: &std::ffi::OsStr) -> bool {
    name.as_encoded_bytes().eq_ignore_ascii_case(b".git")
}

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
pub(crate) fn directory(path: &Path) -> Result<bool, &'static str> {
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

/// Resolve the working directory before walking its ancestors for project roots.
pub(crate) fn working_directory(path: &Path) -> Result<PathBuf, &'static str> {
    let cwd = std::path::absolute(path).map_err(|_| "invalid_cwd")?;
    if cwd.to_string_lossy().chars().any(char::is_control) || !directory(&cwd)? {
        return Err("invalid_cwd");
    }
    // Unix preserves parent segments. Validate the original route first so a
    // link hidden by a later parent segment cannot bypass the directory check.
    let mut normalized = PathBuf::new();
    for component in cwd.components() {
        if component == std::path::Component::ParentDir {
            normalized.pop();
        } else {
            normalized.push(component);
        }
    }
    Ok(normalized)
}

pub(crate) fn boundary(cwd: &Path, report: &mut Report) -> PathBuf {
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

/// Project depth is measured from the same Git boundary on both sides.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    Project(usize),
    Personal,
    Explicit,
}

pub(crate) struct Package {
    pub id: String,
    pub dir: PathBuf,
    pub label: String,
    pub scope: Scope,
    pub partial: bool,
    pub header: manifest::Manifest,
    pub manifest_metadata: Metadata,
}

pub(crate) struct Inventory {
    pub report: Report,
    pub packages: Vec<Package>,
}

struct Scan<'a> {
    scope: Scope,
    agent: &'a Agent,
    query: Option<&'a str>,
    packages: Vec<Package>,
    report: Report,
    roots: HashSet<PathBuf>,
    entries: usize,
    manifests: usize,
}

impl<'a> Scan<'a> {
    fn new(query: Option<&'a str>, agent: &'a Agent) -> Self {
        Self {
            scope: Scope::Explicit,
            agent,
            query,
            packages: Vec::new(),
            report: Report::default(),
            roots: HashSet::new(),
            entries: 0,
            manifests: 0,
        }
    }

    fn root(&mut self, path: PathBuf, label: &str) {
        let state = match directory(&path) {
            Ok(false) => "absent",
            Err(reason) => {
                self.report.skip(label, reason);
                "skipped"
            }
            Ok(true) => match fs::canonicalize(&path) {
                Ok(key) => {
                    if self.roots.contains(&key) {
                        return;
                    }
                    // A nested root can count the same package twice under
                    // different scopes. Keep the first scan and flag the gap.
                    if self
                        .roots
                        .iter()
                        .any(|root| key.starts_with(root) || root.starts_with(&key))
                    {
                        self.report.skip(label, "overlapping_roots");
                        "skipped"
                    } else {
                        self.roots.insert(key);
                        self.walk(&path, label, 0, false)
                    }
                }
                Err(_) => {
                    self.report.skip(label, "unreadable");
                    "skipped"
                }
            },
        };
        self.report.checked.push(crate::Checked {
            path: label.to_owned(),
            state,
        });
    }

    fn walk(&mut self, dir: &Path, label: &str, depth: usize, nested: bool) -> &'static str {
        let Ok(entries) = fs::read_dir(dir) else {
            self.report.skip(label, "unreadable");
            return "skipped";
        };
        let mut children = Vec::new();
        let mut has_manifest = false;
        for entry in entries {
            if self.entries == MAX_ENTRIES {
                self.report.skip(label, "limit_reached");
                return "read";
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
                    self.inspect(&path, label, depth, nested, &meta);
                } else {
                    self.report.skip(label, "invalid_manifest");
                }
            } else if meta.is_dir() && !git_marker(&filename) {
                children.push(path);
            }
        }

        children.sort_unstable();
        for child in children {
            if depth >= MAX_DEPTH || self.entries >= MAX_ENTRIES {
                self.report.skip(label, "limit_reached");
                return "read";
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
        "read"
    }

    fn inspect(
        &mut self,
        path: &Path,
        label: &str,
        depth: usize,
        nested: bool,
        initial: &Metadata,
    ) {
        if self.manifests >= MAX_MANIFESTS {
            self.report.skip(label, "limit_reached");
            return;
        }
        self.manifests += 1;
        let meta = match manifest::read(path, initial) {
            Ok(meta) => meta,
            Err(reason) => {
                self.report.skip(label, reason);
                return;
            }
        };
        let Some(dir) = path.parent() else {
            return;
        };
        let Some(id) = self.agent.id(dir, &meta.name) else {
            self.report.skip(label, "invalid_name");
            return;
        };
        if self.query.is_some_and(|query| query != id) {
            return;
        }
        // A versioned or grouped Antigravity package requires client-specific
        // selection. Its presence alone cannot confirm which version is visible.
        let uncertain = matches!(self.agent, Agent::Antigravity) && depth != 1;
        if nested {
            self.report.skip(label, "nested_manifest");
        } else if uncertain {
            self.report.skip(label, "nested_layout");
        }
        if !meta.has_description {
            self.report.warn(label, "invalid_description");
        }
        if label.rsplit('/').next() != Some(id) {
            self.report.warn(label, "directory_mismatch");
        }
        if self.query.is_some() {
            self.report.matches.push(format!("{label}/SKILL.md"));
        }
        self.packages.push(Package {
            id: id.to_owned(),
            dir: dir.to_owned(),
            label: label.to_owned(),
            scope: self.scope,
            partial: nested || uncertain,
            header: meta,
            manifest_metadata: initial.clone(),
        });
    }

    fn finish(mut self) -> Inventory {
        self.report.warnings.sort_unstable();
        self.report.warnings.dedup();
        Inventory {
            report: self.report,
            packages: self.packages,
        }
    }
}

// Restore checks only the destination scope, using the client's identity rules.
pub(crate) fn scan_root(path: &Path, agent: &Agent, query: &str) -> Inventory {
    let mut scan = Scan::new(Some(query), agent);
    scan.root(path.to_owned(), "target:");
    scan.finish()
}

pub(crate) fn scan(
    query: Option<&str>,
    agent: &Agent,
    context: &Context<'_>,
) -> Result<Inventory, &'static str> {
    let mut scan = Scan::new(query, agent);
    if let Agent::Custom(path) = agent {
        let root = std::path::absolute(path).map_err(|_| "Invalid skills directory.")?;
        if path.as_os_str().is_empty() || !matches!(directory(&root), Ok(true)) {
            return Err("Expected an existing local skills directory without links.");
        }
        scan.report.boundary = "custom";
        scan.root(root, "custom:");
        return Ok(scan.finish());
    }

    let project = agent.project();
    let personal = agent.personal();
    let cwd = working_directory(context.cwd)
        .map_err(|_| "Expected an existing local working directory without links.")?;
    let root = if project.is_empty() {
        scan.report.boundary = "user";
        cwd.clone()
    } else {
        boundary(&cwd, &mut scan.report)
    };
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
        let prefix = if path.is_empty() {
            format!("{scope}:")
        } else {
            format!("{scope}:/{path}")
        };
        scan.scope = Scope::Project(relative.components().count());
        for location in &project {
            // Use the same personal scope as backup when home is the working directory.
            if Some(dir) == context.home && personal.contains(location) {
                continue;
            }
            scan.root(dir.join(location), &format!("{prefix}/{location}"));
        }
        if dir == root {
            break;
        }
    }
    scan.scope = Scope::Personal;
    if let Some(home) = context.home.filter(|dir| !dir.as_os_str().is_empty()) {
        for location in personal {
            scan.root(home.join(location), &format!("user:/{location}"));
        }
    } else if !personal.is_empty() {
        scan.report.skip("user:/", "unknown_home");
    }
    if matches!(agent, Agent::Codex) {
        if let Some(home) = context.codex_home.filter(|dir| !dir.as_os_str().is_empty()) {
            scan.root(home.join("skills"), "codex:/skills");
        }
    }
    Ok(scan.finish())
}
