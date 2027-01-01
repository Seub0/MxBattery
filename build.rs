//! Ajoute à l'exe son icône, son numéro de version et son manifeste.
fn main() {
    println!("cargo:rerun-if-changed=assets");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    winresource::WindowsResource::new()
        .set_icon("assets/app.ico")
        .set_manifest_file("assets/app.manifest")
        .set("ProductName", "MxBattery")
        .set("FileDescription", "MxBattery")
        .set("LegalCopyright", "MIT. MxAkku (c) 2026 Jan Heinemann, portage Rust (c) 2027 Seubzero")
        .compile()
        .expect("ressources Windows");
}
