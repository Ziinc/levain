// The Kotlin and Swift halves are built into the app by Tauri's mobile
// build. The plugin is driven from Rust only, so it exposes no commands to a
// webview.
fn main() {
    tauri_plugin::Builder::new(&[])
        .android_path("android")
        .ios_path("ios")
        .build();
}
