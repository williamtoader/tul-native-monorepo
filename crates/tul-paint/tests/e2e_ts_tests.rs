use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use libdevtuls::{load_suite_folder, run_suite_script, JsRunOptions, LaunchConfig, SandboxSession};

#[test]
fn e2e_tul_paint_typescript_suite() {
    let suite_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("e2e");
    let scripts = load_suite_folder(&suite_dir).expect("load tul-paint e2e suite");
    let bin = env!("CARGO_BIN_EXE_tul-paint");

    let session = Arc::new(
        SandboxSession::launch(
            LaunchConfig::binary(bin)
                .with_viewport(1100.0, 760.0)
                .with_startup_timeout(Duration::from_secs(20))
                .with_default_timeout(Duration::from_secs(6)),
        )
        .expect("launch tul-paint"),
    );

    for script in &scripts {
        let trace = run_suite_script(&session, script, JsRunOptions::default(), None);
        assert!(
            trace.passed,
            "tul-paint script {} failed: {:?}",
            script.relative_path, trace.steps
        );
    }

    session.shutdown();
}
