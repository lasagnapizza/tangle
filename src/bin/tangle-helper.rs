//! Chromium's other processes on macOS.
//!
//! Chromium draws each page, talks to the GPU and plays sound in processes of
//! their own. On Linux and Windows those are `tangle` started again with a
//! `--type` switch. On macOS each kind has to be a small app of its own inside
//! the bundle (`Tangle Browser Helper (Renderer).app` and so on), and all of
//! them are this program. `packaging/macos.sh` puts it there.
//!
//! It takes no part in the app itself: it goes into the sandbox, loads Chromium
//! and lets it run.

#[cfg(target_os = "macos")]
fn main() -> std::process::ExitCode {
    use cef::{args::Args, *};
    use std::process::ExitCode;

    let args = Args::new();
    let exe = std::env::current_exe().unwrap_or_default();
    // From Helper.app/Contents/MacOS up to the bundle's Frameworks folder.
    let framework = exe.parent().unwrap_or(&exe).join("../../..").join(sys::FRAMEWORK_PATH);
    if !framework.exists() {
        eprintln!("tangle-helper: no Chromium at {}", framework.display());
        return ExitCode::FAILURE;
    }
    // Before Chromium is loaded, which is what the sandbox is there to hold.
    let mut sandbox = sandbox::Sandbox::new();
    sandbox.initialize(args.as_main_args());

    let loader = library_loader::LibraryLoader::new(&exe, true);
    if !loader.load() {
        eprintln!("tangle-helper: could not load {}", framework.display());
        return ExitCode::FAILURE;
    }

    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let code = execute_process(Some(args.as_main_args()), None::<&mut App>, std::ptr::null_mut());
    drop(loader);
    ExitCode::from(code.clamp(0, 255) as u8)
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("tangle-helper is only used on macOS. Here, run tangle.");
}
