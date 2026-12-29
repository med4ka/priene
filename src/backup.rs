//! Preview or publish one selected package. No backup is written during discovery.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use same_file::Handle;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::integrity::{self, Check, Entry, component, io_error};
use crate::{Agent, Context, Report, discovery, manifest};

#[cfg(test)]
mod tests;

const PRIVACY: &str = "Backups are unencrypted and include hidden files. Use a private folder on a separate device when possible.";

#[derive(Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Inventory {
    pub(crate) schema_version: u8,
    pub(crate) agent: String,
    pub(crate) scope: String,
    pub(crate) project_prefix: String,
    pub(crate) folder: String,
    pub(crate) name: String,
    pub(crate) id: String,
    pub(crate) created_unix: u64,
    pub(crate) files: Vec<Entry>,
}

pub(crate) fn absolute(path: &Path) -> Check<PathBuf> {
    if path.as_os_str().is_empty() || path.components().any(|c| c == Component::ParentDir) {
        return Err("invalid_path");
    }
    let full = std::path::absolute(path).map_err(io_error)?;
    for part in full.components() {
        if let Component::Normal(name) = part {
            component(name.to_str().ok_or("unsafe_name")?)?;
        }
    }
    Ok(full)
}

pub(crate) fn exists(path: &Path) -> Check<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(io_error(err)),
    }
}

pub(crate) fn reserved(part: &str) -> bool {
    let lower = part.to_ascii_lowercase();
    lower.starts_with(".priene-")
        || matches!(
            lower.as_str(),
            ".agents"
                | ".agent"
                | ".codex"
                | ".claude"
                | ".opencode"
                | ".github"
                | ".hermes"
                | ".gemini"
                | ".copilot"
        )
}

// Apply the same prefix rules before saving and when reading an archive.
pub(crate) fn project_component(part: &str) -> Check<()> {
    component(part)?;
    if reserved(part) {
        return Err("invalid_scope");
    }
    Ok(())
}

// Match the selected directory against known roots without opening unrelated packages.
fn scope(agent: &Agent, context: &Context<'_>, source: &Path) -> Check<(&'static str, String)> {
    let cwd = discovery::working_directory(context.cwd).map_err(|_| "invalid_cwd")?;
    let mut report = Report::default();
    let root = discovery::boundary(&cwd, &mut report);
    if report.incomplete {
        return Err("unknown_boundary");
    }
    // The home directory can also be the working directory. Its shared
    // skill roots must retain their personal scope after a transfer.
    let mut roots = Vec::new();
    if let Some(home) = context.home.filter(|p| p.is_absolute()) {
        for suffix in agent.personal() {
            roots.push((home.join(suffix), None));
        }
    }
    if *agent == Agent::Codex {
        if let Some(home) = context.codex_home.filter(|p| p.is_absolute()) {
            roots.push((home.join("skills"), None));
        }
    }
    for dir in cwd.ancestors() {
        for suffix in agent.project() {
            roots.push((dir.join(suffix), Some(dir)));
        }
        if dir == root {
            break;
        }
    }
    let mut matching = roots.iter().filter(|(path, _)| source.starts_with(path));
    if let Some((location, project)) = matching.next() {
        // A repository nested in a personal skill root would make the same
        // package eligible for two different restore destinations.
        if matching.any(|(other, _)| other != location) {
            return Err("ambiguous_layout");
        }
        let relative = source.strip_prefix(location).map_err(|_| "outside_scope")?;
        let depth = relative.components().count();
        if !(1..=8).contains(&depth) || (*agent == Agent::Antigravity && depth != 1) {
            return Err("ambiguous_layout");
        }
        for parent in source.ancestors().skip(1).take(depth) {
            if exists(&parent.join("SKILL.md"))? {
                return Err("nested_manifest");
            }
        }
        if let Some(project) = project {
            let prefix = project.strip_prefix(&root).map_err(|_| "invalid_scope")?;
            for part in prefix.iter() {
                project_component(part.to_str().ok_or("unsafe_name")?)?;
            }
            return Ok(("project", prefix.to_string_lossy().replace('\\', "/")));
        }
        return Ok(("user", String::new()));
    }
    Err("outside_scope")
}

fn destination(path: &Path, source: &Path, context: &Context<'_>) -> Check<()> {
    if integrity::staging(path) {
        return Err("reserved_destination");
    }
    let parent = path.parent().ok_or("invalid_destination")?;
    component(
        path.file_name()
            .and_then(|s| s.to_str())
            .ok_or("unsafe_name")?,
    )?;
    if !discovery::directory(parent)? {
        return Err("missing_parent");
    }
    if exists(path)? {
        return Err("destination_exists");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if fs::metadata(parent).map_err(io_error)?.permissions().mode() & 0o022 != 0 {
            return Err("shared_parent");
        }
    }
    let source_key = fs::canonicalize(source).map_err(io_error)?;
    let parent_key = fs::canonicalize(parent).map_err(io_error)?;
    if parent_key.starts_with(source_key) {
        return Err("overlap");
    }
    validate_export_location(path, context)
}

/// Keep backups and passports outside working trees and skill packages.
/// Linked worktrees use a `.git` file, so any marker is enough to stop the export.
pub(crate) fn validate_export_location(path: &Path, context: &Context<'_>) -> Check<()> {
    for dir in path.ancestors().skip(1) {
        if exists(&dir.join(".git"))? || exists(&dir.join("SKILL.md"))? {
            return Err("unsafe_destination");
        }
    }
    outside_skill_roots(path, context)
}

pub(crate) fn outside_skill_roots(path: &Path, context: &Context<'_>) -> Check<()> {
    // Check the proposed leaf too, so creating a new discovery root is forbidden.
    for dir in path.ancestors() {
        let leaf = dir.file_name().and_then(|s| s.to_str()).unwrap_or_default();
        if leaf.eq_ignore_ascii_case(".git") {
            return Err("unsafe_destination");
        }
        if leaf.eq_ignore_ascii_case("skills") {
            let owner = dir.parent().ok_or("unsafe_destination")?;
            let key = owner
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or_default();
            if [
                ".agents",
                ".agent",
                ".claude",
                ".opencode",
                "opencode",
                ".gemini",
                "config",
                ".github",
                ".copilot",
                ".hermes",
                ".codex",
                ".kiro",
                ".cline",
                ".junie",
            ]
            .iter()
            .any(|s| key.eq_ignore_ascii_case(s))
                || context
                    .codex_home
                    .is_some_and(|home| same_file::is_same_file(home, owner).unwrap_or(false))
            {
                return Err("unsafe_destination");
            }
        }
    }
    Ok(())
}

fn plan(agent: &Agent, context: &Context<'_>, source: &Path) -> Check<Inventory> {
    let (scope, project_prefix) = scope(agent, context, source)?;
    let folder = source
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("unsafe_name")?;
    component(folder)?;
    let path = source.join("SKILL.md");
    let meta = fs::symlink_metadata(&path).map_err(io_error)?;
    if !meta.is_file() || discovery::linked(&meta) {
        return Err("invalid_manifest");
    }
    let header = manifest::read(&path, &meta)?;
    let id = agent
        .id(source, &header.name)
        .ok_or("invalid_name")?
        .to_owned();
    if !header.name.is_empty() && !crate::valid_name(&header.name) {
        return Err("invalid_name");
    }
    let files = integrity::snapshot(source, None)?;
    if !manifest::unchanged(&meta, &fs::symlink_metadata(path).map_err(io_error)?) {
        return Err("source_changed");
    }
    Ok(Inventory {
        schema_version: 1,
        agent: agent.label().to_owned(),
        scope: scope.to_owned(),
        project_prefix,
        folder: folder.to_owned(),
        name: header.name,
        id,
        created_unix: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "clock_error")?
            .as_secs(),
        files,
    })
}

pub(crate) fn same_dir(path: &Path, identity: &Handle) -> bool {
    matches!(discovery::directory(path), Ok(true))
        && Handle::from_path(path).is_ok_and(|current| &current == identity)
}

fn transaction(out: &Path, populate: impl FnOnce(&Path) -> Check<()>) -> Check<()> {
    let parent = out.parent().ok_or("invalid_destination")?;
    transaction_in(parent, out, populate)
}

// Recovery stages outside active skill roots. Check both parent identities
// before the exclusive rename, even when a different process won the race.
pub(crate) fn transaction_in(
    base: &Path,
    out: &Path,
    populate: impl FnOnce(&Path) -> Check<()>,
) -> Check<()> {
    let parent = out.parent().ok_or("invalid_destination")?;
    let stage_owner = Handle::from_path(base).map_err(io_error)?;
    let owner = Handle::from_path(parent).map_err(io_error)?;
    let mut builder = tempfile::Builder::new();
    builder.prefix(".priene-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let stage = builder.tempdir_in(base).map_err(io_error)?;
    let Ok(key) = Handle::from_path(stage.path()) else {
        let _ = stage.keep();
        return Err("cleanup_unverified");
    };
    let result = populate(stage.path());
    if !same_dir(base, &stage_owner) || !same_dir(stage.path(), &key) {
        let _ = stage.keep();
        return Err("cleanup_unverified");
    }
    drop(key);
    let result = result.and_then(|()| {
        if !same_dir(parent, &owner) {
            return Err("destination_changed");
        }
        renamore::rename_exclusive(stage.path(), out).map_err(|err| {
            if err.kind() == io::ErrorKind::AlreadyExists || exists(out) == Ok(true) {
                "destination_exists"
            } else {
                "exclusive_publish_failed"
            }
        })
    });
    if let Err(reason) = result {
        stage.close().map_err(|_| "cleanup_failed")?;
        return Err(reason);
    }
    let _ = stage.keep();
    Ok(())
}

pub(crate) fn manifest_sha256(encoded: &[u8]) -> String {
    format!("{:x}", Sha256::digest(encoded))
}

pub(crate) fn verify_archive(dir: &Path, expected: &Inventory, encoded: &[u8]) -> Check<()> {
    integrity::verify(&dir.join("files"), &expected.files)?;
    // Recheck the manifest after streaming the payload, which can take several seconds.
    if !discovery::directory(dir)? || fs::read_dir(dir).map_err(io_error)?.take(3).count() != 2 {
        return Err("verification_failed");
    }
    let path = dir.join("manifest.json");
    let meta = fs::symlink_metadata(&path).map_err(io_error)?;
    if !meta.is_file() || discovery::linked(&meta) || meta.len() != encoded.len() as u64 {
        return Err("verification_failed");
    }
    let mut file = manifest::open_checked(&path, &meta)?;
    let mut bytes = vec![0; encoded.len()];
    std::io::Read::read_exact(&mut file, &mut bytes).map_err(io_error)?;
    if bytes != encoded {
        return Err("verification_failed");
    }
    Ok(())
}

fn save(source: &Path, out: &Path, inventory: &Inventory, context: &Context<'_>) -> Check<String> {
    let bytes = serde_json::to_vec_pretty(inventory).map_err(|_| "invalid_manifest")?;
    transaction(out, |stage| {
        let copied = integrity::snapshot(source, Some(&stage.join("files")))?;
        if copied != inventory.files {
            return Err("source_changed");
        }
        {
            let mut file = File::create_new(stage.join("manifest.json")).map_err(io_error)?;
            file.write_all(&bytes).map_err(io_error)?;
            file.sync_all().map_err(io_error)?;
        }
        verify_archive(stage, inventory, &bytes)?;
        integrity::verify(source, &inventory.files)?;
        destination(out, source, context)
    })?;
    verify_archive(out, inventory, &bytes).map_err(|_| "published_unverified")?;
    Ok(manifest_sha256(&bytes))
}

/// A summary deliberately excludes file names, contents and machine-specific paths.
#[derive(Serialize)]
pub struct Outcome {
    schema_version: u8,
    command: &'static str,
    mode: &'static str,
    status: &'static str,
    exit_code: u8,
    agent: String,
    scope: Option<String>,
    verified: bool,
    manifest_sha256: Option<String>,
    file_count: usize,
    bytes: u64,
    reason: Option<&'static str>,
    warnings: [&'static str; 1],
    next_step: &'static str,
}

/// Rebuild the complete plan for every invocation, including explicit writes.
pub fn backup(
    agent: &Agent,
    context: &Context<'_>,
    skill: &Path,
    out: &Path,
    apply: bool,
) -> Outcome {
    let mut summary = Outcome {
        schema_version: 1,
        command: "backup",
        mode: if apply { "apply" } else { "preview" },
        status: "preview",
        exit_code: 0,
        agent: agent.label().to_owned(),
        scope: None,
        verified: false,
        manifest_sha256: None,
        file_count: 0,
        bytes: 0,
        reason: None,
        warnings: [PRIVACY],
        next_step: "Review the selected folder and destination before using --apply.",
    };
    let result = (|| {
        if matches!(agent, Agent::Profile(_)) {
            return Err("unsupported_source");
        }
        let source = absolute(skill)?;
        let out = absolute(out)?;
        if !discovery::directory(&source)? {
            return Err("missing_source");
        }
        destination(&out, &source, context)?;
        let inventory = plan(agent, context, &source)?;
        summary.scope = Some(inventory.scope.clone());
        summary.file_count = inventory.files.len();
        summary.bytes = inventory.files.iter().map(|file| file.size).sum();
        if apply {
            summary.manifest_sha256 = Some(save(&source, &out, &inventory, context)?);
            summary.status = "saved";
            summary.verified = true;
            summary.next_step = "Keep the manifest SHA-256 separately. Keep the original until recovery has been tested.";
        }
        Ok(())
    })();
    if let Err(reason) = result {
        summary.reason = Some(reason);
        if reason == "destination_exists" {
            summary.exit_code = 2;
            summary.status = "conflict";
            summary.next_step = "Choose a new destination. Existing files were left untouched.";
        } else {
            summary.exit_code = 3;
            summary.status = "incomplete";
            summary.next_step = match reason {
                "published_unverified" => "Inspect the destination. Do not rely on this backup.",
                "cleanup_failed" | "cleanup_unverified" => {
                    "Check the private folder for a leftover staging directory."
                }
                _ => "Check the selected package and private destination, then preview again.",
            };
        }
    }
    summary
}

impl Outcome {
    /// Print the backup status without disclosing the source or output path.
    ///
    /// # Errors
    ///
    /// Returns an error if the stream cannot accept the complete report.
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
            if let Some(digest) = &self.manifest_sha256 {
                writeln!(out, "  manifest SHA-256 {digest}")?;
            }
            if let Some(reason) = self.reason {
                writeln!(out, "  {reason}")?;
            }
            writeln!(out, "{PRIVACY}")?;
            writeln!(out, "{}", self.next_step)?;
        }
        out.flush()?;
        Ok(self.exit_code)
    }
}
