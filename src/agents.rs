//! Conventional roots for local inspection, independent of client installation.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::{discovery, integrity, manifest};

/// A discovery profile or one explicitly selected directory containing skill packages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Agent {
    Codex,
    Claude,
    OpenCode,
    Antigravity,
    Gemini,
    Copilot,
    Hermes,
    Orca,
    Custom(PathBuf),
    /// A validated, explicitly selected profile for read-only inspection.
    Profile(AgentProfile),
}

const SHARED: &str = ".agents/skills";
const CLAUDE: &str = ".claude/skills";

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Identity {
    #[default]
    Name,
    Folder,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Definition {
    schema_version: u8,
    name: String,
    #[serde(default)]
    project: Vec<String>,
    #[serde(default)]
    user: Vec<String>,
    #[serde(default)]
    identity: Identity,
}

/// A profile is constructed only after validating every relative search root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentProfile(Definition);

impl Definition {
    fn validate(&self) -> Result<(), &'static str> {
        if self.schema_version != 1 {
            return Err("Expected profile schema_version 1.");
        }
        let name = &self.name;
        if !(1..=64).contains(&name.len())
            || !name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            || name.starts_with('-')
            || name.ends_with('-')
            || name.contains("--")
            || name == "custom"
            || Agent::named(name).is_some()
        {
            return Err(
                "Use a unique profile name with lowercase letters, digits and single hyphens.",
            );
        }
        if !(1..=16).contains(&(self.project.len() + self.user.len())) {
            return Err("Supply 1 to 16 project or user roots in the profile.");
        }
        for scope in [&self.project, &self.user] {
            let mut roots = Vec::<PathBuf>::new();
            for root in scope {
                if root.len() > 240
                    || root.contains(['~', '$', '%'])
                    || root
                        .split('/')
                        .any(|part| integrity::component(part).is_err())
                {
                    return Err(
                        "Use relative profile roots with forward slashes and no variables or parent segments.",
                    );
                }
                let path = PathBuf::from(root.to_ascii_lowercase());
                if roots
                    .iter()
                    .any(|other| path.starts_with(other) || other.starts_with(&path))
                {
                    return Err("Overlapping profile roots within one scope are not allowed.");
                }
                roots.push(path);
            }
        }
        Ok(())
    }
}

impl Agent {
    /// Named profiles in the order used by the full inventory.
    pub const ALL: [Self; 8] = [
        Self::Codex,
        Self::Claude,
        Self::OpenCode,
        Self::Antigravity,
        Self::Gemini,
        Self::Copilot,
        Self::Hermes,
        Self::Orca,
    ];

    /// Stable CLI label. Custom roots never expose their absolute location.
    pub fn label(&self) -> &str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude-code",
            Self::OpenCode => "opencode",
            Self::Antigravity => "antigravity",
            Self::Gemini => "gemini-cli",
            Self::Copilot => "github-copilot",
            Self::Hermes => "hermes",
            Self::Orca => "orca",
            Self::Custom(_) => "custom",
            Self::Profile(profile) => &profile.0.name,
        }
    }

    /// Resolve a CLI identifier. Unknown agents require an explicit root.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|agent| agent.label() == name)
    }

    /// Load a local JSON profile chosen by the caller. No configuration is auto-discovered.
    ///
    /// # Errors
    ///
    /// Rejects linked files, files larger than 16 KiB and invalid or ambiguous definitions.
    pub fn from_profile(path: &Path) -> Result<Self, &'static str> {
        const INVALID: &str = "Expected a readable local profile file without links, up to 16 KiB.";
        let path = std::path::absolute(path).map_err(|_| INVALID)?;
        if !matches!(
            discovery::directory(path.parent().ok_or(INVALID)?),
            Ok(true)
        ) {
            return Err(INVALID);
        }
        let before = fs::symlink_metadata(&path).map_err(|_| INVALID)?;
        if !before.is_file() || discovery::linked(&before) || before.len() > 16 * 1024 {
            return Err(INVALID);
        }
        let mut bytes = vec![0; before.len() as usize];
        manifest::open_checked(&path, &before)
            .map_err(|_| INVALID)?
            .read_exact(&mut bytes)
            .map_err(|_| INVALID)?;
        if !manifest::unchanged(&before, &fs::symlink_metadata(&path).map_err(|_| INVALID)?) {
            return Err("Profile changed while reading.");
        }
        // Serde also accepts a positional array for a struct. Require named fields
        // so a contributor can review the meaning of every root before scanning.
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
        if bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
            return Err("Expected a profile JSON object with named fields.");
        }
        let definition: Definition = serde_json::from_slice(bytes)
            .map_err(|_| "Invalid profile JSON. Check the field names, types and identity rule.")?;
        definition.validate()?;
        Ok(Self::Profile(AgentProfile(definition)))
    }

    pub(crate) fn project(&self) -> Vec<&str> {
        match self {
            Self::Codex | Self::Orca => vec![SHARED],
            Self::Claude => vec![CLAUDE],
            Self::OpenCode => vec![".opencode/skills", SHARED, CLAUDE],
            Self::Antigravity => vec![SHARED, ".agent/skills"],
            Self::Gemini => vec![SHARED, ".gemini/skills"],
            Self::Copilot => vec![".github/skills", SHARED, CLAUDE],
            Self::Hermes => vec![".hermes/skills", SHARED],
            Self::Custom(_) => vec![],
            Self::Profile(profile) => profile.0.project.iter().map(String::as_str).collect(),
        }
    }

    pub(crate) fn personal(&self) -> Vec<&str> {
        match self {
            Self::OpenCode => vec![".config/opencode/skills", SHARED, CLAUDE],
            Self::Antigravity => vec![".gemini/config/skills", SHARED],
            Self::Copilot => vec![".copilot/skills", SHARED],
            Self::Hermes => vec![".hermes/skills"],
            Self::Profile(profile) => profile.0.user.iter().map(String::as_str).collect(),
            _ => self.project(),
        }
    }

    // OpenCode v2 resolves SKILL.md by its immediate directory, even when the
    // frontmatter supplies a different display name.
    pub(crate) fn id<'a>(&self, dir: &'a Path, name: &'a str) -> Option<&'a str> {
        let folder = dir.file_name()?.to_str()?;
        let id = match self {
            Self::OpenCode => folder,
            Self::Profile(profile) if profile.0.identity == Identity::Folder => folder,
            Self::Claude if name.is_empty() => folder,
            _ => name,
        };
        crate::valid_name(id).then_some(id)
    }
}
