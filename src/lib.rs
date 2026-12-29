//! Read-only discovery of local agent skills for a specified working directory.

mod agents;
pub mod backup;
mod compare;
mod discovery;
mod integrity;
mod manifest;
pub mod passport;
pub mod report;
mod resolve;
pub mod restore;

pub use agents::{Agent, AgentProfile};
pub use compare::{CompareOptions, Comparison, FileChange, Row, compare, compare_packages};
pub use resolve::explain_for;

use std::path::Path;

use serde::Serialize;

/// A root inspected by discovery, identified relative to its scope.
#[derive(Serialize)]
pub struct Checked {
    pub path: String,
    pub state: &'static str,
}

/// A machine-readable diagnostic without OS messages or absolute paths.
#[derive(Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct Warning {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub side: Option<String>,
    pub path: String,
    pub reason: &'static str,
}

/// A point-in-time view of the locations checked, with paths relative to their scope.
#[derive(Default)]
pub struct Report {
    pub boundary: &'static str,
    pub checked: Vec<Checked>,
    pub matches: Vec<String>,
    pub warnings: Vec<Warning>,
    pub incomplete: bool,
    pub candidate: Option<&'static str>,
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

    fn warn(&mut self, label: &str, reason: &'static str) {
        self.warnings.push(Warning {
            side: None,
            path: label.to_owned(),
            reason,
        });
    }

    fn skip(&mut self, label: &str, reason: &'static str) {
        self.incomplete = true;
        self.warn(label, reason);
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
    let context = Context {
        cwd,
        home,
        codex_home,
    };
    explain_for(name, &Agent::Codex, &context, None)
}

/// Paths supplied by the caller so isolated scans never need to change process state.
pub struct Context<'a> {
    pub cwd: &'a Path,
    pub home: Option<&'a Path>,
    pub codex_home: Option<&'a Path>,
}

fn valid_name(name: &str) -> bool {
    !name.trim().is_empty() && !name.contains(['/', '\\']) && !name.chars().any(char::is_control)
}
