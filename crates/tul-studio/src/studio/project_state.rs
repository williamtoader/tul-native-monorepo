use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const PROJECT_STATE_DIR: &str = ".tulstudio";

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedBreakpoint {
    pub file: String,
    pub line: u32,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub condition: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProjectWorkspaceState {
    #[serde(default)]
    pub open_files: Vec<String>,
    #[serde(default)]
    pub active_file: Option<String>,
    #[serde(default)]
    pub breakpoints: Vec<SavedBreakpoint>,
    #[serde(default)]
    pub active_run_config_id: Option<String>,
    #[serde(default)]
    pub custom_program: Option<String>,
    #[serde(default)]
    pub custom_args: Option<String>,
    #[serde(default)]
    pub custom_cwd: Option<String>,
    #[serde(default)]
    pub launch_with_debugger: bool,
    #[serde(default)]
    pub viewport_w: Option<f32>,
    #[serde(default)]
    pub viewport_h: Option<f32>,
}

impl ProjectWorkspaceState {
    pub fn project_dir(project_root: &Path) -> PathBuf {
        project_root.join(PROJECT_STATE_DIR)
    }

    pub fn plugins_kv_dir(project_root: &Path) -> PathBuf {
        Self::project_dir(project_root).join("plugins")
    }

    pub fn state_file_path(project_root: &Path) -> PathBuf {
        Self::project_dir(project_root).join("workspace.json")
    }

    pub fn ensure_project_dir(project_root: &Path) -> Result<PathBuf, String> {
        let dir = Self::project_dir(project_root);
        fs::create_dir_all(&dir)
            .map_err(|e| format!("Failed creating {}: {e}", dir.display()))?;
        let plugins_dir = Self::plugins_kv_dir(project_root);
        fs::create_dir_all(&plugins_dir)
            .map_err(|e| format!("Failed creating {}: {e}", plugins_dir.display()))?;
        Ok(dir)
    }

    pub fn load(project_root: &Path) -> Self {
        let path = Self::state_file_path(project_root);
        let Ok(raw) = fs::read_to_string(&path) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self, project_root: &Path) -> Result<(), String> {
        Self::ensure_project_dir(project_root)?;
        let path = Self::state_file_path(project_root);
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed serializing project workspace state: {e}"))?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json).map_err(|e| format!("Failed writing {}: {e}", tmp.display()))?;
        fs::rename(&tmp, &path)
            .map_err(|e| format!("Failed renaming {} to {}: {e}", tmp.display(), path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ensure_save_and_load_roundtrip() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("tul-project-state-test-{unique}"));
        fs::create_dir_all(&root).unwrap();

        let dir = ProjectWorkspaceState::ensure_project_dir(&root).unwrap();
        assert_eq!(dir, root.join(".tulstudio"));
        assert!(root.join(".tulstudio/plugins").is_dir());

        let state = ProjectWorkspaceState {
            open_files: vec!["src/main.rs".into(), "Cargo.toml".into()],
            active_file: Some("src/main.rs".into()),
            breakpoints: vec![SavedBreakpoint {
                file: "src/main.rs".into(),
                line: 42,
                enabled: true,
                condition: Some("x > 0".into()),
            }],
            active_run_config_id: Some("tul-lint".into()),
            custom_program: Some("/tmp/demo".into()),
            custom_args: Some("--fast".into()),
            custom_cwd: Some(root.to_string_lossy().into_owned()),
            launch_with_debugger: true,
            viewport_w: Some(1280.0),
            viewport_h: Some(800.0),
        };

        state.save(&root).unwrap();
        let loaded = ProjectWorkspaceState::load(&root);
        assert_eq!(loaded, state);

        let _ = fs::remove_dir_all(&root);
    }
}
