//! Chromium draws pages, plays their sound and reaches the internet in
//! processes of their own. On macOS each has to be a small app inside
//! Lucerna's bundle; this is their program. On Windows and Linux Lucerna
//! starts itself for them, and this does nothing.

#[cfg(all(target_os = "macos", feature = "web"))]
fn main() -> std::process::ExitCode {
    use cef::{api_hash, args::Args, execute_process, library_loader::LibraryLoader, sys};

    let Ok(program) = std::env::current_exe() else {
        return std::process::ExitCode::FAILURE;
    };
    let chromium = LibraryLoader::new(&program, true);
    if !chromium.load() {
        eprintln!("Chromium could not be loaded");
        return std::process::ExitCode::FAILURE;
    }
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let args = Args::new();
    let code = execute_process(Some(args.as_main_args()), None, std::ptr::null_mut());
    // Without unloading Chromium, which its threads don't survive.
    std::process::exit(code)
}

#[cfg(not(all(target_os = "macos", feature = "web")))]
fn main() {}
