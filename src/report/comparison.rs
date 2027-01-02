//! Keep file availability separate from client-specific checks.

use std::io::{self, Write};

use crate::Row;

#[derive(serde::Serialize)]
pub(super) struct Summary {
    total: usize,
    available: usize,
    pub(super) source_only: usize,
    conflicts: usize,
    incomplete: usize,
    pub(super) review: usize,
}

impl Summary {
    pub(super) fn new(rows: &[Row]) -> Self {
        let count = |status| rows.iter().filter(|row| row.status == status).count();
        Self {
            total: rows.len(),
            available: count("identical") + count("shared"),
            source_only: count("source_only"),
            conflicts: count("conflict"),
            incomplete: count("incomplete"),
            review: rows.iter().filter(|row| !row.review.is_empty()).count(),
        }
    }

    pub(super) fn text(&self, out: &mut impl Write) -> io::Result<()> {
        let suffix = if self.conflicts == 1 { "" } else { "s" };
        let plural = if self.total == 1 { "" } else { "s" };
        writeln!(out, "{} source package{plural}", self.total)?;
        writeln!(
            out,
            "  {} available  {} source only  {} conflict{suffix}  {} incomplete",
            self.available, self.source_only, self.conflicts, self.incomplete
        )?;
        let verb = if self.review == 1 { "needs" } else { "need" };
        writeln!(out, "  {} {verb} review for compatibility", self.review)
    }
}

fn explanation(reason: &str) -> &'static str {
    match reason {
        "duplicate_source" => {
            "Multiple source packages use this ID. Run priene doctor on the source profile before choosing a copy."
        }
        "projected_id_collision" => {
            "Different source IDs would become the same destination ID. Choose distinct IDs before migrating."
        }
        "multiple_targets" => {
            "Several destination packages match. Check each location and preserve local edits."
        }
        "id_mismatch" => {
            "The source and destination IDs differ. Compare the folder and manifest names."
        }
        "scope_mismatch" => {
            "The copies apply to different scopes or project depths. Confirm who should see each copy."
        }
        "content_mismatch" => "The packages have different files or file contents.",
        "target_id_missing" => "The destination needs a valid skill ID. Check the manifest name.",
        "target_id_change" => "Check the destination ID against the folder and manifest name.",
        "target_scope_unavailable" => "The destination has no configured root for this scope.",
        "scope_unverified" => "Check the intended scope of the selected folder.",
        "missing_description" => "Check the missing or empty description.",
        "compatibility_declared" => "Check the requirements declared in the compatibility field.",
        "tools_declared" => "Review the allowed-tools field against the destination's permissions.",
        "claude_skill_dir" => "Check references to the Claude skill directory.",
        "claude_plugin_root" => "Check references to the Claude plugin directory.",
        "codex_home" => "Check references to the Codex home directory.",
        _ => "Review this package before moving it.",
    }
}

pub(super) fn rows(out: &mut impl Write, rows: &[Row]) -> io::Result<()> {
    for row in rows {
        write!(out, "  {} {}  {}", row.status, row.name, row.source)?;
        for other in &row.targets {
            write!(out, " -> {other}")?;
        }
        writeln!(out)?;
        for code in row.reasons.iter().chain(&row.review) {
            writeln!(out, "    {code}  {}", explanation(code))?;
        }
        if let Some(files) = &row.files {
            for file in files {
                writeln!(out, "    {} {}", file.status, file.path)?;
            }
        }
        if let Some(n) = row.omitted_files {
            writeln!(out, "    {n} more file differences omitted.")?;
        }
    }
    if rows
        .iter()
        .any(|row| row.files.is_none() && row.reasons.contains(&"content_mismatch"))
    {
        writeln!(
            out,
            "Add --files to see changed file names before choosing a copy."
        )?;
    }
    Ok(())
}
