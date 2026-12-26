fn main() {
    for name in ["LAVORA_REPO", "LAVORA_PUBKEY"] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    // Dengan daftar ini Tauri menolak perintah dari webview yang tidak disebut di capabilities/.
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&["shell", "page", "terminal"]))).unwrap();
}
