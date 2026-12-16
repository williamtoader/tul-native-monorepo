#[cfg(feature = "native-debug")]
fn main() {
    tul_plugin_sdk::run_native_debug_session::<git_studio_rs::GitStudioPlugin>("git-studio");
}

#[cfg(not(feature = "native-debug"))]
fn main() {
    eprintln!("Build with `--features native-debug` to run the native plugin debug harness.");
}
