//! Embeds the app icon in the Windows executable. GPUI loads icon resource 1
//! for every window, so this also sets the window and taskbar icon.

fn main() {
    println!("cargo:rerun-if-changed=assets/lucerna.ico");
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
