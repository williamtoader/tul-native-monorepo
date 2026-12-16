#[cfg(feature = "native-debug")]
fn main() {
    tul_plugin_sdk::run_native_debug_session::<theme_pack_rs::AuroraThemePack>("theme_pack.main");
}

#[cfg(not(feature = "native-debug"))]
fn main() {
    eprintln!("Build with `--features native-debug` to run the native plugin debug harness.");
}
