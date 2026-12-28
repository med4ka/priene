//! Project each client's observed IDs onto the same set of profile columns.

use std::collections::BTreeMap;
use std::io::{self, Write};

use serde::Serialize;

use super::{Details, Document, NextStep, limitations};
use crate::{Agent, Checked, Context, Warning, discovery};

#[derive(Serialize)]
pub(super) struct Profile {
    agent: &'static str,
    boundary: &'static str,
    packages: usize,
    incomplete: bool,
    checked: Vec<Checked>,
}

type Locations = BTreeMap<&'static str, Vec<String>>;

#[derive(Serialize)]
pub(super) struct Skill {
    name: String,
    locations: Locations,
}

#[derive(Serialize)]
pub(super) struct Duplicate {
    agent: &'static str,
    name: String,
    paths: Vec<String>,
}

struct Survey {
    profiles: Vec<Profile>,
    ids: BTreeMap<String, Locations>,
    warnings: Vec<Warning>,
}

fn retry(warnings: &[Warning]) -> NextStep {
    let message = if warnings.iter().any(|w| w.reason == "overlapping_roots") {
        "Check the nested skill roots separately with --skills-dir before comparing copies."
    } else if warnings.iter().any(|w| {
        matches!(
            w.reason,
            "invalid_header" | "invalid_yaml" | "invalid_name" | "invalid_utf8"
        )
    }) {
        "Check the SKILL.md frontmatter, its YAML delimiters and the skill name. Then scan again."
    } else {
        return NextStep::retry();
    };
    NextStep::new("review_warnings", message)
}

impl Survey {
    fn collect(agents: &[Agent], context: &Context<'_>) -> Result<Self, &'static str> {
        let mut profiles = Vec::new();
        let mut ids = BTreeMap::<String, Locations>::new();
        let mut warnings = Vec::new();
        if agents.is_empty()
            || (agents.len() > 1 && agents.iter().any(|a| matches!(a, Agent::Custom(_))))
        {
            return Err("Choose named profiles or one skills directory.");
        }
        for (index, agent) in agents.iter().enumerate() {
            if agents[..index].contains(agent) {
                return Err("Repeated profile.");
            }
            let scan = discovery::scan(None, agent, context)?;
            let label = agent.label();
            profiles.push(Profile {
                agent: label,
                boundary: scan.report.boundary,
                packages: scan.packages.len(),
                incomplete: scan.report.incomplete,
                checked: scan.report.checked,
            });
            for mut warning in scan.report.warnings {
                warning.side = Some(label);
                warnings.push(warning);
            }
            // A shared directory can have different IDs under different profiles.
            for package in scan.packages {
                ids.entry(package.id)
                    .or_default()
                    .entry(label)
                    .or_default()
                    .push(package.label);
            }
        }
        Ok(Self {
            profiles,
            ids,
            warnings,
        })
    }

    fn document(self, doctor: bool) -> Document {
        let Self {
            profiles,
            ids,
            warnings,
        } = self;
        let incomplete = profiles.iter().any(|p| p.incomplete);
        let orca = profiles.iter().any(|p| p.agent == "orca");
        let review = !warnings.is_empty()
            || ids
                .values()
                .any(|locations| locations.values().any(|paths| paths.len() > 1));
        let details = if doctor {
            let mut duplicates = Vec::new();
            for (name, locations) in ids {
                for (agent, paths) in locations {
                    if paths.len() > 1 {
                        duplicates.push(Duplicate {
                            agent,
                            name: name.clone(),
                            paths,
                        });
                    }
                }
            }
            Details::Doctor {
                profiles,
                duplicates,
            }
        } else {
            let rows = ids
                .into_iter()
                .map(|(name, locations)| Skill { name, locations })
                .collect();
            Details::List { profiles, rows }
        };
        let (status, exit_code, next_step) = if incomplete {
            ("incomplete", 3, retry(&warnings))
        } else if doctor && review {
            (
                "review",
                2,
                NextStep::new(
                    "review_findings",
                    "Check SKILL.md names and descriptions. Compare duplicate locations before editing.",
                ),
            )
        } else if review {
            (
                "complete",
                0,
                NextStep::new("run_doctor", "Run priene doctor with the same profiles."),
            )
        } else {
            (
                if doctor { "clear" } else { "complete" },
                0,
                NextStep::new(
                    "check_picker",
                    "Confirm availability in the client's skill picker.",
                ),
            )
        };
        Document {
            schema_version: 1,
            mode: "read_only",
            status,
            exit_code,
            activation_checked: false,
            limitations: limitations(orca),
            details,
            warnings,
            next_step,
        }
    }
}

impl Document {
    /// Group package locations by exact ID and profile in a read-only scan.
    ///
    /// # Errors
    ///
    /// Returns a usage error for invalid roots or profile selections.
    pub fn list(agents: &[Agent], context: &Context<'_>) -> Result<Self, &'static str> {
        Ok(Survey::collect(agents, context)?.document(false))
    }

    /// Identify metadata issues and repeated IDs within each selected profile.
    ///
    /// # Errors
    ///
    /// Returns a usage error for invalid roots or profile selections.
    pub fn doctor(agents: &[Agent], context: &Context<'_>) -> Result<Self, &'static str> {
        Ok(Survey::collect(agents, context)?.document(true))
    }
}

pub(super) fn list_text(
    out: &mut impl Write,
    status: &str,
    profiles: &[Profile],
    rows: &[Skill],
) -> io::Result<()> {
    writeln!(out, "Skill IDs: {} ({status})", rows.len())?;
    // Keep free-form names last so their Unicode display width cannot shift a count.
    for profile in profiles {
        write!(out, "{}  ", profile.agent)?;
    }
    writeln!(out, "Skill")?;
    if rows.is_empty() {
        return writeln!(out, "No skills observed in the checked folders.");
    }
    for row in rows {
        for profile in profiles {
            let count = row.locations.get(profile.agent).map_or(0, Vec::len);
            let cell = match (count, profile.incomplete) {
                (0, true) => "?".to_owned(),
                (0, false) => "-".to_owned(),
                (_, true) => format!("{count}?"),
                (_, false) => count.to_string(),
            };
            write!(out, "{cell:>width$}  ", width = profile.agent.len())?;
        }
        writeln!(out, "{}", row.name)?;
    }
    writeln!(
        out,
        "Counts show locations. - means no match. ? means incomplete."
    )
}

pub(super) fn doctor_text(
    out: &mut impl Write,
    status: &str,
    profiles: &[Profile],
    duplicates: &[Duplicate],
) -> io::Result<()> {
    writeln!(out, "Skill check: {status}")?;
    for profile in profiles {
        let partial = if profile.incomplete {
            " (incomplete)"
        } else {
            ""
        };
        let suffix = if profile.packages == 1 { "" } else { "s" };
        writeln!(
            out,
            "  {}  {} package{suffix}{partial}",
            profile.agent, profile.packages
        )?;
    }
    if profiles.iter().all(|p| p.packages == 0) {
        writeln!(out, "No skills observed in the checked folders.")?;
    }
    for group in duplicates {
        writeln!(out, "  duplicate {}  {}", group.agent, group.name)?;
        for path in &group.paths {
            writeln!(out, "    {path}")?;
        }
    }
    Ok(())
}
