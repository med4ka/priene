//! Directional comparison of local package trees. No content is executed or printed.

use std::collections::BTreeMap;
use std::fs::{self, Metadata};
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::discovery::{self, Inventory, Package, Scope};
use crate::{Agent, Context, Warning, manifest};

/// Paths and names remain separate even when a name contains punctuation.
#[derive(serde::Serialize)]
pub struct Row {
    pub status: &'static str,
    pub name: String,
    pub source: String,
    pub targets: Vec<String>,
}

/// A line per source package plus warnings from both discovery profiles.
pub struct Comparison {
    pub rows: Vec<Row>,
    pub warnings: Vec<Warning>,
    pub code: u8,
}

type Files = BTreeMap<PathBuf, Metadata>;
type Check<T> = Result<T, &'static str>;

fn files(root: &Path) -> Check<Files> {
    let mut entries = 0;
    let mut result = BTreeMap::new();
    let mut pending = vec![PathBuf::new()];
    while let Some(relative) = pending.pop() {
        let dir = root.join(&relative);
        if !discovery::directory(&dir)? {
            return Err("changed_during_read");
        }
        for entry in fs::read_dir(dir).map_err(|_| "unreadable")? {
            entries += 1;
            if entries > 10_000 || relative.components().count() > 8 {
                return Err("limit_reached");
            }
            let entry = entry.map_err(|_| "unreadable")?;
            let path = relative.join(entry.file_name());
            let meta = fs::symlink_metadata(entry.path()).map_err(|_| "unreadable")?;
            if discovery::linked(&meta) {
                return Err("link_skipped");
            }
            if entry.file_name() == ".git" {
                return Err("embedded_repository");
            }
            if meta.is_dir() {
                pending.push(path);
            } else if meta.is_file() {
                result.insert(path, meta);
            } else {
                return Err("unsupported_file");
            }
        }
    }
    if !result.contains_key(Path::new("SKILL.md")) {
        return Err("changed_during_read");
    }
    Ok(result)
}

fn same_contents(a: &Path, b: &Path) -> Check<bool> {
    let left = files(a)?;
    let right = files(b)?;
    if left.keys().ne(right.keys()) {
        return Ok(false);
    }
    let mut buffers = [[0u8; 8192]; 2];
    let mut remaining = 128 * 1024 * 1024;
    for (relative, first) in left {
        let second = &right[&relative];
        if first.len() != second.len() {
            return Ok(false);
        }
        if first.len() > remaining {
            return Err("limit_reached");
        }
        remaining -= first.len();
        let pa = a.join(&relative);
        let pb = b.join(&relative);
        let mut fa = manifest::open_checked(&pa, &first)?;
        let mut fb = manifest::open_checked(&pb, second)?;
        let mut bytes = first.len();
        while bytes > 0 {
            let n = bytes.min(8192) as usize;
            fa.read_exact(&mut buffers[0][..n])
                .map_err(|_| "unreadable")?;
            fb.read_exact(&mut buffers[1][..n])
                .map_err(|_| "unreadable")?;
            if buffers[0][..n] != buffers[1][..n] {
                return Ok(false);
            }
            bytes -= n as u64;
        }
        for (path, initial) in [(&pa, &first), (&pb, second)] {
            let current = fs::symlink_metadata(path).map_err(|_| "changed_during_read")?;
            if !manifest::unchanged(initial, &current) {
                return Err("changed_during_read");
            }
        }
    }
    Ok(true)
}

fn classify(
    source: &Package,
    ambiguous: bool,
    targets: &[&Package],
    target: &Inventory,
) -> Check<&'static str> {
    if source.partial || targets.iter().any(|p| p.partial) {
        return Err("uncertain_layout");
    }
    if ambiguous || targets.len() > 1 {
        return Ok("conflict");
    }
    let Some(other) = targets.first() else {
        return if target.report.incomplete {
            Err("partial_target")
        } else {
            Ok("source_only")
        };
    };
    let known_scopes = source.scope != Scope::Explicit && other.scope != Scope::Explicit;
    if source.id != other.id || (known_scopes && source.scope != other.scope) {
        return Ok("conflict");
    }
    let a = fs::canonicalize(&source.dir).map_err(|_| "unreadable")?;
    let b = fs::canonicalize(&other.dir).map_err(|_| "unreadable")?;
    if a == b {
        return Ok("shared");
    }
    if same_contents(&source.dir, &other.dir)? {
        Ok("identical")
    } else {
        Ok("conflict")
    }
}

/// Compare every source package with the selected destination. Files remain unchanged.
///
/// # Errors
///
/// Returns a usage error for identical profiles or invalid roots.
pub fn compare(
    from: &Agent,
    to: &Agent,
    context: &Context<'_>,
) -> Result<Comparison, &'static str> {
    if from == to || (from.label() == to.label() && !matches!(from, Agent::Custom(_))) {
        return Err("Choose two different agents or directories.");
    }
    let source = discovery::scan(None, from, context)?;
    let target = discovery::scan(None, to, context)?;
    let mut incomplete = source.report.incomplete || target.report.incomplete;
    let mut conflict = false;
    let mut rows = Vec::new();
    let mut consequences = Vec::new();
    let mut counts = BTreeMap::new();
    for package in &source.packages {
        *counts.entry(&package.id).or_insert(0) += 1;
    }
    for package in &source.packages {
        let ambiguous = counts[&package.id] > 1;
        let matches: Vec<_> = target
            .packages
            .iter()
            .filter(|p| p.id == package.id || p.dir.file_name() == package.dir.file_name())
            .collect();
        let status = classify(package, ambiguous, &matches, &target).unwrap_or_else(|reason| {
            consequences.push(Warning {
                side: Some("comparison".to_owned()),
                path: package.label.clone(),
                reason,
            });
            incomplete = true;
            "incomplete"
        });
        conflict |= status == "conflict";
        rows.push(Row {
            status,
            name: package.id.clone(),
            source: package.label.clone(),
            targets: matches.into_iter().map(|p| p.label.clone()).collect(),
        });
    }
    // Report the blocked roots first, then the packages affected by those gaps.
    let mut warnings = Vec::new();
    for (side, report) in [("source", source.report), ("target", target.report)] {
        for mut warning in report.warnings {
            warning.side = Some(side.to_owned());
            warnings.push(warning);
        }
    }
    warnings.extend(consequences);
    let code = if incomplete {
        3
    } else if conflict {
        2
    } else {
        0
    };
    Ok(Comparison {
        rows,
        warnings,
        code,
    })
}
