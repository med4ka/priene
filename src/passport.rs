//! Compare portable skill inventories without retaining paths or copying instructions.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;

use same_file::Handle;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::discovery::{self, Scope};
use crate::integrity::{self, Check, io_error};
use crate::{Agent, Context, backup, manifest, valid_name};

const MAX_BYTES: usize = 4 * 1024 * 1024;

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Passport {
    schema_version: u8,
    agent: String,
    skills: Vec<Skill>,
}

#[derive(Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(deny_unknown_fields)]
struct Skill {
    name: String,
    scope: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    project_depth: Option<usize>,
    sha256: String,
}

impl Passport {
    fn capture(agent: &Agent, context: &Context<'_>) -> Check<Self> {
        if matches!(agent, Agent::Profile(_)) {
            return Err("unsupported_profile");
        }
        let scan = discovery::scan(None, agent, context).map_err(|_| "invalid_root")?;
        if scan.report.incomplete {
            return Err("incomplete_scan");
        }
        let mut available = 1024 * 1024 * 1024;
        let mut skills = Vec::with_capacity(scan.packages.len());
        for package in scan.packages {
            let header = package.dir.join("SKILL.md");
            let before = fs::symlink_metadata(&header).map_err(io_error)?;
            let meta = manifest::read(&header, &before)?;
            if agent.id(&package.dir, &meta.name) != Some(&package.id) {
                return Err("source_changed");
            }
            let files = integrity::snapshot_with_budget(&package.dir, None, &mut available)?;
            if !manifest::unchanged(&before, &fs::symlink_metadata(&header).map_err(io_error)?) {
                return Err("source_changed");
            }
            // Length prefixes distinguish adjacent names. The sorted paths use
            // portable separators and the digest excludes OS-specific mode bits.
            let mut hash = Sha256::new();
            for file in files {
                hash.update((file.path.len() as u64).to_be_bytes());
                hash.update(file.path.as_bytes());
                hash.update(file.size.to_be_bytes());
                hash.update(file.sha256.as_bytes());
            }
            let (scope, project_depth) = match package.scope {
                Scope::Personal => ("user", None),
                Scope::Project(depth) => ("project", Some(depth)),
                Scope::Explicit => ("custom", None),
            };
            skills.push(Skill {
                name: package.id,
                scope: scope.to_owned(),
                project_depth,
                sha256: format!("{:x}", hash.finalize()),
            });
        }
        skills.sort_unstable();
        Ok(Self {
            schema_version: 1,
            agent: agent.label().to_owned(),
            skills,
        })
    }

    fn load(path: &Path) -> Check<Self> {
        let path = std::path::absolute(path).map_err(io_error)?;
        if !discovery::directory(path.parent().ok_or("invalid_path")?)? {
            return Err("missing_parent");
        }
        let meta = fs::symlink_metadata(&path).map_err(io_error)?;
        if !meta.is_file() || discovery::linked(&meta) || meta.len() > MAX_BYTES as u64 {
            return Err("invalid_passport");
        }
        let mut bytes = vec![0; meta.len() as usize];
        manifest::open_checked(&path, &meta)?
            .read_exact(&mut bytes)
            .map_err(io_error)?;
        if !manifest::unchanged(&meta, &fs::symlink_metadata(&path).map_err(io_error)?) {
            return Err("source_changed");
        }
        let mut doc: Self = serde_json::from_slice(&bytes).map_err(|_| "invalid_passport")?;
        if doc.schema_version != 1 {
            return Err("unsupported_version");
        }
        let custom = doc.agent == "custom";
        if (!custom && Agent::named(&doc.agent).is_none()) || doc.skills.len() > 1_000 {
            return Err("invalid_passport");
        }
        for skill in &doc.skills {
            let scope_ok = if custom {
                skill.scope == "custom"
            } else {
                matches!(skill.scope.as_str(), "user" | "project")
            };
            if !valid_name(&skill.name)
                || !scope_ok
                || (skill.scope == "project") != skill.project_depth.is_some()
                || skill.sha256.len() != 64
                || !skill
                    .sha256
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            {
                return Err("invalid_passport");
            }
        }
        doc.skills.sort_unstable();
        Ok(doc)
    }
}

fn destination(path: &Path, agent: &Agent, context: &Context<'_>) -> Check<()> {
    let parent = path.parent().ok_or("invalid_path")?;
    if !discovery::directory(parent)? {
        return Err("missing_parent");
    }
    if backup::exists(path)? {
        return Err("destination_exists");
    }
    if integrity::staging(path)
        || path
            .file_name()
            .and_then(|s| s.to_str())
            .is_none_or(|s| s.eq_ignore_ascii_case("SKILL.md"))
    {
        return Err("unsafe_destination");
    }
    backup::validate_export_location(path, context)?;
    if let Agent::Custom(root) = agent {
        let root = fs::canonicalize(root).map_err(io_error)?;
        if fs::canonicalize(parent)
            .map_err(io_error)?
            .starts_with(root)
        {
            return Err("overlap");
        }
    }
    Ok(())
}

fn save(agent: &Agent, context: &Context<'_>, path: &Path, apply: bool) -> Check<Passport> {
    let path = backup::absolute(path)?;
    destination(&path, agent, context)?;
    let parent = path.parent().ok_or("invalid_path")?;
    let owner = Handle::from_path(parent).map_err(io_error)?;
    let passport = Passport::capture(agent, context)?;
    let bytes = serde_json::to_vec_pretty(&passport).map_err(|_| "invalid_passport")?;
    if bytes.len() > MAX_BYTES {
        return Err("limit_reached");
    }
    if apply {
        let mut file = tempfile::Builder::new()
            .prefix(".priene-")
            .tempfile_in(parent)
            .map_err(io_error)?;
        file.write_all(&bytes).map_err(io_error)?;
        file.as_file().sync_all().map_err(io_error)?;
        if Passport::capture(agent, context)? != passport {
            return Err("source_changed");
        }
        if !backup::same_dir(parent, &owner) {
            return Err("destination_changed");
        }
        destination(&path, agent, context)?;
        file.persist_noclobber(&path).map_err(|err| {
            if err.error.kind() == io::ErrorKind::AlreadyExists || backup::exists(&path) == Ok(true)
            {
                "destination_exists"
            } else {
                "exclusive_publish_failed"
            }
        })?;
        if Passport::load(&path).as_ref() != Ok(&passport) {
            return Err("published_unverified");
        }
    }
    Ok(passport)
}

#[derive(Serialize)]
struct Row {
    name: String,
    status: &'static str,
    before: usize,
    after: usize,
    scope_changed: bool,
}

fn changes(before: &Passport, after: &Passport) -> Vec<Row> {
    // Keep all copies. Pairing duplicates by directory would require storing private paths.
    let mut groups = BTreeMap::<&str, (Vec<&Skill>, Vec<&Skill>)>::new();
    for skill in &before.skills {
        groups.entry(&skill.name).or_default().0.push(skill);
    }
    for skill in &after.skills {
        groups.entry(&skill.name).or_default().1.push(skill);
    }
    groups
        .into_iter()
        .map(|(name, (left, right))| {
            let status = match (left.as_slice(), right.as_slice()) {
                (a, b) if a == b => "unchanged",
                ([], _) => "added",
                (_, []) => "missing",
                ([a], [b]) if a.sha256 != b.sha256 => "modified",
                ([_], [_]) => "scope_changed",
                _ => "conflict",
            };
            Row {
                name: name.to_owned(),
                status,
                before: left.len(),
                after: right.len(),
                scope_changed: matches!((left.as_slice(), right.as_slice()), ([a], [b])
                    if a.scope != b.scope || a.project_depth != b.project_depth),
            }
        })
        .collect()
}

/// A portable inventory report. The stored passport is a separate document.
#[derive(Serialize)]
pub struct Outcome {
    schema_version: u8,
    command: &'static str,
    action: &'static str,
    mode: &'static str,
    status: &'static str,
    exit_code: u8,
    activation_checked: bool,
    source: Option<String>,
    target: Option<String>,
    packages: usize,
    rows: Vec<Row>,
    reason: Option<&'static str>,
}

impl Outcome {
    fn new(
        action: &'static str,
        mode: &'static str,
        result: Check<(Passport, Option<Passport>)>,
    ) -> Self {
        let mut outcome = Self {
            schema_version: 1,
            command: "passport",
            action,
            mode,
            status: "incomplete",
            exit_code: 3,
            activation_checked: false,
            source: None,
            target: None,
            packages: 0,
            rows: Vec::new(),
            reason: None,
        };
        match result {
            Err(reason) => {
                outcome.reason = Some(reason);
                if reason == "destination_exists" {
                    outcome.status = "conflict";
                    outcome.exit_code = 2;
                }
            }
            Ok((before, after)) => {
                outcome.packages = before.skills.len();
                outcome.exit_code = 0;
                if let Some(after) = after {
                    outcome.rows = changes(&before, &after);
                    outcome.target = Some(after.agent);
                    if outcome.rows.iter().any(|row| row.status != "unchanged") {
                        outcome.status = "changes";
                        outcome.exit_code = 2;
                    } else {
                        outcome.status = "unchanged";
                    }
                } else {
                    outcome.status = if mode == "apply" { "saved" } else { "preview" };
                }
                outcome.source = Some(before.agent);
            }
        }
        outcome
    }

    /// Render one result without disclosing the passport's path or file digests.
    ///
    /// # Errors
    ///
    /// Returns an error if the complete result cannot be written.
    pub fn write(&self, mut out: impl Write, json: bool) -> io::Result<u8> {
        if json {
            serde_json::to_writer(&mut out, self)?;
            writeln!(out)?;
        } else if let Some(reason) = self.reason {
            writeln!(out, "{} ({reason})", self.status)?;
            if reason == "incomplete_scan" {
                writeln!(
                    out,
                    "Run priene doctor with the same profile before retrying."
                )?;
            } else if reason == "unsafe_destination" {
                writeln!(
                    out,
                    "Use --out with a new file in a private folder outside Git working trees and skill folders."
                )?;
            }
        } else {
            let source = self.source.as_deref().unwrap_or_default();
            writeln!(
                out,
                "{} ({} recorded packages in {source})",
                self.status, self.packages
            )?;
            if let Some(target) = &self.target {
                let changed = self.rows.iter().filter(|row| row.status != "unchanged");
                writeln!(
                    out,
                    "Changed IDs in {target}: {} of {}",
                    changed.clone().count(),
                    self.rows.len()
                )?;
                for row in changed {
                    write!(out, "  {}  {}", row.status, row.name)?;
                    if row.status == "conflict" {
                        write!(out, "  ({} before, {} now)", row.before, row.after)?;
                    } else if row.status == "modified" && row.scope_changed {
                        write!(out, "  (scope also changed)")?;
                    }
                    writeln!(out)?;
                }
            } else {
                writeln!(
                    out,
                    "Keep IDs and digests private. A passport cannot restore files."
                )?;
            }
            writeln!(out, "Local files only. Client activation was not checked.")?;
        }
        out.flush()?;
        Ok(self.exit_code)
    }
}

/// Preview an inventory or publish it to a new file after verifying a second scan.
pub fn export(agent: &Agent, context: &Context<'_>, path: &Path, apply: bool) -> Outcome {
    let mode = if apply { "apply" } else { "preview" };
    let result = save(agent, context, path, apply).map(|doc| (doc, None));
    Outcome::new("export", mode, result)
}

/// Compare a saved passport with one live profile explicitly selected by the caller.
pub fn check(agent: &Agent, context: &Context<'_>, path: &Path) -> Outcome {
    let result = Passport::load(path)
        .and_then(|old| Passport::capture(agent, context).map(|new| (old, Some(new))));
    Outcome::new("check", "read_only", result)
}

/// Compare two saved inventories without consulting installed skills.
pub fn diff(old: &Path, new: &Path) -> Outcome {
    let result =
        Passport::load(old).and_then(|old| Passport::load(new).map(|new| (old, Some(new))));
    Outcome::new("diff", "read_only", result)
}
