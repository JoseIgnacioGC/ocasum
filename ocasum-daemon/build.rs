fn main() {
    println!("cargo:rerun-if-env-changed=OCASUM_VERSION");
    let ver = std::env::var("OCASUM_VERSION")
        .ok()
        .map(|s| s.trim().trim_start_matches(['v', 'V']).to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
    println!("cargo:rustc-env=OCASUM_VERSION={ver}");

    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../assets/ocasum.ico");
        res.set("FileVersion", &ver);
        res.set("ProductVersion", &ver);
        let _ = res.compile();
    }
}
