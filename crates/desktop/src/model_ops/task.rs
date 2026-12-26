//! All filesystem and desktop operations run off the renderer thread.
use forge3d_core::{
    AppError, FileEntry, ForkRequest, ForkResult, Model, Patch, Result, Slicer, actions,
    actions::TrashRequest, details, index,
};
use std::{collections::HashSet, path::Path};

#[derive(Clone, Copy, Default, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) enum After {
    #[default]
    Copy,
    Open(Slicer),
    Reveal,
}

impl After {
    fn action(self) -> &'static str {
        match self {
            Self::Copy => "none",
            Self::Open(_) => "open",
            Self::Reveal => "reveal",
        }
    }

    fn slicer(self) -> Slicer {
        match self {
            Self::Open(slicer) => slicer,
            _ => Slicer::default(),
        }
    }
}

pub(super) enum Operation {
    Update(Patch),
    Fork {
        revision: String,
        source: FileEntry,
        target: String,
        after: After,
    },
    Trash(TrashRequest),
    Launch(String, After),
}

pub(super) enum Done {
    Updated(Box<Model>),
    Reload {
        opened: bool,
        file: Option<String>,
        notice: Option<String>,
    },
    Launched {
        opened: bool,
    },
}

fn created(result: ForkResult, zh: bool) -> Done {
    let result = result.localized(zh);
    let notice = if result.warnings.is_empty() && result.after_status != "failed" {
        None
    } else {
        // The copy is already on disk. Select it for retry via Open or Reveal,
        // and never keep a Fork confirmation around after this point.
        let path = &result.path;
        let title = if zh {
            format!("已创建 {path}")
        } else {
            format!("Created {path}")
        };
        Some(
            std::iter::once(title)
                .chain(result.warnings)
                .collect::<Vec<_>>()
                .join(" · "),
        )
    };
    Done::Reload {
        opened: result.after_status == "open",
        file: Some(result.path),
        notice,
    }
}

impl Operation {
    pub(super) fn execute(self, root: &Path, id: &str, zh: bool) -> Result<Done> {
        if !matches!(self, Self::Launch(..)) && !index::indexed(root) {
            return Err(AppError::new(
                "INDEX_REQUIRED",
                "Build the index before editing.",
                "编辑前请先建立索引。",
            ));
        }
        match self {
            Self::Update(patch) => {
                let updated = actions::update(root, id, patch)?;
                Ok(Done::Updated(Box::new(updated)))
            }
            Self::Fork {
                revision,
                source,
                target,
                after,
            } => {
                let current = details(root, id)?;
                let file = current.find(&source.path)?;
                if current.revision != revision
                    || (file.size, &file.modified) != (source.size, &source.modified)
                {
                    return Err(AppError::new(
                        "FILE_CHANGED",
                        "The model or source changed. Refresh and check the source before copying.",
                        "模型或源文件已变化，请刷新并重新核对后再创建副本。",
                    ));
                }
                let request = ForkRequest {
                    source: source.path,
                    target,
                    after: after.action().into(),
                    slicer: after.slicer(),
                };
                Ok(created(actions::fork(root, id, request)?, zh))
            }
            Self::Trash(request) => {
                let warnings = actions::trash(root, id, request)?;
                let notice = (!warnings.is_empty()).then(|| {
                    warnings
                        .into_iter()
                        .map(|w| w.localized(zh).message)
                        .collect::<Vec<_>>()
                        .join(" · ")
                });
                Ok(Done::Reload {
                    file: None,
                    notice,
                    opened: false,
                })
            }
            Self::Launch(path, action) => {
                actions::launch(root, id, &path, action.action(), action.slicer())?;
                Ok(Done::Launched {
                    opened: matches!(action, After::Open(_)),
                })
            }
        }
    }
}

// UI names contain only a basename. The core performs the final validation
// and exclusive copy, including collision checks after a dialog was opened.
pub(super) fn stem(name: &str) -> &str {
    let base = name.rsplit('/').next().unwrap_or_default();
    match base.rsplit_once('.') {
        Some((stem, ext)) if ext.eq_ignore_ascii_case("3mf") => stem,
        _ => base,
    }
}

pub(super) fn suggested_name(m: &Model, source: &str) -> String {
    let initial = stem(source);
    let used: HashSet<_> = m.files.iter().map(|f| f.path.to_lowercase()).collect();
    let mut name = initial.to_owned();
    for n in 2.. {
        if !used.contains(&format!("working/{}.3mf", name.to_lowercase())) {
            break;
        }
        name = format!("{initial} ({n})");
    }
    name
}

pub(super) fn destination(input: &str) -> Result<String> {
    let base = stem(input.trim()).trim();
    if input.contains(['/', '\\']) || matches!(base, "" | "." | "..") {
        return Err(AppError::new(
            "INVALID_PATH",
            "Enter a filename without a folder.",
            "请填写文件名，不要包含目录。",
        ));
    }
    Ok(format!("working/{base}.3mf"))
}

pub(super) fn metadata_patch(model: &Model, fields: [String; 5]) -> Result<Patch> {
    let [name, author, category, tags, url] = fields;
    if name.trim().is_empty() {
        return Err(AppError::new(
            "INVALID_NAME",
            "Enter a model name.",
            "请填写模型名称。",
        ));
    }
    // Preserve the exact YAML for unchanged properties, including tag lists
    // with punctuation. A clear must still become an explicit empty value.
    let changed = |input: String, old: &str| (input != old).then(|| input.trim().to_owned());
    let tags = (tags != model.tags.join(", ")).then(|| {
        let mut seen = HashSet::new();
        tags.split([',', '，'])
            .map(str::trim)
            .filter(|tag| !tag.is_empty() && seen.insert(*tag))
            .map(str::to_owned)
            .collect()
    });
    Ok(Patch {
        revision: model.revision.clone(),
        name: changed(name, &model.name),
        author: changed(author, &model.author),
        category: changed(category, &model.category),
        tags,
        url: changed(url, &model.url),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use forge3d_core::scan;
    use std::fs;

    #[test]
    fn names_stay_under_working_and_keep_multidot_stems() {
        let m = Model {
            files: vec![FileEntry {
                path: "working/Test.v2.3MF".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(suggested_name(&m, "originals/test.v2.3mf"), "test.v2 (2)");
        assert_eq!(destination(" 试印.3MF ").unwrap(), "working/试印.3mf");
        for bad in ["", ".3mf", "../out", "dir/test", "dir\\test", " . "] {
            assert!(destination(bad).is_err());
        }
    }

    #[test]
    fn metadata_keeps_explicit_clears_and_unchanged_values() {
        let m = Model {
            name: "Vase".into(),
            tags: vec!["a,b".into()],
            author: "Someone".into(),
            ..Default::default()
        };
        let mut fields = ["Vase", "", "", "a,b", ""].map(str::to_owned);
        let patch = metadata_patch(&m, fields.clone()).unwrap();
        assert_eq!(patch.name, None);
        assert_eq!(patch.author.as_deref(), Some(""));
        assert_eq!(patch.tags, None);
        fields[3] = "家居，PLA, 家居".into();
        assert_eq!(
            metadata_patch(&m, fields).unwrap().tags.unwrap(),
            ["家居", "PLA"]
        );
    }

    #[test]
    fn fork_requires_index_checks_changes_and_never_replaces_a_copy() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let model = root.join("Draft");
        fs::create_dir(&model).unwrap();
        let id = "c383371a-e019-4880-b24f-fc8e9eaa47c0";
        fs::write(model.join("model.yaml"), format!("id: {id}\n")).unwrap();
        let path = model.join("print.3mf");
        fs::write(&path, b"original").unwrap();
        let lib = scan::scan(root, false).unwrap();
        let m = &lib.models[0];
        let copy = || {
            Operation::Fork {
                revision: m.revision.clone(),
                source: m.files[0].clone(),
                target: "working/test.3mf".into(),
                after: After::Copy,
            }
            .execute(root, &m.id, true)
        };
        assert_eq!(copy().err().unwrap().code, "INDEX_REQUIRED");
        scan::scan(root, true).unwrap();
        assert!(
            matches!(copy().unwrap(), Done::Reload { file: Some(file), .. } if file == "working/test.3mf")
        );
        let target = model.join("working/test.3mf");
        assert_eq!(fs::read(&target).unwrap(), b"original");
        fs::write(&target, b"edited").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"original");
        assert_eq!(copy().err().unwrap().code, "FILE_CHANGED");
        let latest = details(root, id).unwrap();
        let retry = Operation::Fork {
            revision: latest.revision.clone(),
            source: latest.find("print.3mf").unwrap().clone(),
            target: "working/test.3mf".into(),
            after: After::Copy,
        }
        .execute(root, id, false);
        assert_eq!(retry.err().unwrap().code, "TARGET_EXISTS");
        assert_eq!(fs::read(&target).unwrap(), b"edited");
    }

    #[test]
    fn launch_failure_keeps_the_created_path_and_warning() {
        let result = ForkResult {
            path: "working/ok.3mf".into(),
            created: true,
            after_status: "failed".into(),
            warnings: vec!["No slicer".into()],
            zh_warnings: vec!["未找到切片软件".into()],
            ..Default::default()
        };
        let Done::Reload {
            file: Some(file),
            notice: Some(text),
            opened: false,
        } = created(result, true)
        else {
            panic!()
        };
        assert_eq!(file, "working/ok.3mf");
        assert!(text.contains(&file) && text.contains("未找到切片软件"));
    }
}
