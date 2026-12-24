//! Bettet Icon und Versionsangaben in die EXE ein.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    // Das Ziel zählt, nicht der Rechner, der baut.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    winresource::WindowsResource::new()
        .set_icon("assets/icon.ico")
        .set("ProductName", "AmbiPlayer")
        .set("FileDescription", "AmbiPlayer")
        .compile()
        .expect("Icon konnte nicht eingebettet werden");
}
