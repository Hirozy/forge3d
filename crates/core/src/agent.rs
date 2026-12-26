//! Project-local agent setup. Requests select a mode and confirm its preview.
//! All paths, instructions and executable arguments are chosen on this host.
mod config;

use crate::lock::{create_codex_dir, lock_library, publish_agent_file};
use crate::platform::fs::{Directory, child_file, codex_dir, file_info, mcp_config, open_root};
use crate::{AppError, Result};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

const GUIDE: &str = include_str!("agent/instructions.md");
const BEGIN: &str = "<!-- forge3d:begin -->";
const END: &str = "<!-- forge3d:end -->";
const CODEX: &str = ".codex/config.toml";
const FILES: [&str; 4] = ["AGENTS.md", "CLAUDE.md", CODEX, ".mcp.json"];
const MAX_BYTES: u64 = 1 << 20;

#[derive(Serialize)]
pub struct Report {
    workspace: PathBuf,
    root: PathBuf,
    executable: PathBuf,
    force: bool,
    pub revision: String,
    files: Vec<Change>,
}

#[derive(Serialize)]
struct Change {
    path: &'static str,
    status: &'static str,
    // Never expose existing instructions, server environment or credentials.
    #[serde(skip)]
    before: Option<String>,
    #[serde(skip)]
    after: Option<String>,
}

fn append(text: &str, block: &str) -> String {
    let separator = if text.is_empty() || text.ends_with("\n\n") {
        ""
    } else if text.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    format!("{text}{separator}{block}")
}

fn instructions(text: &str, force: bool) -> Option<String> {
    let mut markers = text.match_indices("<!-- forge3d:");
    let Some((start, _)) = markers.next() else {
        return Some(append(text, GUIDE));
    };
    // Only one complete, unambiguous section belongs to Forge3D. Never
    // guess where personal instructions end, even during a forced update.
    let (end, _) = markers.next()?;
    if markers.next().is_some()
        || !text[start..].starts_with(BEGIN)
        || !text[end..].starts_with(END)
    {
        return None;
    }
    let end = end + END.len();
    let block = &text[start..end];
    let guide = GUIDE.trim_end();
    if block.replace("\r\n", "\n") == guide {
        return Some(text.to_owned());
    }
    if !force {
        return None;
    }
    let mut result = text.to_owned();
    if block.contains("\r\n") {
        result.replace_range(start..end, &guide.replace('\n', "\r\n"));
    } else {
        result.replace_range(start..end, guide);
    }
    Some(result)
}

fn render(
    path: &str,
    existing: Option<&str>,
    exe: &str,
    root: &str,
    force: bool,
) -> Option<String> {
    let text = existing.unwrap_or_default();
    match path {
        "AGENTS.md" => instructions(text, force),
        "CLAUDE.md" => {
            if text
                .lines()
                .any(|line| matches!(line.trim(), "@AGENTS.md" | "@./AGENTS.md"))
            {
                Some(text.to_owned())
            } else {
                Some(append(text, "@AGENTS.md\n"))
            }
        }
        CODEX => config::codex(existing, exe, root, force),
        ".mcp.json" => config::claude(existing, exe, root, force),
        _ => None,
    }
}

fn read(dir: &Directory, name: &str) -> io::Result<Option<String>> {
    let opened = if name == ".mcp.json" {
        mcp_config(dir)
    } else {
        child_file(dir, name)
    };
    let file = match opened {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    if file_info(&file)?.links != 1 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut text = String::new();
    file.take(MAX_BYTES + 1).read_to_string(&mut text)?;
    if text.len() as u64 > MAX_BYTES || text.contains('\0') {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Some(text))
}

fn current(dir: &Directory, path: &str) -> io::Result<Option<String>> {
    if path != CODEX {
        return read(dir, path);
    }
    match codex_dir(dir) {
        Ok(sub) => read(&sub, "config.toml"),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn conflict() -> AppError {
    AppError::new(
        "AGENT_CONFLICT",
        "Agent configuration changed. Review the preview again.",
        "Agent 配置已变化，请重新预览后再确认。",
    )
}

fn plan(
    dir: &Directory,
    workspace: PathBuf,
    root: &Path,
    force: bool,
    executable: &Path,
) -> Result<Report> {
    let invalid = || {
        AppError::new(
            "INVALID_PATH",
            "Agent setup requires Unicode paths.",
            "初始化 Agent 需要有效的 Unicode 路径。",
        )
    };
    if !executable.is_absolute() {
        return Err(AppError::new(
            "INVALID_PATH",
            "Agent setup requires an absolute path to the Forge3D app.",
            "初始化 Agent 需要 Forge3D 应用的绝对路径。",
        ));
    }
    let exe = executable.to_str().ok_or_else(invalid)?;
    let library = root.to_str().ok_or_else(invalid)?;
    let mut files = Vec::with_capacity(FILES.len());
    let mut revision = Sha256::new();
    revision.update(serde_json::to_vec(&(&workspace, library, exe, force))?);
    for path in FILES {
        let (before, mut after) = match current(dir, path) {
            Ok(before) => {
                let after = render(path, before.as_deref(), exe, library, force)
                    .filter(|s| s.len() as u64 <= MAX_BYTES);
                (before, after)
            }
            Err(_) => (None, None),
        };
        // Do not create an import of an unverified or linked instruction file.
        if path == "CLAUDE.md"
            && files
                .iter()
                .any(|f: &Change| f.path == "AGENTS.md" && f.after.is_none())
        {
            after = None;
        }
        let status = match (&before, &after) {
            (_, None) => "conflict",
            (None, _) => "create",
            (Some(a), Some(b)) if !force && a == b => "unchanged",
            _ => "update",
        };
        revision.update(serde_json::to_vec(&(path, &before, &after))?);
        files.push(Change {
            path,
            status,
            before,
            after,
        });
    }
    Ok(Report {
        workspace,
        root: root.to_owned(),
        executable: executable.to_owned(),
        force,
        revision: format!("{:x}", revision.finalize()),
        files,
    })
}

fn location(root: &Path) -> Result<PathBuf> {
    let home = crate::config::home()?;
    let folder = crate::config::workspace(root, &home);
    // Project setup must never turn into a global client configuration edit.
    let full = folder.canonicalize()?;
    if full.parent().is_none() || full == home.canonicalize()? {
        return Err(AppError::new(
            "INVALID_PATH",
            "Choose a dedicated workspace for agent setup.",
            "请在独立的工作目录中初始化 Agent。",
        ));
    }
    open_root(root)?;
    Ok(folder)
}

/// The desktop app supplies its own executable to launch the MCP server.
pub fn preview(root: &Path, force: bool, executable: &Path) -> Result<Report> {
    let folder = location(root)?;
    plan(&open_root(&folder)?, folder, root, force, executable)
}

/// The revision binds the executable, force mode, library and on-disk files.
pub fn init(root: &Path, revision: &str, force: bool, executable: &Path) -> Result<Report> {
    let folder = location(root)?;
    let dir = lock_library(&folder)?;
    let mut report = plan(&dir, folder, root, force, executable)?;
    if revision != report.revision {
        return Err(conflict());
    }
    for change in &mut report.files {
        let Some(after) = &change.after else { continue };
        if change.status == "unchanged" {
            continue;
        }
        let sub;
        let (parent, name) = if change.path == CODEX {
            sub = match codex_dir(&dir) {
                Ok(folder) => folder,
                Err(e) if e.kind() == io::ErrorKind::NotFound => create_codex_dir(&dir)?,
                Err(_) => return Err(conflict()),
            };
            (&sub, "config.toml")
        } else {
            (&*dir, change.path)
        };
        let replace = change.before.is_some();
        publish_agent_file(parent, name, after.as_bytes(), replace, || {
            if read(parent, name).map_err(|_| conflict())? != change.before {
                return Err(conflict());
            }
            Ok(())
        })?;
        change.status = if replace { "updated" } else { "created" };
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn setup_confirms_the_exact_executable_force_mode_and_workspace_files() {
        let temp = tempdir().unwrap();
        let root = temp.path();
        let app = root.join("Forge3D Desktop").join("forge3d");
        let other = root.join("different-app");
        assert!(preview(root, false, Path::new("forge3d")).is_err());
        let plan = preview(root, false, &app).unwrap();
        assert_eq!(
            init(root, "", false, &app).err().unwrap().code,
            "AGENT_CONFLICT"
        );
        let confirm = |force, executable: &Path| {
            init(root, &plan.revision, force, executable)
                .err()
                .unwrap()
                .code
        };
        assert_eq!(confirm(false, &other), "AGENT_CONFLICT");
        assert_eq!(confirm(true, &app), "AGENT_CONFLICT");
        fs::write(root.join("AGENTS.md"), "Keep this text.").unwrap();
        assert_eq!(confirm(false, &app), "AGENT_CONFLICT");
        assert!(!root.join(".mcp.json").exists());
        let forced = preview(root, true, &app).unwrap();
        init(root, &forced.revision, true, &app).unwrap();
        assert!(
            fs::read_to_string(root.join("AGENTS.md"))
                .unwrap()
                .starts_with("Keep this text.")
        );
        let claude: serde_json::Value =
            serde_json::from_slice(&fs::read(root.join(".mcp.json")).unwrap()).unwrap();
        assert_eq!(
            claude["mcpServers"]["forge3d"]["command"],
            app.to_str().unwrap()
        );
        let codex = fs::read_to_string(root.join(CODEX))
            .unwrap()
            .parse::<toml_edit::DocumentMut>()
            .unwrap();
        assert_eq!(
            codex["mcp_servers"]["forge3d"]["command"].as_str(),
            app.to_str()
        );
        assert_eq!(
            preview(root, false, &app)
                .unwrap()
                .files
                .iter()
                .filter(|c| c.status == "unchanged")
                .count(),
            FILES.len()
        );
        assert!(!crate::index::indexed(root));
    }

    #[test]
    fn force_refreshes_one_complete_guide_and_preserves_personal_text() {
        for newline in ["\n", "\r\n"] {
            let old =
                format!("我的说明\n{BEGIN}\nold guide\n{END}\nAfter\n").replace('\n', newline);
            assert!(instructions(&old, false).is_none());
            let new = instructions(&old, true).unwrap();
            assert_eq!(
                new,
                format!("我的说明\n{GUIDE}After\n").replace('\n', newline)
            );
            for force in [true, false] {
                assert_eq!(instructions(&new, force).unwrap(), new);
            }
        }
        for ambiguous in [
            format!("{BEGIN}\nunfinished"),
            format!("{END}\n{BEGIN}"),
            format!("{GUIDE}personal\n{GUIDE}"),
            format!("{BEGIN}\n{BEGIN}\n{END}"),
        ] {
            assert!(instructions(&ambiguous, true).is_none());
        }
    }

    #[test]
    fn merges_english_guide_without_replacing_personal_instructions_or_exposing_secrets() {
        let temp = tempdir().unwrap();
        let root = temp.path();
        fs::write(root.join("AGENTS.md"), "Keep local instructions.").unwrap();
        fs::write(root.join("CLAUDE.md"), "# Existing\n@./AGENTS.md\n").unwrap();
        fs::create_dir(root.join(".codex")).unwrap();
        fs::write(
            root.join(CODEX),
            "[mcp_servers.other.env]\nKEY='private-setting'\n",
        )
        .unwrap();
        let existing = r#"{"mcpServers":{"forge3d":{"command":"personal"}}}"#;
        fs::write(root.join(".mcp.json"), existing).unwrap();
        let exe = std::env::current_exe().unwrap();
        let first = preview(root, false, &exe).unwrap();
        assert!(
            !serde_json::to_string(&first)
                .unwrap()
                .contains("private-setting")
        );
        let result = init(root, &first.revision, false, &exe).unwrap();
        assert_eq!(
            result.files.iter().map(|f| f.status).collect::<Vec<_>>(),
            ["updated", "unchanged", "updated", "conflict"]
        );
        let guide = fs::read_to_string(root.join("AGENTS.md")).unwrap();
        assert!(
            GUIDE.is_ascii()
                && guide.contains(GUIDE)
                && [
                    "list_filaments",
                    "add_filaments",
                    "update_filament",
                    "image_path",
                    "Filaments/<product_id>/",
                    "filament.yaml"
                ]
                .iter()
                .all(|field| guide.contains(field))
                && guide.starts_with("Keep local instructions.")
        );
        assert_eq!(
            fs::read_to_string(root.join("CLAUDE.md")).unwrap(),
            "# Existing\n@./AGENTS.md\n"
        );
        assert!(
            fs::read_to_string(root.join(CODEX))
                .unwrap()
                .contains("private-setting")
        );
        assert_eq!(
            fs::read_to_string(root.join(".mcp.json")).unwrap(),
            existing
        );
        let next = preview(root, false, &exe).unwrap();
        let next = init(root, &next.revision, false, &exe).unwrap();
        assert_eq!(next.files[0].status, "unchanged");
        assert_eq!(fs::read_to_string(root.join("AGENTS.md")).unwrap(), guide);
    }

    #[test]
    fn refuses_to_replace_links_or_import_linked_instructions() {
        let temp = tempdir().unwrap();
        let root = temp.path();
        let original = root.join("original.3mf");
        fs::write(&original, b"test").unwrap();
        fs::hard_link(&original, root.join("AGENTS.md")).unwrap();
        let outside = tempdir().unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(outside.path(), root.join(".codex")).unwrap();
            std::os::unix::fs::symlink(&original, root.join(".mcp.json")).unwrap();
        }
        #[cfg(windows)]
        {
            fs::write(root.join(".codex"), b"file").unwrap();
            fs::hard_link(&original, root.join(".mcp.json")).unwrap();
        }
        let exe = std::env::current_exe().unwrap();
        for force in [false, true] {
            let plan = preview(root, force, &exe).unwrap();
            let report = init(root, &plan.revision, force, &exe).unwrap();
            assert!(report.files.iter().all(|f| f.status == "conflict"));
        }
        assert_eq!(fs::read(original).unwrap(), b"test");
        assert!(!root.join("CLAUDE.md").exists());
        assert!(!outside.path().join("config.toml").exists());
    }
}
