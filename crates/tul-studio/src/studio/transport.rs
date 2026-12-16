use std::path::{Path, PathBuf};
use std::process::Command;

pub trait WorkspaceFs: Send + Sync {
    fn read_to_string(&self, path: &Path) -> Result<String, String>;
    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), String>;
    fn exists(&self, path: &Path) -> bool;
    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, String>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct LocalWorkspaceFs;

impl WorkspaceFs for LocalWorkspaceFs {
    fn read_to_string(&self, path: &Path) -> Result<String, String> {
        std::fs::read_to_string(path).map_err(|e| e.to_string())
    }

    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), String> {
        std::fs::write(path, contents).map_err(|e| e.to_string())
    }

    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, String> {
        let entries = std::fs::read_dir(path).map_err(|e| e.to_string())?;
        Ok(entries.flatten().map(|e| e.path()).collect())
    }
}

pub trait ProcessTransport: Send + Sync {
    fn run_output(&self, program: &str, args: &[&str], cwd: &Path) -> Result<String, String>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct LocalProcessTransport;

impl ProcessTransport for LocalProcessTransport {
    fn run_output(&self, program: &str, args: &[&str], cwd: &Path) -> Result<String, String> {
        let out = Command::new(program)
            .args(args)
            .current_dir(cwd)
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).into_owned());
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_workspace_fs_and_process_transport_work() {
        let fs = LocalWorkspaceFs;
        assert!(fs.exists(Path::new("Cargo.toml")));
        let proc = LocalProcessTransport;
        let out = proc
            .run_output("echo", &["tul-transport-ok"], Path::new("."))
            .unwrap();
        assert_eq!(out.trim(), "tul-transport-ok");
    }
}
