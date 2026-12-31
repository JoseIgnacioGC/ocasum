use ocasum_core::config::{CURRENT_SCHEMA_VERSION, config_json_schema};
use ocasum_core::control::{daemon_pipe_name, ui_pipe_name};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

pub fn build_manifest(automation_enabled: bool, include_schema: bool) -> Value {
    #[cfg(feature = "dev-control")]
    let caps = vec!["read", "user_control", "dev_full"];
    #[cfg(not(feature = "dev-control"))]
    let caps = vec!["read", "user_control"];
    let mut obj = json!({
        "tool": "ocasum-ctl",
        "version": env!("CARGO_PKG_VERSION"),
        "schema_version": CURRENT_SCHEMA_VERSION,
        "automation_api": automation_enabled,
        "capabilities": caps,
        "pipes": {
            "daemon": daemon_pipe_name(),
            "ui": ui_pipe_name()
        },
        "commands": {
            "user": [
                "agent-manifest [--no-schema]",
                "skill",
                "install-skill [--path <dir>]",
                "automation <enable|disable|status>",
                "status",
                "config get",
                "config schema",
                "config write-schema <path>",
                "config validate <json-patch>",
                "config patch <json-patch>",
                "action <toggle|light|dark|reset_auto|postpone|pause|resume|reload|quit> [--minutes <N>]",
                "schedule",
                "monitors",
                "cursors"
            ],
            "dev_only": cfg!(feature = "dev-control")
        }
    });
    if include_schema && let Some(map) = obj.as_object_mut() {
        map.insert(String::from("config_schema"), config_json_schema());
    }
    obj
}

pub fn render_skill_markdown() -> String {
    let mut out = String::new();
    out.push_str("---\n");
    out.push_str("name: ocasum\n");
    out.push_str("description: Control and configure Ocasum (Windows day/night theme switcher) via `ocasum-ctl` JSON IPC. Always inspect `ocasum-ctl agent-manifest` once per version before mutating settings.\n");
    out.push_str("---\n\n");
    out.push_str("# Ocasum CLI (`ocasum-ctl`)\n\n");
    out.push_str("Use `ocasum-ctl` instead of editing `config.toml` directly so patches are validated atomically and reloaded immediately by the running background service.\n\n");
    out.push_str("## Discovery\n");
    out.push_str("1. Run `ocasum-ctl agent-manifest` to read the exact version, schema, and capabilities of the installed binary.\n");
    out.push_str("2. If `automation_api` is `false`, enable it with `ocasum-ctl automation enable`.\n\n");
    out.push_str("## Common Commands\n");
    out.push_str("- `ocasum-ctl status`\n");
    out.push_str("- `ocasum-ctl config get`\n");
    out.push_str("- `ocasum-ctl config validate '{\"dark_hour\":19}'`\n");
    out.push_str("- `ocasum-ctl config patch '{\"dark_hour\":19,\"switch_accent_color\":true}'`\n");
    out.push_str("- `ocasum-ctl action <toggle|light|dark|reset_auto|postpone|pause|resume|reload>`\n");
    out.push_str("- `ocasum-ctl schedule` / `ocasum-ctl monitors` / `ocasum-ctl cursors`\n");
    out
}

pub fn default_skill_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".gemini").join("config").join("skills").join("ocasum")
}

pub fn install_skill(dir: &Path) -> std::io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let path = dir.join("SKILL.md");
    fs::write(&path, render_skill_markdown())?;
    Ok(path)
}
