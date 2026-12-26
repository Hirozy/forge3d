use forge3d_core::{agent, config};
use serde_json::json;
use std::{env, fs, path::PathBuf, process::Command};

#[test]
fn workspace_settings_and_agent_setup() {
    // Run with an isolated home without changing the test runner's environment.
    let app = env::current_exe().unwrap();
    let Some(home) = env::var_os("FORGE3D_TEST_HOME") else {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        let result = Command::new(app)
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            .env("FORGE3D_TEST_HOME", &home)
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        return;
    };
    let home = PathBuf::from(home);
    assert_eq!(config::home().unwrap(), home);
    fs::create_dir(&home).unwrap();
    let workspace = home.join("Forge3D");
    assert_eq!(config::resolve_root(None).unwrap(), workspace);
    assert!(!workspace.exists());

    let settings = home.join(".config/forge3d/config.yaml");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(&settings, "root: ~/Forge3D/Models\n").unwrap();
    let root = config::resolve_root(None).unwrap();
    assert_eq!(root, workspace.join("Models"));
    fs::create_dir_all(&root).unwrap();
    let preview = agent::preview(&root, false, &app).unwrap();
    assert!(!workspace.join("AGENTS.md").exists());
    agent::init(&root, &preview.revision, false, &app).unwrap();
    for path in ["AGENTS.md", "CLAUDE.md", ".codex/config.toml", ".mcp.json"] {
        assert!(workspace.join(path).is_file());
        assert!(!root.join(path).exists());
        assert!(!home.join(path).exists());
    }
    let mcp: serde_json::Value =
        serde_json::from_slice(&fs::read(workspace.join(".mcp.json")).unwrap()).unwrap();
    let server = &mcp["mcpServers"]["forge3d"];
    assert_eq!(server["command"], json!(app));
    assert_eq!(server["args"], json!(["--root", root, "mcp"]));
    assert!(!root.join(".forge3d").exists());
    assert_eq!(
        agent::preview(&home, true, &app).err().unwrap().code,
        "INVALID_PATH"
    );

    fs::write(&settings, "root: [\n").unwrap();
    assert_eq!(
        config::resolve_root(None).unwrap_err().code,
        "INVALID_CONFIG"
    );
    assert_eq!(
        config::resolve_root(Some(workspace.clone())).unwrap(),
        workspace
    );
}
