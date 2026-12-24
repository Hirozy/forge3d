//! Merge only the Forge3D server. A conflict returns no contents, including
//! for parse errors whose diagnostics could contain another server's secrets.
use serde_json::json;
use serde_yaml::{Mapping, Value};
use toml_edit::{Array, DocumentMut, Item, Table, value};

pub(super) fn codex(existing: Option<&str>, executable: &str, root: &str) -> Option<String> {
    let input = existing.unwrap_or_default();
    let mut doc = input.parse::<DocumentMut>().ok()?;
    let mut servers = Table::new();
    servers.set_implicit(true);
    let servers = doc
        .entry("mcp_servers")
        .or_insert(Item::Table(servers))
        .as_table_like_mut()?;
    let args = ["--root", root, "mcp"];
    if let Some(entry) = servers.get("forge3d") {
        let server = entry.as_table_like()?;
        let actual = server.get("args")?.as_array()?;
        return (server.len() == 2
            && server.get("command")?.as_str()? == executable
            && actual.iter().map(|arg| arg.as_str()).eq(args.map(Some)))
        .then(|| input.to_owned());
    }
    let mut server = Table::new();
    server["command"] = value(executable);
    server["args"] = value(args.into_iter().collect::<Array>());
    servers.insert("forge3d", Item::Table(server));
    Some(doc.to_string())
}

pub(super) fn claude(existing: Option<&str>, executable: &str, root: &str) -> Option<String> {
    let input = existing.unwrap_or("{}");
    // Keep strict JSON syntax but deserialize into an ordered mapping that
    // rejects duplicate keys at every depth, unlike serde_json::Value.
    let mut doc: Value = serde_json::from_str(input).ok()?;
    let servers = doc
        .as_mapping_mut()?
        .entry("mcpServers".into())
        .or_insert_with(|| Value::Mapping(Mapping::new()))
        .as_mapping_mut()?;
    let mut server = serde_yaml::to_value(json!({
        "type": "stdio", "command": executable, "args": ["--root", root, "mcp"]
    }))
    .ok()?;
    if let Some(entry) = servers.get("forge3d") {
        // Claude also accepts stdio servers with an implicit transport.
        if entry.get("type").is_none() {
            server.as_mapping_mut()?.remove("type");
        }
        return (*entry == server).then(|| input.to_owned());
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
        let config = codex(None, EXE, ROOT).unwrap();
        assert!(config.contains("[mcp_servers.forge3d]"));
        assert_eq!(codex(Some(&config), EXE, ROOT).unwrap(), config);
        assert!(codex(Some(&config), EXE, "/other").is_none());

        let config = claude(None, EXE, ROOT).unwrap();
        let doc: serde_json::Value = serde_json::from_str(&config).unwrap();
        assert_eq!(
            doc["mcpServers"]["forge3d"],
            json!({"type":"stdio", "command":EXE, "args":["--root",ROOT,"mcp"]})
        );
        assert_eq!(claude(Some(&config), EXE, ROOT).unwrap(), config);
        assert!(claude(Some(&config), "/other", ROOT).is_none());
    }

    #[test]
    fn merges_keep_other_settings() {
        for input in [
            "# user's config\n[mcp_servers.other]\ncommand = 'other' # keep\n",
            "mcp_servers = { other = { command = 'other' } } # keep\n",
            "mcp_servers.other.command = 'other' # keep\n",
        ] {
            let config = codex(Some(input), EXE, ROOT).unwrap();
            assert!(config.contains("# keep"));
            let doc = config.parse::<DocumentMut>().unwrap();
            assert_eq!(
                doc["mcp_servers"]["other"]["command"].as_str(),
                Some("other")
            );
            assert_eq!(codex(Some(&config), EXE, ROOT).unwrap(), config);
        }
        let input = r#"{"custom":[true, 2],"mcpServers":{"other":{"env":{"a":"b"}}}}"#;
        let merged = claude(Some(input), EXE, ROOT).unwrap();
        let mut doc: serde_json::Value = serde_json::from_str(&merged).unwrap();
        doc["mcpServers"].as_object_mut().unwrap().remove("forge3d");
        assert_eq!(
            doc,
            serde_json::from_str::<serde_json::Value>(input).unwrap()
        );
    }

    #[test]
    fn invalid_ambiguous_and_conflicting_configs_are_skipped() {
        for input in [
            "[invalid",
            "mcp_servers = 1",
            "[mcp_servers.forge3d]\nurl = 'custom'",
            "[mcp_servers]\n[mcp_servers]",
        ] {
            assert!(codex(Some(input), EXE, ROOT).is_none());
        }
        for input in [
            "",
            "null",
            "[]",
            r#"{"mcpServers":null}"#,
            r#"{"mcpServers":{"forge3d":{"command":"other"}}}"#,
            r#"{"mcpServers":{"other":{},"other":{}}}"#,
            r#"{"mcpServers":{},"mcp\u0053ervers":{}}"#,
        ] {
            assert!(claude(Some(input), EXE, ROOT).is_none());
        }
    }
}
