//! Resolve an explicit candidate without changing the client's search scope.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use crate::discovery::{self, Inventory};
use crate::{Agent, Context, Report, manifest, valid_name};

fn candidate(
    name: &str,
    path: &Path,
    agent: &Agent,
    inventory: &Inventory,
) -> Result<&'static str, &'static str> {
    let dir = std::path::absolute(path).map_err(|_| "invalid_path")?;
    if !discovery::directory(&dir)? {
        return Ok("missing");
    }
    let path = dir.join("SKILL.md");
    let meta = fs::symlink_metadata(&path).map_err(|err| match err.kind() {
        ErrorKind::NotFound => "missing",
        _ => "unreadable",
    })?;
    if discovery::linked(&meta) {
        return Err("link_skipped");
    }
    if !meta.is_file() {
        return Err("invalid_manifest");
    }
    let header = manifest::read(&path, &meta)?;
    let id = agent.id(&dir, &header.name).ok_or("invalid_name")?;
    if id != name {
        return Ok("name_mismatch");
    }
    let key = fs::canonicalize(&dir).map_err(|_| "unreadable")?;
    for package in &inventory.packages {
        if fs::canonicalize(&package.dir).map_err(|_| "unreadable")? == key {
            return Ok("in_scope");
        }
    }
    if inventory.report.incomplete {
        return Ok("unverified");
    }
    Ok("outside_scope")
}

/// Inspect one exact skill ID and optionally assess a separate package directory.
///
/// # Errors
///
/// Returns a usage error if the ID or selected search root is invalid.
pub fn explain_for(
    name: &str,
    agent: &Agent,
    context: &Context<'_>,
    path: Option<&Path>,
) -> Result<Report, &'static str> {
    if !valid_name(name) {
        return Err("Expected a skill name without paths or control characters.");
    }
    let mut inventory = discovery::scan(Some(name), agent, context)?;
    if let Some(dir) = path {
        inventory.report.candidate = Some(
            candidate(name, dir, agent, &inventory).unwrap_or_else(|reason| reason),
        );
    }
    Ok(inventory.report)
}
