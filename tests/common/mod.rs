//! Each command runs outside the developer's home and uses disposable skill roots.

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

pub struct Workspace(pub PathBuf);

impl Workspace {
    pub fn isolated() -> Self {
        let root = std::env::temp_dir().join(format!(
            "priene test {} {}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        for dir in ["home", "repo/.git", "repo/src", "standalone"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        Self(root)
    }

    pub fn manifest(&self, folder: &str, bytes: &[u8]) {
        let path = self.0.join(folder);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("SKILL.md"), bytes).unwrap();
    }

    pub fn skill(&self, root: &str) {
        self.manifest(
            &format!("{root}/.agents/skills/review"),
            b"---\nname: review\ndescription: Check releases.\n---\n",
        );
    }

    pub fn run(&self, args: &[&str], code: i32) -> String {
        let output = Command::new(env!("CARGO_BIN_EXE_priene"))
            .current_dir(&self.0)
            .args(args)
            .env("HOME", self.0.join("home"))
            .env("USERPROFILE", self.0.join("home"))
            .env("CODEX_HOME", self.0.join("codex"))
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(code), "{output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(!text.contains(self.0.to_string_lossy().as_ref()));
        if code == 64 {
            assert!(text.is_empty());
            assert!(!output.stderr.is_empty());
        }
        text
    }

    pub fn explain(&self, cwd: &str, code: i32) -> String {
        self.run(&["explain", "review", "--cwd", cwd], code)
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
