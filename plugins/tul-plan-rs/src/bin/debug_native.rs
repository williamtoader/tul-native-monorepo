#[cfg(feature = "native-debug")]
fn main() {
    tul_plugin_sdk::run_native_debug_session::<tul_plan_rs::TulPlanPlugin>("tul-plan");
}

#[cfg(not(feature = "native-debug"))]
fn main() {
    eprintln!("Build with `--features native-debug` to run the native plugin debug harness.");
}
