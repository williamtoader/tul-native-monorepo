use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{GoToDefinition, ShowCompletions, ShowHover};
use gpui_kit::{
    actions, Action, App, Global, KeyBinding, KeyBindingContextPredicate, Keystroke, Modifiers,
    OperatingSystem,
};

use crate::studio::lsp::completions::fuzzy_score;
use crate::studio::menus::build_studio_menus_with_context;
use crate::studio::settings::StudioSettings;

actions!(
    tul_studio,
    [
        OpenCommandPalette,
        OpenSettings,
        QuitApp,
        SelectTargetApp,
        OpenProjectFolder,
        NewFile,
        SaveActiveFile,
        SaveAllFiles,
        RevertActiveFile,
        ShowLocalHistory,
        FocusReferencesPanel,
        FocusLocalHistoryPanel,
        ReopenClosedTab,
        CloseActiveTab,
        CloseAllTabs,
        RevealActiveFileInFinder,
        OpenSuiteFolder,
        ReloadSuiteFolder,
        OpenFindInFile,
        OpenReplaceInFile,
        FindInWorkspace,
        ReplaceInWorkspace,
        GoToLine,
        ToggleLineComment,
        DuplicateLineOrSelection,
        FormatDocument,
        FindReferences,
        RenameSymbol,
        ShowCodeActions,
        ToggleEditorSoftWrap,
        FoldAllEditor,
        UnfoldAllEditor,
        ToggleMarkdownPreview,
        ToggleMarkdownSplitPreview,
        ResetWorkspaceLayout,
        FocusLauncherPanel,
        FocusProjectFilesPanel,
        FocusSearchReplacePanel,
        FocusPreviewPanel,
        FocusScriptEditorPanel,
        FocusCodegenPanel,
        FocusTracePanel,
        FocusPerfPanel,
        FocusConsolePanel,
        FocusDebuggerPanel,
        FocusInspectorPanel,
        FocusStateInspectorPanel,
        FocusTerminalPanel,
        FocusWelcomePanel,
        ToggleDocumentOutline,
        ToggleLeftDock,
        ToggleBottomDock,
        ToggleRightDock,
        ToggleMaximizeActiveStack,
        EditorZoomIn,
        EditorZoomOut,
        EditorZoomReset,
        CycleTheme,
        SetThemeOrbit,
        SetThemeExecutive,
        SetThemeNordic,
        SetThemeCyber,
        SetThemeLight,
        SetThemeRetro,
        LaunchSandbox,
        LaunchWithDebugger,
        RestartSandbox,
        StopSandbox,
        CaptureSnapshot,
        ToggleLivePreview,
        TogglePickLocator,
        ToggleRecordMode,
        TogglePaintFlashing,
        RunActiveScript,
        RunAllSuiteScripts,
        DebugStart,
        DebugResume,
        DebugPause,
        DebugStepOver,
        DebugStepInto,
        DebugStepOut,
        DebugStop,
        DebugToggleMuteBreakpoints,
        DebugToggleStopOnEntry,
        DebugClearAllBreakpoints,
        RunActiveConfig,
        DebugActiveContext,
        StopActiveProcess,
        EditRunConfigs,
        NewTerminalShell,
        ReloadAllPlugins,
        OpenPluginManager,
        WindowMinimize,
        WindowZoom,
        PopoutActiveStack,
        MergeAllProjectWindows,
        NextProjectTab,
        PrevProjectTab,
        CloseCurrentWindow,
        ShowKeyboardShortcuts,
        ShowWorkspaceDiagnostics,
        RunPerfBenchmark,
        ToggleLiveProfiling,
        ExportPerfMarkdown,
        ExportPerfJson,
    ]
);

#[derive(Clone, PartialEq, Debug)]
pub struct TriggerPluginMenuItem {
    pub plugin_id: String,
    pub command: String,
}

impl Action for TriggerPluginMenuItem {
    fn boxed_clone(&self) -> Box<dyn Action> {
        Box::new(self.clone())
    }

    fn partial_eq(&self, action: &dyn Action) -> bool {
        action
            .as_any()
            .downcast_ref::<Self>()
            .is_some_and(|other| other == self)
    }

    fn name(&self) -> &'static str {
        "tul_studio::TriggerPluginMenuItem"
    }

    fn name_for_type() -> &'static str {
        "tul_studio::TriggerPluginMenuItem"
    }

    fn build(_: serde_json::Value) -> anyhow::Result<Box<dyn Action>> {
        Err(anyhow::anyhow!(
            "TriggerPluginMenuItem requires plugin_id and command parameters"
        ))
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct OpenRecentProject {
    pub path: PathBuf,
}

impl Action for OpenRecentProject {
    fn boxed_clone(&self) -> Box<dyn Action> {
        Box::new(self.clone())
    }

    fn partial_eq(&self, action: &dyn Action) -> bool {
        action
            .as_any()
            .downcast_ref::<Self>()
            .is_some_and(|other| other == self)
    }

    fn name(&self) -> &'static str {
        "tul_studio::OpenRecentProject"
    }

    fn name_for_type() -> &'static str {
        "tul_studio::OpenRecentProject"
    }

    fn build(_: serde_json::Value) -> anyhow::Result<Box<dyn Action>> {
        Err(anyhow::anyhow!("OpenRecentProject requires path"))
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct OpenRecentFile {
    pub path: PathBuf,
}

impl Action for OpenRecentFile {
    fn boxed_clone(&self) -> Box<dyn Action> {
        Box::new(self.clone())
    }

    fn partial_eq(&self, action: &dyn Action) -> bool {
        action
            .as_any()
            .downcast_ref::<Self>()
            .is_some_and(|other| other == self)
    }

    fn name(&self) -> &'static str {
        "tul_studio::OpenRecentFile"
    }

    fn name_for_type() -> &'static str {
        "tul_studio::OpenRecentFile"
    }

    fn build(_: serde_json::Value) -> anyhow::Result<Box<dyn Action>> {
        Err(anyhow::anyhow!("OpenRecentFile requires path"))
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct FocusPluginPanel {
    pub plugin_id: String,
    pub panel_id: String,
    pub title: String,
}

impl Action for FocusPluginPanel {
    fn boxed_clone(&self) -> Box<dyn Action> {
        Box::new(self.clone())
    }

    fn partial_eq(&self, action: &dyn Action) -> bool {
        action
            .as_any()
            .downcast_ref::<Self>()
            .is_some_and(|other| other == self)
    }

    fn name(&self) -> &'static str {
        "tul_studio::FocusPluginPanel"
    }

    fn name_for_type() -> &'static str {
        "tul_studio::FocusPluginPanel"
    }

    fn build(_: serde_json::Value) -> anyhow::Result<Box<dyn Action>> {
        Err(anyhow::anyhow!("FocusPluginPanel requires plugin panel fields"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommandCategory {
    General,
    File,
    Edit,
    View,
    Panels,
    Theme,
    Sandbox,
    Test,
    Debug,
    Run,
    Tools,
    Window,
    Help,
    Performance,
}

impl CommandCategory {
    pub fn label(self) -> &'static str {
        match self {
            Self::General => "Studio",
            Self::File => "File",
            Self::Edit => "Edit",
            Self::View => "View",
            Self::Panels => "Panel",
            Self::Theme => "Theme",
            Self::Sandbox => "Sandbox",
            Self::Test => "Test",
            Self::Debug => "Debug",
            Self::Run => "Run",
            Self::Tools => "Tools",
            Self::Window => "Window",
            Self::Help => "Help",
            Self::Performance => "Perf",
        }
    }

    pub fn icon(self) -> IconName {
        match self {
            Self::General => IconName::Command,
            Self::File => IconName::FolderOpen,
            Self::Edit => IconName::Code,
            Self::View => IconName::LayoutDashboard,
            Self::Panels => IconName::PanelLeft,
            Self::Theme => IconName::Palette,
            Self::Sandbox => IconName::Play,
            Self::Test => IconName::Check,
            Self::Debug => IconName::Bug,
            Self::Run => IconName::Play,
            Self::Tools => IconName::Blocks,
            Self::Window => IconName::LayoutDashboard,
            Self::Help => IconName::Info,
            Self::Performance => IconName::Gauge,
        }
    }
}

pub struct CommandSpec {
    pub id: &'static str,
    pub title: &'static str,
    pub category: CommandCategory,
    pub keywords: &'static [&'static str],
    pub default_shortcut: Option<&'static str>,
    pub key_context: Option<&'static str>,
    pub make_action: fn() -> Box<dyn Action>,
}

const EDITOR_CTX: &str = "Input && mode == editor";

pub(crate) const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "studio.command_palette",
        title: "Open Command Palette",
        category: CommandCategory::General,
        keywords: &["palette", "commands", "search", "actions"],
        default_shortcut: Some("secondary-shift-p"),
        key_context: None,
        make_action: || Box::new(OpenCommandPalette),
    },
    CommandSpec {
        id: "studio.open_settings",
        title: "Open Settings",
        category: CommandCategory::General,
        keywords: &["settings", "preferences", "config", "options", "keybindings", "theme"],
        default_shortcut: Some("secondary-,"),
        key_context: None,
        make_action: || Box::new(OpenSettings),
    },
    CommandSpec {
        id: "studio.quit",
        title: "Quit TulStudio",
        category: CommandCategory::General,
        keywords: &["exit", "close", "quit"],
        default_shortcut: Some("secondary-q"),
        key_context: None,
        make_action: || Box::new(QuitApp),
    },
    CommandSpec {
        id: "file.open_project",
        title: "Open Project Folder…",
        category: CommandCategory::File,
        keywords: &["workspace", "directory", "folder", "project"],
        default_shortcut: Some("secondary-alt-o"),
        key_context: None,
        make_action: || Box::new(OpenProjectFolder),
    },
    CommandSpec {
        id: "file.save",
        title: "Save Active File",
        category: CommandCategory::File,
        keywords: &["write", "disk", "save"],
        default_shortcut: Some("secondary-s"),
        key_context: None,
        make_action: || Box::new(SaveActiveFile),
    },
    CommandSpec {
        id: "file.local_history",
        title: "Show Local History…",
        category: CommandCategory::File,
        keywords: &["undo", "history", "snapshot", "restore", "diff"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(ShowLocalHistory),
    },
    CommandSpec {
        id: "panel.references",
        title: "Focus Panel: References",
        category: CommandCategory::Panels,
        keywords: &["references", "usages", "lsp", "tree"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(FocusReferencesPanel),
    },
    CommandSpec {
        id: "panel.local_history",
        title: "Focus Panel: Local History",
        category: CommandCategory::Panels,
        keywords: &["history", "snapshot", "undo", "restore"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(FocusLocalHistoryPanel),
    },
    CommandSpec {
        id: "file.close_tab",
        title: "Close Active Tab",
        category: CommandCategory::File,
        keywords: &["close", "tab", "editor"],
        default_shortcut: Some("secondary-w"),
        key_context: None,
        make_action: || Box::new(CloseActiveTab),
    },
    CommandSpec {
        id: "file.select_target",
        title: "Select Target App…",
        category: CommandCategory::File,
        keywords: &["binary", "executable", "app", "sandbox"],
        default_shortcut: Some("secondary-o"),
        key_context: None,
        make_action: || Box::new(SelectTargetApp),
    },
    CommandSpec {
        id: "file.open_suite",
        title: "Open Test Suite Folder…",
        category: CommandCategory::File,
        keywords: &["e2e", "tests", "folder", "suite"],
        default_shortcut: Some("secondary-shift-o"),
        key_context: None,
        make_action: || Box::new(OpenSuiteFolder),
    },
    CommandSpec {
        id: "file.reload_suite",
        title: "Reload Test Suite Folder",
        category: CommandCategory::File,
        keywords: &["refresh", "reload", "suite"],
        default_shortcut: Some("secondary-shift-r"),
        key_context: None,
        make_action: || Box::new(ReloadSuiteFolder),
    },
    CommandSpec {
        id: "editor.trigger_completions",
        title: "Trigger Code Completions",
        category: CommandCategory::Edit,
        keywords: &["autocomplete", "intellisense", "suggest", "lsp", "completion"],
        default_shortcut: Some("ctrl-space"),
        key_context: Some(EDITOR_CTX),
        make_action: || Box::new(ShowCompletions),
    },
    CommandSpec {
        id: "editor.go_to_definition",
        title: "Go to Definition",
        category: CommandCategory::Edit,
        keywords: &["jump", "symbol", "lsp", "definition"],
        default_shortcut: Some("f12"),
        key_context: Some(EDITOR_CTX),
        make_action: || Box::new(GoToDefinition),
    },
    CommandSpec {
        id: "editor.show_hover",
        title: "Show Hover Documentation",
        category: CommandCategory::Edit,
        keywords: &["docs", "type", "tooltip", "lsp", "hover"],
        default_shortcut: Some("secondary-k secondary-i"),
        key_context: Some(EDITOR_CTX),
        make_action: || Box::new(ShowHover),
    },
    CommandSpec {
        id: "editor.find",
        title: "Find in Active Editor",
        category: CommandCategory::Edit,
        keywords: &["search", "text", "find"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(OpenFindInFile),
    },
    CommandSpec {
        id: "editor.replace",
        title: "Find and Replace in Active Editor",
        category: CommandCategory::Edit,
        keywords: &["substitute", "replace", "search"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(OpenReplaceInFile),
    },
    CommandSpec {
        id: "editor.toggle_soft_wrap",
        title: "Toggle Soft Wrap",
        category: CommandCategory::Edit,
        keywords: &["word wrap", "line wrap", "editor"],
        default_shortcut: Some("alt-z"),
        key_context: None,
        make_action: || Box::new(ToggleEditorSoftWrap),
    },
    CommandSpec {
        id: "editor.fold_all",
        title: "Fold All Regions",
        category: CommandCategory::Edit,
        keywords: &["collapse", "fold", "code"],
        default_shortcut: Some("secondary-alt-["),
        key_context: None,
        make_action: || Box::new(FoldAllEditor),
    },
    CommandSpec {
        id: "editor.unfold_all",
        title: "Unfold All Regions",
        category: CommandCategory::Edit,
        keywords: &["expand", "unfold", "code"],
        default_shortcut: Some("secondary-alt-]"),
        key_context: None,
        make_action: || Box::new(UnfoldAllEditor),
    },
    CommandSpec {
        id: "view.reset_layout",
        title: "Reset Workspace Layout",
        category: CommandCategory::View,
        keywords: &["docks", "tabs", "default", "restore", "layout"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(ResetWorkspaceLayout),
    },
    CommandSpec {
        id: "markdown.toggle_preview",
        title: "Toggle Markdown Preview",
        category: CommandCategory::View,
        keywords: &["markdown", "preview", "md", "render"],
        default_shortcut: Some("secondary-shift-v"),
        key_context: None,
        make_action: || Box::new(ToggleMarkdownPreview),
    },
    CommandSpec {
        id: "markdown.toggle_split_preview",
        title: "Toggle Markdown Split Preview",
        category: CommandCategory::View,
        keywords: &["markdown", "split", "preview", "side by side", "md"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(ToggleMarkdownSplitPreview),
    },
    CommandSpec {
        id: "panel.project_files",
        title: "Focus Panel: Project Files",
        category: CommandCategory::Panels,
        keywords: &["explorer", "tree", "sidebar", "files"],
        default_shortcut: Some("secondary-1"),
        key_context: None,
        make_action: || Box::new(FocusProjectFilesPanel),
    },
    CommandSpec {
        id: "panel.search_replace",
        title: "Workspace Find & Replace",
        category: CommandCategory::Panels,
        keywords: &["search", "find", "replace", "workspace", "grep"],
        default_shortcut: Some("secondary-shift-h"),
        key_context: None,
        make_action: || Box::new(FocusSearchReplacePanel),
    },
    CommandSpec {
        id: "panel.preview",
        title: "Focus Panel: Live Preview",
        category: CommandCategory::Panels,
        keywords: &["screenshot", "viewport", "canvas", "preview"],
        default_shortcut: Some("secondary-2"),
        key_context: None,
        make_action: || Box::new(FocusPreviewPanel),
    },
    CommandSpec {
        id: "panel.script_editor",
        title: "Focus Panel: Test Script",
        category: CommandCategory::Panels,
        keywords: &["typescript", "json", "e2e", "script"],
        default_shortcut: Some("secondary-3"),
        key_context: None,
        make_action: || Box::new(FocusScriptEditorPanel),
    },
    CommandSpec {
        id: "panel.debugger",
        title: "Focus Panel: Debugger",
        category: CommandCategory::Panels,
        keywords: &["lldb", "dap", "breakpoints", "variables"],
        default_shortcut: Some("secondary-4"),
        key_context: None,
        make_action: || Box::new(FocusDebuggerPanel),
    },
    CommandSpec {
        id: "panel.console",
        title: "Focus Panel: Console & REPL",
        category: CommandCategory::Panels,
        keywords: &["logs", "terminal", "repl", "js"],
        default_shortcut: Some("secondary-5"),
        key_context: None,
        make_action: || Box::new(FocusConsolePanel),
    },
    CommandSpec {
        id: "panel.inspector",
        title: "Focus Panel: UI Inspector",
        category: CommandCategory::Panels,
        keywords: &["dom", "elements", "locator", "tree"],
        default_shortcut: Some("secondary-6"),
        key_context: None,
        make_action: || Box::new(FocusInspectorPanel),
    },
    CommandSpec {
        id: "panel.launcher",
        title: "Focus Panel: Sandbox Launcher",
        category: CommandCategory::Panels,
        keywords: &["target", "viewport", "launcher"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(FocusLauncherPanel),
    },
    CommandSpec {
        id: "panel.codegen",
        title: "Focus Panel: Rust Codegen",
        category: CommandCategory::Panels,
        keywords: &["generate", "rust test", "codegen"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(FocusCodegenPanel),
    },
    CommandSpec {
        id: "panel.trace",
        title: "Focus Panel: Test Trace",
        category: CommandCategory::Panels,
        keywords: &["steps", "timeline", "trace"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(FocusTracePanel),
    },
    CommandSpec {
        id: "panel.perf",
        title: "Focus Panel: Performance Profiler",
        category: CommandCategory::Panels,
        keywords: &["benchmark", "latency", "cpu", "memory"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(FocusPerfPanel),
    },
    CommandSpec {
        id: "panel.state_inspector",
        title: "Focus Panel: App State & Focus",
        category: CommandCategory::Panels,
        keywords: &["state", "focus", "registered", "devtools"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(FocusStateInspectorPanel),
    },
    CommandSpec {
        id: "theme.cycle",
        title: "Cycle Color Theme",
        category: CommandCategory::Theme,
        keywords: &["appearance", "dark", "light", "palette", "color"],
        default_shortcut: Some("secondary-alt-t"),
        key_context: None,
        make_action: || Box::new(CycleTheme),
    },
    CommandSpec {
        id: "theme.orbit",
        title: "Theme: Orbit Workstation",
        category: CommandCategory::Theme,
        keywords: &["dark", "orbit", "theme"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(SetThemeOrbit),
    },
    CommandSpec {
        id: "theme.executive",
        title: "Theme: Executive Workstation",
        category: CommandCategory::Theme,
        keywords: &["dark", "executive", "theme"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(SetThemeExecutive),
    },
    CommandSpec {
        id: "theme.nordic",
        title: "Theme: Industrial Graphite",
        category: CommandCategory::Theme,
        keywords: &["dark", "nordic", "graphite", "theme"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(SetThemeNordic),
    },
    CommandSpec {
        id: "theme.cyber",
        title: "Theme: Phosphor Terminal",
        category: CommandCategory::Theme,
        keywords: &["dark", "cyber", "phosphor", "theme"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(SetThemeCyber),
    },
    CommandSpec {
        id: "theme.light",
        title: "Theme: Pro Light",
        category: CommandCategory::Theme,
        keywords: &["light", "day", "bright", "theme"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(SetThemeLight),
    },
    CommandSpec {
        id: "theme.retro",
        title: "Theme: 90's Workstation",
        category: CommandCategory::Theme,
        keywords: &["retro", "classic", "theme"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(SetThemeRetro),
    },
    CommandSpec {
        id: "sandbox.launch",
        title: "Launch Target Sandbox",
        category: CommandCategory::Sandbox,
        keywords: &["start", "run", "app", "sandbox"],
        default_shortcut: Some("secondary-l"),
        key_context: None,
        make_action: || Box::new(LaunchSandbox),
    },
    CommandSpec {
        id: "sandbox.launch_debug",
        title: "Launch Target with Debugger",
        category: CommandCategory::Sandbox,
        keywords: &["lldb", "attach", "debug", "launch"],
        default_shortcut: Some("secondary-shift-d"),
        key_context: None,
        make_action: || Box::new(LaunchWithDebugger),
    },
    CommandSpec {
        id: "sandbox.restart",
        title: "Restart Target Sandbox",
        category: CommandCategory::Sandbox,
        keywords: &["reload", "relaunch", "restart"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(RestartSandbox),
    },
    CommandSpec {
        id: "sandbox.stop",
        title: "Stop Target Sandbox",
        category: CommandCategory::Sandbox,
        keywords: &["kill", "terminate", "stop"],
        default_shortcut: Some("secondary-shift-x"),
        key_context: None,
        make_action: || Box::new(StopSandbox),
    },
    CommandSpec {
        id: "sandbox.snapshot",
        title: "Capture UI Snapshot & Screenshot",
        category: CommandCategory::Sandbox,
        keywords: &["refresh", "dom", "png", "capture"],
        default_shortcut: Some("secondary-shift-s"),
        key_context: None,
        make_action: || Box::new(CaptureSnapshot),
    },
    CommandSpec {
        id: "sandbox.toggle_live_preview",
        title: "Toggle Live Preview Streaming",
        category: CommandCategory::Sandbox,
        keywords: &["screenshot", "stream", "live", "preview"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(ToggleLivePreview),
    },
    CommandSpec {
        id: "sandbox.toggle_pick_locator",
        title: "Toggle Pick Locator Mode",
        category: CommandCategory::Sandbox,
        keywords: &["inspect", "element", "selector", "pick"],
        default_shortcut: Some("secondary-shift-c"),
        key_context: None,
        make_action: || Box::new(TogglePickLocator),
    },
    CommandSpec {
        id: "sandbox.toggle_record_mode",
        title: "Toggle Record Mode",
        category: CommandCategory::Sandbox,
        keywords: &["record", "steps", "capture"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(ToggleRecordMode),
    },
    CommandSpec {
        id: "sandbox.toggle_paint_flashing",
        title: "Toggle Paint Flashing",
        category: CommandCategory::Sandbox,
        keywords: &["repaint", "overlay", "debug", "paint"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(TogglePaintFlashing),
    },
    CommandSpec {
        id: "test.run_active",
        title: "Run Active Test Script",
        category: CommandCategory::Test,
        keywords: &["playwright", "e2e", "execute", "script"],
        default_shortcut: Some("secondary-r"),
        key_context: None,
        make_action: || Box::new(RunActiveScript),
    },
    CommandSpec {
        id: "test.run_suite",
        title: "Run Entire Test Suite",
        category: CommandCategory::Test,
        keywords: &["all", "suite", "e2e", "batch"],
        default_shortcut: Some("secondary-shift-e"),
        key_context: None,
        make_action: || Box::new(RunAllSuiteScripts),
    },
    CommandSpec {
        id: "debug.start",
        title: "Debug: Start / Rerun Target",
        category: CommandCategory::Debug,
        keywords: &["lldb", "dap", "cargo", "build"],
        default_shortcut: Some("f5"),
        key_context: None,
        make_action: || Box::new(DebugStart),
    },
    CommandSpec {
        id: "debug.resume",
        title: "Debug: Resume Program",
        category: CommandCategory::Debug,
        keywords: &["continue", "run", "breakpoint"],
        default_shortcut: Some("f9"),
        key_context: None,
        make_action: || Box::new(DebugResume),
    },
    CommandSpec {
        id: "debug.pause",
        title: "Debug: Pause Execution",
        category: CommandCategory::Debug,
        keywords: &["break", "interrupt", "pause"],
        default_shortcut: Some("f6"),
        key_context: None,
        make_action: || Box::new(DebugPause),
    },
    CommandSpec {
        id: "debug.step_over",
        title: "Debug: Step Over",
        category: CommandCategory::Debug,
        keywords: &["next", "line", "step"],
        default_shortcut: Some("f8"),
        key_context: None,
        make_action: || Box::new(DebugStepOver),
    },
    CommandSpec {
        id: "debug.step_into",
        title: "Debug: Step Into",
        category: CommandCategory::Debug,
        keywords: &["enter", "function", "step"],
        default_shortcut: Some("f7"),
        key_context: None,
        make_action: || Box::new(DebugStepInto),
    },
    CommandSpec {
        id: "debug.step_out",
        title: "Debug: Step Out",
        category: CommandCategory::Debug,
        keywords: &["finish", "return", "step"],
        default_shortcut: Some("shift-f8"),
        key_context: None,
        make_action: || Box::new(DebugStepOut),
    },
    CommandSpec {
        id: "debug.stop",
        title: "Debug: Stop Session",
        category: CommandCategory::Debug,
        keywords: &["terminate", "detach", "stop"],
        default_shortcut: Some("shift-f5"),
        key_context: None,
        make_action: || Box::new(DebugStop),
    },
    CommandSpec {
        id: "debug.toggle_mute_breakpoints",
        title: "Debug: Toggle Mute All Breakpoints",
        category: CommandCategory::Debug,
        keywords: &["disable", "mute", "breakpoints"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(DebugToggleMuteBreakpoints),
    },
    CommandSpec {
        id: "debug.toggle_stop_on_entry",
        title: "Debug: Toggle Stop on Entry",
        category: CommandCategory::Debug,
        keywords: &["main", "entry", "pause"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(DebugToggleStopOnEntry),
    },
    CommandSpec {
        id: "debug.clear_breakpoints",
        title: "Debug: Clear All Breakpoints",
        category: CommandCategory::Debug,
        keywords: &["remove", "delete", "breakpoints"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(DebugClearAllBreakpoints),
    },
    CommandSpec {
        id: "perf.run_benchmark",
        title: "Run Burst Performance Benchmark (12×)",
        category: CommandCategory::Performance,
        keywords: &["latency", "p95", "benchmark", "profile"],
        default_shortcut: Some("secondary-shift-b"),
        key_context: None,
        make_action: || Box::new(RunPerfBenchmark),
    },
    CommandSpec {
        id: "perf.toggle_live_profiling",
        title: "Toggle Live Performance Profiling",
        category: CommandCategory::Performance,
        keywords: &["monitor", "cpu", "rss", "live"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(ToggleLiveProfiling),
    },
    CommandSpec {
        id: "perf.export_markdown",
        title: "Export Performance Report (Markdown)…",
        category: CommandCategory::Performance,
        keywords: &["save", "md", "report"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(ExportPerfMarkdown),
    },
    CommandSpec {
        id: "perf.export_json",
        title: "Export Performance Report (JSON)…",
        category: CommandCategory::Performance,
        keywords: &["save", "json", "report"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(ExportPerfJson),
    },
    CommandSpec {
        id: "file.new_file",
        title: "New File…",
        category: CommandCategory::File,
        keywords: &["create", "file", "new"],
        default_shortcut: Some("secondary-n"),
        key_context: None,
        make_action: || Box::new(NewFile),
    },
    CommandSpec {
        id: "file.save_all",
        title: "Save All Files",
        category: CommandCategory::File,
        keywords: &["save", "all", "dirty", "buffers"],
        default_shortcut: Some("secondary-alt-s"),
        key_context: None,
        make_action: || Box::new(SaveAllFiles),
    },
    CommandSpec {
        id: "file.revert",
        title: "Revert Active File",
        category: CommandCategory::File,
        keywords: &["reload", "discard", "revert", "disk"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(RevertActiveFile),
    },
    CommandSpec {
        id: "file.reopen_closed_tab",
        title: "Reopen Closed Tab",
        category: CommandCategory::File,
        keywords: &["restore", "undo", "closed", "tab"],
        default_shortcut: Some("secondary-shift-t"),
        key_context: None,
        make_action: || Box::new(ReopenClosedTab),
    },
    CommandSpec {
        id: "file.close_all_tabs",
        title: "Close All Tabs",
        category: CommandCategory::File,
        keywords: &["close", "tabs", "clear"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(CloseAllTabs),
    },
    CommandSpec {
        id: "file.reveal_in_finder",
        title: "Reveal Active File in Finder",
        category: CommandCategory::File,
        keywords: &["finder", "reveal", "folder", "explorer"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(RevealActiveFileInFinder),
    },
    CommandSpec {
        id: "edit.find_in_workspace",
        title: "Find in Workspace…",
        category: CommandCategory::Edit,
        keywords: &["grep", "search", "files", "workspace"],
        default_shortcut: Some("secondary-shift-f"),
        key_context: None,
        make_action: || Box::new(FindInWorkspace),
    },
    CommandSpec {
        id: "edit.replace_in_workspace",
        title: "Replace in Workspace…",
        category: CommandCategory::Edit,
        keywords: &["replace", "workspace", "refactor"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(ReplaceInWorkspace),
    },
    CommandSpec {
        id: "edit.go_to_line",
        title: "Go to Line…",
        category: CommandCategory::Edit,
        keywords: &["jump", "line", "goto"],
        default_shortcut: Some("ctrl-g"),
        key_context: None,
        make_action: || Box::new(GoToLine),
    },
    CommandSpec {
        id: "edit.toggle_line_comment",
        title: "Toggle Line Comment",
        category: CommandCategory::Edit,
        keywords: &["comment", "uncomment", "line"],
        default_shortcut: Some("secondary-/"),
        key_context: None,
        make_action: || Box::new(ToggleLineComment),
    },
    CommandSpec {
        id: "edit.duplicate",
        title: "Duplicate Line or Selection",
        category: CommandCategory::Edit,
        keywords: &["duplicate", "clone", "copy", "line", "selection"],
        default_shortcut: Some("secondary-d"),
        key_context: Some(EDITOR_CTX),
        make_action: || Box::new(DuplicateLineOrSelection),
    },
    CommandSpec {
        id: "edit.format_document",
        title: "Format Document",
        category: CommandCategory::Edit,
        keywords: &["format", "prettier", "rustfmt", "gofmt", "lsp"],
        default_shortcut: Some("shift-alt-f"),
        key_context: None,
        make_action: || Box::new(FormatDocument),
    },
    CommandSpec {
        id: "edit.find_references",
        title: "Find References",
        category: CommandCategory::Edit,
        keywords: &["references", "usages", "lsp"],
        default_shortcut: Some("shift-f12"),
        key_context: None,
        make_action: || Box::new(FindReferences),
    },
    CommandSpec {
        id: "edit.rename_symbol",
        title: "Rename Symbol",
        category: CommandCategory::Edit,
        keywords: &["rename", "refactor", "lsp"],
        default_shortcut: Some("f2"),
        key_context: None,
        make_action: || Box::new(RenameSymbol),
    },
    CommandSpec {
        id: "edit.code_actions",
        title: "Code Actions…",
        category: CommandCategory::Edit,
        keywords: &["quick fix", "refactor", "lsp", "actions"],
        default_shortcut: Some("secondary-."),
        key_context: None,
        make_action: || Box::new(ShowCodeActions),
    },
    CommandSpec {
        id: "panel.terminal",
        title: "Focus Panel: Terminal",
        category: CommandCategory::Panels,
        keywords: &["shell", "zsh", "bash", "terminal"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(FocusTerminalPanel),
    },
    CommandSpec {
        id: "panel.welcome",
        title: "Focus Panel: Welcome",
        category: CommandCategory::Panels,
        keywords: &["home", "welcome", "start"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(FocusWelcomePanel),
    },
    CommandSpec {
        id: "view.toggle_outline",
        title: "Toggle Document Outline",
        category: CommandCategory::View,
        keywords: &["symbols", "outline", "toc", "headings"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(ToggleDocumentOutline),
    },
    CommandSpec {
        id: "view.toggle_left_dock",
        title: "Toggle Left Dock",
        category: CommandCategory::View,
        keywords: &["sidebar", "left", "dock", "explorer"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(ToggleLeftDock),
    },
    CommandSpec {
        id: "view.toggle_bottom_dock",
        title: "Toggle Bottom Dock",
        category: CommandCategory::View,
        keywords: &["bottom", "dock", "terminal", "panel"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(ToggleBottomDock),
    },
    CommandSpec {
        id: "view.toggle_right_dock",
        title: "Toggle Right Dock",
        category: CommandCategory::View,
        keywords: &["right", "dock", "inspector", "plugins"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(ToggleRightDock),
    },
    CommandSpec {
        id: "view.toggle_maximize_stack",
        title: "Maximize / Restore Active Stack",
        category: CommandCategory::View,
        keywords: &["maximize", "restore", "zen", "stack"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(ToggleMaximizeActiveStack),
    },
    CommandSpec {
        id: "view.zoom_in",
        title: "Zoom In (Increase Editor Font Size)",
        category: CommandCategory::View,
        keywords: &["font", "bigger", "zoom in"],
        default_shortcut: Some("secondary-="),
        key_context: None,
        make_action: || Box::new(EditorZoomIn),
    },
    CommandSpec {
        id: "view.zoom_out",
        title: "Zoom Out (Decrease Editor Font Size)",
        category: CommandCategory::View,
        keywords: &["font", "smaller", "zoom out"],
        default_shortcut: Some("secondary--"),
        key_context: None,
        make_action: || Box::new(EditorZoomOut),
    },
    CommandSpec {
        id: "view.zoom_reset",
        title: "Reset Font Size",
        category: CommandCategory::View,
        keywords: &["font", "default", "reset zoom"],
        default_shortcut: Some("secondary-0"),
        key_context: None,
        make_action: || Box::new(EditorZoomReset),
    },
    CommandSpec {
        id: "run.active_config",
        title: "Run Active Configuration",
        category: CommandCategory::Run,
        keywords: &["run", "configuration", "execute"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(RunActiveConfig),
    },
    CommandSpec {
        id: "run.debug_context",
        title: "Debug Active Context",
        category: CommandCategory::Run,
        keywords: &["debug", "launch", "active"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(DebugActiveContext),
    },
    CommandSpec {
        id: "run.stop",
        title: "Stop Active Process",
        category: CommandCategory::Run,
        keywords: &["stop", "kill", "terminate"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(StopActiveProcess),
    },
    CommandSpec {
        id: "run.edit_configs",
        title: "Edit Run Configurations…",
        category: CommandCategory::Run,
        keywords: &["configurations", "settings", "run"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(EditRunConfigs),
    },
    CommandSpec {
        id: "run.new_terminal",
        title: "New Terminal Shell",
        category: CommandCategory::Run,
        keywords: &["terminal", "shell", "new"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(NewTerminalShell),
    },
    CommandSpec {
        id: "tools.reload_plugins",
        title: "Reload All Plugins",
        category: CommandCategory::Tools,
        keywords: &["plugins", "wasm", "hot reload"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(ReloadAllPlugins),
    },
    CommandSpec {
        id: "tools.plugin_manager",
        title: "Plugin Manager…",
        category: CommandCategory::Tools,
        keywords: &["plugins", "extensions", "permissions", "settings"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(OpenPluginManager),
    },
    CommandSpec {
        id: "window.minimize",
        title: "Minimize Window",
        category: CommandCategory::Window,
        keywords: &["minimize", "window"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(WindowMinimize),
    },
    CommandSpec {
        id: "window.zoom",
        title: "Zoom Window",
        category: CommandCategory::Window,
        keywords: &["zoom", "maximize", "window"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(WindowZoom),
    },
    CommandSpec {
        id: "window.popout_stack",
        title: "Popout Active Stack",
        category: CommandCategory::Window,
        keywords: &["popout", "detach", "window"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(PopoutActiveStack),
    },
    CommandSpec {
        id: "window.merge_all_projects",
        title: "Merge All Project Windows",
        category: CommandCategory::Window,
        keywords: &["merge", "windows", "projects", "tabs", "intellij"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(MergeAllProjectWindows),
    },
    CommandSpec {
        id: "window.next_project_tab",
        title: "Next Project Tab",
        category: CommandCategory::Window,
        keywords: &["project", "tab", "next", "switch"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(NextProjectTab),
    },
    CommandSpec {
        id: "window.prev_project_tab",
        title: "Previous Project Tab",
        category: CommandCategory::Window,
        keywords: &["project", "tab", "previous", "switch"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(PrevProjectTab),
    },
    CommandSpec {
        id: "window.close",
        title: "Close Window",
        category: CommandCategory::Window,
        keywords: &["close", "window"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(CloseCurrentWindow),
    },
    CommandSpec {
        id: "help.keyboard_shortcuts",
        title: "Keyboard Shortcuts Reference",
        category: CommandCategory::Help,
        keywords: &["keybindings", "shortcuts", "keys", "help"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(ShowKeyboardShortcuts),
    },
    CommandSpec {
        id: "help.workspace_diagnostics",
        title: "Workspace Diagnostics",
        category: CommandCategory::Help,
        keywords: &["diagnostics", "lsp", "health", "status"],
        default_shortcut: None,
        key_context: None,
        make_action: || Box::new(ShowWorkspaceDiagnostics),
    },
];

pub fn all_commands() -> &'static [CommandSpec] {
    COMMANDS
}

pub fn find_command(id: &str) -> Option<&'static CommandSpec> {
    COMMANDS.iter().find(|c| c.id == id)
}

pub fn host_os() -> OperatingSystem {
    if cfg!(target_os = "macos") {
        OperatingSystem::Mac
    } else if cfg!(target_os = "windows") {
        OperatingSystem::Windows
    } else {
        OperatingSystem::Linux
    }
}

pub fn effective_shortcut(spec: &CommandSpec, settings: &StudioSettings) -> Option<String> {
    if let Some(custom) = settings.keybindings.get(spec.id) {
        let trimmed = custom.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    } else {
        spec.default_shortcut.map(str::to_string)
    }
}

pub fn effective_shortcut_by_id(id: &str, settings: &StudioSettings) -> Option<String> {
    find_command(id).and_then(|spec| effective_shortcut(spec, settings))
}

pub fn is_customized(spec: &CommandSpec, settings: &StudioSettings) -> bool {
    settings.keybindings.contains_key(spec.id)
}

pub fn validate_keystroke_sequence(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let os = host_os();
    let mut normalized = Vec::new();
    for tok in trimmed.split_whitespace() {
        Keystroke::parse_with_os(tok, os)
            .map_err(|_| format!("Invalid keystroke `{tok}` (use e.g. `cmd-shift-p`, `ctrl-space`, `f8`)"))?;
        normalized.push(tok.to_ascii_lowercase());
    }
    Ok(normalized.join(" "))
}

pub fn keystroke_to_binding_string(ks: &Keystroke) -> Option<String> {
    let key = ks.key.trim().to_ascii_lowercase();
    if key.is_empty()
        || matches!(
            key.as_str(),
            "shift" | "control" | "ctrl" | "alt" | "option" | "command" | "cmd" | "super" | "meta" | "win" | "fn"
        )
    {
        return None;
    }

    let mut parts: Vec<&str> = Vec::new();
    if ks.modifiers.control {
        parts.push("ctrl");
    }
    if ks.modifiers.alt {
        parts.push("alt");
    }
    if ks.modifiers.shift {
        parts.push("shift");
    }
    if ks.modifiers.platform {
        parts.push("secondary");
    }
    if ks.modifiers.function {
        parts.push("fn");
    }

    let mut out = parts.join("-");
    if !out.is_empty() {
        out.push('-');
    }
    out.push_str(&key);
    Some(out)
}

pub fn format_shortcut_display(raw: &str) -> String {
    let mac = cfg!(target_os = "macos");
    let mut chord_strs = Vec::new();
    for chord in raw.split_whitespace() {
        let mut tokens: Vec<&str> = chord.split('-').collect();
        if tokens.is_empty() {
            continue;
        }
        // Keep trailing empty segment when binding literal `-` (`cmd--`)
        if chord.ends_with("--") {
            tokens.pop();
            if let Some(last) = tokens.last_mut() {
                *last = "-";
            }
        }
        let key_tok = tokens.pop().unwrap_or("");
        let mut ctrl = false;
        let mut alt = false;
        let mut shift = false;
        let mut platform = false;
        let mut fn_key = false;
        for m in tokens {
            match m.to_ascii_lowercase().as_str() {
                "ctrl" => ctrl = true,
                "alt" => alt = true,
                "shift" => shift = true,
                "cmd" | "super" | "win" => platform = true,
                "secondary" => {
                    if mac {
                        platform = true;
                    } else {
                        ctrl = true;
                    }
                }
                "fn" => fn_key = true,
                _ => {}
            }
        }
        let formatted_key = format_key_label(key_tok);
        if mac {
            let mut s = String::new();
            if fn_key {
                s.push_str("Fn");
            }
            if ctrl {
                s.push('⌃');
            }
            if alt {
                s.push('⌥');
            }
            if shift {
                s.push('⇧');
            }
            if platform {
                s.push('⌘');
            }
            s.push_str(&formatted_key);
            chord_strs.push(s);
        } else {
            let mut parts: Vec<String> = Vec::new();
            if ctrl {
                parts.push("Ctrl".into());
            }
            if alt {
                parts.push("Alt".into());
            }
            if shift {
                parts.push("Shift".into());
            }
            if platform {
                parts.push("Super".into());
            }
            if fn_key {
                parts.push("Fn".into());
            }
            parts.push(formatted_key);
            chord_strs.push(parts.join("+"));
        }
    }
    chord_strs.join(" ")
}

fn format_key_label(tok: &str) -> String {
    match tok.to_ascii_lowercase().as_str() {
        "space" => "Space".into(),
        "escape" => "Esc".into(),
        "enter" => "↵".into(),
        "backspace" => "⌫".into(),
        "delete" => "Del".into(),
        "tab" => "Tab".into(),
        "up" => "↑".into(),
        "down" => "↓".into(),
        "left" => "←".into(),
        "right" => "→".into(),
        other if other.len() == 1 => other.to_ascii_uppercase(),
        other if other.starts_with('f') && other[1..].chars().all(|c| c.is_ascii_digit()) => {
            other.to_ascii_uppercase()
        }
        other => other.to_string(),
    }
}

fn canonical_sequence(raw: &str) -> Option<Vec<(Modifiers, String)>> {
    let os = host_os();
    let mut seq = Vec::new();
    for tok in raw.split_whitespace() {
        let ks = Keystroke::parse_with_os(tok, os).ok()?;
        seq.push((ks.modifiers, ks.key.to_ascii_lowercase()));
    }
    (!seq.is_empty()).then_some(seq)
}

fn contexts_overlap(a: Option<&'static str>, b: Option<&'static str>) -> bool {
    match (a, b) {
        (None, _) | (_, None) => true,
        (Some(ca), Some(cb)) => ca == cb,
    }
}

pub fn find_keybinding_conflicts(settings: &StudioSettings) -> HashMap<String, Vec<&'static str>> {
    struct Entry {
        id: &'static str,
        ctx: Option<&'static str>,
        seq: Vec<(Modifiers, String)>,
    }

    let entries: Vec<Entry> = COMMANDS
        .iter()
        .filter_map(|spec| {
            let raw = effective_shortcut(spec, settings)?;
            let seq = canonical_sequence(&raw)?;
            Some(Entry {
                id: spec.id,
                ctx: spec.key_context,
                seq,
            })
        })
        .collect();

    let mut conflicts: HashMap<String, Vec<&'static str>> = HashMap::new();
    for (i, a) in entries.iter().enumerate() {
        for (j, b) in entries.iter().enumerate() {
            if i == j {
                continue;
            }
            if a.seq == b.seq && contexts_overlap(a.ctx, b.ctx) {
                conflicts.entry(a.id.to_string()).or_default().push(b.id);
            }
        }
    }
    conflicts
}

pub fn filter_commands(query: &str) -> Vec<&'static CommandSpec> {
    let q = query.trim();
    if q.is_empty() {
        return COMMANDS.iter().collect();
    }

    let terms: Vec<&str> = q.split_whitespace().collect();
    let mut scored: Vec<(i32, usize, &'static CommandSpec)> = Vec::new();

    for (idx, spec) in COMMANDS.iter().enumerate() {
        let cat = spec.category.label();
        let keywords = spec.keywords.join(" ");
        let full_label = format!("{cat}: {} {keywords} {}", spec.title, spec.id);

        let mut total = 0i32;
        let mut matched_all = true;
        for term in &terms {
            let title_score = fuzzy_score(term, spec.title);
            let cat_title = format!("{cat} {}", spec.title);
            let cat_score = fuzzy_score(term, &cat_title);
            let full_score = fuzzy_score(term, &full_label);

            let best_term = match (title_score, cat_score, full_score) {
                (Some(t), c, f) => {
                    let boost = if spec
                        .title
                        .split(|ch: char| !ch.is_alphanumeric())
                        .any(|w| w.to_ascii_lowercase().starts_with(&term.to_ascii_lowercase()))
                    {
                        2500
                    } else {
                        1200
                    };
                    Some((t + boost).max(c.unwrap_or(i32::MIN)).max(f.unwrap_or(i32::MIN)))
                }
                (None, Some(c), f) => Some((c + 400).max(f.unwrap_or(i32::MIN))),
                (None, None, Some(f)) => Some(f),
                (None, None, None) => None,
            };

            if let Some(s) = best_term {
                total += s;
            } else {
                matched_all = false;
                break;
            }
        }
        if matched_all {
            scored.push((total, idx, spec));
        }
    }

    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, _, s)| s).collect()
}

struct BaseKeybindings(Vec<KeyBinding>);

impl Global for BaseKeybindings {}

pub fn snapshot_base_keybindings(cx: &mut App) {
    let bindings: Vec<KeyBinding> = cx.key_bindings().borrow().bindings().cloned().collect();
    cx.set_global(BaseKeybindings(bindings));
}

pub fn normalize_plugin_shortcut(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut chords = Vec::new();
    for chord_raw in trimmed.split_whitespace() {
        let chord = chord_raw.trim();
        if chord.is_empty() {
            continue;
        }
        let mut parts: Vec<String> = Vec::new();
        let mut key_tok: Option<String> = None;
        if chord.contains('+') {
            let mut segs: Vec<&str> = chord.split('+').collect();
            if chord.ends_with("++") {
                segs.pop();
                if let Some(last) = segs.last_mut() {
                    *last = "+";
                }
            }
            if let Some(k) = segs.pop() {
                key_tok = Some(k.to_ascii_lowercase());
            }
            for m in segs {
                match m.trim().to_ascii_lowercase().as_str() {
                    "" => {}
                    "cmd" | "meta" | "super" | "command" | "secondary" => {
                        parts.push("secondary".into())
                    }
                    "ctrl" | "control" => parts.push("ctrl".into()),
                    "alt" | "opt" | "option" => parts.push("alt".into()),
                    "shift" => parts.push("shift".into()),
                    "fn" => parts.push("fn".into()),
                    _ => return None,
                }
            }
        } else {
            let mut segs: Vec<&str> = chord.split('-').collect();
            if chord.ends_with("--") {
                segs.pop();
                if let Some(last) = segs.last_mut() {
                    *last = "-";
                }
            }
            if let Some(k) = segs.pop() {
                key_tok = Some(k.to_ascii_lowercase());
            }
            for m in segs {
                match m.trim().to_ascii_lowercase().as_str() {
                    "" => {}
                    "cmd" | "meta" | "super" | "command" | "secondary" => {
                        parts.push("secondary".into())
                    }
                    "ctrl" | "control" => parts.push("ctrl".into()),
                    "alt" | "opt" | "option" => parts.push("alt".into()),
                    "shift" => parts.push("shift".into()),
                    "fn" => parts.push("fn".into()),
                    _ => return None,
                }
            }
        }
        let key = key_tok?;
        if key.is_empty() {
            return None;
        }
        parts.push(key);
        chords.push(parts.join("-"));
    }
    if chords.is_empty() {
        return None;
    }
    let normalized = chords.join(" ");
    validate_keystroke_sequence(&normalized).ok()
}

pub fn apply_studio_keybindings_and_menus_with_context(
    settings: &StudioSettings,
    plugin_menus: &[(String, tul_plugin_abi::MenuContribution)],
    plugin_panels: &[(String, String, String)],
    cx: &mut App,
) {
    if cx.has_global::<BaseKeybindings>() {
        let base = cx.global::<BaseKeybindings>().0.clone();
        cx.clear_key_bindings();
        cx.bind_keys(base);
    }

    let mut studio_bindings = Vec::with_capacity(COMMANDS.len() + plugin_menus.len());
    let mut builtin_seqs: Vec<Vec<(Modifiers, String)>> = Vec::new();
    for spec in COMMANDS {
        let Some(raw) = effective_shortcut(spec, settings) else {
            continue;
        };
        if let Some(seq) = canonical_sequence(&raw) {
            builtin_seqs.push(seq);
        }
        let ctx_pred = spec
            .key_context
            .and_then(|c| KeyBindingContextPredicate::parse(c).ok())
            .map(Rc::new);
        if let Ok(binding) = KeyBinding::load(&raw, (spec.make_action)(), ctx_pred, false, None, cx)
        {
            studio_bindings.push(binding);
        }
        // Ensure global Save / Find in Workspace win over gpui-base Input defaults (e.g. cmd-shift-f -> Replace).
        if matches!(spec.id, "file.save" | "edit.find_in_workspace") {
            let input_pred = KeyBindingContextPredicate::parse("Input").ok().map(Rc::new);
            if let Ok(binding) =
                KeyBinding::load(&raw, (spec.make_action)(), input_pred, false, None, cx)
            {
                studio_bindings.push(binding);
            }
        }
    }

    for (pid, contrib) in plugin_menus {
        let Some(raw) = contrib.shortcut.as_deref() else {
            continue;
        };
        let Some(ks) = normalize_plugin_shortcut(raw) else {
            continue;
        };
        let Some(seq) = canonical_sequence(&ks) else {
            continue;
        };
        if builtin_seqs.iter().any(|b| b == &seq) {
            continue;
        }
        let action = TriggerPluginMenuItem {
            plugin_id: pid.clone(),
            command: contrib.command.clone(),
        };
        if let Ok(binding) = KeyBinding::load(&ks, Box::new(action.clone()), None, false, None, cx)
        {
            studio_bindings.push(binding);
        }
        if ks.contains("secondary-") {
            let input_pred = KeyBindingContextPredicate::parse("Input").ok().map(Rc::new);
            if let Ok(binding) =
                KeyBinding::load(&ks, Box::new(action), input_pred, false, None, cx)
            {
                studio_bindings.push(binding);
            }
        }
    }

    cx.bind_keys(studio_bindings);
    cx.set_menus(build_studio_menus_with_context(
        settings,
        plugin_menus,
        plugin_panels,
    ));
}

pub fn apply_studio_keybindings_and_menus(settings: &StudioSettings, cx: &mut App) {
    apply_studio_keybindings_and_menus_with_context(settings, &[], &[], cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_keybindings_parse_and_have_no_conflicts() {
        for spec in all_commands() {
            if let Some(raw) = spec.default_shortcut {
                let norm = validate_keystroke_sequence(raw)
                    .unwrap_or_else(|e| panic!("invalid default on {}: {e}", spec.id));
                assert!(!norm.is_empty(), "empty default on {}", spec.id);
                assert!(canonical_sequence(&norm).is_some());
            }
        }
        let conflicts = find_keybinding_conflicts(&StudioSettings::default());
        assert!(
            conflicts.is_empty(),
            "unexpected default keybinding conflicts: {conflicts:?}"
        );
    }

    #[test]
    fn custom_keybinding_override_and_unbind_and_conflict_detection() {
        let mut s = StudioSettings::default();
        let save_spec = find_command("file.save").unwrap();
        assert_eq!(
            effective_shortcut(save_spec, &s).as_deref(),
            Some("secondary-s")
        );

        s.keybindings.insert("file.save".into(), String::new());
        assert_eq!(effective_shortcut(save_spec, &s), None);

        s.keybindings
            .insert("studio.open_settings".into(), "cmd-s".into());
        s.keybindings.insert("file.save".into(), "secondary-s".into());
        let conflicts = find_keybinding_conflicts(&s);
        if cfg!(target_os = "macos") {
            assert!(
                conflicts
                    .get("studio.open_settings")
                    .is_some_and(|list| list.contains(&"file.save")),
                "expected cmd-s and secondary-s conflict on macOS: {conflicts:?}"
            );
        }
    }

    #[test]
    fn format_shortcut_display_and_fuzzy_command_filtering() {
        let disp = format_shortcut_display("secondary-shift-p");
        assert!(!disp.is_empty());
        if cfg!(target_os = "macos") {
            assert_eq!(disp, "⇧⌘P");
            assert_eq!(format_shortcut_display("ctrl-space"), "⌃Space");
        } else {
            assert_eq!(disp, "Ctrl+Shift+P");
        }

        let dbg_steps = filter_commands("dbg stp");
        assert!(dbg_steps.iter().any(|c| c.id == "debug.step_over"));
        assert!(dbg_steps.iter().any(|c| c.id == "debug.step_into"));

        let settings_matches = filter_commands("set");
        assert_eq!(
            settings_matches.first().map(|c| c.id),
            Some("studio.open_settings")
        );

        let themes = filter_commands("theme");
        assert!(themes.iter().any(|c| c.id == "theme.cyber"));
    }

    #[test]
    fn normalize_plugin_shortcut_parses_and_avoids_builtin_conflicts() {
        assert_eq!(
            normalize_plugin_shortcut("Cmd+Shift+.").as_deref(),
            Some("secondary-shift-.")
        );
        assert_eq!(
            normalize_plugin_shortcut("Cmd+Shift+A").as_deref(),
            Some("secondary-shift-a")
        );
        assert_eq!(
            normalize_plugin_shortcut("Ctrl+Alt+K").as_deref(),
            Some("ctrl-alt-k")
        );
        assert_eq!(
            normalize_plugin_shortcut("secondary-shift-.").as_deref(),
            Some("secondary-shift-.")
        );
        assert_eq!(normalize_plugin_shortcut(""), None);
        assert_eq!(normalize_plugin_shortcut("BogusMod+X"), None);

        let feedback_seq = canonical_sequence("secondary-shift-.").expect("valid keystroke");
        for spec in all_commands() {
            if let Some(raw) = spec.default_shortcut {
                assert_ne!(
                    canonical_sequence(raw).as_ref(),
                    Some(&feedback_seq),
                    "secondary-shift-. unexpectedly collides with {}",
                    spec.id
                );
            }
        }
    }
}
