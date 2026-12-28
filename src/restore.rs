//! Restore a verified package into a new client location without reading its origin.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::backup::{self, Inventory, exists, project_component};
use crate::integrity::{self, Check, component, io_error};
use crate::{Agent, Context, Report, discovery, manifest};

const MAX_MANIFEST: u64 = 64 * 1024 * 1024;

struct Archive {
    dir: PathBuf,
    encoded: Vec<u8>,
    data: Inventory,
    permissions_portable: bool,
}

fn read_inventory(dir: &Path) -> Check<(Inventory, Vec<u8>)> {
    if integrity::staging(dir) || !discovery::directory(dir)? {
        return Err("invalid_archive");
    }
    let path = dir.join("manifest.json");
    let meta = fs::symlink_metadata(&path).map_err(io_error)?;
    if !meta.is_file() || discovery::linked(&meta) || meta.len() > MAX_MANIFEST {
        return Err("invalid_manifest");
    }
    let mut encoded = vec![0; meta.len() as usize];
    manifest::open_checked(&path, &meta)?
        .read_exact(&mut encoded)
        .map_err(io_error)?;
    let data: Inventory = serde_json::from_slice(&encoded).map_err(|_| "invalid_manifest")?;
    if data.schema_version != 1 {
        return Err("unsupported_version");
    }
    if data.files.is_empty() || data.files.len() > 10_000 || data.created_unix == 0 {
        return Err("invalid_manifest");
    }
    component(&data.folder)?;
    if !matches!(data.scope.as_str(), "project" | "user")
        || (data.scope == "user" && !data.project_prefix.is_empty())
    {
        return Err("invalid_scope");
    }
    if !data.project_prefix.is_empty() {
        for part in data.project_prefix.split('/') {
            project_component(part)?;
        }
    }
    Ok((data, encoded))
}

impl Archive {
    fn open(path: &Path) -> Check<Self> {
        let dir = backup::absolute(path)?;
        let (mut data, encoded) = read_inventory(&dir)?;
        let agent = Agent::named(&data.agent).ok_or("unknown_source")?;
        let mut permissions_portable = true;
        for file in &mut data.files {
            if file.executable.is_some_and(|mask| mask & !0o111 != 0) {
                return Err("invalid_permissions");
            }
            if cfg!(unix) != file.executable.is_some() {
                permissions_portable = false;
                file.executable = if cfg!(unix) { Some(0) } else { None };
            }
        }

        // Inventory paths are evidence only. The walker obtains every path from
        // the filesystem, then compares the complete ordered list to the manifest.
        backup::verify_archive(&dir, &data, &encoded)?;
        let path = dir.join("files/SKILL.md");
        let meta = fs::symlink_metadata(&path).map_err(io_error)?;
        if !meta.is_file() || discovery::linked(&meta) {
            return Err("invalid_header");
        }
        let header = manifest::read(&path, &meta)?;
        if header.name != data.name
            || (!data.name.is_empty() && !crate::valid_name(&data.name))
            || agent.id(Path::new(&data.folder), &header.name) != Some(data.id.as_str())
        {
            return Err("identity_mismatch");
        }
        Ok(Self {
            dir,
            encoded,
            data,
            permissions_portable,
        })
    }
}

struct Destination<'a> {
    agent: &'a Agent,
    roots: Vec<PathBuf>,
    base: PathBuf,
    package: PathBuf,
    label: String,
}

impl<'a> Destination<'a> {
    fn resolve(archive: &Archive, context: &Context<'_>, agent: &'a Agent) -> Check<Self> {
        let data = &archive.data;
        let (base, label) = if data.scope == "user" {
            let home = context
                .home
                .filter(|p| p.is_absolute())
                .ok_or("unknown_home")?;
            (backup::absolute(home)?, "user")
        } else {
            let cwd = backup::absolute(context.cwd)?;
            if !discovery::directory(&cwd)? {
                return Err("invalid_cwd");
            }
            let mut report = Report::default();
            let boundary = discovery::boundary(&cwd, &mut report);
            if report.incomplete {
                return Err("unknown_boundary");
            }
            let label = if report.boundary == "repo" {
                "repo"
            } else {
                "cwd"
            };
            (boundary, label)
        };
        if !discovery::directory(&base)? || integrity::staging(&base) {
            return Err("unsafe_destination");
        }
        let key = fs::canonicalize(&base).map_err(io_error)?;
        if key.starts_with(fs::canonicalize(&archive.dir).map_err(io_error)?) {
            return Err("overlap");
        }
        for dir in base.ancestors() {
            if exists(&dir.join("SKILL.md"))? {
                return Err("nested_manifest");
            }
        }
        let scope = base.join(&data.project_prefix);
        backup::outside_skill_roots(&scope, context)?;
        // A project rooted at the user's home would install a global skill.
        if data.scope == "project" {
            if let Some(home) = context.home.filter(|h| h.is_absolute()) {
                if scope == home
                    || (discovery::directory(&scope)?
                        && discovery::directory(home)?
                        && same_file::is_same_file(&scope, home).map_err(io_error)?)
                {
                    return Err("ambiguous_scope");
                }
            }
        }
        // Write only to the primary root. Other roots in this scope may
        // already provide the same skill even when the primary is absent.
        let locations = if data.scope == "user" {
            agent.personal()
        } else {
            agent.project()
        };
        let mut roots: Vec<_> = locations.iter().map(|root| scope.join(root)).collect();
        if data.scope == "user" && *agent == Agent::Codex {
            if let Some(home) = context.codex_home.filter(|dir| !dir.as_os_str().is_empty()) {
                roots.push(home.join("skills"));
            }
        }
        let mut relative = PathBuf::from(&data.project_prefix);
        relative.push(locations.first().ok_or("unsupported_target")?);
        relative.push(&data.folder);
        let package = base.join(&relative);
        let label = format!("{label}:/{}", relative.to_string_lossy().replace('\\', "/"));
        Ok(Self {
            agent,
            roots,
            base,
            package,
            label,
        })
    }

    // Publish the first missing component in one rename. This leaves no partial
    // project hierarchy when copying or validating the package fails.
    fn publication(&self, data: &Inventory) -> Check<PathBuf> {
        let relative = self
            .package
            .strip_prefix(&self.base)
            .map_err(|_| "invalid_scope")?;
        let mut path = self.base.clone();
        for part in relative.iter() {
            path.push(part);
            if !exists(&path)? {
                let id = self.agent.id(&self.package, &data.name).unwrap_or(&data.id);
                for root in &self.roots {
                    let inv = discovery::scan_root(root, self.agent, id);
                    if !inv.packages.is_empty() {
                        return Err("destination_exists");
                    }
                    if inv.report.incomplete {
                        return Err("incomplete_target");
                    }
                }
                return Ok(path);
            }
            if path == self.package {
                return Err("destination_exists");
            }
            if !discovery::directory(&path)?
                || exists(&path.join(".git"))?
                || exists(&path.join("SKILL.md"))?
            {
                return Err("unsafe_destination");
            }
        }
        Err("destination_exists")
    }

    fn publish(&self, archive: &Archive, context: &Context<'_>, out: &Path) -> Check<()> {
        let data = &archive.data;
        let tail = self
            .package
            .strip_prefix(out)
            .map_err(|_| "invalid_scope")?;
        backup::transaction_in(&self.base, out, |stage| {
            let mut copy = stage.to_owned();
            for part in tail.iter() {
                copy.push(part);
                fs::create_dir(&copy).map_err(io_error)?;
            }
            let files = integrity::snapshot_into(&archive.dir.join("files"), Some(&copy))?;
            if files != data.files {
                return Err("source_changed");
            }
            integrity::verify(&copy, &data.files)?;
            backup::verify_archive(&archive.dir, data, &archive.encoded)?;
            let latest = Self::resolve(archive, context, self.agent)?;
            if latest.package != self.package || latest.publication(data)? != out {
                return Err("destination_changed");
            }
            Ok(())
        })?;
        integrity::verify(&self.package, &data.files).map_err(|_| "published_unverified")
    }
}

/// A verified restore confirms file integrity only. The client may still need configuration.
#[derive(Serialize)]
pub struct Outcome {
    schema_version: u8,
    command: &'static str,
    mode: &'static str,
    to: &'static str,
    status: &'static str,
    exit_code: u8,
    scope: Option<String>,
    destination: Option<String>,
    file_count: usize,
    bytes: u64,
    verified: bool,
    activation_checked: bool,
    reason: Option<&'static str>,
    warnings: Vec<&'static str>,
    next_step: &'static str,
}

/// Restore into Codex using the original single-target interface.
pub fn restore(context: &Context<'_>, path: &Path, apply: bool) -> Outcome {
    restore_to(context, path, apply, &Agent::Codex)
}

/// Preview or apply a verified backup for Codex, Claude Code or OpenCode.
pub fn restore_to(context: &Context<'_>, path: &Path, apply: bool, agent: &Agent) -> Outcome {
    let mut report = Outcome {
        schema_version: 1,
        command: "restore",
        mode: if apply { "apply" } else { "preview" },
        to: agent.label(),
        status: "preview",
        exit_code: 0,
        scope: None,
        destination: None,
        file_count: 0,
        bytes: 0,
        verified: false,
        activation_checked: false,
        reason: None,
        warnings: vec![
            "Only restore backups from a trusted source. Client activation was not checked.",
        ],
        next_step: "Review the destination and scope before using --apply.",
    };
    let result = (|| {
        if !matches!(agent, Agent::Codex | Agent::Claude | Agent::OpenCode) {
            return Err("unsupported_target");
        }
        let archive = Archive::open(path)?;
        let data = &archive.data;
        let target = Destination::resolve(&archive, context, agent)?;
        report.file_count = data.files.len();
        report.bytes = data.files.iter().map(|f| f.size).sum();
        report.scope = Some(data.scope.clone());
        report.destination = Some(target.label.clone());
        if !archive.permissions_portable {
            report
                .warnings
                .push("Check execute permissions after changing operating systems.");
        }
        if data.name.is_empty() && *agent == Agent::Codex {
            report
                .warnings
                .push("SKILL.md is missing a name. Codex discovery requires one.");
        }
        if data.agent != agent.label() {
            report
                .warnings
                .push("Check client-specific requirements before invoking the skill.");
        }
        let out = target.publication(data)?;
        if apply {
            target.publish(&archive, context, &out)?;
            report.verified = true;
            report.status = "restored";
            report.next_step = "Check discovery in the target client from the restored scope.";
        }
        Ok(())
    })();
    if let Err(reason) = result {
        report.reason = Some(reason);
        if reason == "destination_exists" {
            report.status = "conflict";
            report.exit_code = 2;
            report.next_step =
                "Keep the existing copy and compare the packages before making changes.";
        } else {
            report.exit_code = 3;
            report.status = "incomplete";
            report.next_step = match reason {
                "published_unverified" => {
                    "Inspect the destination before using any restored files."
                }
                "cleanup_failed" | "cleanup_unverified" => {
                    "Inspect the target root for a leftover staging folder."
                }
                _ => "Check the backup and destination, then preview again.",
            };
        }
    }
    report
}

impl Outcome {
    /// Emit one restore result and its process exit code.
    ///
    /// # Errors
    ///
    /// Returns an error when the complete report cannot be written.
    pub fn write(&self, mut out: impl Write, json: bool) -> io::Result<u8> {
        if json {
            serde_json::to_writer(&mut out, self)?;
            writeln!(out)?;
        } else {
            writeln!(
                out,
                "{} ({} files, {} bytes)",
                self.status, self.file_count, self.bytes
            )?;
            if let Some(label) = &self.destination {
                writeln!(out, "  destination {label}")?;
            }
            if let Some(reason) = self.reason {
                writeln!(out, "  {reason}")?;
            }
            for warning in &self.warnings {
                writeln!(out, "  {warning}")?;
            }
            writeln!(out, "{}", self.next_step)?;
        }
        out.flush()?;
        Ok(self.exit_code)
    }
}
