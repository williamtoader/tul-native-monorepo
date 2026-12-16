pub mod client;
pub mod completions;
pub mod manager;
pub mod providers;

use std::path::{Path, PathBuf};

pub use manager::{discover_rust_analyzer, discover_ts_lsp, LspManager};
pub use providers::{attach_editor_intelligence, attach_lsp_to_editor, StudioLspProvider};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum LspKind {
    Rust,
    TypeScript,
    Go,
    /// Dynamically registered language server contributed by a WASM plugin.
    Plugin(String),
}

impl LspKind {
    pub fn from_language_id(lang_id: &str) -> Self {
        let lower = lang_id.trim().to_ascii_lowercase();
        match lower.as_str() {
            "rust" => Self::Rust,
            "typescript" | "typescriptreact" | "javascript" | "javascriptreact" => {
                Self::TypeScript
            }
            "go" => Self::Go,
            _ => Self::Plugin(lower),
        }
    }

    pub fn slot_key(&self) -> &str {
        match self {
            Self::Rust => "rust",
            Self::TypeScript => "typescript",
            Self::Go => "go",
            Self::Plugin(lang) => lang.as_str(),
        }
    }

    pub fn label(&self) -> &str {
        match self {
            Self::Rust => "rust-analyzer",
            Self::TypeScript => "TS/JS LSP",
            Self::Go => "gopls",
            Self::Plugin(lang) => lang.as_str(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LspServerStatus {
    Stopped,
    Starting,
    Ready(String),
    Unavailable(String),
    Error(String),
}

impl LspServerStatus {
    pub fn short_label(&self) -> String {
        match self {
            Self::Stopped => "Idle".to_string(),
            Self::Starting => "Starting…".to_string(),
            Self::Ready(name) => name.clone(),
            Self::Unavailable(msg) => {
                if msg.contains("not installed") {
                    "Not installed".to_string()
                } else {
                    "Fallback".to_string()
                }
            }
            Self::Error(_) => "Error".to_string(),
        }
    }

    pub fn detail(&self) -> Option<&str> {
        match self {
            Self::Unavailable(msg) | Self::Error(msg) => Some(msg.as_str()),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub enum LspNotification {
    Diagnostics {
        path: PathBuf,
        diagnostics: Vec<lsp_types::Diagnostic>,
    },
    StatusChanged {
        kind: LspKind,
        status: LspServerStatus,
    },
}

/// Tree-sitter language identifier for `EditorState::language(...)`.
pub fn language_for_path(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());
    match ext.as_deref() {
        Some("rs") => "rust",
        Some("go") => "go",
        Some("ts" | "mts" | "cts") => "typescript",
        Some("tsx") => "tsx",
        Some("js" | "mjs" | "cjs" | "jsx") => "javascript",
        Some("json" | "jsonc") => "json",
        Some("toml") => "toml",
        Some("md" | "markdown" | "mdx") => "markdown",
        Some("yaml" | "yml") => "yaml",
        Some("sh" | "bash" | "zsh") => "bash",
        Some("html" | "htm") => "html",
        Some("css" | "scss") => "css",
        _ => "plaintext",
    }
}

/// LSP `languageId` and server kind for supported languages.
pub fn lsp_language_id(path: &Path) -> Option<(&'static str, LspKind)> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());
    match ext.as_deref() {
        Some("rs") => Some(("rust", LspKind::Rust)),
        Some("go") => Some(("go", LspKind::Go)),
        Some("ts" | "mts" | "cts") => Some(("typescript", LspKind::TypeScript)),
        Some("tsx") => Some(("typescriptreact", LspKind::TypeScript)),
        Some("js" | "mjs" | "cjs") => Some(("javascript", LspKind::TypeScript)),
        Some("jsx") => Some(("javascriptreact", LspKind::TypeScript)),
        _ => None,
    }
}

pub fn path_to_uri(path: &Path) -> anyhow::Result<lsp_types::Uri> {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let url = url::Url::from_file_path(&abs)
        .map_err(|_| anyhow::anyhow!("cannot convert path to file URI: {}", abs.display()))?;
    url.as_str()
        .parse::<lsp_types::Uri>()
        .map_err(|e| anyhow::anyhow!("invalid lsp_types::Uri: {e}"))
}

pub fn uri_to_path(uri: &lsp_types::Uri) -> Option<PathBuf> {
    url::Url::parse(uri.as_str())
        .ok()
        .and_then(|u| u.to_file_path().ok())
}
