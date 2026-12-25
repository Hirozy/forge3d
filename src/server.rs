//! Loopback-only HTTP service. The browser can select an indexed relative
//! path but never passes a local source path to the import or media APIs.
use crate::{
    AppError, ForkRequest, Library, Patch, Result, SearchInput, Slicer, actions, agent, details,
    filaments, image, import, index, launch_result, scan,
    uploads::{self, Destination},
};
use axum::{
    Extension, Json, Router,
    body::{Body, to_bytes},
    extract::{DefaultBodyLimit, FromRequest, Multipart, Path, Query, Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{MethodRouter, get, patch, post},
};
use hyper::server::conn::http1;
use hyper_util::{
    rt::{TokioIo, TokioTimer},
    service::TowerToHyperService,
};
use rust_embed::RustEmbed;
use serde::{Deserialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    io::SeekFrom,
    ops::Range,
    path::PathBuf,
    sync::{Arc, RwLock},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt},
    net::TcpListener,
    sync::watch,
    task::{JoinSet, spawn_blocking},
    time,
};
use tokio_util::io::ReaderStream;

#[derive(RustEmbed)]
#[folder = "$OUT_DIR/web/"]
struct Web;

const UPLOAD_LIMIT: usize = 1 << 30;
const JSON_LIMIT: usize = 1 << 20;
// Allow multipart framing in addition to the individual field limits.
const FILAMENT_LIMIT: usize = filaments::sample::BATCH_LIMIT + JSON_LIMIT + (64 << 10);
pub(crate) const REFRESH_INTERVAL: Duration = Duration::from_secs(3);

struct Api {
    root: PathBuf,
    port: u16,
    // Reuse only the file list. Image and open_asset revalidate each file.
    last: RwLock<Option<Arc<Library>>>,
}
type Shared = Arc<Api>;

impl Api {
    fn remember(&self, library: &Library) {
        *self.last.write().unwrap() = Some(Arc::new(library.clone()));
    }

    fn snapshot(&self) -> Result<Arc<Library>> {
        if let Some(snapshot) = self.last.read().unwrap().as_ref() {
            return Ok(snapshot.clone());
        }
        let library = Arc::new(scan::scan(&self.root, false)?);
        *self.last.write().unwrap() = Some(library.clone());
        Ok(library)
    }

    fn writable(&self) -> Result<()> {
        if !index::indexed(&self.root) {
            return Err(AppError::new(
                "INDEX_REQUIRED",
                "Read-only preview. Build the index first.",
                "当前为只读预览，请先建立索引",
            ));
        }
        Ok(())
    }

    fn invalidate(&self) {
        *self.last.write().unwrap() = None;
    }
}

async fn blocking<T: Send + 'static>(
    job: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    spawn_blocking(job).await.map_err(|e| {
        AppError::new(
            "IO_ERROR",
            format!("Background operation failed. {e}"),
            format!("后台操作失败。{e}"),
        )
    })?
}

async fn refresh_index(api: Shared, json: bool) {
    let mut timer = time::interval(REFRESH_INTERVAL);
    timer.set_missed_tick_behavior(time::MissedTickBehavior::Skip);
    loop {
        timer.tick().await;
        let api = api.clone();
        if let Err(e) = blocking(move || {
            if index::indexed(&api.root) {
                api.remember(&scan::scan(&api.root, true)?);
            }
            Ok(())
        })
        .await
        {
            if json {
                eprintln!("{}", serde_json::json!(e));
            } else {
                eprintln!("Could not refresh the index. {e}");
            }
        }
    }
}

pub async fn serve(root: PathBuf, port: u16, json: bool) -> Result<()> {
    let dir = root.clone();
    let initial = blocking(move || {
        scan::scan(&dir, false).map_err(|mut err| {
            err.message = if err.code == "NOT_FOUND" && !dir.exists() {
                format!(
                    "Library folder '{}' does not exist. Create it or use --root to select an existing folder.",
                    dir.display()
                )
            } else {
                format!("Could not scan the library at '{}'. {err}", dir.display())
            };
            err
        })
    }).await?;
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port))
        .await
        .map_err(|err| {
            if err.kind() != std::io::ErrorKind::AddrInUse {
                return AppError::from(err);
            }
            let mut error = AppError::new(
                "IO_ERROR",
                format!("Port {port} is already in use on 127.0.0.1."),
                format!("127.0.0.1 的端口 {port} 已被占用。"),
            );
            error.suggestion = "forge3d serve --port 0".into();
            error
        })?;
    let addr = listener.local_addr()?;
    let banner = crate::cli::server_banner(&initial, addr, json);
    let api = Arc::new(Api {
        root,
        port: addr.port(),
        last: RwLock::new(Some(Arc::new(initial))),
    });
    let app = router(api.clone());
    #[cfg(unix)]
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    #[cfg(windows)]
    let mut terminate = tokio::signal::windows::ctrl_break()?;
    let mut clients = JoinSet::new();
    let (stop, _) = watch::channel(());
    anstream::eprintln!("{banner}");
    let refresh = tokio::spawn(refresh_index(api, json));
    let interrupt = tokio::signal::ctrl_c();
    tokio::pin!(interrupt);
    loop {
        tokio::select! {
            _ = terminate.recv() => break,
            _ = &mut interrupt => break,
            Some(_) = clients.join_next() => {},
            incoming = listener.accept() => {
                let (socket, _) = incoming?;
                let service = TowerToHyperService::new(app.clone());
                let mut shutdown = stop.subscribe();
                clients.spawn(async move {
                    let conn = http1::Builder::new()
                        .timer(TokioTimer::new())
                        .header_read_timeout(Duration::from_secs(5))
                        .max_header_size(64 << 10)
                        .serve_connection(TokioIo::new(socket), service);
                    tokio::pin!(conn);
                    tokio::select! {
                        _ = &mut conn => {},
                        _ = shutdown.changed() => {
                            conn.as_mut().graceful_shutdown();
                            let _ = conn.await;
                        }
                    }
                });
            }
        }
    }
    refresh.abort();
    drop(stop);
    let _ = time::timeout(Duration::from_secs(10), async {
        while clients.join_next().await.is_some() {}
    })
    .await;
    Ok(())
}

fn router(api: Shared) -> Router {
    Router::new()
        .route("/api/v1/agent/init", get(preview_agent).post(init_agent))
        .route(
            "/api/v1/filaments",
            get(list_filaments)
                .post(add_filaments)
                .layer(DefaultBodyLimit::max(FILAMENT_LIMIT)),
        )
        .route(
            "/api/v1/filaments/{id}",
            patch(update_filament)
                .delete(delete_filament)
                .layer(DefaultBodyLimit::max(FILAMENT_LIMIT)),
        )
        .route("/api/v1/filaments/{id}/image", get(filament_image))
        .route("/api/v1/models", get(models))
        .route("/api/v1/models/{number}", get(model).patch(update))
        .route("/api/v1/models/{number}/image", get(media))
        .route("/api/v1/models/{number}/video", get(media))
        .route("/api/v1/models/{number}/download", get(download))
        .route(
            "/api/v1/models/{number}/assets",
            upload_route(Destination::Assets),
        )
        .route(
            "/api/v1/models/{number}/originals",
            upload_route(Destination::Originals),
        )
        .route("/api/v1/models/{number}/open", post(launch))
        .route("/api/v1/models/{number}/reveal", post(launch))
        .route("/api/v1/models/{number}/fork", post(fork))
        .route("/api/v1/models/{number}/file-notes", post(set_file_notes))
        .route("/api/v1/models/{number}/trash", post(trash))
        .route(
            "/api/v1/models/import",
            post(upload).layer(DefaultBodyLimit::max(UPLOAD_LIMIT)),
        )
        .route("/api/v1/scan", post(rescan))
        .fallback(get(static_asset))
        .layer(middleware::from_fn_with_state(api.clone(), guard))
        .with_state(api)
}

async fn static_asset(uri: Uri) -> Response {
    let path = match uri.path() {
        "/" => "index.html",
        p => p.trim_start_matches('/'),
    };
    match Web::get(path) {
        Some(asset) => {
            let mime = mime_guess::from_path(path).first_or_octet_stream();
            (
                [(header::CONTENT_TYPE, mime.as_ref())],
                asset.data.into_owned(),
            )
                .into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[derive(Clone, Copy)]
struct Language(bool);

fn response_language(value: &str) -> bool {
    let mut best = 0.0;
    let mut chinese = false;
    for part in value.split(',') {
        let mut fields = part.trim().split(';');
        let base = fields
            .next()
            .unwrap_or("")
            .trim()
            .split('-')
            .next()
            .unwrap_or("");
        if !base.eq_ignore_ascii_case("zh") && !base.eq_ignore_ascii_case("en") {
            continue;
        }
        let q = match fields.next() {
            None => 1.0,
            Some(field) => field
                .trim()
                .strip_prefix("q=")
                .and_then(|n| n.parse::<f32>().ok())
                .unwrap_or(0.0),
        };
        if q > best && q <= 1.0 {
            best = q;
            chinese = base.eq_ignore_ascii_case("zh");
        }
    }
    chinese
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status = match self.code.as_str() {
            "NOT_FOUND" => StatusCode::NOT_FOUND,
            "FORBIDDEN" => StatusCode::FORBIDDEN,
            "FILE_TOO_LARGE" => StatusCode::PAYLOAD_TOO_LARGE,
            "INDEX_REQUIRED" | "AMBIGUOUS" | "TARGET_EXISTS" | "METADATA_CONFLICT"
            | "NO_PREFERRED_FILE" | "FILE_CHANGED" | "AGENT_CONFLICT" => StatusCode::CONFLICT,
            "IO_ERROR" | "TRASH_FAILED" => StatusCode::INTERNAL_SERVER_ERROR,
            _ => StatusCode::BAD_REQUEST,
        };
        // The request middleware chooses a language after handler completion.
        (Extension(self), status).into_response()
    }
}

async fn guard(State(api): State<Shared>, mut request: Request, next: Next) -> Response {
    let h = request.headers();
    let host = h
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let port = if api.port == 80 {
        String::new()
    } else {
        format!(":{}", api.port)
    };
    let local = h.get_all(header::HOST).iter().count() == 1
        && (host == format!("127.0.0.1{port}") || host == format!("localhost{port}"));
    let same_origin = h
        .get_all(header::ORIGIN)
        .iter()
        .all(|v| v == format!("http://{host}").as_str());
    let read = matches!(*request.method(), Method::GET | Method::HEAD);
    let zh = response_language(
        h.get(header::ACCEPT_LANGUAGE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or(""),
    );
    let is_api = request.uri().path().starts_with("/api/");
    // No CORS. Third-party pages cannot send this custom header without a
    // preflight, and the exact Host check prevents DNS rebinding.
    let mut response =
        if !local || !same_origin || (!read && h.get("x-forge3d").is_none_or(|v| v != "1")) {
            AppError::new(
                "FORBIDDEN",
                "Use the local Forge3D page for this action.",
                "请从本机 Forge3D 页面操作",
            )
            .into_response()
        } else {
            request.extensions_mut().insert(Language(zh));
            next.run(request).await
        };
    if let Some(error) = response.extensions_mut().remove::<AppError>() {
        response = (response.status(), Json(error.localized(zh))).into_response();
    }
    let h = response.headers_mut();
    if is_api {
        h.insert(header::VARY, HeaderValue::from_static("Accept-Language"));
        h.insert(
            header::CONTENT_LANGUAGE,
            HeaderValue::from_static(if zh { "zh-CN" } else { "en" }),
        );
        h.entry(header::CACHE_CONTROL)
            .or_insert(HeaderValue::from_static("no-store"));
    }
    h.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    h.insert("referrer-policy", HeaderValue::from_static("same-origin"));
    h.insert(
        "cross-origin-resource-policy",
        HeaderValue::from_static("same-origin"),
    );
    h.insert(
        "content-security-policy",
        HeaderValue::from_static(concat!(
            "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; ",
            "media-src 'self' blob:; frame-ancestors 'none'; base-uri 'none'; ",
            "object-src 'none'; form-action 'self'"
        )),
    );
    response
}

fn cached(headers: &HeaderMap, mime: &str, data: Vec<u8>) -> Response {
    let tag = format!("\"{:x}\"", Sha256::digest(&data));
    let mut res = if headers
        .get(header::IF_NONE_MATCH)
        .is_some_and(|v| v == tag.as_str())
    {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        ([(header::CONTENT_TYPE, mime)], data).into_response()
    };
    res.headers_mut()
        .insert(header::ETAG, HeaderValue::from_str(&tag).unwrap());
    res.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-cache"),
    );
    res
}

fn invalid_request() -> AppError {
    AppError::new(
        "INVALID_REQUEST",
        "Check the JSON request parameters.",
        "请检查 JSON 请求参数",
    )
}

async fn parse<T: DeserializeOwned>(request: Request) -> Result<T> {
    let data = to_bytes(request.into_body(), JSON_LIMIT)
        .await
        .map_err(|_| invalid_request())?;
    serde_json::from_slice(if data.is_empty() { b"{}" } else { &data })
        .map_err(|_| invalid_request())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AgentPreview {
    #[serde(default)]
    force: bool,
}

async fn preview_agent(
    State(api): State<Shared>,
    Query(args): Query<AgentPreview>,
) -> Result<Json<agent::Report>> {
    blocking(move || agent::preview(&api.root, args.force))
        .await
        .map(Json)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AgentInitRequest {
    revision: String,
    #[serde(default)]
    force: bool,
}

async fn init_agent(State(api): State<Shared>, request: Request) -> Result<Json<agent::Report>> {
    let args: AgentInitRequest = parse(request).await?;
    if args.revision.is_empty() {
        return Err(invalid_request());
    }
    // Agent setup only touches workspace configuration and needs no model index.
    blocking(move || agent::init(&api.root, Some(&args.revision), args.force))
        .await
        .map(Json)
}

async fn list_filaments(State(api): State<Shared>) -> Result<Json<filaments::Inventory>> {
    blocking(move || filaments::list(&api.root)).await.map(Json)
}

fn filament_target(id: &str) -> Result<filaments::Target> {
    if uuid::Uuid::try_parse(id).is_ok() || id.starts_with("legacy-") {
        return Ok(filaments::Target::Product(id.to_owned()));
    }
    id.parse::<std::num::NonZeroU32>()
        .map(|id| filaments::Target::Spool(id.get()))
        .map_err(|_| AppError::new("INVALID_ARGUMENT", "Invalid spool ID.", "料卷编号无效"))
}

#[derive(Default, Deserialize)]
struct SampleQuery {
    #[serde(default)]
    index: usize,
}

async fn filament_image(
    State(api): State<Shared>,
    Path(id): Path<String>,
    Query(query): Query<SampleQuery>,
    headers: HeaderMap,
) -> Result<Response> {
    let id = filament_target(&id)?;
    blocking(move || {
        let (bytes, mime) = filaments::image(&api.root, id, query.index)?;
        Ok(cached(&headers, mime, bytes))
    })
    .await
}

// Keep web uploads separate from MCP's local image paths. Read the whole
// form before any write so a truncated part cannot add stock.
#[derive(Default)]
struct SampleFiles {
    files: Vec<Vec<u8>>,
    replace_cover: bool,
}

impl SampleFiles {
    fn decode(self) -> Result<Option<filaments::sample::Upload>> {
        filaments::sample::batch(
            self.files,
            self.replace_cover,
            filaments::sample::from_bytes,
        )
    }
}

async fn filament_request<T: DeserializeOwned>(request: Request) -> Result<(T, SampleFiles)> {
    let multipart = request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|h| h.to_str().ok())
        .and_then(|h| h.split(';').next())
        .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("multipart/form-data"));
    if !multipart {
        return Ok((parse(request).await?, SampleFiles::default()));
    }
    let invalid = || {
        AppError::new(
            "INVALID_REQUEST",
            "Send one JSON data field and either images to append or a single image to replace the cover.",
            "请在 data 字段提交一份 JSON，使用 images 追加图片或使用 image 更换封面。",
        )
    };
    let large = || {
        AppError::new(
            "FILE_TOO_LARGE",
            "Send up to 16 images of 16 MiB each, 64 MiB total, and up to 1 MiB of JSON.",
            "每次最多上传 16 张图片，单张不超过 16 MiB，合计不超过 64 MiB，JSON 数据最大为 1 MiB。",
        )
    };
    if exceeds_limit(&request, FILAMENT_LIMIT) {
        return Err(large());
    }
    let read_error = |err: axum::extract::multipart::MultipartError| {
        if err.status() == StatusCode::PAYLOAD_TOO_LARGE {
            large()
        } else {
            invalid()
        }
    };
    let mut form = Multipart::from_request(request, &())
        .await
        .map_err(|_| invalid())?;
    let mut data = None;
    let mut images = SampleFiles::default();
    while let Some(mut part) = form.next_field().await.map_err(read_error)? {
        let limit = match (part.name(), part.file_name()) {
            (Some("data"), None) if data.is_none() => JSON_LIMIT,
            (Some(field @ ("image" | "images")), Some(name))
                if !images.replace_cover
                    && (field == "images" || images.files.is_empty())
                    && crate::platform::fs::valid_component(name) =>
            {
                if images.files.len() == filaments::sample::MAX_FILES {
                    return Err(large());
                }
                images.replace_cover = field == "image";
                filaments::sample::LIMIT
            }
            _ => return Err(invalid()),
        };
        let mut bytes = Vec::new();
        while let Some(chunk) = part.chunk().await.map_err(read_error)? {
            if bytes.len() + chunk.len() > limit {
                return Err(large());
            }
            bytes.extend_from_slice(&chunk);
        }
        if part.name() == Some("data") {
            data = Some(bytes);
        } else {
            images.files.push(bytes);
        }
    }
    let data = data.ok_or_else(invalid)?;
    if images.files.is_empty() {
        return Err(invalid());
    }
    Ok((
        serde_json::from_slice(&data).map_err(|_| invalid_request())?,
        images,
    ))
}

async fn add_filaments(
    State(api): State<Shared>,
    request: Request,
) -> Result<Json<filaments::Inventory>> {
    api.writable()?;
    let (args, image) = filament_request(request).await?;
    blocking(move || {
        let sample = image.decode()?;
        api.writable()?;
        filaments::add(&api.root, args, sample)
    })
    .await
    .map(Json)
}

async fn update_filament(
    State(api): State<Shared>,
    Path(id): Path<String>,
    request: Request,
) -> Result<Json<filaments::Inventory>> {
    api.writable()?;
    let id = filament_target(&id)?;
    let (args, image) = filament_request(request).await?;
    blocking(move || {
        let sample = image.decode()?;
        api.writable()?;
        filaments::update(&api.root, id, args, sample)
    })
    .await
    .map(Json)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeleteFilament {
    revision: String,
}

async fn delete_filament(
    State(api): State<Shared>,
    Path(id): Path<String>,
    request: Request,
) -> Result<Json<filaments::Inventory>> {
    api.writable()?;
    let id = filament_target(&id)?;
    let args: DeleteFilament = parse(request).await?;
    blocking(move || {
        api.writable()?;
        filaments::delete(&api.root, id, &args.revision)
    })
    .await
    .map(Json)
}

async fn models(
    State(api): State<Shared>,
    Extension(Language(zh)): Extension<Language>,
    Query(q): Query<SearchInput>,
    headers: HeaderMap,
) -> Result<Response> {
    blocking(move || {
        let library = scan::scan(&api.root, false)?;
        api.remember(&library);
        let data = serde_json::to_vec(&q.filter(library).localized(zh))?;
        Ok(cached(&headers, "application/json; charset=utf-8", data))
    })
    .await
}

async fn model(
    State(api): State<Shared>,
    Path(number): Path<String>,
    Extension(Language(zh)): Extension<Language>,
) -> Result<Response> {
    let m = blocking(move || details(&api.root, &number)).await?;
    Ok(Json(m.localized(zh)).into_response())
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
struct ScanRequest {
    dry_run: bool,
    rebuild: bool,
}

async fn rescan(
    State(api): State<Shared>,
    Extension(Language(zh)): Extension<Language>,
    request: Request,
) -> Result<Response> {
    let args: ScanRequest = parse(request).await?;
    let lib = blocking(move || {
        let l = if args.rebuild && !args.dry_run {
            scan::rebuild(&api.root)?
        } else {
            scan::scan(&api.root, !args.dry_run)?
        };
        api.remember(&l);
        Ok(l)
    })
    .await?;
    Ok(Json(lib.localized(zh)).into_response())
}

async fn update(
    State(api): State<Shared>,
    Path(number): Path<String>,
    Extension(Language(zh)): Extension<Language>,
    request: Request,
) -> Result<Response> {
    api.writable()?;
    let patch: Patch = parse(request).await?;
    let m = blocking(move || {
        let m = actions::update(&api.root, &number, patch)?;
        api.invalidate();
        Ok(m)
    })
    .await?;
    Ok(Json(m.localized(zh)).into_response())
}

async fn fork(
    State(api): State<Shared>,
    Path(number): Path<String>,
    Extension(Language(zh)): Extension<Language>,
    request: Request,
) -> Result<Response> {
    api.writable()?;
    let args: ForkRequest = parse(request).await?;
    let result = blocking(move || {
        let result = actions::fork(&api.root, &number, args)?;
        api.invalidate();
        Ok(result)
    })
    .await?;
    Ok(Json(result.localized(zh)).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileNotesRequest {
    path: String,
    revision: String,
    notes: String,
}

async fn set_file_notes(
    State(api): State<Shared>,
    Path(number): Path<String>,
    Extension(Language(zh)): Extension<Language>,
    request: Request,
) -> Result<Response> {
    api.writable()?;
    let args: FileNotesRequest = parse(request).await?;
    let m = blocking(move || {
        let m =
            actions::set_file_notes(&api.root, &number, &args.path, &args.revision, &args.notes)?;
        api.invalidate();
        Ok(m)
    })
    .await?;
    Ok(Json(m.localized(zh)).into_response())
}

async fn trash(
    State(api): State<Shared>,
    Path(number): Path<String>,
    Extension(Language(zh)): Extension<Language>,
    request: Request,
) -> Result<Response> {
    api.writable()?;
    let args: actions::TrashRequest = parse(request).await?;
    let warnings = blocking(move || {
        let warnings = actions::trash(&api.root, &number, args)?;
        api.invalidate();
        Ok(warnings)
    })
    .await?;
    let warnings: Vec<_> = warnings
        .into_iter()
        .map(|w| w.localized(zh).message)
        .collect();
    Ok(Json(serde_json::json!({"ok": true, "warnings": warnings})).into_response())
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
struct LaunchRequest {
    path: String,
    slicer: Slicer,
}

async fn launch(
    State(api): State<Shared>,
    Path(number): Path<String>,
    request: Request,
) -> Result<Response> {
    let action = if request.uri().path().ends_with("/open") {
        "open"
    } else {
        "reveal"
    };
    let args: LaunchRequest = parse(request).await?;
    let value =
        blocking(move || launch_result(&api.root, &number, &args.path, action, args.slicer))
            .await?;
    Ok(Json(value).into_response())
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct MediaRequest {
    path: String,
    kind: String,
    plate: String,
}

async fn media(
    State(api): State<Shared>,
    Path(number): Path<String>,
    Query(q): Query<MediaRequest>,
    uri: Uri,
    headers: HeaderMap,
) -> Result<Response> {
    if uri.path().ends_with("/video") {
        let (file, mime) = blocking(move || {
            let lib = api.snapshot()?;
            let m = lib.find(&number)?;
            let f = m.find(&q.path)?;
            if f.group != "video" {
                return Err(AppError::new(
                    "INVALID_PATH",
                    "Choose a video attachment.",
                    "请选择视频附件",
                ));
            }
            let file = image::open_asset(&api.root, m, f)?;
            let mime = mime_guess::from_path(&q.path).first_or_octet_stream();
            Ok((file, mime))
        })
        .await?;
        return stream_file(file, mime.as_ref(), &headers).await;
    }
    let plate = if q.plate.is_empty() {
        0
    } else {
        q.plate.parse::<usize>().map_err(|_| {
            AppError::new(
                "INVALID_ARGUMENT",
                "Invalid plate number.",
                "无效的打印盘编号",
            )
        })?
    };
    blocking(move || {
        let lib = api.snapshot()?;
        let m = lib.find(&number)?;
        let f = m.find(&q.path)?;
        let (bytes, mime) = image::image(&api.root, m, f, &q.kind, plate)?;
        Ok(cached(&headers, &mime, bytes))
    })
    .await
}

async fn download(
    State(api): State<Shared>,
    Path(number): Path<String>,
    Query(q): Query<MediaRequest>,
    headers: HeaderMap,
) -> Result<Response> {
    let (file, name) = blocking(move || {
        let lib = api.snapshot()?;
        let model = lib.find(&number)?;
        let entry = model.find(&q.path)?;
        let file = image::open_asset(&api.root, model, entry)?;
        let name = entry.path.rsplit('/').next().unwrap_or_default();
        // filename* uses UTF-8 percent encoding and literal spaces must be %20.
        let name: String = url::form_urlencoded::byte_serialize(name.as_bytes()).collect();
        Ok((file, name.replace('+', "%20").replace('*', "%2A")))
    })
    .await?;
    let mut response = stream_file(file, "application/octet-stream", &headers).await?;
    response.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        format!("attachment; filename*=UTF-8''{name}")
            .parse()
            .unwrap(),
    );
    Ok(response)
}

// Convert inclusive HTTP byte positions to half-open file ranges. Ignore
// unsatisfiable members when at least one other member can be served.
fn byte_ranges(value: &str, size: u64) -> Option<Vec<Range<u64>>> {
    let mut ranges = Vec::new();
    let mut remaining = size;
    for (i, part) in value.strip_prefix("bytes=")?.split(',').enumerate() {
        if i >= 16 {
            return None;
        }
        let (start, end) = part.trim().split_once('-')?;
        let range = if start.is_empty() {
            size.saturating_sub(end.parse().ok()?)..size
        } else {
            let first = start.parse::<u64>().ok()?;
            let stop = if end.is_empty() {
                size
            } else {
                let last = end.parse::<u64>().ok()?;
                if last < first {
                    return None;
                }
                last.saturating_add(1).min(size)
            };
            first..stop
        };
        if !range.is_empty() {
            // As in ServeContent, ignore a Range that would amplify the file.
            let Some(left) = remaining.checked_sub(range.end - range.start) else {
                return Some(Vec::new());
            };
            remaining = left;
            ranges.push(range);
        }
    }
    (!ranges.is_empty()).then_some(ranges)
}

fn multipart_ranges(
    mut file: tokio::fs::File,
    mime: &str,
    size: u64,
    ranges: Vec<Range<u64>>,
) -> (Body, String, u64) {
    let boundary = uuid::Uuid::new_v4().simple().to_string();
    let closing = format!("--{boundary}--\r\n");
    let mut length = closing.len() as u64;
    let mut parts = Vec::with_capacity(ranges.len());
    for range in ranges {
        let preamble = format!(
            "--{boundary}\r\nContent-Type: {mime}\r\nContent-Range: bytes {}-{}/{size}\r\n\r\n",
            range.start,
            range.end - 1
        );
        let count = range.end - range.start;
        length += preamble.len() as u64 + count + 2;
        parts.push((preamble, range.start, count));
    }
    // A bounded pipe applies backpressure and closes on client disconnect.
    // Seek on the same validated handle, even if a file is replaced mid-play.
    let (reader, mut writer) = tokio::io::duplex(64 << 10);
    tokio::spawn(async move {
        for (preamble, offset, count) in parts {
            writer.write_all(preamble.as_bytes()).await?;
            file.seek(SeekFrom::Start(offset)).await?;
            if tokio::io::copy(&mut (&mut file).take(count), &mut writer).await? != count {
                return Err(std::io::ErrorKind::UnexpectedEof.into());
            }
            writer.write_all(b"\r\n").await?;
        }
        writer.write_all(closing.as_bytes()).await
    });
    (
        Body::from_stream(ReaderStream::new(reader)),
        format!("multipart/byteranges; boundary={boundary}"),
        length,
    )
}

async fn stream_file(file: std::fs::File, mime: &str, headers: &HeaderMap) -> Result<Response> {
    let mut file = tokio::fs::File::from_std(file);
    let size = file.metadata().await?.len();
    let mime = if mime.starts_with("video/") {
        mime
    } else {
        "application/octet-stream"
    };
    let ranges = match headers.get(header::RANGE) {
        None => Vec::new(),
        Some(value) => {
            let Some(ranges) = value.to_str().ok().and_then(|v| byte_ranges(v, size)) else {
                return Ok((
                    StatusCode::RANGE_NOT_SATISFIABLE,
                    [(header::CONTENT_RANGE, format!("bytes */{size}"))],
                )
                    .into_response());
            };
            ranges
        }
    };
    let mut response = Response::new(Body::empty());
    if !ranges.is_empty() {
        *response.status_mut() = StatusCode::PARTIAL_CONTENT;
    }
    let (body, content_type, length) = match ranges.as_slice() {
        [] => (
            Body::from_stream(ReaderStream::new(file.take(size))),
            mime.to_owned(),
            size,
        ),
        [r] => {
            file.seek(SeekFrom::Start(r.start)).await?;
            response.headers_mut().insert(
                header::CONTENT_RANGE,
                format!("bytes {}-{}/{size}", r.start, r.end - 1)
                    .parse()
                    .unwrap(),
            );
            let count = r.end - r.start;
            (
                Body::from_stream(ReaderStream::new(file.take(count))),
                mime.to_owned(),
                count,
            )
        }
        _ => multipart_ranges(file, mime, size, ranges),
    };
    let h = response.headers_mut();
    h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    h.insert(header::CONTENT_LENGTH, length.into());
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&content_type).unwrap(),
    );
    *response.body_mut() = body;
    Ok(response)
}

fn exceeds_limit(request: &Request, limit: usize) -> bool {
    request
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|n| n.parse::<u64>().ok())
        .is_some_and(|n| n > limit as u64)
}

// Account for multipart framing separately from the file's own byte limit.
fn body_limit(destination: Destination) -> usize {
    usize::try_from(destination.limit() + (1 << 20)).unwrap_or(usize::MAX)
}

fn upload_route(destination: Destination) -> MethodRouter<Shared> {
    post(upload_model_file)
        .route_layer(Extension(destination))
        .route_layer(DefaultBodyLimit::max(body_limit(destination)))
}

fn invalid_upload() -> AppError {
    AppError::new(
        "INVALID_REQUEST",
        "Upload one complete file in the file field.",
        "请在 file 字段中上传一个完整的文件",
    )
}

async fn upload_model_file(
    State(api): State<Shared>,
    Path(number): Path<String>,
    Extension(destination): Extension<Destination>,
    Extension(Language(zh)): Extension<Language>,
    request: Request,
) -> Result<Response> {
    api.writable()?;
    if exceeds_limit(&request, body_limit(destination)) {
        return Err(destination.too_large());
    }
    let read_error = |err: axum::extract::multipart::MultipartError| {
        if err.status() == StatusCode::PAYLOAD_TOO_LARGE {
            destination.too_large()
        } else {
            invalid_upload()
        }
    };
    let mut form = Multipart::from_request(request, &())
        .await
        .map_err(|_| invalid_upload())?;
    let mut part = form
        .next_field()
        .await
        .map_err(read_error)?
        .filter(|field| field.name() == Some("file"))
        .ok_or_else(invalid_upload)?;
    let name = part.file_name().ok_or_else(invalid_upload)?.to_owned();
    let root = api.root.clone();
    let id = number.clone();
    let (upload, file) = blocking(move || uploads::begin(&root, &id, destination, &name)).await?;
    let mut file = tokio::io::BufWriter::with_capacity(256 << 10, tokio::fs::File::from_std(file));
    let mut size = 0;
    while let Some(chunk) = part.chunk().await.map_err(read_error)? {
        size += chunk.len() as u64;
        if size > destination.limit() {
            return Err(destination.too_large());
        }
        file.write_all(&chunk).await?;
    }
    drop(part);
    if form.next_field().await.map_err(read_error)?.is_some() {
        return Err(invalid_upload());
    }
    file.flush().await?;
    file.get_ref().sync_all().await?;
    drop(file);
    let model = blocking(move || {
        api.writable()?;
        let result = upload.finish(&api.root, &number, size);
        api.invalidate();
        result
    })
    .await?;
    Ok(Json(model.localized(zh)).into_response())
}

fn upload_error() -> AppError {
    AppError::new(
        "INVALID_REQUEST",
        "Could not read the upload. Each import is limited to 1 GiB.",
        "无法读取上传文件，单次导入最多 1 GiB",
    )
}

async fn upload(
    State(api): State<Shared>,
    Extension(Language(zh)): Extension<Language>,
    request: Request,
) -> Result<Response> {
    api.writable()?;
    if exceeds_limit(&request, UPLOAD_LIMIT) {
        return Err(upload_error());
    }
    let mut form = Multipart::from_request(request, &()).await.map_err(|_| {
        AppError::new(
            "INVALID_REQUEST",
            "Choose the 3MF files to import.",
            "请选择要导入的 3MF 文件",
        )
    })?;
    let mut stage = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        stage.permissions(std::fs::Permissions::from_mode(0o700));
    }
    let stage = stage.prefix("forge3d-import-").tempdir()?;
    let (mut name, mut url, mut paths) = (String::new(), String::new(), Vec::new());
    while let Some(mut part) = form.next_field().await.map_err(|_| upload_error())? {
        match part.name() {
            Some("name" | "url") => {
                let is_name = part.name() == Some("name");
                let mut buf = Vec::new();
                while let Some(chunk) = part.chunk().await.map_err(|_| upload_error())? {
                    if buf.len() + chunk.len() > 65536 {
                        return Err(AppError::new(
                            "INVALID_REQUEST",
                            "The model name or URL is too long.",
                            "模型名或链接过长",
                        ));
                    }
                    buf.extend_from_slice(&chunk);
                }
                let text = String::from_utf8(buf).map_err(|_| upload_error())?;
                if is_name {
                    name = text;
                } else {
                    url = text;
                }
            }
            Some("files") => {
                let filename = part.file_name().unwrap_or("");
                if !crate::platform::fs::valid_component(filename)
                    || !filename.to_ascii_lowercase().ends_with(".3mf")
                {
                    return Err(AppError::new(
                        "INVALID_PATH",
                        "Upload an original 3MF file with a valid name.",
                        "请上传文件名有效的 3MF 原件",
                    ));
                }
                let path = stage.path().join(filename);
                let mut options = tokio::fs::OpenOptions::new();
                #[cfg(unix)]
                options.mode(0o600);
                let mut file = match options.write(true).create_new(true).open(&path).await {
                    Ok(file) => file,
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                        return Err(AppError::new(
                            "TARGET_EXISTS",
                            format!("The upload includes multiple files named {filename}."),
                            format!("导入文件有重名 {filename}"),
                        ));
                    }
                    Err(e) => return Err(e.into()),
                };
                while let Some(chunk) = part.chunk().await.map_err(|_| upload_error())? {
                    file.write_all(&chunk).await?;
                }
                file.flush().await?;
                paths.push(path);
            }
            _ => {
                return Err(AppError::new(
                    "INVALID_REQUEST",
                    "Unsupported upload field.",
                    "不支持的上传字段",
                ));
            }
        }
    }
    let m = blocking(move || {
        // Keep staging alive until the synchronous copy finishes, even when
        // the browser disconnects after the last part has arrived.
        let _stage = stage;
        api.writable()?;
        let m = import::import_model(&api.root, &name, &url, &paths)?;
        api.invalidate();
        Ok(m)
    })
    .await?;
    Ok(Json(m.localized(zh)).into_response())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::Value;
    use std::{
        fs,
        io::{Cursor, Write},
    };
    use tempfile::TempDir;
    use tower::ServiceExt;
    use zip::{ZipWriter, write::SimpleFileOptions};

    pub(crate) fn fixture() -> (TempDir, Vec<u8>) {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("034.暴风");
        fs::create_dir(&dir).unwrap();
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

    #[test]
    fn startup_reports_the_bound_address_and_initial_library() {
        let (tmp, _) = fixture();
        fs::write(tmp.path().join("034.暴风/photo.png"), b"sample").unwrap();
        let mut library = scan::scan(tmp.path(), false).unwrap();
        let addr = "127.0.0.1:51023".parse().unwrap();
        let banner = crate::cli::server_banner(&library, addr, false);
        for part in [
            env!("CARGO_PKG_VERSION"),
            "http://127.0.0.1:51023/",
            &library.root,
            "1 model, 1 project",
            "Read-only preview",
            "Build index",
            "Ctrl+C",
        ] {
            assert!(banner.contains(part), "{banner}");
        }
        library.indexed = true;
        let indexed = crate::cli::server_banner(&library, addr, false);
        assert!(indexed.contains("Indexed") && indexed.contains("auto-refresh"));
        assert!(!indexed.contains("Build index"));
        let json = crate::cli::server_banner(&library, addr, true);
        assert_eq!(json.lines().count(), 1);
        assert_eq!(
            serde_json::from_str::<Value>(&json).unwrap(),
            serde_json::json!({
                "event": "ready", "version": env!("CARGO_PKG_VERSION"),
                "url": "http://127.0.0.1:51023/", "root": library.root,
                "indexed": true, "models": 1, "projects": 1
            })
        );
    }

    fn app(tmp: &TempDir) -> Router {
        router(Arc::new(Api {
            root: tmp.path().to_path_buf(),
            port: 7331,
            last: RwLock::new(None),
        }))
    }

    async fn request(
        app: &Router,
        method: &str,
        route: &str,
        body: impl Into<Body>,
        headers: &[(&str, &str)],
    ) -> (u16, HeaderMap, Vec<u8>) {
        let mut request = Request::builder()
            .method(method)
            .uri(format!("/api/v1{route}"));
        let h = request.headers_mut().unwrap();
        h.insert(header::HOST, "127.0.0.1:7331".parse().unwrap());
        for (name, value) in headers {
            h.insert(
                header::HeaderName::from_bytes(name.as_bytes()).unwrap(),
                value.parse().unwrap(),
            );
        }
        let response = app
            .clone()
            .oneshot(request.body(body.into()).unwrap())
            .await
            .unwrap();
        let (parts, body) = response.into_parts();
        let bytes = to_bytes(body, 4 << 20).await.unwrap();
        (parts.status.as_u16(), parts.headers, bytes.to_vec())
    }

    const WRITE: &[(&str, &str)] = &[("x-forge3d", "1"), ("origin", "http://127.0.0.1:7331")];

    #[tokio::test]
    async fn agent_setup_requires_local_confirmation_of_the_current_preview() {
        use serde_json::json;
        let (tmp, data) = fixture();
        let app = app(&tmp);
        let route = "/agent/init";
        let (status, _, body) = request(&app, "GET", route, "", &[]).await;
        assert_eq!(status, 200);
        let plan: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            fs::canonicalize(plan["workspace"].as_str().unwrap()).unwrap(),
            tmp.path().canonicalize().unwrap()
        );
        let confirm = json!({"revision":plan["revision"]}).to_string();
        let foreign = &[("origin", "https://example.com"), ("x-forge3d", "1")];
        for headers in [&[][..], &foreign[..]] {
            assert_eq!(
                request(&app, "POST", route, confirm.clone(), headers)
                    .await
                    .0,
                403
            );
        }
        for invalid in [
            json!({}),
            json!({"revision":""}),
            json!({"revision":plan["revision"],"root":"other"}),
            json!({"revision":plan["revision"],"command":"other"}),
        ] {
            assert_eq!(
                request(&app, "POST", route, invalid.to_string(), WRITE)
                    .await
                    .0,
                400
            );
        }
        assert!(!tmp.path().join("AGENTS.md").exists());
        let (status, _, body) = request(&app, "POST", route, confirm.clone(), WRITE).await;
        assert_eq!(status, 200, "{}", String::from_utf8_lossy(&body));
        let report: Value = serde_json::from_slice(&body).unwrap();
        assert!(
            report["files"]
                .as_array()
                .unwrap()
                .iter()
                .all(|file| file["status"] == "created")
        );
        assert!(tmp.path().join("AGENTS.md").is_file());
        let (status, _, body) = request(&app, "POST", route, confirm, WRITE).await;
        assert_eq!(status, 409);
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap()["code"],
            "AGENT_CONFLICT"
        );
        assert!(!index::indexed(tmp.path()));
        assert_eq!(fs::read(tmp.path().join("034.暴风/A+B.3mf")).unwrap(), data);
    }

    #[tokio::test]
    async fn agent_force_requires_a_matching_preview_and_rechecks_edits() {
        use serde_json::json;
        let (tmp, _) = fixture();
        let app = app(&tmp);
        let route = "/agent/init";
        let forced = "/agent/init?force=true";
        let get = async |path: &str| {
            let (status, _, body) = request(&app, "GET", path, "", &[]).await;
            assert_eq!(status, 200);
            serde_json::from_slice::<Value>(&body).unwrap()
        };
        let post = |rev: &Value| {
            let body = json!({"revision":rev, "force":true}).to_string();
            request(&app, "POST", route, body, WRITE)
        };
        // Even if all files would be created identically, changing force
        // must invalidate the ordinary preview.
        let regular = get(route).await;
        assert_eq!(post(&regular["revision"]).await.0, 409);
        let plan = get(forced).await;
        let guide = tmp.path().join("AGENTS.md");
        fs::write(&guide, "Personal instructions\n").unwrap();
        assert_eq!(post(&plan["revision"]).await.0, 409);
        assert!(!tmp.path().join(".mcp.json").exists());
        assert_eq!(
            fs::read_to_string(&guide).unwrap(),
            "Personal instructions\n"
        );
        let plan = get(forced).await;
        assert_eq!(post(&plan["revision"]).await.0, 200);
        let plan = get(forced).await;
        assert!(
            plan["files"]
                .as_array()
                .unwrap()
                .iter()
                .all(|f| f["status"] == "update")
        );
        assert_eq!(post(&plan["revision"]).await.0, 200);
        assert!(
            get(route).await["files"]
                .as_array()
                .unwrap()
                .iter()
                .all(|f| f["status"] == "unchanged")
        );
    }

    #[tokio::test]
    async fn filaments_require_index_and_current_inventory_revision() {
        use serde_json::json;
        let tmp = tempfile::tempdir().unwrap();
        let app = app(&tmp);
        let route = "/filaments";
        let get = async || {
            let (status, _, body) = request(&app, "GET", route, "", &[]).await;
            assert_eq!(status, 200);
            serde_json::from_slice::<Value>(&body).unwrap()
        };
        let initial = get().await;
        assert_eq!(initial["products"], json!([]));
        let add = json!({
            "revision": initial["revision"], "brand": "Demo", "material": "PLA",
            "color": "黑色", "code": "0024", "quantity": 2, "price": 42.5
        });
        for (method, url) in [
            ("POST", route),
            ("PATCH", "/filaments/1"),
            ("DELETE", "/filaments/1"),
        ] {
            assert_eq!(request(&app, method, url, "", &[]).await.0, 403);
            let (status, _, body) = request(&app, method, url, "", WRITE).await;
            assert_eq!(status, 409);
            assert_eq!(
                serde_json::from_slice::<Value>(&body).unwrap()["code"],
                "INDEX_REQUIRED"
            );
        }
        assert!(!tmp.path().join("Filaments").exists());
        assert_eq!(request(&app, "POST", "/scan", "", WRITE).await.0, 200);
        let post = || request(&app, "POST", route, add.to_string(), WRITE);
        let (status, _, body) = post().await;
        assert_eq!(status, 200, "{}", String::from_utf8_lossy(&body));
        let added: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(added["products"][0]["spools"].as_array().unwrap().len(), 2);
        assert_eq!(post().await.0, 409);

        let edit = json!({
            "revision": added["revision"], "brand": "Demo", "material": "PLA",
            "color": "黑色", "status": "in_use", "price": 42.5,
            "measurement": {"grams": 380, "date": "2025-01-01"}
        });
        let zh = &[("x-forge3d", "1"), ("accept-language", "zh-CN")];
        let (status, _, body) = request(&app, "PATCH", "/filaments/0", edit.to_string(), zh).await;
        assert_eq!(status, 400);
        assert!(String::from_utf8(body).unwrap().contains("料卷编号无效"));
        let url = format!("/filaments/{}", added["products"][0]["spools"][0]["id"]);
        let patch = || request(&app, "PATCH", &url, edit.to_string(), WRITE);
        let (status, _, body) = patch().await;
        assert_eq!(status, 200, "{}", String::from_utf8_lossy(&body));
        let saved: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            saved["products"][0]["spools"][0]["measurement"],
            edit["measurement"]
        );
        assert_eq!(saved["products"][0]["code"], "0024");
        assert!(saved["products"][0]["spools"][0].get("code").is_none());
        assert_eq!(saved["products"][0]["spools"][0]["status"], "in_use");
        assert_eq!(saved["products"][0]["spools"][1]["status"], "unopened");
        let (status, _, body) = patch().await;
        assert_eq!(status, 409);
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap()["code"],
            "METADATA_CONFLICT"
        );
        assert_eq!(get().await, saved);
        let delete = |revision: &Value| {
            request(
                &app,
                "DELETE",
                &url,
                json!({"revision":revision}).to_string(),
                WRITE,
            )
        };
        assert_eq!(delete(&added["revision"]).await.0, 409);
        assert_eq!(get().await, saved);
        assert_eq!(delete(&saved["revision"]).await.0, 200);
        let remaining = get().await;
        assert_eq!(
            remaining["products"][0]["spools"],
            json!([saved["products"][0]["spools"][1]])
        );
        assert_eq!(delete(&remaining["revision"]).await.0, 404);
    }

    #[tokio::test]
    async fn filament_image_follows_the_product_and_inventory_revision() {
        use serde_json::json;
        let tmp = tempfile::tempdir().unwrap();
        let app = app(&tmp);
        scan::scan(tmp.path(), true).unwrap();
        let new = json!({
            "revision":"missing", "brand":"Demo", "material":"PLA", "color":"Red", "quantity":2
        });
        let png = |width| {
            let mut out = Cursor::new(Vec::new());
            ::image::DynamicImage::new_rgb8(width, 1)
                .write_to(&mut out, ::image::ImageFormat::Png)
                .unwrap();
            out.into_inner()
        };
        let form = |args: &Value, bytes: &[u8]| {
            let mut body = format!(
                "--BOUND\r\nContent-Disposition: form-data; name=\"data\"\r\n\r\n{args}\r\n\
                 --BOUND\r\nContent-Disposition: form-data; name=\"image\"; filename=\"sample.png\"\r\n\r\n"
            ).into_bytes();
            body.extend_from_slice(bytes);
            body.extend_from_slice(b"\r\n--BOUND--\r\n");
            body
        };
        let bytes = png(1);
        let body = form(&new, &bytes);
        let (status, _, response) = request(&app, "POST", "/filaments", body, UPLOAD).await;
        assert_eq!(status, 200, "{}", String::from_utf8_lossy(&response));
        let added: Value = serde_json::from_slice(&response).unwrap();
        assert_eq!(added["products"].as_array().unwrap().len(), 1);
        let product = &added["products"][0];
        assert!(product["image"].is_string());
        assert!(product["spools"][0].get("image").is_none());
        let route = format!("/filaments/{}", product["product_id"].as_str().unwrap());
        let route = route.as_str();
        let url = format!("{route}/image?v=1");
        let url = url.as_str();
        let (status, headers, data) = request(&app, "GET", url, "", &[]).await;
        assert_eq!(status, 200);
        assert_eq!(headers[header::CONTENT_TYPE], "image/png");
        assert_eq!(headers["x-content-type-options"], "nosniff");
        assert_eq!(data, bytes);
        let cached = &[("if-none-match", headers[header::ETAG].to_str().unwrap())];
        assert_eq!(request(&app, "GET", url, "", cached).await.0, 304);
        let replacement = png(2);
        let mut change = json!({"revision":"missing"});
        let stale = form(&change, &replacement);
        assert_eq!(request(&app, "PATCH", route, stale, UPLOAD).await.0, 409);
        assert_eq!(request(&app, "GET", url, "", &[]).await.2, bytes);
        change["revision"] = added["revision"].clone();
        let valid = form(&change, &replacement);
        let (status, _, response) = request(&app, "PATCH", route, valid, UPLOAD).await;
        assert_eq!(status, 200);
        assert_eq!(request(&app, "GET", url, "", cached).await.2, replacement);
        let saved: Value = serde_json::from_slice(&response).unwrap();
        assert_eq!(saved["products"][0]["spools"], product["spools"]);
        assert_eq!(
            request(&app, "GET", "/filaments/2/image", "", &[]).await.2,
            replacement
        );
        let clear = json!({"revision":saved["revision"], "remove_image":true});
        assert_eq!(
            request(&app, "PATCH", route, clear.to_string(), WRITE)
                .await
                .0,
            200
        );
        assert_eq!(request(&app, "GET", url, "", &[]).await.0, 404);
    }

    #[tokio::test]
    async fn malformed_filament_forms_do_not_change_stock() {
        let tmp = tempfile::tempdir().unwrap();
        let app = app(&tmp);
        scan::scan(tmp.path(), true).unwrap();
        let data =
            r#"{"revision":"missing","brand":"Demo","material":"PLA","color":"Red","quantity":1}"#;
        let field =
            format!("--BOUND\r\nContent-Disposition: form-data; name=\"data\"\r\n\r\n{data}\r\n");
        let file =
            "--BOUND\r\nContent-Disposition: form-data; name=\"image\"; filename=\"a.png\"\r\n\r\n";
        let end = "--BOUND--\r\n";
        let upload = |body| request(&app, "POST", "/filaments", body, UPLOAD);
        for invalid in [
            format!("{field}{end}"),
            format!("{field}{field}{end}"),
            format!("{field}{file}truncated"),
            format!("{field}{file}<svg/>\r\n{end}"),
            format!("{field}{file}one\r\n{file}two\r\n{end}"),
            format!("{field}{file}image\r\n{end}").replace("a.png", "../outside.png"),
        ] {
            assert_eq!(upload(invalid).await.0, 400);
        }
        let large = format!(
            "{field}{file}{}\r\n{end}",
            "x".repeat(filaments::sample::LIMIT + 1)
        );
        assert_eq!(upload(large).await.0, 413);
        let large = field.replace(data, &" ".repeat(JSON_LIMIT + 1));
        assert_eq!(upload(format!("{large}{end}")).await.0, 413);
        let mut path = serde_json::from_str::<Value>(data).unwrap();
        path["image_path"] = "local.png".into();
        assert_eq!(
            request(&app, "POST", "/filaments", path.to_string(), WRITE)
                .await
                .0,
            400
        );
        assert!(!tmp.path().join("Filaments").exists());
        assert!(!tmp.path().join("filament-images").exists());
    }

    #[tokio::test]
    async fn file_notes_require_index_and_current_revision_and_can_be_cleared() {
        use serde_json::json;
        let (tmp, data) = fixture();
        let app = app(&tmp);
        let dir = tmp.path().join("034.暴风");
        let path = "working/配色.3mf";
        fs::create_dir(dir.join("working")).unwrap();
        fs::write(dir.join(path), &data).unwrap();
        let route = "/models/034/file-notes";
        let post = |body: Value| request(&app, "POST", route, body.to_string(), WRITE);
        let revision = details(tmp.path(), "034").unwrap().revision;
        let notes = "改为双色\n加厚底座";
        let payload = json!({"path": path, "revision": revision, "notes": notes});
        assert_eq!(post(payload.clone()).await.0, 409);
        assert_eq!(request(&app, "POST", "/scan", "", WRITE).await.0, 200);
        for (body, code) in [
            (
                json!({"path": path, "revision": revision}),
                "INVALID_REQUEST",
            ),
            (
                json!({"path": path, "revision": revision, "notes": notes, "extra": true}),
                "INVALID_REQUEST",
            ),
            (
                json!({"path": "A+B.3mf", "revision": revision, "notes": notes}),
                "INVALID_PATH",
            ),
        ] {
            let (status, _, bytes) = post(body).await;
            assert_eq!(status, 400);
            assert_eq!(
                serde_json::from_slice::<Value>(&bytes).unwrap()["code"],
                code
            );
        }
        let (status, _, bytes) = post(payload.clone()).await;
        assert_eq!(status, 200);
        let saved: crate::Model = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(saved.find(path).unwrap().notes, notes);
        assert_ne!(saved.revision, revision);
        let (status, _, bytes) = post(payload).await;
        assert_eq!(status, 409);
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).unwrap()["code"],
            "METADATA_CONFLICT"
        );
        let (status, _, bytes) =
            post(json!({"path": path, "revision": saved.revision, "notes": ""})).await;
        assert_eq!(status, 200);
        let cleared: Value = serde_json::from_slice(&bytes).unwrap();
        assert!(
            cleared["files"]
                .as_array()
                .unwrap()
                .iter()
                .all(|file| file.get("notes").is_none())
        );
        assert_eq!(fs::read(dir.join(path)).unwrap(), data);
    }

    #[tokio::test]
    async fn trash_requires_local_write_index_and_current_working_file() {
        let (tmp, data) = fixture();
        let app = app(&tmp);
        let dir = tmp.path().join("034.暴风");
        let working = dir.join("working/copy.3mf");
        fs::create_dir(dir.join("working")).unwrap();
        fs::write(&working, &data).unwrap();
        let model = details(tmp.path(), "034").unwrap();
        let file = model.find("working/copy.3mf").unwrap();
        let payload = serde_json::json!({
            "path": file.path, "modified": file.modified,
            "size": file.size, "revision": model.revision
        });
        let route = "/models/034/trash";
        assert_eq!(
            request(&app, "POST", route, payload.to_string(), &[])
                .await
                .0,
            403
        );
        assert_eq!(
            request(&app, "POST", route, payload.to_string(), WRITE)
                .await
                .0,
            409
        );
        assert_eq!(request(&app, "POST", "/scan", "", WRITE).await.0, 200);
        assert_eq!(
            request(&app, "POST", route, r#"{"path":"working/copy.3mf"}"#, WRITE)
                .await
                .0,
            400
        );
        let mut original = payload.clone();
        original["path"] = "A+B.3mf".into();
        assert_eq!(
            request(&app, "POST", route, original.to_string(), WRITE)
                .await
                .0,
            400
        );

        fs::write(&working, b"external edit").unwrap();
        let mut headers = WRITE.to_vec();
        headers.push(("accept-language", "zh-CN"));
        let (status, _, body) = request(&app, "POST", route, payload.to_string(), &headers).await;
        assert_eq!(status, 409);
        let error: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(error["code"], "FILE_CHANGED");
        assert!(error["message"].as_str().unwrap().contains("工作文件"));
        assert_eq!(fs::read(&working).unwrap(), b"external edit");
        assert_eq!(fs::read(dir.join("A+B.3mf")).unwrap(), data);
    }

    #[tokio::test]
    async fn preview_and_boundaries() {
        let (tmp, _) = fixture();
        let app = app(&tmp);
        assert!(matches!(
            request(&app, "POST", "/import-org", "{}", WRITE).await.0,
            404 | 405
        ));
        for (route, status) in [
            ("/models?query=%E6%9A%B4%E9%A3%8E", 200),
            ("/models/034", 200),
            ("/models/34", 404),
            ("/models/034/image?kind=plate&path=A%2BB.3mf&plate=1", 200),
            ("/models/034/image?kind=asset&path=A%2BB.3mf", 400),
            ("/models/034/image?kind=asset&path=../secret.png", 404),
            ("/models/034/video?path=A%2BB.3mf", 400),
        ] {
            let (got, _, body) = request(&app, "GET", route, "", &[]).await;
            assert_eq!(got, status, "{route} {}", String::from_utf8_lossy(&body));
        }
        for h in [
            [("host", "untrusted.test:7331")],
            [("origin", "http://untrusted.test")],
        ] {
            assert_eq!(request(&app, "GET", "/models", "", &h).await.0, 403)
        }
        for (headers, text, status) in [
            (&[][..], "{}", 403),
            (&[("origin", "null"), ("x-forge3d", "1")][..], "{}", 403),
            (WRITE, r#"{"dry_run":true}"#, 200),
            (WRITE, r#"{"dryRun":true}"#, 400),
        ] {
            assert_eq!(
                request(&app, "POST", "/scan", text, headers).await.0,
                status
            )
        }
        assert_eq!(
            request(&app, "POST", "/scan", " ".repeat(JSON_LIMIT + 1), WRITE)
                .await
                .0,
            400
        );
        assert_eq!(
            request(&app, "POST", "/models/034/fork", "{}", WRITE)
                .await
                .0,
            409
        );
        assert!(!tmp.path().join(".forge3d").exists());
    }

    #[tokio::test]
    async fn open_and_fork_accept_only_known_slicers() {
        let (tmp, _) = fixture();
        let app = app(&tmp);
        assert_eq!(request(&app, "POST", "/scan", "", WRITE).await.0, 200);
        for (payload, expected) in [
            (r#"{"path":"A+B.3mf"}"#, "INVALID_PATH"),
            (r#"{"path":"A+B.3mf","slicer":"orca"}"#, "INVALID_PATH"),
            (r#"{"slicer":"orca"}"#, "NO_PREFERRED_FILE"),
            (r#"{"slicer":"bambu"}"#, "NO_PREFERRED_FILE"),
            (r#"{"slicer":"/tmp/other"}"#, "INVALID_REQUEST"),
            (r#"{"orca_slicer":"/tmp/other"}"#, "INVALID_REQUEST"),
        ] {
            let (_, _, data) = request(&app, "POST", "/models/034/open", payload, WRITE).await;
            assert_eq!(
                serde_json::from_slice::<Value>(&data).unwrap()["code"],
                expected
            );
        }
        let payload =
            r#"{"source":"A+B.3mf","target":"working/copy.3mf","after":"open","slicer":"other"}"#;
        let (status, _, _) = request(&app, "POST", "/models/034/fork", payload, WRITE).await;
        assert_eq!(status, 400);
        assert!(!tmp.path().join("034.暴风/working").exists());
    }

    #[tokio::test]
    async fn fork_cache_external_save_and_video_seek() {
        let (tmp, data) = fixture();
        let app = app(&tmp);
        assert_eq!(request(&app, "POST", "/scan", "", WRITE).await.0, 200);
        assert!(index::indexed(tmp.path()));
        let payload = r#"{"source":"A+B.3mf","target":"working/副本.3mf"}"#;
        for status in [200, 409] {
            let (code, _, data) = request(&app, "POST", "/models/034/fork", payload, WRITE).await;
            assert_eq!(code, status, "{}", String::from_utf8_lossy(&data));
            if status == 409 {
                assert_eq!(
                    serde_json::from_slice::<Value>(&data).unwrap()["suggestion"],
                    "working/副本 (2).3mf"
                );
            }
        }
        let (_, initial, _) = request(&app, "GET", "/models", "", &[]).await;
        let cache = [("if-none-match", initial[header::ETAG].to_str().unwrap())];
        assert_eq!(request(&app, "GET", "/models", "", &cache).await.0, 304);
        let dir = tmp.path().join("034.暴风/working");
        fs::write(dir.join("另存为.3mf"), data).unwrap();
        fs::write(dir.join("video.mp4"), b"123456").unwrap();
        let (code, _, body) = request(&app, "GET", "/models", "", &cache).await;
        assert_eq!(code, 200);
        assert!(
            String::from_utf8(body)
                .unwrap()
                .contains("working/另存为.3mf")
        );
        for (range, status, expected) in [
            ("bytes=1-3", 206, "234"),
            ("bytes=-2", 206, "56"),
            ("bytes=4-", 206, "56"),
            ("bytes=9-", 416, ""),
        ] {
            let (code, _, body) = request(
                &app,
                "GET",
                "/models/034/video?path=working%2Fvideo.mp4",
                "",
                &[("range", range)],
            )
            .await;
            assert_eq!(
                (code, String::from_utf8(body).unwrap()),
                (status, expected.to_owned())
            );
        }
    }

    #[tokio::test]
    async fn video_multipart_ranges() {
        let (tmp, _) = fixture();
        fs::write(tmp.path().join("034.暴风/clip.mp4"), b"abcdefghij").unwrap();
        let app = app(&tmp);
        let route = "/models/034/video?path=clip.mp4";
        let (status, headers, body) = request(
            &app,
            "GET",
            route,
            "",
            &[("range", "bytes=4-5, 0-1, 20-, -2")],
        )
        .await;
        assert_eq!(status, 206);
        assert!(!headers.contains_key(header::CONTENT_RANGE));
        assert_eq!(headers[header::CONTENT_LENGTH], body.len().to_string());
        let boundary = headers[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .strip_prefix("multipart/byteranges; boundary=")
            .unwrap();
        let mut expected = String::new();
        for (positions, bytes) in [("4-5", "ef"), ("0-1", "ab"), ("8-9", "ij")] {
            expected.push_str(&format!(
                "--{boundary}\r\nContent-Type: video/mp4\r\nContent-Range: bytes {positions}/10\r\n\r\n{bytes}\r\n"
            ));
        }
        expected.push_str(&format!("--{boundary}--\r\n"));
        assert_eq!(body, expected.as_bytes());
        let single = byte_ranges("bytes=8-, 99-", 10).unwrap();
        assert_eq!(single.len(), 1);
        assert_eq!(single[0], 8..10);
        assert!(byte_ranges("bytes=4-3, 8-", 10).is_none());
        assert!(byte_ranges(&format!("bytes={}0-0", "0-0,".repeat(16)), 50).is_none());
        let (status, _, body) = request(&app, "GET", route, "", &[("range", "bytes=0-,0-")]).await;
        assert_eq!(status, 200);
        assert_eq!(body, b"abcdefghij");
    }

    fn form(name: &str, data: impl AsRef<[u8]>) -> Vec<u8> {
        let mut body = format!(
            "--BOUND\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\n\r\n"
        )
        .into_bytes();
        body.extend_from_slice(data.as_ref());
        body.extend_from_slice(b"\r\n--BOUND--\r\n");
        body
    }

    const UPLOAD: &[(&str, &str)] = &[
        ("x-forge3d", "1"),
        ("content-type", "multipart/form-data; boundary=BOUND"),
    ];

    #[tokio::test]
    async fn append_original_requires_a_valid_project_and_writable_library() {
        let (tmp, bytes) = fixture();
        let app = app(&tmp);
        let dir = tmp.path().join("034.暴风");
        let route = "/models/034/originals";
        let name = "new.3mf";
        let valid = || form(name, &bytes);
        assert_eq!(request(&app, "POST", route, valid(), UPLOAD).await.0, 409);
        assert!(!dir.join("originals").exists());
        scan::scan(tmp.path(), true).unwrap();
        assert_eq!(
            request(&app, "POST", route, valid(), &UPLOAD[1..]).await.0,
            403
        );
        let mut large = UPLOAD.to_vec();
        large.push(("content-length", "2000000000"));
        assert_eq!(request(&app, "POST", route, "", &large).await.0, 413);
        let no_model = ZipWriter::new(Cursor::new(Vec::new()))
            .finish()
            .unwrap()
            .into_inner();
        for (body, code) in [
            (form("../outside.3mf", &bytes), "INVALID_PATH"),
            (form("photo.png", &bytes), "INVALID_PATH"),
            (form(name, b"not a ZIP"), "INVALID_FILE"),
            (form(name, &no_model), "INVALID_FILE"),
        ] {
            let (status, _, data) = request(&app, "POST", route, body, UPLOAD).await;
            assert_eq!(status, 400, "{}", String::from_utf8_lossy(&data));
            assert_eq!(
                serde_json::from_slice::<Value>(&data).unwrap()["code"],
                code
            );
        }
        assert!(!dir.join("outside.3mf").exists());
        assert_eq!(fs::read_dir(dir.join("originals")).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn append_original_preserves_model_and_makes_the_new_project_forkable() {
        let (tmp, bytes) = fixture();
        let app = app(&tmp);
        let dir = tmp.path().join("034.暴风");
        let name = "更新 + 2.3MF";
        let dest = format!("originals/{name}");
        let yaml = "# keep\nname: Demo\npreferred: working/copy.3mf\n";
        fs::write(dir.join("model.yaml"), yaml).unwrap();
        fs::create_dir(dir.join("working")).unwrap();
        fs::write(dir.join("working/copy.3mf"), &bytes).unwrap();
        scan::scan(tmp.path(), true).unwrap();
        let route = "/models/034/originals";
        let preview =
            "/models/034/image?kind=plate&plate=1&path=originals%2F%E6%9B%B4%E6%96%B0+%2B+2.3MF";
        assert_eq!(request(&app, "GET", preview, "", &[]).await.0, 404);
        let (status, _, data) = request(&app, "POST", route, form(name, &bytes), UPLOAD).await;
        assert_eq!(status, 200, "{}", String::from_utf8_lossy(&data));
        let model: crate::Model = serde_json::from_slice(&data).unwrap();
        assert_eq!(model.number, "034");
        assert_eq!(model.preferred, "working/copy.3mf");
        assert_eq!(model.find(&dest).unwrap().group, "original");
        assert_eq!(model.find(&dest).unwrap().plates, [1]);
        assert_eq!(request(&app, "GET", preview, "", &[]).await.0, 200);
        assert_eq!(
            request(&app, "POST", route, form(name, b"replace"), UPLOAD)
                .await
                .0,
            409
        );
        assert_eq!(scan::scan(tmp.path(), false).unwrap().models.len(), 1);
        assert_eq!(fs::read_to_string(dir.join("model.yaml")).unwrap(), yaml);
        for file in ["A+B.3mf", "working/copy.3mf", &dest] {
            assert_eq!(fs::read(dir.join(file)).unwrap(), bytes);
        }
        let payload = serde_json::json!({"source":dest, "target":"working/new.3mf"});
        assert_eq!(
            request(&app, "POST", "/models/034/fork", payload.to_string(), WRITE)
                .await
                .0,
            200
        );
        assert_eq!(fs::read(dir.join("working/new.3mf")).unwrap(), bytes);
    }

    #[tokio::test]
    async fn attach_and_retrieve_files_in_an_existing_model() {
        let (tmp, original) = fixture();
        let app = app(&tmp);
        let dir = tmp.path().join("034.暴风");
        let route = "/models/034/assets";
        let clip = "0123456789".repeat(220_000); // larger than Axum's default limit
        assert_eq!(
            request(&app, "POST", route, form("clip.mp4", "preview"), UPLOAD)
                .await
                .0,
            409
        );
        assert!(!dir.join("assets").exists());
        scan::scan(tmp.path(), true).unwrap();
        // Prime the snapshot to verify immediate playback after a successful upload.
        let video = "/models/034/video?path=assets%2Fclip.mp4";
        assert_eq!(request(&app, "GET", video, "", &[]).await.0, 404);
        let (status, _, data) = request(&app, "POST", route, form("clip.mp4", &clip), UPLOAD).await;
        assert_eq!(status, 200, "{}", String::from_utf8_lossy(&data));
        let model: Value = serde_json::from_slice(&data).unwrap();
        assert!(model["files"].as_array().unwrap().iter().any(|f| {
            f["group"] == "video" && f["path"] == "assets/clip.mp4" && f["size"] == clip.len()
        }));
        let (status, h, data) = request(&app, "GET", video, "", &[("range", "bytes=-4")]).await;
        assert_eq!(status, 206);
        assert_eq!(h[header::CONTENT_TYPE], "video/mp4");
        assert_eq!(data, b"6789");
        let (status, _, data) =
            request(&app, "POST", route, form("clip.mp4", "replace"), UPLOAD).await;
        assert_eq!(status, 409);
        assert_eq!(
            serde_json::from_slice::<Value>(&data).unwrap()["code"],
            "TARGET_EXISTS"
        );
        assert_eq!(
            fs::read(dir.join("assets/clip.mp4")).unwrap(),
            clip.as_bytes()
        );

        let name = "图 + 1#.pdf";
        let content = "<script>unused</script>";
        assert_eq!(
            request(&app, "POST", route, form(name, content), UPLOAD)
                .await
                .0,
            200
        );
        let query = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("path", &format!("assets/{name}"))
            .finish();
        let url = format!("/models/034/download?{query}");
        let (status, h, data) = request(&app, "GET", &url, "", &[]).await;
        assert_eq!(status, 200);
        assert_eq!(h[header::CONTENT_TYPE], "application/octet-stream");
        assert_eq!(h["x-content-type-options"], "nosniff");
        assert_eq!(
            h[header::CONTENT_DISPOSITION],
            "attachment; filename*=UTF-8''%E5%9B%BE%20%2B%201%23.pdf"
        );
        assert_eq!(data, content.as_bytes());
        for (url, status) in [
            (format!("/models/034/image?kind=asset&{query}"), 400),
            (format!("/models/034/video?{query}"), 400),
            ("/models/034/download?path=A%2BB.3mf".into(), 400),
            ("/models/034/download?path=..%2Fprivate.txt".into(), 404),
        ] {
            assert_eq!(request(&app, "GET", &url, "", &[]).await.0, status, "{url}");
        }
        assert_eq!(fs::read(dir.join("A+B.3mf")).unwrap(), original);
        assert!(!dir.join("model.yaml").exists());
    }

    #[tokio::test]
    async fn incomplete_or_invalid_uploads_leave_no_attachment() {
        let (tmp, _) = fixture();
        let app = app(&tmp);
        let dir = tmp.path().join("034.暴风/assets");
        scan::scan(tmp.path(), true).unwrap();
        let route = "/models/034/assets";
        let headers = [
            ("x-forge3d", "1"),
            ("accept-language", "zh-CN"),
            ("content-type", "multipart/form-data; boundary=BOUND"),
        ];
        let part = "--BOUND\r\nContent-Disposition: form-data; name=\"file\"; filename=\"clip.mp4\"\r\n\r\n";
        let end = "\r\n--BOUND--\r\n";
        let valid = format!("{part}data{end}");
        assert_eq!(
            request(&app, "POST", route, valid.clone(), &headers[1..])
                .await
                .0,
            403
        );
        assert_eq!(
            request(&app, "POST", "/models/999/assets", valid.clone(), &headers)
                .await
                .0,
            404
        );
        let mut large = headers.to_vec();
        large.push(("content-length", "5000000000"));
        let (status, _, data) = request(&app, "POST", route, "", &large).await;
        assert_eq!(status, 413);
        assert!(String::from_utf8(data).unwrap().contains("4 GiB"));
        for body in [
            format!("{part}{}", "x".repeat(300_000)),
            format!("{part}data\r\n{valid}"),
            format!("{part}{end}"),
            valid.replace("\"file\"", "\"extra\""),
            valid.replace("clip.mp4", "../outside.mp4"),
            valid.replace("clip.mp4", "original.3mf"),
            valid.replace("clip.mp4", "model.yaml"),
            valid.replace("clip.mp4", "page.html"),
        ] {
            let (status, _, data) = request(&app, "POST", route, body, &headers).await;
            assert_eq!(status, 400, "{}", String::from_utf8_lossy(&data));
            assert!(!dir.exists() || fs::read_dir(&dir).unwrap().next().is_none());
        }
        assert!(!tmp.path().join("034.暴风/outside.mp4").exists());
    }

    #[tokio::test]
    async fn upload_names_and_limits() {
        let (tmp, data) = fixture();
        let app = app(&tmp);
        scan::scan(tmp.path(), true).unwrap();
        let headers = [
            ("x-forge3d", "1"),
            ("content-type", "multipart/form-data; boundary=BOUND"),
        ];
        for (filenames, status) in [
            (&["../escape.3mf"][..], 400),
            #[cfg(windows)]
            (&["NUL.3mf"], 400),
            #[cfg(windows)]
            (&["stream:part.3mf"], 400),
            (&["bad.exe"], 400),
            (&["dup.3mf", "dup.3mf"], 409),
            (&["文件+名.3mf"], 200),
        ] {
            let mut body =
                "--BOUND\r\nContent-Disposition: form-data; name=\"name\"\r\n\r\n导入\r\n"
                    .as_bytes()
                    .to_vec();
            for filename in filenames {
                write!(
                    body,
                    "--BOUND\r\nContent-Disposition: form-data; name=\"files\"; filename=\"{filename}\"\r\n\r\n"
                )
                .unwrap();
                body.extend_from_slice(&data);
                body.extend_from_slice(b"\r\n");
            }
            body.extend_from_slice(b"--BOUND--\r\n");
            let (got, _, body) = request(&app, "POST", "/models/import", body, &headers).await;
            assert_eq!(got, status, "{}", String::from_utf8_lossy(&body));
            if got == 200 {
                let model: Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(model["number"], "035");
                assert_eq!(model["files"][0]["path"], "originals/文件+名.3mf");
            }
        }
        let mut headers = headers.to_vec();
        headers.push(("content-length", "1073741825"));
        assert_eq!(
            request(&app, "POST", "/models/import", "", &headers)
                .await
                .0,
            400
        );
    }

    #[tokio::test]
    async fn localized_warnings_leave_user_text_and_index_unchanged() {
        let (tmp, _) = fixture();
        let root = tmp.path();
        fs::write(
            root.join("034.暴风/model.yaml"),
            "name: 正在更新\nnotes: Missing cover file %s. 查看\ncover: 原始 + 50%.png\n",
        )
        .unwrap();
        scan::scan(root, true).unwrap();
        let index = root.join(".forge3d/library.db");
        let before = fs::read(&index).unwrap();
        let app = app(&tmp);
        let zh_headers = [("accept-language", "zh-CN, en;q=0.6")];
        let en_headers = [("accept-language", "zh-CN;q=0.4, en-US")];
        let (en, zh) = tokio::join!(
            request(&app, "GET", "/models", "", &en_headers),
            request(&app, "GET", "/models", "", &zh_headers)
        );
        assert_ne!(en.1[header::ETAG], zh.1[header::ETAG]);
        for ((status, headers, data), lang, text) in [
            (&zh, "zh-CN", "封面文件缺失"),
            (&en, "en", "Missing cover file"),
        ] {
            assert_eq!(*status, 200);
            assert_eq!(headers[header::CONTENT_LANGUAGE], lang);
            assert_eq!(headers[header::VARY], "Accept-Language");
            let lib: Value = serde_json::from_slice(data).unwrap();
            let m = &lib["models"][0];
            assert_eq!(m["name"], "正在更新");
            assert_eq!(m["notes"], "Missing cover file %s. 查看");
            let warning = m["warnings"][0].as_str().unwrap();
            assert!(
                warning.contains(text) && warning.contains("原始 + 50%.png"),
                "{warning}"
            );
        }
        let (status, _, data) = request(&app, "GET", "/models/999", "", &zh_headers).await;
        assert_eq!(status, 404);
        assert!(String::from_utf8(data).unwrap().contains("找不到模型"));
        let headers = [("x-forge3d", "1"), ("accept-language", "zh-CN")];
        let (status, _, _) = request(&app, "POST", "/scan", "{}", &headers).await;
        assert_eq!(status, 200);
        assert_eq!(before, fs::read(index).unwrap());
    }
}
