use crate::config::{apply_endpoint_target, resolve_endpoint, save_config_to, LensConfig};
use owo_colors::OwoColorize;
use std::path::Path;

pub(super) fn parse_bool_toggle(key: &str, val: &str) -> Result<bool, String> {
    match val.trim().to_lowercase().as_str() {
        "on" | "true" | "1" | "yes" => Ok(true),
        "off" | "false" | "0" | "no" => Ok(false),
        _ => Err(format!("{} must be on|off (or true|false).", key)),
    }
}

pub(super) fn switch_provider_shortcut(
    provider: &str,
    args: &[&str],
    cfg: &mut LensConfig,
    home: &Path,
) {
    let a1 = args.first().copied();
    let a2 = args.get(1).copied();
    if let Err(e) = apply_endpoint_target(cfg, provider, a1, a2) {
        eprintln!("{}", e.red());
        return;
    }
    if let Err(e) = save_config_to(home, cfg) {
        eprintln!("{}", e.red());
    } else {
        println!(
            "Endpoint switched to {} ({})",
            cfg.provider.cyan().bold(),
            resolve_endpoint(cfg)
        );
    }
}
