use tul_plugin_sdk::prelude::*;

#[derive(Default)]
pub struct AuroraThemePack;

impl Plugin for AuroraThemePack {
    fn init(&mut self) {
        host::log_info("theme-pack-rs initialized (10 themes)");
    }
}

export_plugin!(AuroraThemePack);
