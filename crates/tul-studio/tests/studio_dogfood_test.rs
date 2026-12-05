use std::time::Duration;

use tul_studio::{expect, LaunchConfig, SandboxSession};

#[test]
fn direct_launch_demo_app_windows_snapshot_screenshot() -> Result<(), String> {
    let bin = env!("CARGO_BIN_EXE_tul-studio-demo-app");
    let session = SandboxSession::launch(
        LaunchConfig::binary(bin)
            .with_viewport(1100.0, 760.0)
            .with_startup_timeout(Duration::from_secs(20)),
    )?;

    let wins = session.page().windows()?;
    assert!(!wins.is_empty(), "expected at least one demo window");

    let snap = session.page().snapshot()?;
    assert!(
        !snap.elements.is_empty(),
        "expected interactive elements in demo snapshot"
    );

    let (w, h, _b64) = session.page().screenshot_base64()?;
    assert!(w > 0 && h > 0, "expected non-zero screenshot dimensions");

    let png = session.page().screenshot_png()?;
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));

    session.shutdown();
    Ok(())
}

#[test]
fn tul_studio_launches_sandbox_demo_app_and_captures_live_preview() -> Result<(), String> {
    let studio_bin = env!("CARGO_BIN_EXE_tul-studio");
    let session = SandboxSession::launch(
        LaunchConfig::binary(studio_bin)
            .with_viewport(1440.0, 900.0)
            .with_startup_timeout(Duration::from_secs(20))
            .with_default_timeout(Duration::from_secs(12)),
    )?;

    let page = session.page();

    // Click Launch inside TulStudio's Launcher panel (defaults to TulStudio's own binary)
    page.get_by_id("studio-btn-launch").click()?;

    // Wait for sandbox connection; Live Preview is off by default for faster test execution
    expect(page.get_by_id("studio-launcher-status"))
        .to_contain_text("Connected: tul-studio")?;
    expect(page.get_by_id("studio-preview-dims")).to_contain_text("Target ")?;
    expect(page.get_by_id("studio-launcher-error")).to_be_hidden()?;

    // Enable Live Preview and verify initial PNG frame + Refresh work without RPC timeout or errors
    page.get_by_id("preview-toggle-live-btn").click()?;
    expect(page.get_by_id("studio-preview-dims")).to_contain_text("PNG ")?;
    page.get_by_id("preview-refresh-btn").click()?;
    expect(page.get_by_id("studio-preview-dims")).to_contain_text("PNG ")?;
    expect(page.get_by_id("studio-launcher-error")).to_be_hidden()?;

    // Verify TulStudio itself renders cleanly with no focus-binding panic spam
    let studio_png = page.screenshot_png()?;
    assert!(studio_png.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert!(
        !session
            .logs()
            .iter()
            .any(|l| l.text.contains("panicked at")),
        "unexpected panic in TulStudio stderr: {:?}",
        session.logs()
    );

    // Stop child sandbox cleanly before shutting down Studio
    page.get_by_id("studio-btn-stop").click()?;
    expect(page.get_by_id("studio-launcher-status")).to_contain_text("Stopped")?;

    session.shutdown();
    Ok(())
}
