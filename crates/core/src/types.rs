use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub type Result<T> = std::result::Result<T, AppError>;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AppError {
    pub code: String,
    pub message: String,
    #[serde(skip)]
    pub zh_message: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub suggestion: String,
}

impl AppError {
    pub fn new(code: &str, message: impl Into<String>, zh_message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            zh_message: zh_message.into(),
            suggestion: String::new(),
        }
    }

    pub fn localized(mut self, chinese: bool) -> Self {
        if chinese && !self.zh_message.is_empty() {
            self.message = std::mem::take(&mut self.zh_message);
        }
        self
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for AppError {}

impl From<std::io::Error> for AppError {
    fn from(err: std::io::Error) -> Self {
        if err.kind() == std::io::ErrorKind::NotFound {
            Self::new(
                "NOT_FOUND",
                err.to_string(),
                format!("找不到文件或目录。{err}"),
            )
        } else {
            Self::new("IO_ERROR", err.to_string(), format!("读写失败。{err}"))
        }
    }
}

impl From<serde_json::Error> for AppError {
    fn from(err: serde_json::Error) -> Self {
        Self::new(
            "INVALID_REQUEST",
            err.to_string(),
            format!("JSON 格式错误。{err}"),
        )
    }
}

impl From<serde_yaml::Error> for AppError {
    fn from(err: serde_yaml::Error) -> Self {
        Self::new(
            "INVALID_METADATA",
            err.to_string(),
            format!("YAML 格式错误。{err}"),
        )
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(err: rusqlite::Error) -> Self {
        Self::new("IO_ERROR", err.to_string(), format!("索引读写失败。{err}"))
    }
}

impl From<zip::result::ZipError> for AppError {
    fn from(err: zip::result::ZipError) -> Self {
        Self::new(
            "INVALID_FILE",
            err.to_string(),
            format!("压缩包读取失败。{err}"),
        )
    }
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FileEntry {
    #[serde(skip_serializing_if = "is_zero")]
    pub pictures: usize,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub author: String,
    pub path: String,
    pub group: String,
    pub size: u64,
    pub modified: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub plates: Vec<usize>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub has_cover: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub forked_from: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub notes: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub warning: String,
    #[serde(skip)]
    pub zh_warning: String,
}

impl FileEntry {
    pub fn project(&self) -> bool {
        matches!(self.group.as_str(), "original" | "working" | "other")
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Model {
    pub id: String,
    pub dir: String,
    pub name: String,
    pub url: String,
    pub author: String,
    pub category: String,
    pub tags: Vec<String>,
    pub favorite: bool,
    pub notes: String,
    pub cover: String,
    pub preferred: String,
    pub files: Vec<FileEntry>,
    pub revision: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    #[serde(skip)]
    pub zh_warnings: Vec<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub read_only: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    pub root: String,
    pub indexed: bool,
    pub models: Vec<Model>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    #[serde(skip)]
    pub zh_warnings: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ForkResult {
    pub created: bool,
    pub path: String,
    pub forked_from: String,
    pub after_status: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    #[serde(skip)]
    pub zh_warnings: Vec<String>,
}

// English is the on-disk and MCP representation. Translate only the response
// owned by a request, leaving the shared library and the user's data alone.
macro_rules! warning_methods {
    () => {
        pub fn warn(&mut self, en: impl Into<String>, zh: impl Into<String>) {
            self.warnings.push(en.into());
            self.zh_warnings.push(zh.into());
        }
        fn translate_warnings(&mut self) {
            if !self.zh_warnings.is_empty() {
                self.warnings = std::mem::take(&mut self.zh_warnings);
            }
        }
    };
}

impl Model {
    warning_methods!();

    pub fn find(&self, path: &str) -> Result<&FileEntry> {
        self.files.iter().find(|f| f.path == path).ok_or_else(|| {
            AppError::new(
                "NOT_FOUND",
                format!("The file {path} does not exist."),
                format!("文件不存在 {path}"),
            )
        })
    }

    fn translate(&mut self) {
        self.translate_warnings();
        for file in &mut self.files {
            if !file.zh_warning.is_empty() {
                file.warning = std::mem::take(&mut file.zh_warning);
            }
        }
    }

    pub fn localized(mut self, chinese: bool) -> Self {
        if chinese {
            self.translate();
        }
        self
    }

    /// Shared GPUI and MCP search. The caller lowercases the term once per query.
    pub fn matches_query(&self, term: &str) -> bool {
        term.is_empty()
            || self.id.eq_ignore_ascii_case(term)
            || [&self.name, &self.author, &self.category]
                .into_iter()
                .chain(self.tags.iter())
                .any(|s| s.to_lowercase().contains(term))
            || {
                let path = term.replace('\\', "/");
                self.files
                    .iter()
                    .any(|f| f.path.to_lowercase().contains(&path))
            }
    }
}

impl Library {
    warning_methods!();

    pub fn find(&self, id: &str) -> Result<&Model> {
        let id = crate::metadata::model_uuid(id)
            .ok_or_else(|| {
                AppError::new(
                    "INVALID_ARGUMENT",
                    "Use the model UUID from search_models.",
                    "请使用模型的 UUID。",
                )
            })?
            .to_string();
        let mut matches = self.models.iter().filter(|m| m.id == id);
        let model = matches.next().ok_or_else(|| {
            AppError::new(
                "NOT_FOUND",
                format!("Model {id} was not found."),
                format!("找不到模型 {id}"),
            )
        })?;
        if matches.next().is_some() {
            return Err(AppError::new(
                "AMBIGUOUS",
                format!("Multiple models have the UUID {id}."),
                format!("模型 UUID {id} 存在冲突"),
            ));
        }
        Ok(model)
    }

    pub fn localized(mut self, chinese: bool) -> Self {
        if chinese {
            self.translate_warnings();
            for model in &mut self.models {
                model.translate();
            }
        }
        self
    }
}

impl ForkResult {
    warning_methods!();

    pub fn localized(mut self, chinese: bool) -> Self {
        if chinese {
            self.translate_warnings();
        }
        self
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Patch {
    pub revision: String,
    pub name: Option<String>,
    pub url: Option<String>,
    pub author: Option<String>,
    pub category: Option<String>,
    pub tags: Option<Vec<String>>,
    pub favorite: Option<bool>,
    pub notes: Option<String>,
    pub cover: Option<String>,
    pub preferred: Option<String>,
}

/// Clients choose an editor by name. Only local configuration can supply a path.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Slicer {
    #[default]
    Bambu,
    Orca,
}

impl Slicer {
    pub fn name(self) -> &'static str {
        match self {
            Self::Bambu => "Bambu Studio",
            Self::Orca => "OrcaSlicer",
        }
    }

    pub fn config_key(self) -> &'static str {
        match self {
            Self::Bambu => "bambu_studio",
            Self::Orca => "orca_slicer",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ForkRequest {
    pub source: String,
    pub target: String,
    #[serde(default)]
    pub after: String,
    #[serde(default)]
    pub slicer: Slicer,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct SearchInput {
    /// Search by model UUID, name, author, category, tag or relative file path.
    pub query: String,
    pub category: String,
    /// Only show favorites.
    pub favorite: bool,
}

impl SearchInput {
    pub fn filter(&self, mut lib: Library) -> Library {
        let term = self.query.trim().to_lowercase();
        lib.models.retain(|m| {
            (!self.favorite || m.favorite)
                && (self.category.is_empty() || m.category == self.category)
                && m.matches_query(&term)
        });
        lib
    }
}
