//! Typed desktop operations. The webview can reference library-relative model
//! entries and opaque file selections, but cannot choose a filesystem path.
use forge3d_core::{
    AppError, ForkRequest, Library, Patch, Result, Slicer, actions, agent, config,
    filaments::{self, sample},
    import, index, scan,
    transfer::{self, Selection},
    uploads::Destination,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Picker {
    Assets,
    Originals,
    Samples,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UploadKind {
    Assets,
    Originals,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Models,
    Scan {
        dry_run: bool,
        rebuild: bool,
    },
    ChooseRoot,
    AgentPreview {
        force: bool,
    },
    AgentInit {
        revision: String,
        force: bool,
    },
    PickFiles {
        kind: Picker,
    },
    BeginFiles,
    ReleaseFiles,
    OpenUrl {
        url: String,
    },
    SaveAs {
        number: String,
        path: String,
    },
    Open {
        number: String,
        path: String,
        #[serde(default)]
        slicer: Slicer,
    },
    Reveal {
        number: String,
        path: String,
    },
    Filaments,
    AddFilaments {
        data: filaments::Add,
        images: Vec<String>,
    },
    UpdateFilament {
        id: filaments::Target,
        data: filaments::Update,
        images: Vec<String>,
    },
    DeleteFilament {
        id: filaments::Target,
        revision: String,
    },
    Import {
        name: String,
        url: String,
        files: Vec<String>,
    },
    Upload {
        number: String,
        kind: UploadKind,
        file: String,
        name: String,
    },
    Update {
        number: String,
        patch: Patch,
    },
    Fork {
        number: String,
        request: ForkRequest,
    },
    FileNotes {
        number: String,
        path: String,
        revision: String,
        notes: String,
    },
    Trash {
        number: String,
        request: actions::TrashRequest,
    },
}

/// Native dialogs and UI events are separate so tests can run the real
/// command handlers without opening windows or interacting with the desktop.
pub trait Host {
    fn choose_root(&self) -> Result<Option<PathBuf>>;
    fn pick(&self, kind: Picker) -> Result<Vec<PathBuf>>;
    fn save(&self, name: &str) -> Result<Option<PathBuf>>;
    fn progress(&self, id: &str, percent: u8);
    fn open_url(&self, url: &str) -> Result<()>;
}

#[derive(Serialize, Clone)]
pub struct Picked {
    id: String,
    name: String,
    size: u64,
}

#[derive(Clone, Default)]
pub struct Resources {
    pub library: Arc<Library>,
    files: HashMap<String, Arc<Selection>>,
}

impl Resources {
    fn get(&self, id: &str) -> Result<&Selection> {
        self.files.get(id).map(Arc::as_ref).ok_or_else(|| {
            AppError::new("INVALID_PATH", "Choose the file again.", "请重新选择文件。")
        })
    }

    pub fn sample(&self, id: &str) -> Result<sample::Sample> {
        let path = self.get(id)?.checked_path()?;
        sample::from_local(Path::new(&self.library.root), path)
    }

    fn photos(&self, ids: Vec<String>) -> Result<Option<sample::Upload>> {
        sample::batch(ids, false, |id| self.sample(&id))
    }
}

pub struct Session {
    root: Result<PathBuf>,
    executable: PathBuf,
    pub resources: Resources,
    accepting_drops: bool,
}

impl Session {
    pub fn new(root: Result<PathBuf>, executable: PathBuf) -> Self {
        Self {
            root,
            executable,
            resources: Resources::default(),
            accepting_drops: false,
        }
    }

    fn executable(&self) -> Result<&Path> {
        if !self.executable.is_absolute()
            || !self
                .executable
                .symlink_metadata()
                .is_ok_and(|m| m.is_file())
        {
            return Err(AppError::new(
                "NOT_FOUND",
                "The Forge3D executable is missing. Reopen the desktop app.",
                "找不到 Forge3D 应用程序，请重新打开桌面应用。",
            ));
        }
        Ok(&self.executable)
    }

    // A drop outside an open file form must not retain access to a local file.
    pub fn handle_drop(&mut self, paths: Vec<PathBuf>) -> Option<Vec<Picked>> {
        self.accepting_drops
            .then(|| self.select(paths).unwrap_or_default())
    }

    fn select(&mut self, paths: Vec<PathBuf>) -> Result<Vec<Picked>> {
        let selections = paths
            .into_iter()
            .map(Selection::new)
            .collect::<Result<Vec<_>>>()?;
        Ok(selections
            .into_iter()
            .map(|file| {
                let picked = Picked {
                    id: Uuid::new_v4().to_string(),
                    name: file.name().into(),
                    size: file.size(),
                };
                self.resources
                    .files
                    .insert(picked.id.clone(), Arc::new(file));
                picked
            })
            .collect())
    }

    pub fn run(&mut self, host: &impl Host, request: Command, zh: bool) -> Result<Value> {
        self.execute(host, request, zh).map_err(|e| e.localized(zh))
    }

    fn execute(&mut self, host: &impl Host, request: Command, zh: bool) -> Result<Value> {
        use Command::*;
        if matches!(request, ChooseRoot) {
            let Some(path) = host.choose_root()? else {
                return Ok(json!(false));
            };
            // Validate and persist the choice before switching sessions.
            scan::scan(&path, false)?;
            config::save_root(&path)?;
            self.root = Ok(path);
            self.resources = Resources::default();
            self.accepting_drops = false;
            return Ok(json!(true));
        }
        if matches!(request, BeginFiles | ReleaseFiles) {
            self.accepting_drops = matches!(request, BeginFiles);
            self.resources.files.clear();
            return Ok(Value::Null);
        }
        // Retry a malformed or briefly unavailable config after the user
        // corrects it. Never change an already resolved library on a poll.
        if matches!(request, Models)
            && self
                .root
                .as_ref()
                .is_err_and(|err| err.code == "INVALID_CONFIG")
        {
            self.root = config::resolve_root(None);
        }
        let root = self.root.as_deref().map_err(Clone::clone)?;
        if !root.is_dir() {
            return Err(AppError::new(
                "NOT_FOUND",
                format!("Library folder not found. {}", root.display()),
                format!("找不到模型库目录。{}", root.display()),
            ));
        }
        // Agent setup and browsing work before indexing. A frontend check
        // alone cannot protect edits when the index disappears underneath it.
        if matches!(
            request,
            AddFilaments { .. }
                | UpdateFilament { .. }
                | DeleteFilament { .. }
                | Import { .. }
                | Upload { .. }
                | Update { .. }
                | Fork { .. }
                | FileNotes { .. }
                | Trash { .. }
        ) && !index::indexed(root)
        {
            return Err(AppError::new(
                "INDEX_REQUIRED",
                "Read-only preview. Build the index first.",
                "当前为只读预览，请先建立索引",
            ));
        }
        let resources = &mut self.resources;
        let value = match request {
            ChooseRoot | BeginFiles | ReleaseFiles => unreachable!(),
            Models | Scan { .. } => {
                // The UI polls every three seconds while visible. Never create
                // an index implicitly, including after a library switch.
                let lib = match request {
                    Scan {
                        dry_run: false,
                        rebuild: true,
                    } => scan::rebuild(root)?,
                    Scan { dry_run, .. } => scan::scan(root, !dry_run)?,
                    _ => scan::scan(root, index::indexed(root))?,
                };
                resources.library = Arc::new(lib.clone());
                json!(lib.localized(zh))
            }
            PickFiles { kind } => json!(self.select(host.pick(kind)?)?),
            AgentPreview { force } => json!(agent::preview(root, force, self.executable()?)?),
            AgentInit { revision, force } => {
                json!(agent::init(root, &revision, force, self.executable()?)?)
            }
            OpenUrl { url } => {
                let url = url::Url::parse(&url)
                    .ok()
                    .filter(|url| matches!(url.scheme(), "https" | "http") && url.has_host())
                    .ok_or_else(|| {
                        AppError::new("INVALID_URL", "Invalid source URL.", "来源链接无效。")
                    })?;
                host.open_url(url.as_str())?;
                Value::Null
            }
            SaveAs { number, path } => {
                let model = resources.library.find(&number)?;
                let name = model.find(&path)?.path.rsplit('/').next().unwrap();
                if let Some(target) = host.save(name)? {
                    transfer::save_as(root, model, &path, &target)?;
                    json!(true)
                } else {
                    json!(false)
                }
            }
            Open {
                number,
                path,
                slicer,
            } => {
                actions::launch(root, &number, &path, "open", slicer)?;
                json!({"ok": true})
            }
            Reveal { number, path } => {
                actions::launch(root, &number, &path, "reveal", Slicer::default())?;
                json!({"ok": true})
            }
            Filaments => json!(filaments::list(root)?),
            AddFilaments { data, images } => {
                json!(filaments::add(root, data, resources.photos(images)?)?)
            }
            UpdateFilament { id, data, images } => json!(filaments::update(
                root,
                id,
                data,
                resources.photos(images)?
            )?),
            DeleteFilament { id, revision } => json!(filaments::delete(root, id, &revision)?),
            Import { name, url, files } => {
                let mut size = 0u64;
                let paths = files
                    .iter()
                    .map(|id| {
                        let selected = resources.get(id)?;
                        size = size.saturating_add(selected.size());
                        if size > 1 << 30 {
                            return Err(AppError::new(
                                "FILE_TOO_LARGE",
                                "Choose up to 1 GiB of 3MF files.",
                                "3MF 文件合计不能超过 1 GiB。",
                            ));
                        }
                        Ok(selected.checked_path()?.to_path_buf())
                    })
                    .collect::<Result<Vec<_>>>()?;
                json!(import::import_model(root, &name, &url, &paths)?.localized(zh))
            }
            Upload {
                number,
                kind,
                file,
                name,
            } => {
                let destination = match kind {
                    UploadKind::Assets => Destination::Assets,
                    UploadKind::Originals => Destination::Originals,
                };
                let source = resources.get(&file)?;
                if Path::new(source.name()).extension() != Path::new(&name).extension() {
                    return Err(AppError::new(
                        "INVALID_PATH",
                        "Keep the original extension.",
                        "请保留原文件扩展名。",
                    ));
                }
                source.copy_into(root, &number, destination, &name, |p| {
                    host.progress(&file, p)
                })?;
                resources.files.remove(&file);
                Value::Null
            }
            Update { number, patch } => json!(actions::update(root, &number, patch)?.localized(zh)),
            Fork { number, request } => json!(actions::fork(root, &number, request)?.localized(zh)),
            FileNotes {
                number,
                path,
                revision,
                notes,
            } => json!(
                actions::set_file_notes(root, &number, &path, &revision, &notes)?.localized(zh)
            ),
            Trash { number, request } => {
                let warnings: Vec<_> = actions::trash(root, &number, request)?
                    .into_iter()
                    .map(|w| w.localized(zh).message)
                    .collect();
                json!({"ok": true, "warnings": warnings})
            }
        };
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    struct NoDialogs;
    impl Host for NoDialogs {
        fn choose_root(&self) -> Result<Option<PathBuf>> {
            Ok(None)
        }
        fn pick(&self, _: Picker) -> Result<Vec<PathBuf>> {
            panic!("unexpected picker")
        }
        fn save(&self, _: &str) -> Result<Option<PathBuf>> {
            panic!("unexpected export")
        }
        fn progress(&self, _: &str, _: u8) {}
        fn open_url(&self, _: &str) -> Result<()> {
            panic!("unexpected launch")
        }
    }

    fn fixture() -> (TempDir, Session) {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().canonicalize().unwrap();
        let root = home.join("Models");
        fs::create_dir_all(root.join("034.Print/working")).unwrap();
        let executable = home.join("Forge3D Desktop").join("forge3d");
        fs::create_dir(executable.parent().unwrap()).unwrap();
        fs::write(&executable, b"fixture").unwrap();
        (tmp, Session::new(Ok(root), executable))
    }

    fn call(session: &mut Session, request: Value) -> Result<Value> {
        session.run(&NoDialogs, serde_json::from_value(request)?, true)
    }

    #[test]
    fn edits_require_an_index_even_if_the_view_is_stale() {
        let (_tmp, mut session) = fixture();
        let root = session.root.clone().unwrap();
        let preview = call(&mut session, json!({"op":"models"})).unwrap();
        assert_eq!(preview["indexed"], false);
        let revision = &preview["models"][0]["revision"];
        let update =
            json!({"op":"update","number":"034","patch":{"favorite":true,"revision":revision}});
        let requests = [
            update.clone(),
            json!({"op":"fork","number":"034","request":{"source":"a.3mf","target":"working/b.3mf"}}),
            json!({"op":"trash","number":"034","request":{"path":"working/a.3mf","revision":"","size":1,"modified":""}}),
            json!({"op":"file_notes","number":"034","path":"working/a.3mf","revision":"","notes":"draft"}),
            json!({"op":"upload","number":"034","kind":"assets","file":"fake","name":"photo.png"}),
            json!({"op":"import","name":"New","url":"","files":[]}),
            json!({"op":"add_filaments","data":{"brand":"Demo","material":"PLA","color":"Blue","quantity":1,"revision":"missing"},"images":[]}),
            json!({"op":"update_filament","data":{"revision":"missing"},"images":[],"id":1}),
            json!({"op":"delete_filament","revision":"missing","id":1}),
        ];
        for request in requests {
            let error = call(&mut session, request).unwrap_err();
            assert_eq!(error.code, "INDEX_REQUIRED");
            assert!(error.message.contains("只读"));
        }
        assert!(!root.join(".forge3d").exists());
        assert!(!root.join("Filaments").exists());
        call(
            &mut session,
            json!({"op":"scan","dry_run":false,"rebuild":false}),
        )
        .unwrap();
        assert_eq!(
            call(&mut session, update.clone()).unwrap()["favorite"],
            true
        );
        assert_eq!(
            call(&mut session, update).unwrap_err().code,
            "METADATA_CONFLICT"
        );
        fs::remove_file(root.join(".forge3d/library.db")).unwrap();
        assert_eq!(
            call(
                &mut session,
                json!({"op":"delete_filament","revision":"missing","id":1})
            )
            .unwrap_err()
            .code,
            "INDEX_REQUIRED"
        );
    }

    #[test]
    fn desktop_setup_uses_the_running_executable_and_never_falls_back_to_path() {
        let (_tmp, mut session) = fixture();
        let request = json!({"op":"agent_preview","force":false});
        let preview = call(&mut session, request.clone()).unwrap();
        assert_eq!(preview["executable"], json!(session.executable));
        let revision = &preview["revision"];
        let force = json!({"op":"agent_init","force":true,"revision":revision});
        assert_eq!(
            call(&mut session, force).unwrap_err().code,
            "AGENT_CONFLICT"
        );
        call(
            &mut session,
            json!({"op":"agent_init","force":false,"revision":revision}),
        )
        .unwrap();
        let root = session.root.as_ref().unwrap();
        let config: Value =
            serde_json::from_slice(&fs::read(root.join(".mcp.json")).unwrap()).unwrap();
        assert_eq!(
            config["mcpServers"]["forge3d"]["command"],
            json!(session.executable)
        );
        assert!(!index::indexed(root));
        fs::remove_file(&session.executable).unwrap();
        assert_eq!(call(&mut session, request).unwrap_err().code, "NOT_FOUND");
        assert!(
            call(
                &mut session,
                json!({"op":"agent_preview","force":false,"executable":"other"})
            )
            .is_err()
        );
    }

    #[test]
    fn only_active_native_selections_are_accessible() {
        let (tmp, mut session) = fixture();
        let source = tmp.path().canonicalize().unwrap().join("sample.jpg");
        fs::write(&source, b"fixture").unwrap();
        assert!(session.handle_drop(vec![source.clone()]).is_none());
        call(&mut session, json!({"op":"begin_files"})).unwrap();
        let files = session.handle_drop(vec![source.clone()]).unwrap();
        let picked = &files[0];
        assert_eq!(picked.name, "sample.jpg");
        assert!(session.resources.get(source.to_str().unwrap()).is_err());
        assert!(session.resources.get(&picked.id).is_ok());
        call(&mut session, json!({"op":"release_files"})).unwrap();
        assert!(session.resources.get(&picked.id).is_err());
        for url in [
            "file:///tmp/data",
            "javascript:alert(1)",
            "custom://local",
            "about:blank",
        ] {
            assert_eq!(
                call(&mut session, json!({"op":"open_url","url":url}))
                    .unwrap_err()
                    .code,
                "INVALID_URL"
            );
        }
    }
}
