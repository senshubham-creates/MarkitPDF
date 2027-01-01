// Puts the app icon into the Windows .exe, so Explorer, the taskbar and
// shortcuts show it. Other platforms take the icon from elsewhere (the
// .app bundle on a Mac, the window icon set in main.rs).
fn main() {
    // An iPad app carries its libraries in this folder.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("ios") {
        println!("cargo:rustc-link-arg-bins=-Wl,-rpath,@executable_path/Frameworks");
    }
    println!("cargo:rerun-if-changed=assets/icon/markitpdf.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon/markitpdf.ico");
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not embed the app icon: {e}");
        }
    }
}
