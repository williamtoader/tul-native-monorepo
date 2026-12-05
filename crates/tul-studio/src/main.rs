use std::path::PathBuf;

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{
    px, size, App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions,
};
use tul_core::LayoutSettings;
use tul_gpui::{register_keybindings, WorkspaceModel, WorkspaceView};
use tul_studio::studio::panels::{
    CodegenPanel, ConsolePanel, InspectorPanel, LauncherPanel, PerfPanel, PreviewPanel,
    ScriptEditorPanel, StateInspectorPanel, TracePanel,
};
use tul_studio::studio::{
    bind_studio_menu_handlers, register_studio_keybindings_and_menus, studio_default_layout,
    StudioState,
};

#[derive(Default)]
struct StudioCliArgs {
    target: Option<String>,
    suite: Option<PathBuf>,
    auto_launch: bool,
}

fn resolve_cli_path(raw: &str) -> PathBuf {
    let p = PathBuf::from(raw);
    if p.is_absolute() {
        p
    } else if let Ok(cwd) = std::env::current_dir() {
        cwd.join(p)
    } else {
        p
    }
}

fn parse_cli_args() -> StudioCliArgs {
    let mut parsed = StudioCliArgs::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--target" => {
                if let Some(val) = args.next() {
                    parsed.target = Some(resolve_cli_path(&val).to_string_lossy().into_owned());
                }
            }
            "--suite" => {
                if let Some(val) = args.next() {
                    parsed.suite = Some(resolve_cli_path(&val));
                }
            }
            "--launch" => parsed.auto_launch = true,
            "-h" | "--help" => {
                println!(
                    "tul-studio — GPUI DevTools Workbench\n\n\
                     USAGE:\n  \
                     tul-studio [--target <binary>] [--suite <e2e_dir>] [--launch]\n\n\
                     OPTIONS:\n  \
                     --target <path>   Pre-select a target executable or .app bundle\n  \
                     --suite <dir>     Pre-load a TypeScript E2E test suite folder\n  \
                     --launch          Immediately launch the selected target sandbox\n  \
                     -h, --help        Show this help"
                );
                std::process::exit(0);
            }
            _ => {}
        }
    }
    parsed
}

fn main() {
    let cli = parse_cli_args();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            tul_studio::agent::attach_if_env(cx);
            Theme::change(ThemeMode::Dark, None, cx);
            register_keybindings(cx);
            register_studio_keybindings_and_menus(cx);

            let studio = cx.new(StudioState::new);
            studio.update(cx, |s, cx| {
                if let Some(ref target) = cli.target {
                    s.set_target_binary_path(target.clone(), cx);
                }
                if let Some(ref suite) = cli.suite {
                    s.load_suite_from_dir(suite.clone(), cx);
                }
                if cli.auto_launch {
                    s.launch(cx);
                }
            });
            bind_studio_menu_handlers(studio.clone(), cx);
            let workspace = cx.new(|_| {
                WorkspaceModel::new(LayoutSettings {
                    only_resize_active_tabs: true,
                    enable_minimize: true,
                    enable_popout: true,
                    has_headers: true,
                })
            });

            workspace.update(cx, |ws, cx| {
                let s = studio.clone();
                ws.register_component("launcher", move |ctx, w, cx| {
                    let st = s.clone();
                    cx.new(|cx| LauncherPanel::new(ctx, st, w, cx)).into()
                });

                let s = studio.clone();
                ws.register_component("preview", move |ctx, _w, cx| {
                    let st = s.clone();
                    cx.new(|cx| PreviewPanel::new(ctx, st, cx)).into()
                });

                let s = studio.clone();
                ws.register_component("inspector", move |ctx, w, cx| {
                    let st = s.clone();
                    cx.new(|cx| InspectorPanel::new(ctx, st, w, cx)).into()
                });

                let s = studio.clone();
                ws.register_component("state_inspector", move |ctx, _w, cx| {
                    let st = s.clone();
                    cx.new(|cx| StateInspectorPanel::new(ctx, st, cx)).into()
                });

                let s = studio.clone();
                ws.register_component("script_editor", move |ctx, w, cx| {
                    let st = s.clone();
                    cx.new(|cx| ScriptEditorPanel::new(ctx, st, w, cx)).into()
                });

                let s = studio.clone();
                ws.register_component("codegen", move |ctx, _w, cx| {
                    let st = s.clone();
                    cx.new(|cx| CodegenPanel::new(ctx, st, cx)).into()
                });

                let s = studio.clone();
                ws.register_component("trace", move |ctx, _w, cx| {
                    let st = s.clone();
                    cx.new(|cx| TracePanel::new(ctx, st, cx)).into()
                });

                let s = studio.clone();
                ws.register_component("perf", move |ctx, _w, cx| {
                    let st = s.clone();
                    cx.new(|cx| PerfPanel::new(ctx, st, cx)).into()
                });

                let s = studio.clone();
                ws.register_component("console", move |ctx, w, cx| {
                    let st = s.clone();
                    cx.new(|cx| ConsolePanel::new(ctx, st, w, cx)).into()
                });

                let _ = ws.load_layout(studio_default_layout(), cx);
            });

            let bounds = WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1440.0), px(900.0)),
                cx,
            ));
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(bounds),
                    titlebar: Some(TitlebarOptions {
                        title: Some("TulStudio — GPUI Playwright Sandbox".into()),
                        ..Default::default()
                    }),
                    focus: true,
                    show: true,
                    ..Default::default()
                },
                cx,
                |_window, cx| cx.new(|cx| WorkspaceView::new(workspace.clone(), cx)),
            )
            .expect("Failed to open TulStudio window");

            cx.activate(true);
        });
}
