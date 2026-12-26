//! Pure gallery selection rules and the boundary to the existing library.
use forge3d_core::{AppError, FileEntry, Library, Model, Patch, Result, actions, index};
use std::path::Path;

#[derive(Default, PartialEq, Clone, Debug)]
pub enum Filter {
    #[default]
    All,
    Favorites,
    Videos,
    Category(String),
}

impl Filter {
    pub fn accepts(&self, m: &Model) -> bool {
        match self {
            Self::All => true,
            Self::Favorites => m.favorite,
            Self::Videos => m.files.iter().any(|f| f.group == "video"),
            Self::Category(category) => m.category == *category,
        }
    }
}

pub fn matches(lib: &Library, filter: &Filter, query: &str) -> Vec<usize> {
    let term = query.trim().to_lowercase();
    lib.models
        .iter()
        .enumerate()
        .filter_map(|(i, m)| {
            (filter.accepts(m)
                && (term.is_empty()
                    || [&m.number, &m.name, &m.author, &m.category]
                        .into_iter()
                        .chain(m.tags.iter())
                        .any(|s| s.to_lowercase().contains(&term))))
            .then_some(i)
        })
        .collect()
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
    pub number: String,
    pub revision: String,
    pub file: Option<String>,
    pub original: String,
}

impl Draft {
    pub fn new(m: &Model, file: Option<&FileEntry>) -> Self {
        Self {
            number: m.number.clone(),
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
            actions::set_file_notes(root, &self.number, &path, &self.revision, &text)
        } else {
            actions::update(
                root,
                &self.number,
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

    #[test]
    fn leading_zeros_chinese_tags_and_filters() {
        let m = Model {
            number: "001".into(),
            category: "Home".into(),
            tags: vec!["花瓶".into()],
            favorite: true,
            files: vec![FileEntry {
                group: "video".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let lib = Library {
            models: vec![Model::default(), m],
            ..Default::default()
        };
        for filter in [
            Filter::All,
            Filter::Favorites,
            Filter::Videos,
            Filter::Category("Home".into()),
        ] {
            for term in ["001", "花瓶", "home"] {
                assert_eq!(matches(&lib, &filter, term), [1]);
            }
        }
        assert!(matches(&lib, &Filter::All, "0001").is_empty());
    }

    #[test]
    fn save_requires_index_and_rejects_external_changes() {
        use forge3d_core::scan;
        use std::fs;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let model = root.join("034.Print");
        fs::create_dir(&model).unwrap();
        let path = model.join("model.yaml");
        fs::write(&path, "notes: draft\nextra: [1]\n").unwrap();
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
