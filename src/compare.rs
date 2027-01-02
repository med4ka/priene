//! Directional comparison of local package trees. No content is executed or printed.

mod migration;

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, Metadata};
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::discovery::{self, Inventory, Package, Scope};
use crate::{Agent, Context, Warning, manifest};

/// Request a migration preview or opt in to printing changed file names.
#[derive(Default)]
pub struct CompareOptions {
    pub preview: bool,
    pub files: bool,
}

/// Paths and names remain separate even when a name contains punctuation.
#[derive(serde::Serialize)]
pub struct Row {
    pub status: &'static str,
    pub name: String,
    pub source: String,
    pub targets: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reasons: Vec<&'static str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub review: Vec<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<FileChange>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub omitted_files: Option<usize>,
}

/// A difference relative to the package root. File contents are never included.
#[derive(serde::Serialize)]
pub struct FileChange {
    pub status: &'static str,
    pub path: String,
}

/// A line per source package plus warnings from both discovery profiles.
pub struct Comparison {
    pub preview: bool,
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
            if discovery::git_marker(&entry.file_name()) {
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

fn equal_file(
    a: &Path,
    b: &Path,
    first: &Metadata,
    second: &Metadata,
    remaining: &mut u64,
) -> Check<bool> {
    if first.len() != second.len() {
        return Ok(false);
    }
    *remaining = remaining.checked_sub(first.len()).ok_or("limit_reached")?;
    let mut buffers = [[0u8; 8192]; 2];
    let mut fa = manifest::open_checked(a, first)?;
    let mut fb = manifest::open_checked(b, second)?;
    let mut bytes = first.len();
    let mut equal = true;
    while bytes > 0 {
        let n = bytes.min(8192) as usize;
        fa.read_exact(&mut buffers[0][..n])
            .map_err(|_| "unreadable")?;
        fb.read_exact(&mut buffers[1][..n])
            .map_err(|_| "unreadable")?;
        if buffers[0][..n] != buffers[1][..n] {
            equal = false;
            break;
        }
        bytes -= n as u64;
    }
    for (path, initial) in [(a, first), (b, second)] {
        let current = fs::symlink_metadata(path).map_err(|_| "changed_during_read")?;
        if !manifest::unchanged(initial, &current) {
            return Err("changed_during_read");
        }
    }
    Ok(equal)
}

fn same_contents(a: &Path, b: &Path, row: &mut Row, details: bool) -> Check<bool> {
    let left = files(a)?;
    let right = files(b)?;
    if !details && left.keys().ne(right.keys()) {
        return Ok(false);
    }
    let mut changes = Vec::new();
    let mut omitted = 0;
    let mut remaining = 128 * 1024 * 1024;
    // Only a detailed report needs the union of both sets of paths. Hold the
    // sample until every read succeeds so a failure cannot expose a partial diff.
    let mut paths: Vec<_> = left.keys().collect();
    if details {
        paths.extend(right.keys().filter(|key| !left.contains_key(*key)));
        paths.sort_unstable();
    }
    for path in paths {
        let status = match (left.get(path), right.get(path)) {
            (Some(first), Some(second)) => {
                if equal_file(&a.join(path), &b.join(path), first, second, &mut remaining)? {
                    continue;
                }
                "modified"
            }
            (Some(_), None) => "source_only",
            (None, Some(_)) => "target_only",
            (None, None) => continue,
        };
        if !details {
            return Ok(false);
        }
        let name = path.to_str().ok_or("invalid_path")?;
        if name.chars().any(char::is_control) {
            return Err("invalid_path");
        }
        if changes.len() < 100 {
            changes.push(FileChange {
                status,
                path: name.replace(std::path::MAIN_SEPARATOR, "/"),
            });
        } else {
            omitted += 1;
        }
    }
    let equal = changes.is_empty();
    if details {
        row.files = Some(changes);
        row.omitted_files = (omitted > 0).then_some(omitted);
    }
    Ok(equal)
}

fn classify(
    source: &Package,
    ambiguous: bool,
    targets: &[&Package],
    target: &Inventory,
    row: &mut Row,
    details: bool,
) -> Check<&'static str> {
    if source.partial || targets.iter().any(|p| p.partial) {
        return Err("uncertain_layout");
    }
    if ambiguous {
        row.reasons.push("duplicate_source");
    }
    if targets.len() > 1 {
        row.reasons.push("multiple_targets");
    }
    if !row.reasons.is_empty() {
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
    if source.id != other.id {
        row.reasons.push("id_mismatch");
    }
    if known_scopes && source.scope != other.scope {
        row.reasons.push("scope_mismatch");
    }
    if !details && !row.reasons.is_empty() {
        return Ok("conflict");
    }
    let a = fs::canonicalize(&source.dir).map_err(|_| "unreadable")?;
    let b = fs::canonicalize(&other.dir).map_err(|_| "unreadable")?;
    if a == b {
        return Ok(if row.reasons.is_empty() {
            "shared"
        } else {
            "conflict"
        });
    }
    if !same_contents(&source.dir, &other.dir, row, details)? {
        row.reasons.push("content_mismatch");
    }
    Ok(if row.reasons.is_empty() {
        "identical"
    } else {
        "conflict"
    })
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
    compare_packages(from, to, context, CompareOptions::default())
}

/// Optionally include a bounded list of changed file names for unambiguous pairs.
///
/// # Errors
///
/// Returns a usage error for identical profiles or invalid roots.
pub fn compare_packages(
    from: &Agent,
    to: &Agent,
    context: &Context<'_>,
    options: CompareOptions,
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
    // Distinct source IDs can become one ID after switching to a folder-based
    // client, or when leaving one for a client that reads frontmatter.
    let mut projected: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let projections: Vec<_> = source
        .packages
        .iter()
        .map(|p| {
            if options.preview {
                to.id(&p.dir, &p.header.name)
            } else {
                None
            }
        })
        .collect();
    for (package, id) in source.packages.iter().zip(&projections) {
        *counts.entry(&package.id).or_insert(0) += 1;
        if let Some(id) = id {
            projected.entry(id).or_default().insert(&package.id);
        }
    }
    // A package can match by original ID, projected ID and folder simultaneously.
    // Keep discovery positions so a union preserves the report order.
    let mut by_id = BTreeMap::new();
    let mut by_folder = BTreeMap::new();
    for (index, target_package) in target.packages.iter().enumerate() {
        by_id
            .entry(target_package.id.as_str())
            .or_insert_with(Vec::new)
            .push(index);
        by_folder
            .entry(target_package.dir.file_name())
            .or_insert_with(Vec::new)
            .push(index);
    }
    for (package, predicted) in source.packages.iter().zip(projections) {
        let ambiguous = counts[&package.id] > 1;
        let mut positions = Vec::new();
        if let Some(found) = by_id.get(package.id.as_str()) {
            positions.extend_from_slice(found);
        }
        if let Some(found) = predicted
            .filter(|id| *id != package.id)
            .and_then(|id| by_id.get(id))
        {
            positions.extend_from_slice(found);
        }
        if let Some(found) = by_folder.get(&package.dir.file_name()) {
            positions.extend_from_slice(found);
        }
        positions.sort_unstable();
        positions.dedup();
        let matches: Vec<_> = positions
            .into_iter()
            .map(|index| &target.packages[index])
            .collect();
        let mut row = Row {
            status: "incomplete",
            name: package.id.clone(),
            source: package.label.clone(),
            targets: matches.iter().map(|p| p.label.clone()).collect(),
            reasons: Vec::new(),
            review: Vec::new(),
            files: None,
            omitted_files: None,
        };
        if predicted
            .and_then(|id| projected.get(id))
            .is_some_and(|ids| ids.len() > 1)
        {
            row.reasons.push("projected_id_collision");
        }
        let review = if options.preview {
            migration::review(package, to, predicted)
        } else {
            Ok(Vec::new())
        };
        row.status = review
            .and_then(|hints| {
                row.review = hints;
                classify(
                    package,
                    ambiguous,
                    &matches,
                    &target,
                    &mut row,
                    options.files,
                )
            })
            .unwrap_or_else(|reason| {
                consequences.push(Warning {
                    side: Some("comparison".to_owned()),
                    path: package.label.clone(),
                    reason,
                });
                incomplete = true;
                "incomplete"
            });
        conflict |= row.status == "conflict";
        rows.push(row);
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
        preview: options.preview,
        rows,
        warnings,
        code,
    })
}
