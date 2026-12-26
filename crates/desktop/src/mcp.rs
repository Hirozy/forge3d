//! Forge3D MCP tools run over stdio without starting a desktop window.
use forge3d_core::{
    AppError, ForkRequest, Patch, SearchInput, Slicer, actions, details, filaments, scan, search,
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

fn launch_result(
    root: &Path,
    id: &str,
    path: &str,
    action: &str,
    slicer: Slicer,
) -> forge3d_core::Result<serde_json::Value> {
    actions::launch(root, id, path, action, slicer)?;
    Ok(serde_json::json!({"ok": true, "action": action, "id": id, "path": path}))
}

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
    /// Model UUID from search_models.
    #[schemars(extend("format" = "uuid"))]
    id: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ListFilamentsArgs {
    /// Optional case-insensitive search across brand, material, color and product code.
    #[serde(default)]
    query: String,
    /// Match the entire material name, ignoring case.
    material: Option<String>,
    /// Omit to include all statuses, including empty spools.
    status: Option<filaments::Status>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddFilamentsArgs {
    /// Optional local sample photo, absolute or relative to the root from list_filaments.
    /// Replaces just the matching product's cover. Omit to reuse it.
    image_path: Option<PathBuf>,
    /// Append local gallery photos in order. Do not combine with image_path.
    image_paths: Option<Vec<PathBuf>>,
    #[serde(flatten)]
    fields: filaments::Add,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct UpdateFilamentArgs {
    /// Use the product_id string for shared details or a numeric spools[].id for one spool.
    id: filaments::Target,
    /// Local sample photo, absolute or relative to the root from list_filaments.
    /// Replaces the cover for every spool of the matching product.
    image_path: Option<PathBuf>,
    /// Append local gallery photos in order. Do not combine with image_path.
    image_paths: Option<Vec<PathBuf>>,
    #[serde(flatten)]
    fields: filaments::Update,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DeleteFilamentArgs {
    /// Product ID string to delete the whole product or numeric spool ID to delete one spool.
    id: filaments::Target,
    /// Current inventory revision from list_filaments.
    revision: String,
}

fn sample_photos(
    root: &Path,
    path: Option<PathBuf>,
    paths: Option<Vec<PathBuf>>,
) -> forge3d_core::Result<Option<filaments::sample::Upload>> {
    let base = filaments::workspace(root)?;
    let replace = path.is_some();
    let files = path.into_iter().chain(paths.unwrap_or_default()).collect();
    filaments::sample::batch(files, replace, |p| filaments::sample::from_local(&base, &p))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct UpdateArgs {
    /// Model UUID from search_models.
    #[schemars(extend("format" = "uuid"))]
    id: String,
    revision: String,
    name: Option<String>,
    url: Option<String>,
    author: Option<String>,
    category: Option<String>,
    tags: Option<Vec<String>>,
    favorite: Option<bool>,
    /// Model-wide notes. Use set_file_notes for an individual working file.
    notes: Option<String>,
    cover: Option<String>,
    preferred: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PreferArgs {
    /// Model UUID from search_models.
    #[schemars(extend("format" = "uuid"))]
    id: String,
    revision: String,
    /// Relative working file path. Pass an empty string to clear the preference.
    path: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FileNotesArgs {
    /// Model UUID from search_models.
    #[schemars(extend("format" = "uuid"))]
    id: String,
    /// Relative path of a working file from get_model.
    path: String,
    /// Current model revision from get_model.
    revision: String,
    /// Describe changes in this working file. An empty string clears its notes.
    notes: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ForkArgs {
    /// Model UUID from search_models.
    #[schemars(extend("format" = "uuid"))]
    id: String,
    source: String,
    target: String,
    #[serde(default = "no_action")]
    after: String,
    /// Slicer to use when after is open. Defaults to bambu.
    #[serde(default)]
    slicer: Slicer,
}

fn no_action() -> String {
    "none".into()
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct OpenArgs {
    /// Model UUID from search_models.
    #[schemars(extend("format" = "uuid"))]
    id: String,
    #[serde(default)]
    path: String,
    /// Select bambu for Bambu Studio (default) or orca for OrcaSlicer.
    #[serde(default)]
    slicer: Slicer,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RevealArgs {
    /// Model UUID from search_models.
    #[schemars(extend("format" = "uuid"))]
    id: String,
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
        F: FnOnce(&Path) -> forge3d_core::Result<T> + Send + 'static,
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
    #[tool(
        description = "List products, nested spools and the inventory revision. Each product's images array contains ordered paths relative to root. The first is the cover. Filter by query, exact material or spool status."
    )]
    async fn list_filaments(&self, Parameters(a): Parameters<ListFilamentsArgs>) -> ToolResult {
        self.call(move |root| {
            Ok(filaments::list(root)?.filter(&a.query, a.material.as_deref(), a.status))
        })
        .await
    }

    #[tool(
        description = "Add 1 to 100 matching unopened spools with the revision from list_filaments. Use image_paths to append user-provided local JPG, PNG or WebP samples to the shared gallery. Returns updated inventory."
    )]
    async fn add_filaments(&self, Parameters(a): Parameters<AddFilamentsArgs>) -> ToolResult {
        self.call(move |root| {
            let image = sample_photos(root, a.image_path, a.image_paths)?;
            filaments::add(root, a.fields, image)
        })
        .await
    }

    #[tool(
        description = "Use the inventory revision and product_id as id to edit shared details. Append photos with image_paths, replace the cover with image_path, or detach photos by zero-based remove_image_indices. Use a numeric spool id for its status, price or measurement. Omitted fields are preserved."
    )]
    async fn update_filament(&self, Parameters(a): Parameters<UpdateFilamentArgs>) -> ToolResult {
        self.call(move |root| {
            let image = sample_photos(root, a.image_path, a.image_paths)?;
            filaments::update(root, a.id, a.fields, image)
        })
        .await
    }

    #[tool(
        description = "Delete a product and all its spools by product_id, or one spool by numeric id. Only for explicit deletion requests. Deleting the last spool removes the product from inventory. Records and photos remain on disk."
    )]
    async fn delete_filament(&self, Parameters(a): Parameters<DeleteFilamentArgs>) -> ToolResult {
        self.call(move |root| filaments::delete(root, a.id, &a.revision))
            .await
    }

    #[tool(description = "Scan the library. Set dry_run=true to preview without writing files.")]
    async fn scan_library(&self, Parameters(args): Parameters<ScanArgs>) -> ToolResult {
        self.call(move |root| scan::scan(root, !args.dry_run)).await
    }

    #[tool(
        description = "Search by model UUID, name, author, category, tag or relative file path. Combine category and favorite filters."
    )]
    async fn search_models(&self, Parameters(q): Parameters<SearchInput>) -> ToolResult {
        self.call(move |root| search(root, q)).await
    }

    #[tool(
        description = "Get model details, relative file paths, sources, optional working file notes (files[].notes), preferred file, and revision."
    )]
    async fn get_model(&self, Parameters(args): Parameters<ModelArgs>) -> ToolResult {
        self.call(move |root| details(root, &args.id)).await
    }

    #[tool(
        description = "Update the supplied model fields using the revision from get_model. Use empty strings or arrays to clear fields. For working file notes use set_file_notes."
    )]
    async fn update_model(&self, Parameters(a): Parameters<UpdateArgs>) -> ToolResult {
        self.call(move |root| {
            actions::update(
                root,
                &a.id,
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
        description = "Replace a working file's change notes using the revision from get_model. Pass an empty string to clear them. Returns the updated model."
    )]
    async fn set_file_notes(&self, Parameters(a): Parameters<FileNotesArgs>) -> ToolResult {
        self.call(move |root| actions::set_file_notes(root, &a.id, &a.path, &a.revision, &a.notes))
            .await
    }

    #[tool(
        description = "Set or clear the preferred working file using the revision from get_model."
    )]
    async fn set_preferred_file(&self, Parameters(a): Parameters<PreferArgs>) -> ToolResult {
        self.call(move |root| {
            actions::update(
                root,
                &a.id,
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
                &a.id,
                ForkRequest {
                    source: a.source,
                    target: a.target,
                    after: a.after,
                    slicer: a.slicer,
                },
            )
        })
        .await
    }

    #[tool(
        description = "Open a working file in Bambu Studio or OrcaSlicer. Omit path to open the preferred file only."
    )]
    async fn open_file(&self, Parameters(a): Parameters<OpenArgs>) -> ToolResult {
        self.call(move |root| launch_result(root, &a.id, &a.path, "open", a.slicer))
            .await
    }

    #[tool(description = "Show a file in the file manager. Omit path to open the model folder.")]
    async fn reveal_file(&self, Parameters(a): Parameters<RevealArgs>) -> ToolResult {
        self.call(move |root| launch_result(root, &a.id, &a.path, "reveal", Slicer::default()))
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
            instructions: Some(
                "Pass the model UUID from search_models as id. Use get_model for relative file paths. Before editing a 3MF locally, use fork_file \
                 and edit only the new working copy. After saving, call get_model again for the \
                 current revision and files[].notes. Use set_file_notes to record verified changes \
                 to that copy. Reserve update_model for model-wide notes. For filament inventory, \
                 use list_filaments before add_filaments, update_filament or delete_filament. Use its revision \
                 and distinguish shared product fields from physical spool IDs. Record only actual \
                 weighings. Supply image_paths only for intended product samples."
                    .into(),
            ),
        }
    }
}

pub async fn serve(root: PathBuf) -> forge3d_core::Result<()> {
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
    use std::fs;
    use std::io::Cursor;
    use std::time::Duration;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream};

    const MODEL_ID: &str = "c33c3dbe-cb63-45b7-8e0b-0dc694a662b2";

    #[test]
    fn rejects_old_model_numbers() {
        assert!(serde_json::from_value::<ModelArgs>(json!({"number":"034"})).is_err());
    }

    #[test]
    fn slicer_defaults_to_bambu_and_is_only_for_open_or_fork() {
        let default: OpenArgs = serde_json::from_value(json!({"id":MODEL_ID})).unwrap();
        assert_eq!(default.slicer, Slicer::Bambu);
        let args = json!({"id":MODEL_ID,"slicer":"orca"});
        let open: OpenArgs = serde_json::from_value(args.clone()).unwrap();
        assert_eq!(open.slicer, Slicer::Orca);
        assert!(serde_json::from_value::<RevealArgs>(args).is_err());
        assert!(
            serde_json::from_value::<OpenArgs>(json!({"id":MODEL_ID,"slicer":"other"})).is_err()
        );
        let fork: ForkArgs = serde_json::from_value(json!({
            "id":MODEL_ID, "source":"sample.3mf", "target":"working/copy.3mf",
            "after":"open", "slicer":"orca"
        }))
        .unwrap();
        assert_eq!(fork.slicer, Slicer::Orca);
    }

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

    async fn check_filament_tools(
        client: &mut BufReader<DuplexStream>,
        root: &Path,
        tools: &[Value],
    ) {
        for (name, required) in [
            ("list_filaments", &[][..]),
            (
                "add_filaments",
                &["brand", "material", "color", "quantity", "revision"][..],
            ),
            ("update_filament", &["id", "revision"][..]),
            ("delete_filament", &["id", "revision"][..]),
        ] {
            let tool = tools.iter().find(|item| item["name"] == name).unwrap();
            let schema = &tool["inputSchema"];
            assert_eq!(schema["additionalProperties"], false, "{schema}");
            if !required.is_empty() {
                let actual = schema["required"].as_array().unwrap();
                assert_eq!(actual.len(), required.len(), "{schema}");
                assert!(
                    required.iter().all(|k| actual.contains(&json!(k))),
                    "{schema}"
                );
                if name != "delete_filament" {
                    assert!(schema["properties"]["image_path"].is_object(), "{schema}");
                    assert!(schema["properties"]["image_paths"].is_object(), "{schema}");
                }
            }
        }
        let empty = call(client, "list_filaments", json!({}), false).await;
        assert_eq!(empty["products"], json!([]));
        assert_eq!(empty["root"], json!(root));
        assert!(!root.join("Filaments").exists());
        let mut bytes = Cursor::new(Vec::new());
        ::image::DynamicImage::new_rgb8(2, 1)
            .write_to(&mut bytes, ::image::ImageFormat::Png)
            .unwrap();
        let photo = root.join("示例.png");
        fs::write(&photo, bytes.get_ref()).unwrap();
        let args = json!({
            "revision":empty["revision"], "brand":"Example", "material":"PLA", "color":"Blue",
            "code":"00123", "quantity":2, "price":42.5, "image_path": photo
        });
        let added = call(client, "add_filaments", args.clone(), false).await;
        assert_eq!(added["products"].as_array().unwrap().len(), 1);
        let row = &added["products"][0];
        let spools = row["spools"].as_array().unwrap();
        assert_eq!(spools.len(), 2);
        assert!(
            spools
                .iter()
                .all(|s| s.get("image").is_none() && s.get("brand").is_none())
        );
        let product = row["product_id"].as_str().unwrap();
        assert_eq!(row["image"], format!("Filaments/{product}/sample.png"));
        let image = root.join(row["image"].as_str().unwrap());
        assert_eq!(fs::read(&image).unwrap(), *bytes.get_ref());
        assert_eq!(fs::read(&photo).unwrap(), *bytes.get_ref());
        assert_eq!(
            call(client, "add_filaments", args, true).await["code"],
            "METADATA_CONFLICT"
        );
        let edit = json!({"id":spools[1]["id"],"revision":added["revision"],"status":"in_use",
                         "measurement":{"grams":320,"date":"2025-03-19"}});
        let saved = call(client, "update_filament", edit.clone(), false).await;
        assert_eq!(
            call(client, "update_filament", edit, true).await["code"],
            "METADATA_CONFLICT"
        );
        let filtered = call(
            client,
            "list_filaments",
            json!({"query":"00123","material":"pla","status":"in_use"}),
            false,
        )
        .await;
        assert_eq!(filtered["revision"], saved["revision"]);
        let matches = &filtered["products"][0]["spools"];
        assert_eq!(matches.as_array().unwrap().len(), 1);
        assert_eq!(matches[0]["measurement"]["grams"], 320);
        assert_eq!(matches[0]["id"], spools[1]["id"]);
        let clear = json!({"revision":saved["revision"],"id":spools[1]["id"],"status":"empty",
            "measurement":null,"price":null});
        let cleared = call(client, "update_filament", clear, false).await;
        let remaining = &cleared["products"][0]["spools"];
        assert!(remaining[1].get("measurement").is_none());
        assert!(remaining[1].get("price").is_none());
        assert_eq!(remaining[0]["status"], "unopened");
        let remove = json!({"revision":cleared["revision"],"id":product,"remove_image":true});
        let removed = call(client, "update_filament", remove, false).await;
        assert!(removed["products"][0].get("image").is_none());
        let reset = call(
            client,
            "update_filament",
            json!({
                "revision":removed["revision"],"id":product,"image_path":"示例.png"
            }),
            false,
        )
        .await;
        assert_eq!(reset["products"][0]["image"], row["image"]);
        assert_eq!(reset["products"][0]["product_id"], product);
        assert_eq!(&reset["products"][0]["spools"], remaining);
        assert_eq!(fs::read_dir(image.parent().unwrap()).unwrap().count(), 2);
        let unmatched = call(client, "list_filaments", json!({"material":"PL"}), false).await;
        assert_eq!(unmatched["products"], json!([]));
        let extra = root.join("extra.png");
        ::image::DynamicImage::new_rgb8(4, 2).save(&extra).unwrap();
        let mut request =
            json!({"revision":reset["revision"],"id":product,"image_paths":[extra,"missing.png"]});
        call(client, "update_filament", request.clone(), true).await;
        assert_eq!(fs::read_dir(image.parent().unwrap()).unwrap().count(), 2);
        request["image_paths"] = json!([extra, "示例.png"]);
        let appended = call(client, "update_filament", request, false).await;
        let photos = &appended["products"][0]["images"];
        assert_eq!(photos.as_array().unwrap().len(), 2);
        assert_eq!(photos[0], row["image"]);
        let removed = call(
            client,
            "update_filament",
            json!({"id":product,"revision":appended["revision"],"remove_image_indices":[0]}),
            false,
        )
        .await;
        assert_eq!(removed["products"][0]["image"], photos[1]);
        let single = call(
            client,
            "delete_filament",
            json!({"id":spools[0]["id"],"revision":removed["revision"]}),
            false,
        )
        .await;
        assert_eq!(single["products"][0]["spools"], json!([remaining[1]]));
        let deleted = call(
            client,
            "delete_filament",
            json!({"id":product,"revision":single["revision"]}),
            false,
        )
        .await;
        assert_eq!(deleted["products"], json!([]));
        assert!(image.exists());
        assert!(!root.join("filaments.yaml").exists());
        assert!(!root.join("filament-images").exists());
    }

    fn fixture() -> (tempfile::TempDir, Vec<u8>) {
        use std::io::Write;
        use zip::{ZipWriter, write::SimpleFileOptions};
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("暴风");
        fs::create_dir(&dir).unwrap();
        fs::write(
            dir.join("model.yaml"),
            format!("id: {MODEL_ID}\nname: 暴风\n"),
        )
        .unwrap();
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("3D/3dmodel.model", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(br#"<model><metadata name="Title">A+B</metadata></model>"#)
            .unwrap();
        zip.start_file("Metadata/plate_1.png", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01\x00\x00\x00\x01")
            .unwrap();
        let data = zip.finish().unwrap().into_inner();
        fs::write(dir.join("A+B.3mf"), &data).unwrap();
        (tmp, data)
    }

    #[tokio::test]
    async fn independent_stdio_round_trip() {
        let (tmp, source) = fixture();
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
        let instructions = answer["instructions"].as_str().unwrap();
        assert!(instructions.contains("fork_file") && instructions.contains("set_file_notes"));
        client
            .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n")
            .await
            .unwrap();
        let tools = exchange(&mut client, 1, "tools/list", json!({})).await;
        let list = tools["tools"].as_array().unwrap();
        assert_eq!(list.len(), 13);
        let notes_tool = list
            .iter()
            .find(|tool| tool["name"] == "set_file_notes")
            .unwrap();
        let schema = &notes_tool["inputSchema"];
        assert_eq!(schema["additionalProperties"], false);
        let required = schema["required"].as_array().unwrap();
        assert_eq!(required.len(), 4);
        for key in ["id", "path", "revision", "notes"] {
            assert!(required.contains(&json!(key)));
            assert_eq!(schema["properties"][key]["type"], "string");
        }
        for tool in list {
            let name = tool["name"].as_str().unwrap();
            if matches!(
                name,
                "get_model"
                    | "update_model"
                    | "set_preferred_file"
                    | "set_file_notes"
                    | "fork_file"
                    | "open_file"
                    | "reveal_file"
            ) {
                let schema = &tool["inputSchema"];
                assert!(
                    schema["required"]
                        .as_array()
                        .unwrap()
                        .contains(&json!("id")),
                    "{name}"
                );
                assert_eq!(schema["properties"]["id"]["format"], "uuid", "{name}");
                assert!(schema["properties"].get("number").is_none());
            }
            assert_eq!(
                tool["inputSchema"]["properties"]["slicer"].is_object(),
                matches!(name, "open_file" | "fork_file"),
                "{name}"
            );
        }
        assert!(
            list.iter()
                .all(|tool| tool["description"].as_str().unwrap().is_ascii())
        );
        let preview = call(&mut client, "scan_library", json!({"dry_run":true}), false).await;
        assert_eq!(preview["indexed"], false);
        assert!(!root.join(".forge3d").exists());
        check_filament_tools(&mut client, &root, list).await;
        assert!(!root.join(".forge3d").exists());
        let library = call(
            &mut client,
            "search_models",
            json!({"query":MODEL_ID}),
            false,
        )
        .await;
        assert_eq!(library["models"][0]["id"], MODEL_ID);
        assert!(library["models"][0].get("number").is_none());
        let library_root = Path::new(library["root"].as_str().unwrap());
        assert_eq!(library_root, root);
        let args = json!({"id":MODEL_ID,"source":"A+B.3mf","target":"working/副本.3mf"});
        let created = call(&mut client, "fork_file", args.clone(), false).await;
        assert_eq!(created["created"], true);
        assert_eq!(created["after_status"], "none");
        let conflict = call(&mut client, "fork_file", args, true).await;
        assert_eq!(conflict["code"], "TARGET_EXISTS");
        assert_eq!(conflict["suggestion"], "working/副本 (2).3mf");
        let m = call(&mut client, "get_model", json!({"id":MODEL_ID}), false).await;
        let update = json!({
            "id":MODEL_ID, "revision":m["revision"], "tags":["hello"],
            "favorite":true, "notes":"Model notes"
        });
        call(&mut client, "update_model", update.clone(), false).await;
        // Simulate an agent saving the fork directly, outside MCP.
        let dir = library_root.join(m["dir"].as_str().unwrap());
        let path = created["path"].as_str().unwrap();
        assert_eq!(path, "working/副本.3mf");
        let by_path = call(
            &mut client,
            "search_models",
            json!({"query":r"WORKING\副本.3mf"}),
            false,
        )
        .await;
        assert_eq!(by_path["models"][0]["id"], MODEL_ID);
        let copy = dir.join(path);
        let mut zip = zip::ZipWriter::new_append(Cursor::new(fs::read(&copy).unwrap())).unwrap();
        zip.set_comment("Edited locally");
        let edited = zip.finish().unwrap().into_inner();
        assert_ne!(edited, source);
        fs::write(&copy, &edited).unwrap();
        let updated = call(&mut client, "get_model", json!({"id":MODEL_ID}), false).await;
        let notes = "添加归档注释\nEdited locally";
        let mut args =
            json!({"id":MODEL_ID,"revision":updated["revision"],"path":path,"notes":notes});
        let saved = call(&mut client, "set_file_notes", args.clone(), false).await;
        let read = call(&mut client, "get_model", json!({"id":MODEL_ID}), false).await;
        assert_eq!(read["revision"], saved["revision"]);
        assert_eq!(read["notes"], "Model notes");
        let file = read["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["path"] == path)
            .unwrap();
        assert_eq!(file["notes"], notes);
        assert_eq!(file["forked_from"], "A+B.3mf");
        assert_eq!(file["size"], edited.len());
        assert_eq!(fs::read(&copy).unwrap(), edited);
        assert_eq!(fs::read(dir.join("A+B.3mf")).unwrap(), source);
        args["notes"] = json!("");
        let stale = call(&mut client, "set_file_notes", args.clone(), true).await;
        assert_eq!(stale["code"], "METADATA_CONFLICT");
        args["revision"] = read["revision"].clone();
        args["path"] = json!("A+B.3mf");
        let original = call(&mut client, "set_file_notes", args.clone(), true).await;
        assert_eq!(original["code"], "INVALID_PATH");
        args["path"] = json!(path);
        let cleared = call(&mut client, "set_file_notes", args, false).await;
        assert!(
            cleared["files"]
                .as_array()
                .unwrap()
                .iter()
                .all(|f| f.get("notes").is_none())
        );
        assert_eq!(cleared["notes"], "Model notes");
        call(
            &mut client,
            "set_preferred_file",
            json!({"id":MODEL_ID,"revision":cleared["revision"],"path":path}),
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
        assert_eq!(
            details(&root, MODEL_ID).unwrap().preferred,
            "working/副本.3mf"
        );
        drop(client);
        tokio::time::timeout(Duration::from_secs(5), running)
            .await
            .unwrap()
            .unwrap();
    }
}
