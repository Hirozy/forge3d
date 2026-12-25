// Exercise the packaged CLI as a child process. Isolate HOME, the library
// and the launch directory so these tests cannot target a real model.
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Output},
};
use tempfile::tempdir;
use zip::{ZipWriter, write::SimpleFileOptions};

fn invoke(home: &Path, args: &[&str]) -> Output {
    let mut binary = Path::new(env!("CARGO_BIN_EXE_forge3d")).to_path_buf();
    if !binary.is_absolute() {
        // Cross-built test suites run on the target with the binary beside them.
        binary = std::env::current_exe()
            .unwrap()
            .with_file_name(binary.file_name().unwrap());
    }
    Command::new(binary)
        .env(
            "HOME",
            if cfg!(windows) {
                home.join("other")
            } else {
                home.to_owned()
            },
        )
        .env("USERPROFILE", home)
        .env("LC_ALL", "zh_CN.UTF-8")
        .current_dir(home)
        .args(args)
        .output()
        .unwrap()
}

fn success(home: &Path, args: &[&str]) -> Value {
    let out = invoke(home, args);
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn failure(home: &Path, args: &[&str]) -> String {
    let out = invoke(home, args);
    assert!(!out.status.success(), "{args:?}");
    assert!(out.stdout.is_empty());
    String::from_utf8(out.stderr).unwrap()
}

fn json_failure(home: &Path, args: &[&str], code: &str) -> Value {
    let err: Value = serde_json::from_str(&failure(home, args)).unwrap();
    assert_eq!(err["code"], code, "{err}");
    err
}

#[test]
fn server_is_rejected_with_a_readable_suggestion_for_serve() {
    let temp = tempdir().unwrap();
    let home = temp.path();
    let serve = invoke(home, &["serve", "--help"]);
    assert!(serve.status.success());
    assert!(String::from_utf8(serve.stdout).unwrap().contains("--port"));

    let typo = failure(home, &["server"]);
    assert!(typo.starts_with("error: unrecognized subcommand 'server'"));
    assert!(typo.contains("tip:") && typo.contains("'serve'"));
    assert!(typo.contains("\nUsage:") && !typo.contains("\\n"));
    assert_eq!(failure(home, &["server", "--", "--json"]), typo);
    for args in [["--json", "server"], ["server", "--json"]] {
        let err = json_failure(home, &args, "INVALID_ARGUMENT");
        assert_eq!(err["message"], typo.trim());
    }
    fs::create_dir(home.join("Forge3D")).unwrap();
    let missing = failure(home, &["model", "get", "999"]);
    assert_eq!(missing.trim(), "error: Model 999 was not found.");
}

#[test]
fn serve_identifies_the_missing_library_before_announcing_readiness() {
    let temp = tempdir().unwrap();
    let root = temp.path().join("Missing Library");
    let args = ["--root", root.to_str().unwrap(), "serve", "--port", "0"];
    let message = failure(temp.path(), &args);
    assert!(message.contains(root.to_str().unwrap()), "{message}");
    assert!(message.contains("does not exist") && message.contains("--root"));
    assert!(!message.contains("http://"));
    let mut json = args.to_vec();
    json.push("--json");
    let err = json_failure(temp.path(), &json, "NOT_FOUND");
    assert_eq!(
        message.trim(),
        format!("error: {}", err["message"].as_str().unwrap())
    );
    assert!(!root.exists());
}

#[test]
fn completions_work_without_a_library_or_valid_config() {
    let temp = tempdir().unwrap();
    let home = temp.path();
    let config = home.join(".config/forge3d/config.yaml");
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    fs::write(&config, "root: [\n").unwrap();

    for (command, shell, marker) in [
        ("completion", "bash", "COMPREPLY"),
        ("completion", "zsh", "#compdef"),
        ("completion", "fish", "complete -c"),
        ("completion", "powershell", "Register-ArgumentCompleter"),
        ("completion", "elvish", "arg-completer"),
        ("completions", "zsh", "#compdef"),
    ] {
        let out = invoke(home, &[command, shell]);
        assert!(
            out.status.success() && out.stderr.is_empty(),
            "{command} {shell}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let script = String::from_utf8(out.stdout).unwrap();
        for name in [marker, "forge3d", "fork", "slicer"] {
            assert!(script.contains(name), "{command} {shell} lacks {name}");
        }
    }
    assert!(!home.join("Forge3D").exists());
}

#[test]
fn invalid_completion_shell_lists_supported_shells() {
    let temp = tempdir().unwrap();
    let home = temp.path();
    let error = failure(home, &["completion", "unknown"]);
    assert!(error.contains("unknown") && error.contains("zsh"));
    let json = json_failure(
        home,
        &["completion", "unknown", "--json"],
        "INVALID_ARGUMENT",
    );
    assert_eq!(json["message"], error.trim());
}

#[test]
fn defaults_config_and_english_messages() {
    let temp = tempdir().unwrap();
    let home = temp.path();
    let help = invoke(home, &["--help"]);
    assert!(help.status.success());
    assert!(
        String::from_utf8(help.stdout)
            .unwrap()
            .contains("Local 3MF library")
    );
    let workspace = home.join("Forge3D");
    json_failure(home, &["--json", "model", "list"], "NOT_FOUND");
    assert!(!workspace.exists());
    fs::create_dir(&workspace).unwrap();
    let lib = success(home, &["library", "scan", "--json", "--dry-run"]);
    assert_eq!(lib["root"], workspace.to_str().unwrap());
    assert!(!workspace.join(".forge3d").exists());

    let config = home.join(".config/forge3d/config.yaml");
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    fs::write(&config, "root: ~/自定义\n").unwrap();
    let custom = home.join("自定义");
    fs::create_dir_all(custom.join("034.Sample")).unwrap();
    let list = success(home, &["--json", "model", "list"]);
    assert_eq!(list["root"], custom.to_str().unwrap());
    assert_eq!(list["models"][0]["number"], "034");
    let list = invoke(home, &["model", "list"]);
    assert_eq!(
        String::from_utf8(list.stdout).unwrap(),
        "034  Sample  (0)\n1 model, 0 projects\n"
    );
    let err = json_failure(home, &["model", "get", "999", "--json"], "NOT_FOUND");
    assert_eq!(err["message"], "Model 999 was not found.");
    json_failure(
        home,
        &["model", "prefer", "034", "--revision", "abc", "--json"],
        "INVALID_ARGUMENT",
    );
    json_failure(
        home,
        &["library", "import-org", "--json"],
        "INVALID_ARGUMENT",
    );
    json_failure(
        home,
        &["file", "reveal", "999", "--slicer", "orca", "--json"],
        "INVALID_ARGUMENT",
    );
    json_failure(
        home,
        &["file", "open", "999", "--slicer", "unknown", "--json"],
        "INVALID_ARGUMENT",
    );

    fs::write(&config, "root: [\n").unwrap();
    let err = json_failure(home, &["model", "list", "--json"], "INVALID_CONFIG");
    assert!(err["message"].as_str().unwrap().contains("configuration"));
    let override_lib = success(home, &["model", "list", "--root", "Forge3D", "--json"]);
    assert_eq!(override_lib["models"], json!([]));
}

#[test]
fn agent_config_in_forge3d_targets_the_nested_library() {
    let tmp = tempdir().unwrap();
    let home = tmp.path();
    let workspace = home.join("Forge3D");
    let models = workspace.join("Models");
    fs::create_dir_all(&models).unwrap();
    fs::create_dir_all(home.join(".config/forge3d")).unwrap();
    fs::write(
        home.join(".config/forge3d/config.yaml"),
        "root: ~/Forge3D/Models\n",
    )
    .unwrap();
    let report = success(home, &["agent", "init"]);
    assert_eq!(report["workspace"], workspace.to_str().unwrap());
    assert!(workspace.join("AGENTS.md").exists());
    assert!(!models.join("AGENTS.md").exists());
    let config: Value =
        serde_json::from_slice(&fs::read(workspace.join(".mcp.json")).unwrap()).unwrap();
    let server = &config["mcpServers"]["forge3d"];
    assert_eq!(server["command"], report["executable"]);
    assert_eq!(server["args"], json!(["--root", models, "mcp"]));
    assert!(!home.join(".codex/config.toml").exists());
    json_failure(
        home,
        &["agent", "init", "--root", ".", "--json"],
        "INVALID_PATH",
    );
}

#[test]
fn agent_init_previews_then_configures_only_the_selected_workspace() {
    let tmp = tempdir().unwrap();
    let home = tmp.path();
    let workspace = home.join("模型 库");
    fs::create_dir(&workspace).unwrap();
    let preview = success(
        home,
        &["agent", "init", "--root", "模型 库", "--dry-run", "--json"],
    );
    for key in ["workspace", "root"] {
        assert_eq!(
            fs::canonicalize(preview[key].as_str().unwrap()).unwrap(),
            workspace.canonicalize().unwrap()
        );
    }
    assert!(Path::new(preview["executable"].as_str().unwrap()).is_file());
    assert!(fs::read_dir(&workspace).unwrap().next().is_none());
    let paths = ["AGENTS.md", "CLAUDE.md", ".codex/config.toml", ".mcp.json"];
    let check = |report: Value, expected: &str| {
        let files = report["files"].as_array().unwrap();
        assert_eq!(files.len(), paths.len());
        for path in paths {
            assert!(
                files
                    .iter()
                    .any(|f| f["path"] == path && f["status"] == expected),
                "{report}"
            );
        }
    };
    check(preview, "create");
    let init = ["--root", "模型 库", "agent", "init", "--json"];
    check(success(home, &init), "created");
    check(success(home, &init), "unchanged");
    for path in paths {
        assert!(workspace.join(path).is_file());
        assert!(!home.join(path).exists());
    }
    assert!(!workspace.join(".forge3d").exists());
}

#[test]
fn force_refreshes_generated_workspace_files_in_place() {
    let tmp = tempdir().unwrap();
    let home = tmp.path();
    let workspace = home.join("Forge3D");
    fs::create_dir(&workspace).unwrap();
    let init = ["agent", "init", "--json"];
    success(home, &init);
    let guide = workspace.join("AGENTS.md");
    let original = fs::read_to_string(&guide).unwrap();
    let outdated = format!(
        "# My rules\n{}\nPersonal notes\n",
        original.replace("set_file_notes", "outdated_tool")
    );
    fs::write(&guide, &outdated).unwrap();
    let codex = workspace.join(".codex/config.toml");
    let claude = workspace.join(".mcp.json");
    let stale_toml = "# custom\n[mcp_servers.forge3d]\ncommand = 'outdated'\n";
    let stale_json =
        r#"{"mcpServers":{"forge3d":{"command":"outdated"},"other":{"command":"keep"}}}"#;
    fs::write(&codex, stale_toml).unwrap();
    fs::write(&claude, stale_json).unwrap();
    fs::remove_file(workspace.join("CLAUDE.md")).unwrap();
    let ordinary = success(home, &init);
    assert!(
        ordinary["files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["status"] == "conflict")
    );
    let preview = success(home, &["agent", "init", "--force", "--dry-run"]);
    assert_eq!(preview["force"], true);
    assert_eq!(fs::read_to_string(&guide).unwrap(), outdated);
    assert_eq!(fs::read_to_string(&codex).unwrap(), stale_toml);
    assert_eq!(fs::read_to_string(&claude).unwrap(), stale_json);
    assert!(!workspace.join("CLAUDE.md").exists());
    for _ in 0..2 {
        let report = success(home, &["agent", "init", "--force"]);
        assert!(
            report["files"]
                .as_array()
                .unwrap()
                .iter()
                .all(|f| matches!(f["status"].as_str(), Some("updated" | "created")))
        );
        assert_eq!(
            fs::read_to_string(&guide).unwrap(),
            format!("# My rules\n{original}\nPersonal notes\n")
        );
        assert_eq!(
            fs::read_to_string(workspace.join("CLAUDE.md")).unwrap(),
            "@AGENTS.md\n"
        );
        let toml = fs::read_to_string(&codex).unwrap();
        assert!(toml.contains("# custom") && !toml.contains("outdated"));
        let config: Value = serde_json::from_slice(&fs::read(&claude).unwrap()).unwrap();
        assert_eq!(config["mcpServers"]["other"]["command"], "keep");
        assert_eq!(
            config["mcpServers"]["forge3d"]["command"],
            report["executable"]
        );
    }
    assert!(
        success(home, &init)["files"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["status"] == "unchanged")
    );
}

#[test]
fn import_fork_and_patch_with_explicit_clears() {
    let tmp = tempdir().unwrap();
    let home = tmp.path();
    fs::create_dir(home.join("Forge3D")).unwrap();
    let original = home.join("A + B.3mf");
    let mut zip = ZipWriter::new(fs::File::create(&original).unwrap());
    zip.start_file("3D/3dmodel.model", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(b"<model><resources/></model>").unwrap();
    zip.finish().unwrap();
    let bytes = fs::read(&original).unwrap();
    let call = |args: &[&str]| success(home, args);
    let model = call(&["model", "import", "--name", "测试", "A + B.3mf", "--json"]);
    assert_eq!(model["number"], "001");
    let target = "working/副本.3mf";
    let fork = [
        "file",
        "fork",
        "001",
        "--source",
        "originals/A + B.3mf",
        "--target",
        target,
        "--json",
    ];
    let copy = call(&fork);
    assert_eq!(copy["path"], target);
    assert_eq!(copy["after_status"], "none");
    assert_eq!(
        json_failure(home, &fork, "TARGET_EXISTS")["suggestion"],
        "working/副本 (2).3mf"
    );
    let collision = failure(home, &fork[..fork.len() - 1]);
    assert!(collision.contains("tip: try 'working/副本 (2).3mf'"));
    let info = call(&["model", "get", "001", "--json"]);
    let config = home.join(".config/forge3d/config.yaml");
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    // Deliberately invalid overrides keep both launch paths away from the
    // user's installed applications, including the default choice.
    fs::write(
        &config,
        "\u{feff}bambu_studio: ~/MissingBambu/Studio\r\norca_slicer: ~/MissingOrca/OrcaSlicer\r\n",
    )
    .unwrap();
    for (slicer, missing) in [
        (None, "MissingBambu"),
        (Some("bambu"), "MissingBambu"),
        (Some("orca"), "MissingOrca"),
    ] {
        let mut args = vec!["file", "open", "001", "--path", target, "--json"];
        if let Some(slicer) = slicer {
            args.extend(["--slicer", slicer]);
        }
        let err = json_failure(home, &args, "INVALID_CONFIG");
        assert!(
            err["message"]
                .as_str()
                .unwrap()
                .contains(home.join(missing).to_str().unwrap())
        );
    }
    let update = [
        "model",
        "update",
        "001",
        "--revision",
        info["revision"].as_str().unwrap(),
        "--name",
        "别名",
        "--favorite",
        "--tags",
        "a, b",
        "--json",
    ];
    let changed = call(&update);
    assert_eq!(changed["favorite"], true);
    assert_eq!(changed["tags"], json!(["a", "b"]));
    json_failure(home, &update, "METADATA_CONFLICT");
    let results = call(&["model", "list", "--favorite", "--query", "别名", "--json"]);
    assert_eq!(results["models"].as_array().unwrap().len(), 1);
    let preferred = call(&[
        "model",
        "prefer",
        "001",
        "--revision",
        changed["revision"].as_str().unwrap(),
        "--path",
        target,
        "--json",
    ]);
    assert_eq!(preferred["preferred"], target);
    let cleared = call(&[
        "model",
        "prefer",
        "001",
        "--revision",
        preferred["revision"].as_str().unwrap(),
        "--clear",
        "--json",
    ]);
    assert_eq!(cleared["preferred"], "");
    let edited = call(&[
        "model",
        "update",
        "001",
        "--revision",
        cleared["revision"].as_str().unwrap(),
        "--favorite=false",
        "--tags",
        "",
        "--json",
    ]);
    assert_eq!(edited["name"], "别名");
    assert_eq!(edited["favorite"], false);
    assert_eq!(edited["tags"], json!([]));
    let set_notes = |model: &Value, text: &str| {
        call(&[
            "file",
            "notes",
            "001",
            "--path",
            target,
            "--revision",
            model["revision"].as_str().unwrap(),
            "--notes",
            text,
            "--json",
        ])
    };
    let notes = "圆角 + PETG\nSupport angle 45°";
    let saved = set_notes(&edited, notes);
    let read = call(&["model", "get", "001", "--json"]);
    assert_eq!(read["revision"], saved["revision"]);
    assert!(
        read["files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["path"] == target && f["notes"] == notes)
    );
    let cleared = set_notes(&read, "");
    assert!(
        cleared["files"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f.get("notes").is_none())
    );
    let orca_target = "working/orca.3mf";
    let created = call(&[
        "file",
        "fork",
        "001",
        "--source",
        target,
        "--target",
        orca_target,
        "--after",
        "open",
        "--slicer",
        "orca",
        "--json",
    ]);
    assert_eq!(created["created"], true);
    assert_eq!(created["after_status"], "failed");
    assert!(
        created["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|warning| warning.as_str().unwrap().contains("MissingOrca"))
    );
    assert_eq!(
        fs::read(home.join("Forge3D/001.测试").join(orca_target)).unwrap(),
        bytes
    );
    assert_eq!(fs::read(original).unwrap(), bytes);
    assert_eq!(
        fs::read(home.join("Forge3D/001.测试/originals/A + B.3mf")).unwrap(),
        bytes
    );
    assert_eq!(
        fs::read(home.join("Forge3D/001.测试").join(target)).unwrap(),
        bytes
    );
}
