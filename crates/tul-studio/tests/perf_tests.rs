use std::time::Duration;

use tul_studio::{
    build_perf_report, run_perf_benchmark, LaunchConfig, PerfReport, SandboxSession,
};

#[test]
fn e2e_perf_benchmark_against_demo_app() -> Result<(), String> {
    let bin = env!("CARGO_BIN_EXE_tul-studio-demo-app");
    let session = SandboxSession::launch(
        LaunchConfig::binary(bin)
            .with_viewport(1100.0, 760.0)
            .with_startup_timeout(Duration::from_secs(20))
            .with_default_timeout(Duration::from_secs(5)),
    )?;

    let (samples, latest_snap) = run_perf_benchmark(&session, 0, 5, true, None);
    assert_eq!(samples.len(), 5, "expected 5 perf benchmark samples");
    assert!(samples.iter().all(|s| s.ping_ms.is_some()));
    assert!(samples.iter().all(|s| s.snapshot_ms.is_some()));
    assert!(samples.iter().all(|s| s.screenshot_ms.is_some()));

    let snap = latest_snap.expect("expected latest UiSnapshot from benchmark");
    assert!(!snap.elements.is_empty());

    let report = build_perf_report(
        session.app_name().to_string(),
        session.app_pid(),
        bin.to_string(),
        (1100.0, 760.0),
        samples,
        Some(&snap),
        None,
    );

    assert_eq!(report.sample_count, 5);
    assert!(report.snapshot_latency.p95_ms > 0.0);
    assert!(report.screenshot_latency.avg_ms > 0.0);
    assert!(report.estimated_capture_fps.is_some());
    assert!(!report.insights.is_empty());
    assert!(report.ui_complexity.as_ref().unwrap().element_count > 0);

    let md = report.to_markdown();
    assert!(md.contains("# TulStudio Performance Report"));
    assert!(md.contains("## Insights & Recommendations"));

    let json = report.to_json_pretty()?;
    let decoded: PerfReport = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    assert_eq!(decoded.sample_count, 5);

    session.shutdown();
    Ok(())
}
