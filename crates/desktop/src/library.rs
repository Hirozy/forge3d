//! Pure gallery selection rules and the boundary to the existing library.
use forge3d_core::{AppError, FileEntry, Library, Model, Patch, Result, actions, index};
use serde::{Deserialize, Serialize};
use std::{cmp::Reverse, collections::HashMap, path::Path};

#[derive(Default, PartialEq, Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    #[default]
    Grid,
    Large,
    List,
}

#[derive(Default, PartialEq, Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    #[default]
    #[serde(alias = "number_asc")]
    Name,
    #[serde(alias = "number_desc")]
    NameDesc,
    Modified,
}

#[derive(Default, PartialEq, Clone, Copy, Debug)]
pub enum State {
    #[default]
    Any,
    Working,
    Original,
    Review,
}

#[derive(Default, PartialEq, Clone, Debug)]
pub struct Filter {
    pub favorites: bool,
    pub videos: bool,
    pub recent: bool,
    pub category: Option<String>,
    pub state: State,
}

pub fn has_video(m: &Model) -> bool {
    m.files.iter().any(|f| f.group == "video")
}

pub fn needs_review(m: &Model) -> bool {
    !m.warnings.is_empty() || m.files.iter().any(|f| !f.warning.is_empty())
}

pub fn has_preferred(m: &Model) -> bool {
    !m.id.is_empty()
        && !m.read_only
        && !m.preferred.is_empty()
        && m.files
            .iter()
            .any(|f| f.group == "working" && f.path == m.preferred)
}

impl State {
    fn accepts(self, m: &Model) -> bool {
        match self {
            Self::Any => true,
            Self::Working => m.files.iter().any(|f| f.group == "working"),
            Self::Original => {
                m.files.iter().any(|f| f.group == "original")
                    && !m.files.iter().any(|f| f.project() && f.group != "original")
            }
            Self::Review => needs_review(m),
        }
    }
}

/// A refresh may follow a moved model by UUID. A missing or ambiguous UUID
/// only allows restoring a preview of the exact same directory.
pub fn restore_selection(lib: &Library, previous: &Model) -> Option<usize> {
    if let Some(index) = lib
        .models
        .iter()
        .position(|m| m.id == previous.id && m.dir == previous.dir)
    {
        return Some(index);
    }
    if previous.read_only {
        return None;
    }
    selection(lib, &previous.id)
}

pub fn selection(lib: &Library, id: &str) -> Option<usize> {
    if id.is_empty() {
        return None;
    }
    let mut matches = lib.models.iter().enumerate().filter(|(_, m)| m.id == id);
    let (index, _) = matches.next()?;
    matches.next().is_none().then_some(index)
}

fn name_key(m: &Model) -> (String, &str, &str) {
    (m.name.to_lowercase(), &m.dir, &m.id)
}

pub fn matches(
    lib: &Library,
    filter: &Filter,
    query: &str,
    sort: Sort,
    recent: &[String],
) -> Vec<usize> {
    let term = query.trim().to_lowercase();
    let ranks: HashMap<_, _> = recent
        .iter()
        .enumerate()
        .rev()
        .map(|(i, n)| (n, i))
        .collect();
    let mut visible: Vec<_> = lib
        .models
        .iter()
        .enumerate()
        .filter_map(|(i, m)| {
            if (filter.favorites && !m.favorite)
                || (filter.recent && (m.id.is_empty() || !ranks.contains_key(&m.id)))
                || filter.category.as_ref().is_some_and(|c| *c != m.category)
                || (filter.videos && !has_video(m))
                || !filter.state.accepts(m)
            {
                return None;
            }
            m.matches_query(&term).then_some(i)
        })
        .collect();
    if filter.recent {
        visible.sort_by_key(|&i| ranks[&lib.models[i].id]);
        return visible;
    }
    match sort {
        Sort::Name => visible.sort_by_cached_key(|&i| name_key(&lib.models[i])),
        Sort::NameDesc => visible.sort_by_cached_key(|&i| Reverse(name_key(&lib.models[i]))),
        Sort::Modified => visible.sort_by_cached_key(|&i| {
            let m = &lib.models[i];
            let latest = m
                .files
                .iter()
                .filter_map(|f| chrono::DateTime::parse_from_rfc3339(&f.modified).ok())
                .max();
            (Reverse(latest), name_key(m))
        }),
    }
    visible
}

pub fn cover(m: &Model) -> Option<usize> {
    let files = &m.files;
    files
        .iter()
        .position(|f| f.path == m.cover && (f.project() || f.group == "image"))
        .or_else(|| {
            files
                .iter()
                .position(|f| f.group == "original" && f.has_cover)
        })
        .or_else(|| files.iter().position(|f| f.project() && f.has_cover))
        .or_else(|| {
            files
                .iter()
                .position(|f| f.project() && !f.plates.is_empty())
        })
        .or_else(|| files.iter().position(|f| f.group == "image"))
}

pub fn note_text<'a>(m: &'a Model, file: Option<&'a FileEntry>) -> &'a str {
    match file {
        Some(file) if file.group == "working" => &file.notes,
        _ => &m.notes,
    }
}

#[derive(Clone)]
pub struct Draft {
    pub id: String,
    pub revision: String,
    pub file: Option<String>,
    pub original: String,
}

impl Draft {
    pub fn new(m: &Model, file: Option<&FileEntry>) -> Self {
        Self {
            id: m.id.clone(),
            revision: m.revision.clone(),
            file: file
                .filter(|f| f.group == "working")
                .map(|f| f.path.clone()),
            original: note_text(m, file).to_owned(),
        }
    }

    pub fn save(self, root: &Path, text: String) -> Result<Model> {
        if !index::indexed(root) {
            return Err(AppError::new(
                "INDEX_REQUIRED",
                "Build the index before editing.",
                "编辑前请先建立索引。",
            ));
        }
        if let Some(path) = self.file {
            actions::set_file_notes(root, &self.id, &path, &self.revision, &text)
        } else {
            actions::update(
                root,
                &self.id,
                Patch {
                    revision: self.revision,
                    notes: Some(text),
                    ..Default::default()
                },
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_ID: &str = "ad402631-f064-45b1-9059-46dfac900101";

    #[test]
    fn refresh_follows_an_id_but_never_retargets_a_missing_or_ambiguous_one() {
        let mut lib = Library::default();
        for (id, dir) in [("", "Old"), ("", "Other"), (TEST_ID, "Moved")] {
            lib.models.push(Model {
                id: id.into(),
                dir: dir.into(),
                ..Default::default()
            });
        }
        let mut prior = lib.models[1].clone();
        assert_eq!(selection(&lib, ""), None);
        assert_eq!(restore_selection(&lib, &prior), Some(1));
        prior.id = TEST_ID.into();
        assert_eq!(restore_selection(&lib, &prior), Some(2));
        assert_eq!(selection(&lib, TEST_ID), Some(2));
        prior.read_only = true;
        assert_eq!(restore_selection(&lib, &prior), None);
        lib.models[1].id = TEST_ID.into();
        assert_eq!(restore_selection(&lib, &prior), Some(1));
        assert_eq!(selection(&lib, TEST_ID), None);
        prior.read_only = false;
        prior.dir = "Old".into();
        assert_eq!(restore_selection(&lib, &prior), None);
    }

    #[test]
    fn search_combines_paths_names_tags_and_filters() {
        let m = Model {
            id: TEST_ID.into(),
            name: "Vase".into(),
            category: "Home".into(),
            author: "Maker".into(),
            tags: vec!["花瓶".into()],
            favorite: true,
            files: vec![
                FileEntry {
                    group: "video".into(),
                    path: "assets/Print.MP4".into(),
                    ..Default::default()
                },
                FileEntry {
                    group: "working".into(),
                    path: "working/修改.3mf".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let mut lib = Library {
            models: vec![Model::default(), m],
            ..Default::default()
        };
        let filter = Filter {
            favorites: true,
            videos: true,
            recent: true,
            category: Some("Home".into()),
            state: State::Working,
        };
        let find =
            |lib: &Library, term: &str| matches(lib, &filter, term, Sort::Name, &[TEST_ID.into()]);
        for term in [
            "Vase",
            "花瓶",
            "home",
            "maker",
            "  ASSETS/print.mp4 ",
            r"working\修改.3MF",
        ] {
            assert_eq!(find(&lib, term), [1]);
        }
        assert!(find(&lib, "missing").is_empty());
        assert!(matches(&lib, &filter, "", Sort::Name, &[]).is_empty());
        lib.models[1].favorite = false;
        assert!(find(&lib, "").is_empty());
        lib.models[1].favorite = true;
        lib.models[1].category.clear();
        assert!(find(&lib, "").is_empty());
        lib.models[1].category = "Home".into();
        lib.models[1].files.remove(0);
        assert!(find(&lib, "").is_empty());
    }

    #[test]
    fn original_only_allows_media_but_excludes_other_projects() {
        let mut m = Model::default();
        assert!(!State::Original.accepts(&m));
        m.files.push(FileEntry {
            group: "image".into(),
            ..Default::default()
        });
        assert!(!State::Original.accepts(&m));
        m.files.push(FileEntry {
            group: "original".into(),
            ..Default::default()
        });
        assert!(State::Original.accepts(&m));
        m.files.push(FileEntry {
            group: "other".into(),
            ..Default::default()
        });
        assert!(!State::Original.accepts(&m));
        assert!(!State::Working.accepts(&m));
        m.files[2].group = "working".into();
        assert!(State::Working.accepts(&m));
        assert!(!State::Original.accepts(&m));
        assert!(!State::Review.accepts(&m));
        m.files[2].warning = "Invalid data".into();
        assert!(State::Review.accepts(&m));
        m.files.clear();
        m.warnings.push("Missing cover".into());
        assert!(State::Review.accepts(&m));
    }

    #[test]
    fn preferred_shortcut_requires_a_present_working_copy() {
        let mut m = Model {
            id: TEST_ID.into(),
            preferred: "working/copy.3mf".into(),
            ..Default::default()
        };
        assert!(!has_preferred(&m));
        m.files.push(FileEntry {
            group: "original".into(),
            path: "original.3mf".into(),
            ..Default::default()
        });
        m.preferred = "original.3mf".into();
        assert!(!has_preferred(&m));
        m.preferred = "working/copy.3mf".into();
        m.files.push(FileEntry {
            group: "working".into(),
            path: m.preferred.clone(),
            ..Default::default()
        });
        assert!(has_preferred(&m));
        m.id.clear();
        assert!(!has_preferred(&m));
    }

    #[test]
    fn ordering_uses_name_latest_file_instant_and_per_library_recency() {
        let mut lib = Library::default();
        for (index, (name, modified)) in [
            ("Alpha", "2025-01-01T08:00:00+08:00"),
            ("beta", "2025-01-01T00:00:00.123Z"),
            ("Zulu", ""),
            ("alpha", "2025-01-01T00:00:00.12Z"),
        ]
        .into_iter()
        .enumerate()
        {
            lib.models.push(Model {
                name: name.into(),
                id: format!("57cc7f30-435d-4706-b74a-{index:012}"),
                files: vec![FileEntry {
                    modified: modified.into(),
                    ..Default::default()
                }],
                ..Default::default()
            });
        }
        lib.models[0].files.push(FileEntry {
            modified: "2025-01-01T00:00:00.121Z".into(),
            ..Default::default()
        });
        let sort = |sort| matches(&lib, &Filter::default(), "", sort, &[]);
        assert_eq!(sort(Sort::default()), [0, 3, 1, 2]);
        assert_eq!(sort(Sort::NameDesc), [2, 1, 3, 0]);
        assert_eq!(sort(Sort::Modified), [1, 0, 3, 2]);
        let recent = [
            lib.models[3].id.clone(),
            TEST_ID.into(),
            lib.models[1].id.clone(),
            lib.models[2].id.clone(),
        ];
        let filter = Filter {
            recent: true,
            ..Default::default()
        };
        assert_eq!(matches(&lib, &filter, "", Sort::Name, &recent), [3, 1, 2]);
    }

    #[test]
    fn working_only_model_keeps_drafts_separate_even_with_matching_filenames() {
        use forge3d_core::scan;
        use std::fs;

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let model = root.join("Print");
        let first = "working/a/Part.3mf";
        let second = "working/b/Part.3mf";
        for file in [first, second] {
            let path = model.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"sample").unwrap();
        }
        fs::write(
            model.join("model.yaml"),
            format!("id: {TEST_ID}\nnotes: Model\nfiles:\n  - path: {first}\n    notes: A\n"),
        )
        .unwrap();
        let lib = scan::scan(root, true).unwrap();
        let m = &lib.models[0];
        let notes = |m: &Model, path: &str| Draft::new(m, Some(m.find(path).unwrap()));
        assert_eq!(Draft::new(m, None).original, "Model");
        assert_eq!(notes(m, first).original, "A");
        assert!(notes(m, second).original.is_empty());
        let saved = notes(m, second).save(root, "B\n修改".into()).unwrap();
        assert_eq!(notes(&saved, second).original, "B\n修改");
        assert_eq!(
            notes(m, first).save(root, "stale".into()).unwrap_err().code,
            "METADATA_CONFLICT"
        );
        notes(&saved, second).save(root, String::new()).unwrap();
        let refreshed = scan::scan(root, false).unwrap();
        let m = &refreshed.models[0];
        assert_eq!(notes(m, first).original, "A");
        assert!(notes(m, second).original.is_empty());
        assert_eq!(m.notes, "Model");
    }

    #[test]
    fn save_requires_index_and_rejects_external_changes() {
        use forge3d_core::scan;
        use std::fs;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let model = root.join("Print");
        fs::create_dir(&model).unwrap();
        let path = model.join("model.yaml");
        fs::write(&path, format!("id: {TEST_ID}\nnotes: draft\nextra: [1]\n")).unwrap();
        let lib = scan::scan(root, false).unwrap();
        let draft = Draft::new(&lib.models[0], None);
        assert_eq!(
            draft.clone().save(root, "阻止".into()).unwrap_err().code,
            "INDEX_REQUIRED"
        );
        scan::scan(root, true).unwrap();
        let updated = draft
            .clone()
            .save(root, "第一版\n层高 0.2 mm".into())
            .unwrap();
        assert_eq!(updated.notes, "第一版\n层高 0.2 mm");
        assert_eq!(
            draft.save(root, "覆盖".into()).unwrap_err().code,
            "METADATA_CONFLICT"
        );
        assert!(fs::read_to_string(path).unwrap().contains("extra:"));
    }
}
