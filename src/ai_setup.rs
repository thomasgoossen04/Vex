//! `vmm ai-setup`: installs the embedded Vex agent skills and optional pointer
//! snippets in `AGENTS.md` / `CLAUDE.md` so coding agents write idiomatic Vex and query docs
//! with `vex docs`.

use std::path::{Path, PathBuf};

/// The `writing-vex` skill bundled into the compiler binary (kept in sync with the language spec
/// and CLI at `.agents/skills/writing-vex/SKILL.md`).
pub const WRITING_VEX_SKILL: &str = include_str!("../.agents/skills/writing-vex/SKILL.md");

/// Embed the same relative paths we install, including the skill's on-demand references.
macro_rules! desktop_file {
    ($path:literal) => {
        (
            concat!("building-vex-desktop-apps/", $path),
            include_str!(concat!("../.agents/skills/building-vex-desktop-apps/", $path)),
        )
    };
}

/// Files relative to each agent's skills directory.
const SKILL_FILES: &[(&str, &str)] = &[
    ("writing-vex/SKILL.md", WRITING_VEX_SKILL),
    desktop_file!("SKILL.md"),
    desktop_file!("references/visual-defaults.md"),
    desktop_file!("references/rendering.md"),
    desktop_file!("references/shipping.md"),
];

const MARKER_START: &str = "<!-- vex:ai-setup -->";
const MARKER_END: &str = "<!-- /vex:ai-setup -->";

/// Short project-level instruction block inserted into `AGENTS.md` and/or `CLAUDE.md`.
const INSTRUCTION_BLOCK: &str = "\
<!-- vex:ai-setup -->
## Vex

This project uses Vex (`.vx` files, `vmm.toml`). Before writing or editing Vex code:

- Read the `writing-vex` skill (`.agents/skills/writing-vex/SKILL.md` or `.claude/skills/writing-vex/SKILL.md`) for Vex syntax, mutability, memory safety, and idioms. Do not assume C, C++, Rust, or Zig semantics.
- For Vex desktop GUI work also read `building-vex-desktop-apps/SKILL.md` beside `writing-vex` in the same skills directory. User UI directions and references take precedence over its optional visual defaults.
- Query documentation from the terminal instead of guessing APIs:
  - `vex docs list` — list available packages (`std`, bundled packages, project dependencies), spec chapters, guides, and tutorial
  - `vex docs search <query>` — search modules, functions, types, methods, spec, and guides (`--pkg`, `--kind`)
  - `vex docs show <path>` — show full signatures, doc comments, and examples (e.g. `vex docs show std.collections.map.Map`, `vex docs show spec:generics`)
- Run `vmm check` and `vmm test` after changes and fix all errors and warnings.
<!-- /vex:ai-setup -->";

/// Which agent skill layouts to install.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiTarget {
    /// Both agent layouts.
    All,
    /// Standard `.agents/skills/` (Antigravity, Codex, Cursor, OpenCode, etc.) + `AGENTS.md`.
    Agents,
    /// Claude Code `.claude/skills/` + `CLAUDE.md`.
    Claude,
}

impl AiTarget {
    /// Parses `--agent <all|agents|claude>`.
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.to_ascii_lowercase().as_str() {
            "all" => Ok(AiTarget::All),
            "agents" | "standard" => Ok(AiTarget::Agents),
            "claude" | "claude-code" => Ok(AiTarget::Claude),
            _ => Err(format!("unknown agent target `{s}` (expected `all`, `agents`, or `claude`)")),
        }
    }

    fn install_agents(self) -> bool {
        matches!(self, AiTarget::All | AiTarget::Agents)
    }

    fn install_claude(self) -> bool {
        matches!(self, AiTarget::All | AiTarget::Claude)
    }
}

/// Options for [`run_ai_setup`].
#[derive(Clone, Debug)]
pub struct AiSetupOptions {
    pub target: AiTarget,
    /// Install into the user's home directory (`~/.agents/skills/`, `~/.claude/skills/`) instead of a project.
    pub global: bool,
    /// Skip creating/updating `AGENTS.md` and `CLAUDE.md`.
    pub no_instructions: bool,
    /// Override the base directory (defaults to `$HOME` when `global`, else the vmm project root or `cwd`).
    pub dir: Option<PathBuf>,
}

/// Outcome for a single file touched by [`run_ai_setup`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileStatus {
    Created,
    Updated,
    Unchanged,
}

impl FileStatus {
    pub fn label(self) -> &'static str {
        match self {
            FileStatus::Created => "created",
            FileStatus::Updated => "updated",
            FileStatus::Unchanged => "unchanged",
        }
    }
}

/// One file written or checked by [`run_ai_setup`].
#[derive(Clone, Debug)]
pub struct FileAction {
    pub path: PathBuf,
    pub status: FileStatus,
}

/// Summary returned by [`run_ai_setup`].
#[derive(Clone, Debug)]
pub struct SetupReport {
    pub base_dir: PathBuf,
    pub actions: Vec<FileAction>,
}

/// Resolves the user's home directory (`$HOME` on Unix, `%USERPROFILE%` on Windows).
fn user_home_dir() -> Result<PathBuf, String> {
    if let Ok(h) = std::env::var("HOME")
        && !h.is_empty()
    {
        return Ok(PathBuf::from(h));
    }
    if let Ok(h) = std::env::var("USERPROFILE")
        && !h.is_empty()
    {
        return Ok(PathBuf::from(h));
    }
    Err("could not determine home directory (set $HOME)".to_string())
}

/// Installs both Vex skills and (in project mode) updates `AGENTS.md` / `CLAUDE.md`.
pub fn run_ai_setup(cwd: &Path, opts: &AiSetupOptions) -> Result<SetupReport, String> {
    let base_dir = if let Some(ref d) = opts.dir {
        d.clone()
    } else if opts.global {
        user_home_dir()?
    } else {
        crate::vmm::find_project_root(cwd).unwrap_or_else(|_| cwd.to_path_buf())
    };

    let mut actions = Vec::new();

    for (enabled, layout) in [
        (opts.target.install_agents(), ".agents"),
        (opts.target.install_claude(), ".claude"),
    ] {
        if enabled {
            let skills = base_dir.join(layout).join("skills");
            for &(path, content) in SKILL_FILES {
                actions.push(write_if_changed(&skills.join(path), content)?);
            }
        }
    }

    if !opts.global && !opts.no_instructions {
        if opts.target.install_agents() {
            let path = base_dir.join("AGENTS.md");
            actions.push(upsert_instruction_block(&path)?);
        }
        if opts.target.install_claude() {
            let path = base_dir.join("CLAUDE.md");
            actions.push(upsert_instruction_block(&path)?);
        }
    }

    Ok(SetupReport { base_dir, actions })
}

fn write_if_changed(path: &Path, content: &str) -> Result<FileAction, String> {
    if let Ok(existing) = std::fs::read_to_string(path) {
        if existing == content {
            return Ok(FileAction { path: path.to_path_buf(), status: FileStatus::Unchanged });
        }
        std::fs::write(path, content).map_err(|e| format!("cannot write `{}`: {e}", path.display()))?;
        return Ok(FileAction { path: path.to_path_buf(), status: FileStatus::Updated });
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("cannot create `{}`: {e}", parent.display()))?;
    }
    std::fs::write(path, content).map_err(|e| format!("cannot write `{}`: {e}", path.display()))?;
    Ok(FileAction { path: path.to_path_buf(), status: FileStatus::Created })
}

fn upsert_instruction_block(path: &Path) -> Result<FileAction, String> {
    match std::fs::read_to_string(path) {
        Ok(existing) => {
            let next = if let Some(start) = existing.find(MARKER_START)
                && let Some(rel_end) = existing[start..].find(MARKER_END)
            {
                let end = start + rel_end + MARKER_END.len();
                let mut buf = String::with_capacity(existing.len() + INSTRUCTION_BLOCK.len());
                buf.push_str(&existing[..start]);
                buf.push_str(INSTRUCTION_BLOCK);
                buf.push_str(&existing[end..]);
                buf
            } else {
                let mut buf = existing.clone();
                if !buf.is_empty() {
                    if !buf.ends_with('\n') {
                        buf.push('\n');
                    }
                    if !buf.ends_with("\n\n") {
                        buf.push('\n');
                    }
                }
                buf.push_str(INSTRUCTION_BLOCK);
                buf.push('\n');
                buf
            };
            if next == existing {
                Ok(FileAction { path: path.to_path_buf(), status: FileStatus::Unchanged })
            } else {
                std::fs::write(path, next).map_err(|e| format!("cannot write `{}`: {e}", path.display()))?;
                Ok(FileAction { path: path.to_path_buf(), status: FileStatus::Updated })
            }
        }
        Err(_) => {
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent).map_err(|e| format!("cannot create `{}`: {e}", parent.display()))?;
            }
            let content = format!("{INSTRUCTION_BLOCK}\n");
            std::fs::write(path, content).map_err(|e| format!("cannot write `{}`: {e}", path.display()))?;
            Ok(FileAction { path: path.to_path_buf(), status: FileStatus::Created })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vex_ai_setup_test_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn ai_setup_local_default_and_idempotent() {
        let dir = temp_dir("local");
        let opts = AiSetupOptions { target: AiTarget::All, global: false, no_instructions: false, dir: Some(dir.clone()) };
        let r1 = run_ai_setup(&dir, &opts).unwrap();
        assert_eq!(r1.actions.len(), 2 * (SKILL_FILES.len() + 1));
        assert!(r1.actions.iter().all(|a| a.status == FileStatus::Created));
        for (layout, instructions) in [(".agents", "AGENTS.md"), (".claude", "CLAUDE.md")] {
            let skills = dir.join(layout).join("skills");
            for &(path, content) in SKILL_FILES {
                assert_eq!(std::fs::read_to_string(skills.join(path)).unwrap(), content);
            }
            let body = std::fs::read_to_string(dir.join(instructions)).unwrap();
            assert!(body.contains(MARKER_START));
            assert!(body.contains("building-vex-desktop-apps/SKILL.md"));
        }

        // Second run is a no-op.
        let r2 = run_ai_setup(&dir, &opts).unwrap();
        assert!(r2.actions.iter().all(|a| a.status == FileStatus::Unchanged));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ai_setup_preserves_existing_agents_md() {
        let dir = temp_dir("preserve");
        let agents_md = dir.join("AGENTS.md");
        std::fs::write(&agents_md, "# My Project\n\nCustom rules here.\n").unwrap();

        let opts = AiSetupOptions { target: AiTarget::Agents, global: false, no_instructions: false, dir: Some(dir.clone()) };
        let r1 = run_ai_setup(&dir, &opts).unwrap();
        assert_eq!(r1.actions.len(), SKILL_FILES.len() + 1);
        assert_eq!(r1.actions[0].status, FileStatus::Created);
        assert_eq!(r1.actions.last().unwrap().status, FileStatus::Updated);

        let body = std::fs::read_to_string(&agents_md).unwrap();
        assert!(body.starts_with("# My Project\n\nCustom rules here.\n\n<!-- vex:ai-setup -->"));
        assert!(body.contains("vex docs search"));
        assert!(!dir.join(".claude").exists());

        // Replacing an outdated marker block preserves surrounding user text.
        std::fs::write(&agents_md, "# Top\n<!-- vex:ai-setup -->\nold\n<!-- /vex:ai-setup -->\n# Bottom\n").unwrap();
        let r2 = run_ai_setup(&dir, &opts).unwrap();
        assert_eq!(r2.actions.last().unwrap().status, FileStatus::Updated);
        let body2 = std::fs::read_to_string(&agents_md).unwrap();
        assert!(body2.starts_with("# Top\n<!-- vex:ai-setup -->"));
        assert!(body2.ends_with("<!-- /vex:ai-setup -->\n# Bottom\n"));
        assert!(!body2.contains("\nold\n"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ai_setup_refreshes_desktop_references_without_instructions() {
        let dir = temp_dir("references");
        let opts = AiSetupOptions { target: AiTarget::Agents, global: false, no_instructions: true, dir: Some(dir.clone()) };
        run_ai_setup(&dir, &opts).unwrap();
        let skill = dir.join(".agents/skills/building-vex-desktop-apps");
        let entry = std::fs::read_to_string(skill.join("SKILL.md")).unwrap();
        for link in entry.split("](references/").skip(1) {
            let file = link.split_once(')').unwrap().0;
            assert!(skill.join("references").join(file).is_file(), "missing {file}");
        }
        let reference = skill.join("references/rendering.md");
        let original = std::fs::read_to_string(&reference).unwrap();
        std::fs::write(&reference, "outdated").unwrap();
        let report = run_ai_setup(&dir, &opts).unwrap();
        let updated = report.actions.iter().filter(|a| a.status == FileStatus::Updated);
        assert_eq!(updated.count(), 1);
        assert_eq!(std::fs::read_to_string(reference).unwrap(), original);
        assert!(!dir.join("AGENTS.md").exists());
        assert!(!dir.join(".claude").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ai_setup_global_and_no_instructions() {
        let dir = temp_dir("global");
        let opts = AiSetupOptions { target: AiTarget::Claude, global: true, no_instructions: false, dir: Some(dir.clone()) };
        let r = run_ai_setup(&dir, &opts).unwrap();
        assert_eq!(r.actions.len(), SKILL_FILES.len());
        assert!(dir.join(".claude/skills/writing-vex/SKILL.md").is_file());
        assert!(!dir.join("CLAUDE.md").exists());
        assert!(!dir.join("AGENTS.md").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
