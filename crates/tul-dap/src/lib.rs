pub mod cargo_targets;
pub mod dap;
pub mod replay;
pub mod session;

use std::path::PathBuf;

use serde::Serialize;

pub use cargo_targets::{
    build_cargo_target, discover_cargo_targets, parse_cargo_artifact_executable,
};
pub use dap::{discover_lldb_dap, DapTraceEntry};
pub use replay::{
    format_ndjson_trace, parse_ndjson_trace, replay_frames_with_fault, FaultMode, ReplayReport,
    TraceFrame,
};
pub use session::DebugSession;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum DebugTargetKind {
    Bin,
    Example,
    Test,
}

impl DebugTargetKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Bin => "bin",
            Self::Example => "example",
            Self::Test => "test",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CargoDebugTarget {
    pub package: String,
    pub name: String,
    pub kind: DebugTargetKind,
    pub src_path: PathBuf,
}

impl CargoDebugTarget {
    pub fn display_label(&self) -> String {
        format!("{} ({}: {})", self.name, self.kind.label(), self.package)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Breakpoint {
    pub id: u64,
    pub path: PathBuf,
    /// 1-based source line number.
    pub line: u32,
    pub enabled: bool,
    pub condition: Option<String>,
    pub verified: bool,
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum DebugSessionStatus {
    Idle,
    Building(String),
    Running,
    Paused { reason: String, thread_id: i64 },
    Terminated(Option<i64>),
    Error(String),
}

impl DebugSessionStatus {
    pub fn is_active(&self) -> bool {
        matches!(
            self,
            Self::Building(_) | Self::Running | Self::Paused { .. }
        )
    }

    pub fn is_paused(&self) -> bool {
        matches!(self, Self::Paused { .. })
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct DebugThread {
    pub id: i64,
    pub name: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct DebugStackFrame {
    pub id: i64,
    pub name: String,
    pub source_path: Option<PathBuf>,
    pub source_name: Option<String>,
    pub line: u32,
    pub column: u32,
    pub is_library: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct DebugScope {
    pub name: String,
    pub variables_reference: i64,
    pub variables: Vec<DebugVariable>,
}

#[derive(Clone, Debug, Serialize)]
pub struct DebugVariable {
    pub name: String,
    pub value: String,
    pub ty: Option<String>,
    pub variables_reference: i64,
    pub evaluate_name: Option<String>,
    pub expanded: bool,
    pub children: Vec<DebugVariable>,
    pub children_loaded: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct WatchItem {
    pub expression: String,
    pub value: String,
    pub ty: Option<String>,
    pub variables_reference: i64,
    pub expanded: bool,
    pub children: Vec<DebugVariable>,
    pub children_loaded: bool,
    pub is_error: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum DebugConsoleCategory {
    Stdout,
    Stderr,
    Console,
    Command,
    Error,
}

#[derive(Clone, Debug, Serialize)]
pub struct DebugConsoleLine {
    pub category: DebugConsoleCategory,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum DebugSubTab {
    Debugger,
    Console,
    Breakpoints,
    Plugin,
}

#[derive(Clone, Debug)]
pub enum DebugEvent {
    Stopped {
        thread_id: i64,
        reason: String,
    },
    Continued {
        thread_id: i64,
    },
    Output {
        category: DebugConsoleCategory,
        text: String,
    },
    BreakpointVerified {
        path: Option<PathBuf>,
        line: Option<u32>,
        verified: bool,
        message: Option<String>,
    },
    Exited {
        exit_code: Option<i64>,
    },
    Terminated,
}
