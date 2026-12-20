//! Embeds the app icon in the Windows executable (GPUI already embeds a
//! manifest that declares Windows 10 and 11). GPUI loads
//! icon resource 1 for every window, so this also sets the window and
//! taskbar icon. On Linux, lets the app find Chromium's library (libcef.so)
//! in its own folder.

fn main() {
    println!("cargo:rerun-if-changed=assets/lucerna.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-arg-bins=-Wl,-rpath,$ORIGIN");
    }
    #[cfg(windows)]
    {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("assets/lucerna.ico");
        resource.set("ProductName", "Lucerna Presenter");
        resource.set("FileDescription", "Lucerna Presenter");
        if let Err(error) = resource.compile() {
            println!("cargo:warning=could not embed the app icon: {error}");
        }
    }
}
