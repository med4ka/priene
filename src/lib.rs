//! Read-only discovery of local Codex skills for a specified working directory.

mod discovery;
mod manifest;

use std::path::Path;

/// A point-in-time view of the locations checked, with paths relative to their scope.
#[derive(Default)]
pub struct Report {
    pub boundary: &'static str,
    pub checked: Vec<String>,
    pub matches: Vec<String>,
    pub warnings: Vec<String>,
    pub incomplete: bool,
}

impl Report {
    /// Partial evidence takes precedence over a count of visible matches.
    pub fn outcome(&self) -> (&'static str, u8) {
        match (self.incomplete, self.matches.len()) {
            (true, _) => ("incomplete", 3),
            (_, 0) => ("not_found", 1),
            (_, 1) => ("found", 0),
            _ => ("multiple", 2),
        }
    }

    fn skip(&mut self, label: &str, reason: &str) {
        self.incomplete = true;
        self.warnings.push(format!("{reason} {label}"));
    }
}

/// Inspect project and personal roots without invoking the client or loading scripts.
///
/// # Errors
///
/// Returns a usage error if the query or working directory cannot be used.
pub fn explain(
    name: &str,
    cwd: &Path,
    home: Option<&Path>,
    codex_home: Option<&Path>,
) -> Result<Report, &'static str> {
    if name.trim().is_empty() || name.contains(['/', '\\']) || name.chars().any(char::is_control) {
        return Err("Expected a skill name without paths or control characters.");
    }
    discovery::scan(name, cwd, home, codex_home)
}
