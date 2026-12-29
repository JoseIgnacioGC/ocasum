use gpui::App;

#[cfg(debug_assertions)]
hot_ui::bind_gpui!(gpui);

#[cfg(debug_assertions)]
pub fn log_hot_event(line: &str) {
    use std::io::Write as _;
    eprintln!("{line}");
    if let Some(dir) = ocasum_core::config::config_path().parent() {
        let _ = std::fs::create_dir_all(dir);
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("hot-ui.log"))
        {
            let _ = writeln!(f, "{line}");
        }
    }
}

#[cfg(debug_assertions)]
pub fn init(cx: &mut App) {
    let cfg = hot_ui::WatchConfig::for_crate(env!("CARGO_MANIFEST_DIR"));
    log_hot_event(&format!(
        "[hot-ui] watching {}",
        env!("CARGO_MANIFEST_DIR")
    ));
    start_hot_ui_watcher(cx, cfg, |evt, _cx| {
        log_hot_event(&format!("[hot-ui] reload event: {evt:?}"));
    });
}

#[cfg(not(debug_assertions))]
pub fn init(_cx: &mut App) {}
