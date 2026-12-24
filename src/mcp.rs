//! Stdio MCP tools share the same filesystem operations as the CLI and Web UI.
use crate::{
    AppError, ForkRequest, Patch, SearchInput, actions, details, launch_result, scan, search,
};
use rmcp::{
    ErrorData, ServerHandler, ServiceExt,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{CallToolResult, Implementation, ProtocolVersion, ServerCapabilities, ServerInfo},
    tool, tool_handler, tool_router, transport,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::{Path, PathBuf};

type ToolResult = Result<CallToolResult, ErrorData>;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ScanArgs {
    /// Set to true to preview or false to build or refresh the local index.
    #[serde(default)]
    dry_run: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ModelArgs {
    /// Model number, including leading zeros, for example 034.
    number: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct UpdateArgs {
    number: String,
    revision: String,
    name: Option<String>,
    url: Option<String>,
    author: Option<String>,
    category: Option<String>,
    tags: Option<Vec<String>>,
    favorite: Option<bool>,
    notes: Option<String>,
    cover: Option<String>,
    preferred: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PreferArgs {
    number: String,
    revision: String,
    /// Relative working file path. Pass an empty string to clear the preference.
    path: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ForkArgs {
    number: String,
    source: String,
    target: String,
    #[serde(default = "no_action")]
    after: String,
}

fn no_action() -> String {
    "none".into()
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FileArgs {
    number: String,
    #[serde(default)]
    path: String,
}

#[derive(Clone)]
struct Tools {
    root: PathBuf,
    tool_router: ToolRouter<Self>,
}

impl Tools {
    fn new(root: PathBuf) -> Self {
        Self {
            root,
            tool_router: Self::tool_router(),
        }
    }

    async fn call<T, F>(&self, operation: F) -> ToolResult
    where
        T: Serialize,
        F: FnOnce(&Path) -> crate::Result<T> + Send + 'static,
    {
        let root = self.root.clone();
        let result = tokio::task::spawn_blocking(move || {
            operation(&root).and_then(|value| Ok(serde_json::to_value(value)?))
        })
        .await
        .map_err(|e| ErrorData::internal_error(e.to_string(), None))?;
        // Keep domain errors in the tool result so clients can distinguish a
        // conflicting file name from a protocol or argument validation error.
        Ok(match result {
            Ok(value) => CallToolResult::structured(value),
            Err(error) => CallToolResult::structured_error(json!(error)),
        })
    }
}

#[tool_router]
impl Tools {
    #[tool(description = "Scan the library. Set dry_run=true to preview without writing files.")]
    async fn scan_library(&self, Parameters(args): Parameters<ScanArgs>) -> ToolResult {
        self.call(move |root| scan::scan(root, !args.dry_run)).await
    }

    #[tool(
        description = "Search by name, number, author, or tag. Filter by category or favorites."
    )]
    async fn search_models(&self, Parameters(q): Parameters<SearchInput>) -> ToolResult {
        self.call(move |root| search(root, q)).await
    }

    #[tool(
        description = "Get model details, relative file paths, sources, preferred file, and revision."
    )]
    async fn get_model(&self, Parameters(args): Parameters<ModelArgs>) -> ToolResult {
        self.call(move |root| details(root, &args.number)).await
    }

    #[tool(
        description = "Update only the supplied fields using the revision from get_model. Use empty strings or arrays to clear fields."
    )]
    async fn update_model(&self, Parameters(a): Parameters<UpdateArgs>) -> ToolResult {
        self.call(move |root| {
            actions::update(
                root,
                &a.number,
                Patch {
                    revision: a.revision,
                    name: a.name,
                    url: a.url,
                    author: a.author,
                    category: a.category,
                    tags: a.tags,
                    favorite: a.favorite,
                    notes: a.notes,
                    cover: a.cover,
                    preferred: a.preferred,
                },
            )
        })
        .await
    }

    #[tool(
        description = "Set or clear the preferred working file using the revision from get_model."
    )]
    async fn set_preferred_file(&self, Parameters(a): Parameters<PreferArgs>) -> ToolResult {
        self.call(move |root| {
            actions::update(
                root,
                &a.number,
                Patch {
                    revision: a.revision,
                    preferred: Some(a.path),
                    ..Default::default()
                },
            )
        })
        .await
    }

    #[tool(
        description = "Copy a saved project to a new path in working/ without overwriting. The after action defaults to none and also accepts open or reveal. Do not retry when created=true."
    )]
    async fn fork_file(&self, Parameters(a): Parameters<ForkArgs>) -> ToolResult {
        self.call(move |root| {
            actions::fork(
                root,
                &a.number,
                ForkRequest {
                    source: a.source,
                    target: a.target,
                    after: a.after,
                },
            )
        })
        .await
    }

    #[tool(
        description = "Open a working file in Bambu Studio. Omit path to open the preferred file only."
    )]
    async fn open_file(&self, Parameters(a): Parameters<FileArgs>) -> ToolResult {
        self.call(move |root| launch_result(root, &a.number, &a.path, "open"))
            .await
    }

    #[tool(description = "Show a file in the file manager. Omit path to open the model folder.")]
    async fn reveal_file(&self, Parameters(a): Parameters<FileArgs>) -> ToolResult {
        self.call(move |root| launch_result(root, &a.number, &a.path, "reveal"))
            .await
    }
}

#[tool_handler]
impl ServerHandler for Tools {
    fn get_info(&self) -> ServerInfo {
        ServerInfo {
            protocol_version: ProtocolVersion::V_2025_06_18,
            server_info: Implementation {
                name: "forge3d".into(),
                version: env!("CARGO_PKG_VERSION").into(),
                ..Default::default()
            },
            capabilities: ServerCapabilities::builder().enable_tools().build(),
            ..Default::default()
        }
    }
}

pub async fn serve(root: PathBuf) -> crate::Result<()> {
    fn transport_error(error: impl std::fmt::Display) -> AppError {
        AppError::new(
            "IO_ERROR",
            format!("MCP transport failed. {error}"),
            format!("MCP 连接失败。{error}"),
        )
    }
    let service = Tools::new(root)
        .serve(transport::stdio())
        .await
        .map_err(transport_error)?;
    if let rmcp::service::QuitReason::JoinError(err) =
        service.waiting().await.map_err(transport_error)?
    {
        return Err(transport_error(err));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::time::Duration;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream};

    async fn exchange(
        stream: &mut BufReader<DuplexStream>,
        id: u64,
        method: &str,
        params: Value,
    ) -> Value {
        let body = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
        stream
            .write_all(format!("{body}\n").as_bytes())
            .await
            .unwrap();
        let mut line = String::new();
        tokio::time::timeout(Duration::from_secs(5), stream.read_line(&mut line))
            .await
            .unwrap()
            .unwrap();
        let response: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(response["id"], id, "{response}");
        assert!(response.get("error").is_none(), "{response}");
        response["result"].clone()
    }

    async fn call(
        stream: &mut BufReader<DuplexStream>,
        name: &str,
        arguments: Value,
        error: bool,
    ) -> Value {
        let result = exchange(
            stream,
            2,
            "tools/call",
            json!({"name":name,"arguments":arguments}),
        )
        .await;
        assert_eq!(
            result["isError"].as_bool().unwrap_or(false),
            error,
            "{result}"
        );
        let object = &result["structuredContent"];
        assert_eq!(
            serde_json::from_str::<Value>(result["content"][0]["text"].as_str().unwrap()).unwrap(),
            *object
        );
        object.clone()
    }

    #[tokio::test]
    async fn independent_stdio_round_trip() {
        let (tmp, _) = crate::server::tests::fixture();
        let root = tmp.path().to_path_buf();
        let (input, output) = tokio::io::duplex(65536);
        let tools = Tools::new(root.clone());
        let running = tokio::spawn(async move {
            let service = tools.serve(input).await.unwrap();
            service.waiting().await.unwrap()
        });
        let mut client = BufReader::new(output);
        let initialize = json!({
            "protocolVersion":"2025-06-18",
            "clientInfo":{"name":"integration","version":"1"},
            "capabilities":{}
        });
        let answer = exchange(&mut client, 0, "initialize", initialize).await;
        assert_eq!(answer["serverInfo"]["name"], "forge3d");
        assert_eq!(answer["protocolVersion"], "2025-06-18");
        client
            .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n")
            .await
            .unwrap();
        let tools = exchange(&mut client, 1, "tools/list", json!({})).await;
        let list = tools["tools"].as_array().unwrap();
        assert_eq!(list.len(), 8);
        assert!(
            list.iter()
                .all(|tool| tool["description"].as_str().unwrap().is_ascii())
        );
        let preview = call(&mut client, "scan_library", json!({"dry_run":true}), false).await;
        assert_eq!(preview["indexed"], false);
        assert!(!root.join(".forge3d").exists());
        let args = json!({"number":"034","source":"A+B.3mf","target":"working/副本.3mf"});
        let created = call(&mut client, "fork_file", args.clone(), false).await;
        assert_eq!(created["created"], true);
        assert_eq!(created["after_status"], "none");
        let conflict = call(&mut client, "fork_file", args, true).await;
        assert_eq!(conflict["code"], "TARGET_EXISTS");
        assert_eq!(conflict["suggestion"], "working/副本 (2).3mf");
        let m = call(&mut client, "get_model", json!({"number":"034"}), false).await;
        let update =
            json!({"number":"034","revision":m["revision"],"tags":["hello"],"favorite":true});
        let updated = call(&mut client, "update_model", update.clone(), false).await;
        call(
            &mut client,
            "set_preferred_file",
            json!({"number":"034","revision":updated["revision"],"path":"working/副本.3mf"}),
            false,
        )
        .await;
        let stale = call(&mut client, "update_model", update, true).await;
        assert_eq!(stale["code"], "METADATA_CONFLICT");
        let l = call(
            &mut client,
            "search_models",
            json!({"query":"HELLO","favorite":true}),
            false,
        )
        .await;
        assert_eq!(l["models"][0]["preferred"], "working/副本.3mf");
        assert_eq!(details(&root, "034").unwrap().preferred, "working/副本.3mf");
        drop(client);
        tokio::time::timeout(Duration::from_secs(5), running)
            .await
            .unwrap()
            .unwrap();
    }
}
