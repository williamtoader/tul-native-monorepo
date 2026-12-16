use std::collections::HashMap;
use std::io::{Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const MAX_OUTPUT_BUF_BYTES: usize = 4 * 1024 * 1024;

pub enum ToolPoll {
    Data(Vec<u8>),
    Pending,
    Eof,
}

struct RunningTool {
    child: Child,
    stdin: Option<ChildStdin>,
    output: Arc<Mutex<Vec<u8>>>,
    eof_stdout: Arc<AtomicBool>,
    eof_stderr: Arc<AtomicBool>,
}

#[derive(Default)]
pub struct ToolProcessManager {
    next_handle: i32,
    procs: HashMap<i32, RunningTool>,
}

fn resolve_tool_binary(program: &str) -> std::path::PathBuf {
    let p = std::path::Path::new(program);
    if p.components().count() > 1 {
        return p.to_path_buf();
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let cand = dir.join(program);
            if cand.is_file() {
                return cand;
            }
        }
    }
    let mut extra_dirs = Vec::new();
    if let Ok(home) = std::env::var("HOME") {
        extra_dirs.push(std::path::PathBuf::from(&home).join("go/bin"));
        extra_dirs.push(std::path::PathBuf::from(&home).join(".cargo/bin"));
    }
    extra_dirs.push(std::path::PathBuf::from("/opt/homebrew/bin"));
    extra_dirs.push(std::path::PathBuf::from("/usr/local/go/bin"));
    for dir in extra_dirs {
        let cand = dir.join(program);
        if cand.is_file() {
            return cand;
        }
    }
    p.to_path_buf()
}

impl ToolProcessManager {
    pub fn spawn(
        &mut self,
        program: &str,
        args: &[String],
        cwd: Option<&str>,
    ) -> Result<i32, String> {
        let resolved = resolve_tool_binary(program);
        let mut cmd = Command::new(&resolved);
        cmd.args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if program == "git" {
            cmd.env("GIT_TERMINAL_PROMPT", "0");
        }
        if let Some(dir) = cwd
            && !dir.is_empty()
        {
            cmd.current_dir(dir);
        }

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed to spawn {program}: {e}"))?;
        let stdin = child.stdin.take();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let output = Arc::new(Mutex::new(Vec::<u8>::new()));
        let eof_stdout = Arc::new(AtomicBool::new(false));
        let eof_stderr = Arc::new(AtomicBool::new(false));

        if let Some(mut out) = stdout {
            let buf_ref = Arc::clone(&output);
            let eof_ref = Arc::clone(&eof_stdout);
            std::thread::Builder::new()
                .name(format!("tul-plugin-tool-stdout-{program}"))
                .spawn(move || {
                    let mut tmp = [0u8; 4096];
                    while let Ok(n) = out.read(&mut tmp) {
                        if n == 0 {
                            break;
                        }
                        let mut guard = buf_ref.lock().unwrap_or_else(|e| e.into_inner());
                        if guard.len() + n <= MAX_OUTPUT_BUF_BYTES {
                            guard.extend_from_slice(&tmp[..n]);
                        }
                    }
                    eof_ref.store(true, Ordering::Release);
                })
                .ok();
        } else {
            eof_stdout.store(true, Ordering::Release);
        }

        if let Some(mut err) = stderr {
            let buf_ref = Arc::clone(&output);
            let eof_ref = Arc::clone(&eof_stderr);
            std::thread::Builder::new()
                .name(format!("tul-plugin-tool-stderr-{program}"))
                .spawn(move || {
                    let mut tmp = [0u8; 4096];
                    while let Ok(n) = err.read(&mut tmp) {
                        if n == 0 {
                            break;
                        }
                        let mut guard = buf_ref.lock().unwrap_or_else(|e| e.into_inner());
                        if guard.len() + n <= MAX_OUTPUT_BUF_BYTES {
                            guard.extend_from_slice(&tmp[..n]);
                        }
                    }
                    eof_ref.store(true, Ordering::Release);
                })
                .ok();
        } else {
            eof_stderr.store(true, Ordering::Release);
        }

        self.next_handle += 1;
        let handle = self.next_handle;
        self.procs.insert(
            handle,
            RunningTool {
                child,
                stdin,
                output,
                eof_stdout,
                eof_stderr,
            },
        );
        Ok(handle)
    }

    pub fn write_stdin(&mut self, handle: i32, bytes: &[u8]) -> Result<usize, String> {
        let proc = self
            .procs
            .get_mut(&handle)
            .ok_or_else(|| format!("Unknown tool handle {handle}"))?;
        let stdin = proc
            .stdin
            .as_mut()
            .ok_or_else(|| format!("Tool handle {handle} stdin closed"))?;
        stdin
            .write_all(bytes)
            .map_err(|e| format!("Failed writing tool stdin: {e}"))?;
        let _ = stdin.flush();
        Ok(bytes.len())
    }

    pub fn poll_read(&mut self, handle: i32, max_bytes: usize) -> Result<ToolPoll, String> {
        let proc = self
            .procs
            .get_mut(&handle)
            .ok_or_else(|| format!("Unknown tool handle {handle}"))?;
        let data = {
            let mut guard = proc.output.lock().unwrap_or_else(|e| e.into_inner());
            let take_len = guard.len().min(max_bytes.max(1));
            if take_len == 0 {
                Vec::new()
            } else if take_len == guard.len() {
                std::mem::take(&mut *guard)
            } else {
                guard.drain(..take_len).collect()
            }
        };
        if !data.is_empty() {
            return Ok(ToolPoll::Data(data));
        }
        let exited = matches!(proc.child.try_wait(), Ok(Some(_)));
        if exited
            && proc.eof_stdout.load(Ordering::Acquire)
            && proc.eof_stderr.load(Ordering::Acquire)
        {
            if let Some(mut p) = self.procs.remove(&handle) {
                let _ = p.child.wait();
            }
            return Ok(ToolPoll::Eof);
        }
        Ok(ToolPoll::Pending)
    }

    pub fn kill(&mut self, handle: i32) -> Result<(), String> {
        let mut proc = self
            .procs
            .remove(&handle)
            .ok_or_else(|| format!("Unknown tool handle {handle}"))?;
        drop(proc.stdin.take());
        let _ = proc.child.kill();
        let _ = proc.child.wait();
        Ok(())
    }

    pub fn active_count(&self) -> usize {
        self.procs.len()
    }
}

impl Drop for ToolProcessManager {
    fn drop(&mut self) {
        let handles: Vec<i32> = self.procs.keys().copied().collect();
        for h in handles {
            let _ = self.kill(h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poll_read_chunks_large_output_without_dropping() {
        let mut mgr = ToolProcessManager::default();
        let handle = mgr
            .spawn(
                "python3",
                &["-c".into(), "print('x' * 20000, end='')".into()],
                None,
            )
            .expect("spawn python3");

        let mut collected = Vec::new();
        for _ in 0..200 {
            match mgr.poll_read(handle, 4096).expect("poll_read") {
                ToolPoll::Data(chunk) => {
                    assert!(chunk.len() <= 4096, "chunk exceeded max_bytes: {}", chunk.len());
                    collected.extend_from_slice(&chunk);
                }
                ToolPoll::Pending => std::thread::sleep(std::time::Duration::from_millis(10)),
                ToolPoll::Eof => break,
            }
        }
        assert_eq!(collected.len(), 20000);
        assert!(collected.iter().all(|&b| b == b'x'));
    }
}
