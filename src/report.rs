//! Render one read-only assessment for either a person or an agent.

use std::io::{self, Write};
use std::path::{Component, Path};

use serde::Serialize;

use crate::{Agent, Checked, Comparison, Report, Row, Warning};

mod comparison;
mod inventory;
mod setup;

#[derive(Serialize)]
struct Candidate {
    reason: &'static str,
    path: String,
}

#[derive(Serialize)]
struct NextStep {
    action: &'static str,
    message: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<String>,
}

impl NextStep {
    fn new(action: &'static str, message: &'static str) -> Self {
        Self {
            action,
            message,
            path: None,
        }
    }

    fn retry() -> Self {
        Self::new(
            "review_warnings",
            "Resolve the warnings and repeat the check.",
        )
    }
}

#[derive(Serialize)]
#[serde(tag = "command", rename_all = "lowercase")]
enum Details {
    Quick {
        detected: Vec<String>,
        shared_roots: usize,
        skill_ids: usize,
        duplicate_groups: usize,
    },
    Setup {
        version: &'static str,
        path_status: &'static str,
        profiles: Vec<setup::Profile>,
    },
    List {
        profiles: Vec<inventory::Profile>,
        rows: Vec<inventory::Skill>,
    },
    Doctor {
        profiles: Vec<inventory::Profile>,
        duplicates: Vec<inventory::Duplicate>,
    },
    Explain {
        agent: String,
        query: String,
        boundary: &'static str,
        scope: &'static [&'static str],
        checked: Vec<Checked>,
        matches: Vec<String>,
        candidate: Option<Candidate>,
    },
    Migrate {
        from: String,
        to: String,
        summary: comparison::Summary,
        rows: Vec<Row>,
    },
    Compare {
        from: String,
        to: String,
        rows: Vec<Row>,
    },
}

/// The exit code, evidence and recommendation describe the same scan.
#[derive(Serialize)]
pub struct Document {
    schema_version: u8,
    mode: &'static str,
    status: &'static str,
    exit_code: u8,
    activation_checked: bool,
    limitations: &'static [&'static str],
    #[serde(flatten)]
    details: Details,
    warnings: Vec<Warning>,
    next_step: NextStep,
}

fn limitations(orca: bool) -> &'static [&'static str] {
    if orca {
        &["orca_shared_only", "local_files_only"]
    } else {
        &["local_files_only"]
    }
}

fn validate_selection(agents: &[Agent]) -> Result<(), &'static str> {
    if agents.is_empty()
        || (agents.len() > 1 && agents.iter().any(|a| matches!(a, Agent::Custom(_))))
    {
        return Err("Choose named profiles or one skills directory.");
    }
    for (index, agent) in agents.iter().enumerate() {
        if agents[..index]
            .iter()
            .any(|other| other.label() == agent.label())
        {
            return Err("Repeated profile.");
        }
    }
    Ok(())
}

// A user-supplied candidate might be anywhere on disk. Only reveal a relative
// project hint when its parent is a known skill root under the working folder.
fn project_hint(agent: &Agent, cwd: &Path, candidate: &Path) -> Option<String> {
    let folder = std::path::absolute(candidate).ok()?;
    let root = folder.parent()?;
    let depth = agent
        .project()
        .into_iter()
        .filter(|suffix| root.ends_with(suffix))
        .map(|suffix| Path::new(suffix).components().count())
        .max()?;
    let project = root.ancestors().nth(depth)?;
    let base = std::path::absolute(cwd).ok()?;
    let relative = project.strip_prefix(base).ok()?;
    if relative
        .components()
        .any(|c| !matches!(c, Component::Normal(_)))
    {
        return None;
    }
    let path = relative.to_str()?;
    if path.chars().any(char::is_control) {
        return None;
    }
    Some(format!("cwd:/{}", path.replace('\\', "/")))
}

fn advice(code: u8, candidate: Option<&Candidate>, hint: Option<String>) -> NextStep {
    match (code, candidate.map(|c| c.reason)) {
        (3, _) => NextStep::retry(),
        (2, _) => NextStep::new(
            "compare_copies",
            "Compare the listed copies before changing either one.",
        ),
        (_, Some("name_mismatch")) => NextStep::new(
            "check_name",
            "Check the candidate's name and client-specific ID.",
        ),
        (1, Some("outside_scope")) if hint.is_some() => NextStep {
            action: "check_from_directory",
            message: "Check the project folder that owns the candidate.",
            path: hint,
        },
        (_, Some(reason)) if !matches!(reason, "in_scope" | "outside_scope") => NextStep::new(
            "check_candidate",
            "Check the candidate folder and its manifest.",
        ),
        (0, _) => NextStep::new(
            "check_picker",
            "Check the skill picker in the same working directory.",
        ),
        _ => NextStep::new(
            "verify_location",
            "Check the exact skill name and the package location.",
        ),
    }
}

impl Document {
    /// Summarize a search without exposing the caller's absolute candidate path.
    pub fn explain(
        agent: &Agent,
        query: String,
        cwd: &Path,
        path: Option<&Path>,
        report: Report,
    ) -> Self {
        let (status, exit_code) = report.outcome();
        let hint = path
            .filter(|_| report.candidate == Some("outside_scope"))
            .and_then(|dir| project_hint(agent, cwd, dir));
        let candidate = report.candidate.map(|reason| Candidate {
            reason,
            path: "candidate:/SKILL.md".to_owned(),
        });
        let next_step = advice(exit_code, candidate.as_ref(), hint);
        Self {
            schema_version: 1,
            mode: "read_only",
            status,
            exit_code,
            activation_checked: false,
            limitations: limitations(*agent == Agent::Orca),
            details: Details::Explain {
                agent: agent.label().to_owned(),
                query,
                boundary: report.boundary,
                scope: if matches!(agent, Agent::Custom(_)) {
                    &["custom"]
                } else if agent.project().is_empty() {
                    &["user"]
                } else if agent.personal().is_empty() {
                    &["project"]
                } else {
                    &["project", "user"]
                },
                checked: report.checked,
                matches: report.matches,
                candidate,
            },
            warnings: report.warnings,
            next_step,
        }
    }

    /// Preserve every source row, including conflicts in an incomplete scan.
    pub fn compare(from: &Agent, to: &Agent, result: Comparison) -> Self {
        let summary = comparison::Summary::new(&result.rows);
        let (status, next_step) = match result.code {
            3 => ("incomplete", NextStep::retry()),
            2 => (
                "conflict",
                NextStep::new(
                    "review_conflicts",
                    "Keep both versions and review conflicts before moving packages.",
                ),
            ),
            _ if result.preview && result.rows.is_empty() => (
                "complete",
                NextStep::new(
                    "verify_location",
                    "No source packages found. Check the selected source and working directory.",
                ),
            ),
            _ if result.preview && summary.review > 0 => (
                "complete",
                NextStep::new(
                    "review_compatibility",
                    "Review the flagged requirements before moving any packages.",
                ),
            ),
            _ if result.preview && summary.source_only == 0 => (
                "complete",
                NextStep::new(
                    "check_picker",
                    "Check the destination client's skill list before making another copy.",
                ),
            ),
            _ => (
                "complete",
                NextStep::new(
                    "review_packages",
                    "Preserve source-only packages and check the destination client.",
                ),
            ),
        };
        Self {
            schema_version: 1,
            mode: "read_only",
            status,
            exit_code: result.code,
            activation_checked: false,
            limitations: limitations(*from == Agent::Orca || *to == Agent::Orca),
            details: if result.preview {
                Details::Migrate {
                    from: from.label().to_owned(),
                    to: to.label().to_owned(),
                    rows: result.rows,
                    summary,
                }
            } else {
                Details::Compare {
                    from: from.label().to_owned(),
                    to: to.label().to_owned(),
                    rows: result.rows,
                }
            },
            warnings: result.warnings,
            next_step,
        }
    }

    /// Write exactly one assessment and return the corresponding process status.
    ///
    /// # Errors
    ///
    /// Returns an error if the output stream cannot accept the complete report.
    pub fn write(&self, mut out: impl Write, json: bool) -> io::Result<u8> {
        if json {
            serde_json::to_writer(&mut out, self)?;
            writeln!(out)?;
        } else {
            self.text(&mut out)?;
        }
        out.flush()?;
        Ok(self.exit_code)
    }

    fn text(&self, out: &mut impl Write) -> io::Result<()> {
        match &self.details {
            Details::Quick {
                detected,
                shared_roots,
                skill_ids,
                duplicate_groups,
            } => {
                writeln!(out, "Quick check ({})", self.status)?;
                let names = if detected.is_empty() {
                    "none observed".to_owned()
                } else {
                    detected.join(", ")
                };
                writeln!(out, "  Agent-specific folders: {names}")?;
                writeln!(
                    out,
                    "  Shared roots: {shared_roots}  Skill IDs: {skill_ids}  Duplicate groups: {duplicate_groups}"
                )?;
                writeln!(out, "Folders do not confirm installation or activation.")?;
            }
            Details::Setup {
                version,
                path_status,
                profiles,
            } => {
                setup::text(out, self.status, version, path_status, profiles)?;
            }
            Details::List { profiles, rows } => {
                inventory::list_text(out, self.status, profiles, rows)?;
            }
            Details::Doctor {
                profiles,
                duplicates,
            } => {
                inventory::doctor_text(out, self.status, profiles, duplicates)?;
            }
            Details::Explain {
                query,
                boundary,
                checked,
                matches,
                candidate,
                ..
            } => {
                writeln!(out, "{}: {query} ({boundary})", self.status)?;
                for root in checked {
                    writeln!(out, "  checked {} ({})", root.path, root.state)?;
                }
                for path in matches {
                    writeln!(out, "  match {path}")?;
                }
                if let Some(candidate) = candidate {
                    writeln!(out, "  candidate {}", candidate.reason)?;
                }
            }
            Details::Compare { rows, .. } => {
                writeln!(out, "Source packages: {}", rows.len())?;
                let count = |status: &str| rows.iter().filter(|row| row.status == status).count();
                let conflicts = count("conflict");
                let suffix = if conflicts == 1 { "" } else { "s" };
                writeln!(
                    out,
                    "{} source only  {} identical  {} shared  {conflicts} conflict{suffix}  {} incomplete",
                    count("source_only"),
                    count("identical"),
                    count("shared"),
                    count("incomplete")
                )?;
                comparison::rows(out, rows)?;
            }
            Details::Migrate {
                from,
                to,
                summary,
                rows,
            } => {
                writeln!(out, "Migration preview  {from} -> {to}")?;
                summary.text(out)?;
                comparison::rows(out, rows)?;
                writeln!(out, "No files changed.")?;
            }
        }
        for warning in &self.warnings {
            write!(out, "  warning ")?;
            if let Some(side) = &warning.side {
                write!(out, "{side} ")?;
            }
            writeln!(out, "{} {}", warning.reason, warning.path)?;
        }
        writeln!(out, "{}", self.next_step.message)?;
        if let Some(path) = &self.next_step.path {
            writeln!(out, "  {path}")?;
        }
        if self.limitations.contains(&"orca_shared_only") {
            writeln!(
                out,
                "Orca: shared folders only. Check the selected host agent separately."
            )?;
        }
        writeln!(
            out,
            "Local files only. Client activation and plugin sources were not checked."
        )
    }
}
