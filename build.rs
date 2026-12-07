fn main() {
    // Embed the admin manifest (TUN needs elevation, plus Common Controls v6) and the app icon.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set_manifest_file("assets/app.manifest");
        res.set("ProductName", "LoneShield");
        res.set("FileDescription", "LoneShield");
        res.compile().expect("failed to embed Windows resources");
    }
}
