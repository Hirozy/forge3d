//! Merge only the Forge3D server. A conflict returns no contents, including
//! for parse errors whose diagnostics could contain another server's secrets.
use serde_json::json;
use serde_yaml::{Mapping, Value};
use toml_edit::{Array, DocumentMut, Item, Table, value};

pub(super) fn codex(
    existing: Option<&str>,
    executable: &str,
    root: &str,
    force: bool,
) -> Option<String> {
    let input = existing.unwrap_or_default();
    let mut doc = input.parse::<DocumentMut>().ok()?;
    let mut servers = Table::new();
    servers.set_implicit(true);
    let servers = doc
        .entry("mcp_servers")
        .or_insert(Item::Table(servers))
        .as_table_like_mut()?;
    let args = ["--root", root, "mcp"];
    let replacing = servers.contains_key("forge3d");
    if !replacing {
        servers.insert("forge3d", Item::Table(Table::new()));
    }
    let server = servers.get_mut("forge3d")?.as_table_like_mut()?;
    if replacing {
        if server.len() == 2
            && server.get("command").and_then(Item::as_str) == Some(executable)
            && server
                .get("args")
                .and_then(Item::as_array)
                .is_some_and(|actual| actual.iter().map(|arg| arg.as_str()).eq(args.map(Some)))
        {
            return Some(input.to_owned());
        }
        if !force {
            return None;
        }
        // Retain the table's position, comments and inline/block style.
        server.clear();
    }
    server.insert("command", value(executable));
    server.insert("args", value(args.into_iter().collect::<Array>()));
    Some(doc.to_string())
}

pub(super) fn claude(
    existing: Option<&str>,
    executable: &str,
    root: &str,
    force: bool,
) -> Option<String> {
    let input = existing.unwrap_or("{}");
    // Keep strict JSON syntax but deserialize into an ordered mapping that
    // rejects duplicate keys at every depth, unlike serde_json::Value.
    let mut doc: Value = serde_json::from_str(input).ok()?;
    let servers = doc
        .as_mapping_mut()?
        .entry("mcpServers".into())
        .or_insert_with(|| Value::Mapping(Mapping::new()))
        .as_mapping_mut()?;
    let server = serde_yaml::to_value(json!({
        "type": "stdio", "command": executable, "args": ["--root", root, "mcp"]
    }))
    .ok()?;
    if let Some(entry) = servers.get("forge3d") {
        // Claude also accepts stdio servers with an implicit transport.
        let mut actual = entry.as_mapping()?.clone();
        actual.entry("type".into()).or_insert("stdio".into());
        if Value::Mapping(actual) == server {
            return Some(input.to_owned());
        }
        if !force {
            return None;
        }
    }
    servers.insert("forge3d".into(), server);
    Some(serde_json::to_string_pretty(&doc).ok()? + "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Program Files\Forge3D\forge3d.exe";
    const ROOT: &str = "/Users/模型/3D's \"Objects\"";

    #[test]
    fn fresh_configs_round_trip_paths_and_are_idempotent() {
        let config = codex(None, EXE, ROOT, false).unwrap();
        assert!(config.contains("[mcp_servers.forge3d]"));
        assert_eq!(codex(Some(&config), EXE, ROOT, false).unwrap(), config);
        assert!(codex(Some(&config), EXE, "/other", false).is_none());

        let config = claude(None, EXE, ROOT, false).unwrap();
        let doc: serde_json::Value = serde_json::from_str(&config).unwrap();
        assert_eq!(
            doc["mcpServers"]["forge3d"],
            json!({"type":"stdio", "command":EXE, "args":["--root",ROOT,"mcp"]})
        );
        assert_eq!(claude(Some(&config), EXE, ROOT, false).unwrap(), config);
        assert!(claude(Some(&config), "/other", ROOT, false).is_none());
    }

    #[test]
    fn merges_keep_other_settings() {
        for input in [
            "# user's config\n[mcp_servers.other]\ncommand = 'other' # keep\n",
            "mcp_servers = { other = { command = 'other' } } # keep\n",
            "mcp_servers.other.command = 'other' # keep\n",
        ] {
            let config = codex(Some(input), EXE, ROOT, false).unwrap();
            assert!(config.contains("# keep"));
            let doc = config.parse::<DocumentMut>().unwrap();
            assert_eq!(
                doc["mcp_servers"]["other"]["command"].as_str(),
                Some("other")
            );
            assert_eq!(codex(Some(&config), EXE, ROOT, false).unwrap(), config);
        }
        let input = r#"{"custom":[true, 2],"mcpServers":{"other":{"env":{"a":"b"}}}}"#;
        let merged = claude(Some(input), EXE, ROOT, false).unwrap();
        let mut doc: serde_json::Value = serde_json::from_str(&merged).unwrap();
        doc["mcpServers"].as_object_mut().unwrap().remove("forge3d");
        assert_eq!(
            doc,
            serde_json::from_str::<serde_json::Value>(input).unwrap()
        );
    }

    #[test]
    fn force_replaces_only_forge3d_and_preserves_matching_configs() {
        let other = "model = 'custom' # keep\n[mcp_servers.other]\ncommand = 'other' # keep\n";
        for old in [
            "command = 'old'\nargs = ['--root', '/old', 'mcp']",
            "url = 'https://old.invalid'",
        ] {
            let input = format!("{other}[mcp_servers.forge3d]\n{old}\n");
            assert!(codex(Some(&input), EXE, ROOT, false).is_none());
            let updated = codex(Some(&input), EXE, ROOT, true).unwrap();
            assert!(updated.starts_with(other));
            assert!(!updated.contains("old"));
            assert_eq!(codex(Some(&updated), EXE, ROOT, true).unwrap(), updated);
        }
        for old in [
            json!({"command":"old","args":["--root","/old","mcp"]}),
            json!({"type":"http","url":"https://old.invalid"}),
        ] {
            let mut doc =
                json!({"extra":true, "mcpServers":{"other":{"command":"custom"},"forge3d":old}});
            let input = doc.to_string();
            assert!(claude(Some(&input), EXE, ROOT, false).is_none());
            let updated = claude(Some(&input), EXE, ROOT, true).unwrap();
            doc["mcpServers"]["forge3d"] =
                json!({"type":"stdio","command":EXE,"args":["--root",ROOT,"mcp"]});
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&updated).unwrap(),
                doc
            );
            assert_eq!(claude(Some(&updated), EXE, ROOT, true).unwrap(), updated);
        }
    }

    #[test]
    fn invalid_and_ambiguous_configs_are_skipped_even_with_force() {
        for input in [
            "[invalid",
            "mcp_servers = 1",
            "mcp_servers.forge3d = 'invalid'",
            "[mcp_servers]\n[mcp_servers]",
        ] {
            assert!(codex(Some(input), EXE, ROOT, true).is_none());
        }
        for input in [
            "",
            "null",
            "[]",
            r#"{"mcpServers":null}"#,
            r#"{"mcpServers":{"forge3d":null}}"#,
            r#"{"mcpServers":{"other":{},"other":{}}}"#,
            r#"{"mcpServers":{},"mcp\u0053ervers":{}}"#,
        ] {
            assert!(claude(Some(input), EXE, ROOT, true).is_none());
        }
    }
}
