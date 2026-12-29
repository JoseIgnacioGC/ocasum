fn main() {
    let is_windows = std::env::var_os("CARGO_CFG_WINDOWS").is_some();
    if is_windows {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../assets/ocasum.ico");
        let _ = res.compile();
    }
}
