fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/icon.ico");
        println!("cargo:rerun-if-changed=assets/app.manifest");

        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
            let mut res = winresource::WindowsResource::new();
            res.set_icon("assets/icon.ico");
            res.set_manifest_file("assets/app.manifest");
            res.set("ProductName", "LoneShield");
            res.set("FileDescription", "LoneShield Smart Proxy Manager");
            res.set("CompanyName", "LoneShield");
            res.set("LegalCopyright", "Copyright (c) 2026 Emad Hosseini");
            res.compile().expect("failed to compile Windows resource metadata");
        }
    }
}
