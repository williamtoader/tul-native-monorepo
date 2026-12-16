use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

fn default_plugin_debug_mode() -> String {
    "wasm_trace".to_string()
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RunConfigKind {
    Shell {
        program: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        cwd: Option<String>,
        #[serde(default)]
        env: BTreeMap<String, String>,
    },
    Debug {
        binary: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        cwd: Option<String>,
        #[serde(default)]
        stop_on_entry: bool,
    },
    DebugPlugin {
        plugin_id: String,
        #[serde(default = "default_plugin_debug_mode")]
        mode: String,
        #[serde(default = "default_true")]
        sandbox_host: bool,
    },
    Compound {
        configs: Vec<String>,
        #[serde(default)]
        parallel: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunConfig {
    pub id: String,
    pub name: String,
    pub kind: RunConfigKind,
    #[serde(default)]
    pub before_launch: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunConfigStore {
    #[serde(default)]
    pub active_id: Option<String>,
    #[serde(default)]
    pub configs: Vec<RunConfig>,
}

impl RunConfigStore {
    pub fn default_for_project(project_root: &Path) -> Self {
        let root_str = project_root.to_string_lossy().into_owned();
        Self {
            active_id: Some("verify-workspace".into()),
            configs: vec![
                RunConfig {
                    id: "tul-lint".into(),
                    name: "Workspace Lint (tul-lint)".into(),
                    before_launch: Vec::new(),
                    kind: RunConfigKind::Shell {
                        program: "cargo".into(),
                        args: vec!["run".into(), "-p".into(), "tul-lint".into()],
                        cwd: Some(root_str.clone()),
                        env: BTreeMap::from([(
                            "DEVELOPER_DIR".into(),
                            "/Applications/Xcode.app/Contents/Developer".into(),
                        )]),
                    },
                },
                RunConfig {
                    id: "cargo-check".into(),
                    name: "Cargo Check (tul-studio)".into(),
                    before_launch: Vec::new(),
                    kind: RunConfigKind::Shell {
                        program: "cargo".into(),
                        args: vec!["check".into(), "-p".into(), "tul-studio".into()],
                        cwd: Some(root_str.clone()),
                        env: BTreeMap::from([(
                            "DEVELOPER_DIR".into(),
                            "/Applications/Xcode.app/Contents/Developer".into(),
                        )]),
                    },
                },
                RunConfig {
                    id: "cargo-test-core".into(),
                    name: "Test Core & Plugin Host".into(),
                    before_launch: Vec::new(),
                    kind: RunConfigKind::Shell {
                        program: "cargo".into(),
                        args: vec![
                            "test".into(),
                            "-p".into(),
                            "tul-core".into(),
                            "-p".into(),
                            "tul-plugin-host".into(),
                        ],
                        cwd: Some(root_str.clone()),
                        env: BTreeMap::from([(
                            "DEVELOPER_DIR".into(),
                            "/Applications/Xcode.app/Contents/Developer".into(),
                        )]),
                    },
                },
                RunConfig {
                    id: "debug-demo".into(),
                    name: "Debug tul-studio-demo-app".into(),
                    before_launch: Vec::new(),
                    kind: RunConfigKind::Debug {
                        binary: project_root
                            .join("target/debug/tul-studio-demo-app")
                            .to_string_lossy()
                            .into_owned(),
                        args: vec![],
                        cwd: Some(root_str),
                        stop_on_entry: false,
                    },
                },
                RunConfig {
                    id: "verify-workspace".into(),
                    name: "Compound: Lint + Check".into(),
                    before_launch: Vec::new(),
                    kind: RunConfigKind::Compound {
                        configs: vec!["tul-lint".into(), "cargo-check".into()],
                        parallel: true,
                    },
                },
            ],
        }
    }

    pub fn config_file_path(project_root: &Path) -> std::path::PathBuf {
        crate::studio::project_state::ProjectWorkspaceState::project_dir(project_root)
            .join("run-configs.json")
    }

    pub fn legacy_config_file_path(project_root: &Path) -> std::path::PathBuf {
        project_root.join(".tul-studio").join("run-configs.json")
    }

    pub fn load_or_default(project_root: &Path) -> Self {
        let path = Self::config_file_path(project_root);
        if let Ok(raw) = fs::read_to_string(&path)
            && let Ok(mut parsed) = serde_json::from_str::<RunConfigStore>(&raw)
            && !parsed.configs.is_empty()
        {
            if parsed.active_id.is_none() {
                parsed.active_id = parsed.configs.first().map(|c| c.id.clone());
            }
            return parsed;
        }
        let legacy = Self::legacy_config_file_path(project_root);
        if let Ok(raw) = fs::read_to_string(&legacy)
            && let Ok(mut parsed) = serde_json::from_str::<RunConfigStore>(&raw)
            && !parsed.configs.is_empty()
        {
            if parsed.active_id.is_none() {
                parsed.active_id = parsed.configs.first().map(|c| c.id.clone());
            }
            let _ = parsed.save(project_root);
            return parsed;
        }
        let store = Self::default_for_project(project_root);
        let _ = store.save(project_root);
        store
    }

    pub fn save(&self, project_root: &Path) -> Result<(), String> {
        let _ = crate::studio::project_state::ProjectWorkspaceState::ensure_project_dir(project_root)?;
        let path = Self::config_file_path(project_root);
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed serializing run configs: {e}"))?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json).map_err(|e| format!("Failed writing {}: {e}", tmp.display()))?;
        fs::rename(&tmp, &path)
            .map_err(|e| format!("Failed renaming {} to {}: {e}", tmp.display(), path.display()))
    }

    pub fn active_config(&self) -> Option<&RunConfig> {
        self.active_id
            .as_deref()
            .and_then(|id| self.find(id))
            .or_else(|| self.configs.first())
    }

    pub fn set_active(&mut self, id: &str) -> bool {
        if let Some(cfg) = self.find(id) {
            self.active_id = Some(cfg.id.clone());
            true
        } else {
            false
        }
    }

    pub fn upsert(&mut self, cfg: RunConfig) {
        if let Some(existing) = self.configs.iter_mut().find(|c| c.id == cfg.id) {
            *existing = cfg;
        } else {
            let id = cfg.id.clone();
            self.configs.push(cfg);
            if self.active_id.is_none() {
                self.active_id = Some(id);
            }
        }
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.configs.len();
        self.configs.retain(|c| c.id != id);
        let removed = self.configs.len() != before;
        if removed && self.active_id.as_deref() == Some(id) {
            self.active_id = self.configs.first().map(|c| c.id.clone());
        }
        removed
    }

    pub fn merge_discovered_go_configs(&mut self, project_root: &Path) -> bool {
        let mut candidates = Vec::new();
        if project_root.join("go.mod").is_file() && project_root.join("main.go").is_file() {
            candidates.push(("root".to_string(), project_root.to_path_buf()));
        }
        for parent_name in ["examples", "cmd"] {
            let dir = project_root.join(parent_name);
            if let Ok(entries) = fs::read_dir(&dir) {
                let mut subdirs: Vec<std::path::PathBuf> = entries
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.is_dir() && p.join("main.go").is_file())
                    .collect();
                subdirs.sort();
                for sub in subdirs {
                    let has_mod = sub.join("go.mod").is_file() || project_root.join("go.mod").is_file();
                    if has_mod {
                        let name = sub
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("app");
                        candidates.push((format!("{parent_name}/{name}"), sub));
                    }
                }
            }
        }

        let mut changed = false;
        for (rel, dir) in candidates {
            let slug: String = rel
                .to_ascii_lowercase()
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect();
            let slug = slug.trim_matches('-');
            let debug_id = format!("go-debug-{slug}");
            let run_id = format!("go-run-{slug}");
            let dir_str = dir.to_string_lossy().into_owned();
            let main_go_str = dir.join("main.go").to_string_lossy().into_owned();

            if self.find(&debug_id).is_none() {
                self.configs.push(RunConfig {
                    id: debug_id,
                    name: format!("Debug Go ({rel})"),
                    before_launch: Vec::new(),
                    kind: RunConfigKind::Debug {
                        binary: main_go_str,
                        args: Vec::new(),
                        cwd: Some(dir_str.clone()),
                        stop_on_entry: false,
                    },
                });
                changed = true;
            }
            if self.find(&run_id).is_none() {
                self.configs.push(RunConfig {
                    id: run_id,
                    name: format!("Run Go ({rel})"),
                    before_launch: Vec::new(),
                    kind: RunConfigKind::Shell {
                        program: "go".into(),
                        args: vec!["run".into(), ".".into()],
                        cwd: Some(dir_str),
                        env: BTreeMap::new(),
                    },
                });
                changed = true;
            }
        }
        changed
    }

    pub fn find(&self, id_or_name: &str) -> Option<&RunConfig> {
        self.configs
            .iter()
            .find(|c| c.id == id_or_name || c.name.eq_ignore_ascii_case(id_or_name))
    }

    pub fn resolve_execution_plan(&self, id_or_name: &str) -> Result<Vec<RunConfig>, String> {
        let mut out = Vec::new();
        let mut visiting = HashSet::new();
        self.resolve_recursive(id_or_name, &mut visiting, &mut out)?;
        Ok(out)
    }

    fn resolve_recursive(
        &self,
        id_or_name: &str,
        visiting: &mut HashSet<String>,
        out: &mut Vec<RunConfig>,
    ) -> Result<(), String> {
        let cfg = self
            .find(id_or_name)
            .ok_or_else(|| format!("Unknown run configuration '{id_or_name}'"))?;
        if !visiting.insert(cfg.id.clone()) {
            return Err(format!(
                "Cycle detected in compound run configuration '{}'",
                cfg.id
            ));
        }
        for pre_id in &cfg.before_launch {
            self.resolve_recursive(pre_id, visiting, out)?;
        }
        match &cfg.kind {
            RunConfigKind::Compound { configs, .. } => {
                for child_id in configs {
                    self.resolve_recursive(child_id, visiting, out)?;
                }
            }
            RunConfigKind::Shell { .. }
            | RunConfigKind::Debug { .. }
            | RunConfigKind::DebugPlugin { .. } => {
                out.push(cfg.clone());
            }
        }
        visiting.remove(&cfg.id);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_roundtrip_and_compound_resolution() {
        let store = RunConfigStore::default_for_project(Path::new("/tmp/proj"));
        let json = serde_json::to_string_pretty(&store).unwrap();
        let decoded: RunConfigStore = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, store);

        let plan = decoded.resolve_execution_plan("verify-workspace").unwrap();
        let ids: Vec<&str> = plan.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, vec!["tul-lint", "cargo-check"]);
    }

    #[test]
    fn compound_cycle_detection_returns_error() {
        let store = RunConfigStore {
            active_id: Some("a".into()),
            configs: vec![
                RunConfig {
                    id: "a".into(),
                    name: "A".into(),
                    before_launch: Vec::new(),
                    kind: RunConfigKind::Compound {
                        configs: vec!["b".into()],
                        parallel: false,
                    },
                },
                RunConfig {
                    id: "b".into(),
                    name: "B".into(),
                    before_launch: Vec::new(),
                    kind: RunConfigKind::Compound {
                        configs: vec!["a".into()],
                        parallel: false,
                    },
                },
            ],
        };
        let err = store.resolve_execution_plan("a").unwrap_err();
        assert!(err.contains("Cycle detected"));
    }

    #[test]
    fn before_launch_crud_and_persistence_roundtrip() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("tul-run-cfg-test-{unique}"));
        fs::create_dir_all(&root).unwrap();

        let mut store = RunConfigStore::load_or_default(&root);
        assert!(RunConfigStore::config_file_path(&root).is_file());
        assert_eq!(store.active_id.as_deref(), Some("verify-workspace"));

        store.upsert(RunConfig {
            id: "build-first".into(),
            name: "Build First".into(),
            before_launch: Vec::new(),
            kind: RunConfigKind::Shell {
                program: "cargo".into(),
                args: vec!["build".into()],
                cwd: None,
                env: BTreeMap::new(),
            },
        });
        store.upsert(RunConfig {
            id: "run-app".into(),
            name: "Run App".into(),
            before_launch: vec!["build-first".into()],
            kind: RunConfigKind::Debug {
                binary: "/tmp/app".into(),
                args: vec![],
                cwd: None,
                stop_on_entry: false,
            },
        });
        assert!(store.set_active("run-app"));
        store.save(&root).unwrap();

        let reloaded = RunConfigStore::load_or_default(&root);
        assert_eq!(reloaded.active_id.as_deref(), Some("run-app"));
        let plan = reloaded.resolve_execution_plan("run-app").unwrap();
        let ids: Vec<&str> = plan.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, vec!["build-first", "run-app"]);

        let mut mutated = reloaded;
        assert!(mutated.remove("run-app"));
        assert_ne!(mutated.active_id.as_deref(), Some("run-app"));

        let _ = fs::remove_dir_all(&root);
    }
}
