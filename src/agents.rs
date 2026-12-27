//! Conventional roots for local inspection, independent of client installation.

use std::path::{Path, PathBuf};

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
}

const SHARED: &str = ".agents/skills";
const CLAUDE: &str = ".claude/skills";

impl Agent {
    /// Stable CLI label. Custom roots never expose their absolute location.
    pub fn label(&self) -> &'static str {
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
        }
    }

    /// Resolve a CLI identifier. Unknown agents require an explicit root.
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "codex" => Self::Codex,
            "claude-code" => Self::Claude,
            "opencode" => Self::OpenCode,
            "antigravity" => Self::Antigravity,
            "gemini-cli" => Self::Gemini,
            "github-copilot" => Self::Copilot,
            "hermes" => Self::Hermes,
            "orca" => Self::Orca,
            _ => return None,
        })
    }

    pub(crate) fn project(&self) -> &'static [&'static str] {
        match self {
            Self::Codex | Self::Orca => &[SHARED],
            Self::Claude => &[CLAUDE],
            Self::OpenCode => &[".opencode/skills", SHARED, CLAUDE],
            Self::Antigravity => &[SHARED, ".agent/skills"],
            Self::Gemini => &[SHARED, ".gemini/skills"],
            Self::Copilot => &[".github/skills", SHARED, CLAUDE],
            Self::Hermes => &[".hermes/skills", SHARED],
            Self::Custom(_) => &[],
        }
    }

    pub(crate) fn personal(&self) -> &'static [&'static str] {
        match self {
            Self::OpenCode => &[".config/opencode/skills", SHARED, CLAUDE],
            Self::Antigravity => &[".gemini/config/skills", SHARED],
            Self::Copilot => &[".copilot/skills", SHARED],
            Self::Hermes => &[".hermes/skills"],
            _ => self.project(),
        }
    }

    // OpenCode v2 resolves SKILL.md by its immediate directory, even when the
    // frontmatter supplies a different display name.
    pub(crate) fn id<'a>(&self, dir: &'a Path, name: &'a str) -> Option<&'a str> {
        let folder = dir.file_name()?.to_str()?;
        let id = match self {
            Self::OpenCode => folder,
            Self::Claude if name.is_empty() => folder,
            _ => name,
        };
        crate::valid_name(id).then_some(id)
    }
}
