//! Check the running Priene executable and its companion skill independently.

use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Write};
use std::path::Path;

use serde::Serialize;

use super::{Details, Document, NextStep, limitations, validate_selection};
use crate::{Agent, Checked, Context, discovery};

#[derive(Serialize)]
pub(super) struct Profile {
    agent: String,
    status: &'static str,
    checked: Vec<Checked>,
    matches: Vec<String>,
}

// Only inspect the native executable name. A shell alias or launcher can take
// precedence independently, and a different binary must never be run as a probe.
fn path_status(executable: Option<&Path>, search: Option<&OsStr>) -> &'static str {
    let Some(search) = search.filter(|s| !s.is_empty()) else {
        return "not_found";
    };
    let Some(executable) = executable else {
        return "unverified";
    };
    let name = if cfg!(windows) {
        "priene.exe"
    } else {
        "priene"
    };
    for dir in env::split_paths(search) {
        match discovery::directory(&dir) {
            Ok(false) => continue,
            Err(_) => return "unverified",
            Ok(true) => {}
        }
        let file = dir.join(name);
        let meta = match fs::symlink_metadata(&file) {
            Ok(meta) => meta,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(_) => return "unverified",
        };
        if discovery::linked(&meta) {
            return "unverified";
        }
        if !meta.is_file() {
            continue;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if meta.permissions().mode() & 0o111 == 0 {
                continue;
            }
        }
        return match same_file::is_same_file(executable, file) {
            Ok(true) => "current",
            Ok(false) => "other",
            Err(_) => "unverified",
        };
    }
    "not_found"
}

impl Document {
    /// Inspect the first native Priene executable on PATH and look up the
    /// `priene` skill in each profile without starting a client or changing files.
    ///
    /// # Errors
    ///
    /// Returns a usage error for invalid roots or ambiguous profile selections.
    pub fn setup(
        agents: &[Agent],
        context: &Context<'_>,
        executable: Option<&Path>,
        search: Option<&OsStr>,
    ) -> Result<Self, &'static str> {
        validate_selection(agents)?;
        let path_status = path_status(executable, search);
        let mut profiles = Vec::new();
        let mut warnings = Vec::new();
        for agent in agents {
            let report = discovery::scan(Some("priene"), agent, context)?.report;
            let (status, _) = report.outcome();
            profiles.push(Profile {
                agent: agent.label().to_owned(),
                status,
                checked: report.checked,
                matches: report.matches,
            });
            for mut warning in report.warnings {
                warning.side = Some(agent.label().to_owned());
                warnings.push(warning);
            }
        }
        let (status, exit_code, next_step) = if profiles.iter().any(|p| p.status == "incomplete") {
            ("incomplete", 3, NextStep::retry())
        } else if path_status == "unverified" {
            (
                "incomplete",
                3,
                NextStep::new(
                    "check_path",
                    "Inspect relative, linked or inaccessible PATH entries before relying on the command name.",
                ),
            )
        } else if path_status == "other" {
            (
                "review",
                2,
                NextStep::new(
                    "check_binary",
                    "A different Priene executable comes first on PATH. Check its origin before using it.",
                ),
            )
        } else if path_status == "not_found" {
            (
                "review",
                2,
                NextStep::new(
                    "check_path",
                    "Use the trusted executable by absolute path or put its directory on PATH.",
                ),
            )
        } else if profiles.iter().any(|p| p.status != "found") || !warnings.is_empty() {
            (
                "review",
                2,
                NextStep::new(
                    "check_skill",
                    "Run priene explain priene with the affected profile and check its skill folders.",
                ),
            )
        } else {
            (
                "ready",
                0,
                NextStep::new(
                    "check_picker",
                    "Confirm Priene appears in the client's skill picker.",
                ),
            )
        };
        Ok(Self {
            schema_version: 1,
            mode: "read_only",
            status,
            exit_code,
            activation_checked: false,
            limitations: limitations(agents.contains(&Agent::Orca)),
            details: Details::Setup {
                version: env!("CARGO_PKG_VERSION"),
                path_status,
                profiles,
            },
            warnings,
            next_step,
        })
    }
}

pub(super) fn text(
    out: &mut impl Write,
    status: &str,
    version: &str,
    path_status: &str,
    profiles: &[Profile],
) -> io::Result<()> {
    writeln!(out, "Priene {version} setup ({status})")?;
    writeln!(out, "  CLI on PATH  {path_status}")?;
    for profile in profiles {
        writeln!(out, "  {} skill  {}", profile.agent, profile.status)?;
        for path in &profile.matches {
            writeln!(out, "    {path}")?;
        }
    }
    Ok(())
}
