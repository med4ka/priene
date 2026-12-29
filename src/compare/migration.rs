//! Check source requirements against the destination's discovery rules.

use std::fs;
use std::io::Read;

use super::{Agent, Check, Package, Scope, manifest};

fn references(text: &str, variable: &str) -> bool {
    text.split('$').skip(1).any(|tail| {
        if let Some(braced) = tail.strip_prefix('{') {
            return braced
                .strip_prefix(variable)
                .is_some_and(|s| s.starts_with('}'));
        }
        tail.strip_prefix(variable)
            .is_some_and(|s| !s.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_'))
    })
}

/// Return fixed codes only. Never resolve a variable or evaluate the document.
pub(super) fn review(
    source: &Package,
    to: &Agent,
    predicted: Option<&str>,
) -> Check<Vec<&'static str>> {
    let initial = &source.manifest_metadata;
    if initial.len() > 1024 * 1024 {
        return Err("limit_reached");
    }
    if !crate::discovery::directory(&source.dir)? {
        return Err("changed_during_read");
    }
    let path = source.dir.join("SKILL.md");
    let mut bytes = vec![0; initial.len() as usize];
    manifest::open_checked(&path, initial)?
        .read_exact(&mut bytes)
        .map_err(|_| "changed_during_read")?;
    let current = fs::symlink_metadata(&path).map_err(|_| "changed_during_read")?;
    if !manifest::unchanged(initial, &current) {
        return Err("changed_during_read");
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| "invalid_utf8")?;
    let mut hints = Vec::new();
    match predicted {
        None => hints.push("target_id_missing"),
        Some(id) if id != source.id => hints.push("target_id_change"),
        _ => {}
    }
    match (source.scope, to) {
        (Scope::Explicit, _) | (_, Agent::Custom(_)) => hints.push("scope_unverified"),
        (Scope::Project(_), _) if to.project().is_empty() => hints.push("target_scope_unavailable"),
        (Scope::Personal, _) if to.personal().is_empty() => hints.push("target_scope_unavailable"),
        _ => {}
    }
    if !source.header.has_description {
        hints.push("missing_description");
    }
    if source.header.compatibility {
        hints.push("compatibility_declared");
    }
    if source.header.tools {
        hints.push("tools_declared");
    }
    if *to != Agent::Claude {
        if references(text, "CLAUDE_SKILL_DIR") {
            hints.push("claude_skill_dir");
        }
        if references(text, "CLAUDE_PLUGIN_ROOT") {
            hints.push("claude_plugin_root");
        }
    }
    if *to != Agent::Codex && references(text, "CODEX_HOME") {
        hints.push("codex_home");
    }
    Ok(hints)
}
