fn main() {
    // TUN mode needs administrator rights: embed a manifest that makes Windows
    // prompt for elevation at launch (see app.manifest).
    let windows = tauri_build::WindowsAttributes::new().app_manifest(
        include_str!("app.manifest"),
    );
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
        .expect("failed to run tauri-build");
}
