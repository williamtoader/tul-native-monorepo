use std::time::Duration;

use tul_studio::{
    demo_form_script, demo_tasks_and_resize_script, expect, LaunchConfig, SandboxSession,
};

#[test]
fn sandbox_demo_app_end_to_end_playwright_flow() -> Result<(), String> {
    let bin = env!("CARGO_BIN_EXE_tul-studio-demo-app");
    let session = SandboxSession::launch(
        LaunchConfig::binary(bin)
            .with_viewport(1100.0, 760.0)
            .with_startup_timeout(Duration::from_secs(20))
            .with_default_timeout(Duration::from_secs(5)),
    )?;

    let page = session.page();

    // 1. Submit starts disabled until Terms checkbox is checked
    expect(page.get_by_id("submit-btn")).to_be_disabled()?;

    // 2. Fill Name & Email, check Terms, verify Submit enables, click Submit & assert banner
    page.get_by_id("name-input").fill("Ada Lovelace")?;
    page.get_by_id("email-input").fill("ada@analytical.org")?;
    page.get_by_id("terms-checkbox").click()?;
    expect(page.get_by_id("terms-checkbox")).to_be_checked()?;
    expect(page.get_by_id("submit-btn")).to_be_enabled()?;
    page.get_by_id("submit-btn").click()?;
    expect(page.get_by_id("status-banner"))
        .to_contain_text("Saved Ada Lovelace (ada@analytical.org)")?;

    // 3. Counter + Tasks interactions
    page.get_by_id("inc-btn").click()?;
    page.get_by_id("inc-btn").click()?;
    expect(page.get_by_id("counter-value")).to_contain_text("Count: 2")?;

    page.get_by_id("task-input").fill("Verify Playwright IPC")?;
    page.get_by_id("add-task-btn").click()?;
    expect(page.get_by_id("task-count")).to_contain_text("3 tasks")?;

    // 4. Remote OS window resize + responsive readout check
    page.resize(820.0, 620.0)?;
    expect(page.get_by_id("viewport-readout")).to_contain_text("820x620")?;

    // 5. Real Metal PNG screenshot check
    let png = page.screenshot_png()?;
    assert!(
        png.starts_with(b"\x89PNG\r\n\x1a\n"),
        "Expected valid PNG header, got {:?}",
        &png[..8.min(png.len())]
    );
    assert!(
        png.len() > 100,
        "Expected non-trivial PNG screenshot bytes, got len={}",
        png.len()
    );

    // 6. Clean remote shutdown terminates subprocess
    session.shutdown();
    assert!(
        !session.is_child_alive(),
        "Sandbox child process should exit cleanly after shutdown"
    );

    Ok(())
}

#[test]
fn sandbox_demo_app_runs_built_in_studio_scripts_with_screenshots() {
    let bin = env!("CARGO_BIN_EXE_tul-studio-demo-app");
    let session = SandboxSession::launch(
        LaunchConfig::binary(bin)
            .with_viewport(1100.0, 760.0)
            .with_startup_timeout(Duration::from_secs(20))
            .with_default_timeout(Duration::from_secs(5)),
    )
    .expect("launch demo app");

    let form_trace = session.run_script(&demo_form_script(), None);
    assert!(
        form_trace.passed,
        "demo_form_script failed: {:?}",
        form_trace.steps
    );
    assert!(
        form_trace
            .steps
            .last()
            .and_then(|s| s.screenshot_png_base64.as_ref())
            .is_some(),
        "expected screenshot at end of demo_form_script"
    );

    let tasks_trace = session.run_script(&demo_tasks_and_resize_script(), None);
    assert!(
        tasks_trace.passed,
        "demo_tasks_and_resize_script failed: {:?}",
        tasks_trace.steps
    );
    assert!(
        tasks_trace
            .steps
            .last()
            .and_then(|s| s.screenshot_png_base64.as_ref())
            .is_some(),
        "expected screenshot at end of demo_tasks_and_resize_script"
    );

    session.shutdown();
}
