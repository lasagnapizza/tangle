//! Tangle Browser, from its start to its end.
//!
//! A library, because two programs start it: `tangle` (main.rs), and on Windows
//! the DLL that Chromium's sandbox needs (packaging/windows/dll).

mod app;
mod browser;
mod icon;
mod keys;
mod mark;
mod sandbox;
mod store;
mod update;
mod wheel;

use cef::{args::Args, *};
use std::ffi::c_void;

/// Runs Tangle, or the part of Chromium that this process was started for, and
/// says what the process should end with. `sandbox_info` is what Chromium's
/// sandbox needs on Windows, and null everywhere else.
pub fn start(sandbox_info: *mut c_void) -> i32 {
    // `tangle --write-icon icon.png [size] [--padded]` writes the app icon,
    // for installers. A name ending in `.ico` gets the Windows icon file, and
    // `--padded` the room around the card that a macOS icon has.
    let argv: Vec<String> = std::env::args().collect();
    if argv.get(1).map(String::as_str) == Some("--write-icon") {
        let path = argv.get(2).map(String::as_str).unwrap_or("tangle.png");
        let rest = argv.get(3..).unwrap_or_default();
        let size = rest.iter().find_map(|a| a.parse::<u32>().ok()).unwrap_or(256).clamp(16, 1024);
        let padded = rest.iter().any(|a| a == "--padded");
        return match icon::write(std::path::Path::new(path), size, padded) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("tangle: {e}");
                1
            }
        };
    }

    // An update is asked for its version before it is trusted to start, and
    // Chromium starts its other processes from this program. Neither is a
    // launch: no data folder, no lock.
    let version_only = argv.get(1).map(String::as_str) == Some("--version");
    if !version_only && !argv.iter().any(|a| a.starts_with("--type=")) {
        if update::at_launch(argv.get(1..).unwrap_or_default()) {
            return 0;
        }
        // For packaging/update-test.sh: a version that never draws a frame. It
        // is fixed when building, and never set for a release.
        if option_env!("TANGLE_TEST_BROKEN").is_some() {
            eprintln!("tangle: built to fail");
            return 1;
        }
    }

    // On macOS Chromium is a framework inside the app bundle, loaded by hand.
    #[cfg(target_os = "macos")]
    let _chromium = {
        let exe = std::env::current_exe().unwrap_or_default();
        let framework = exe.parent().unwrap_or(&exe).join("../Frameworks").join(sys::FRAMEWORK_PATH);
        if !framework.exists() {
            eprintln!("tangle: no Chromium at {}", framework.display());
            eprintln!("tangle: on macOS it runs from its app bundle, which packaging/macos.sh builds");
            return 1;
        }
        let loader = library_loader::LibraryLoader::new(&exe, false);
        if !loader.load() {
            eprintln!("tangle: could not load {}", framework.display());
            return 1;
        }
        loader
    };

    // Only here, where Chromium's library is known to load on this system.
    if version_only {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return 0;
    }

    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);

    let args = Args::new();
    let Some(cmd) = args.as_cmd_line() else {
        eprintln!("tangle: could not read the command line");
        return 1;
    };

    // Chromium runs its renderer, GPU and utility processes from this same
    // executable. Those child processes stop here.
    let is_browser_process = cmd.has_switch(Some(&CefString::from("type"))) != 1;
    let mut cef_app = browser::build_app();
    let code = execute_process(
        Some(args.as_main_args()),
        Some(&mut cef_app),
        sandbox_info.cast(),
    );
    if !is_browser_process {
        return code.max(0);
    }

    // Addresses and files named on the command line open as pages. If tangle
    // is already running, CEF hands them to it instead (see below).
    let launch: Vec<String> = std::env::args().skip(1).filter(|a| !a.starts_with('-')).collect();
    if !launch.is_empty() {
        browser::post_launch(&launch, &std::env::current_dir().unwrap_or_default());
    }

    let data = store::data_dir();
    let profile = data.join("profile");
    let settings = Settings {
        no_sandbox: if sandbox::settle(sandbox_info) { 0 } else { 1 },
        windowless_rendering_enabled: 1,
        external_message_pump: 1,
        persist_session_cookies: 1,
        root_cache_path: CefString::from(profile.to_string_lossy().as_ref()),
        cache_path: CefString::from(profile.join("default").to_string_lossy().as_ref()),
        log_file: CefString::from(data.join("cef.log").to_string_lossy().as_ref()),
        log_severity: LogSeverity::WARNING,
        ..Default::default()
    };
    if initialize(
        Some(args.as_main_args()),
        Some(&settings),
        Some(&mut cef_app),
        sandbox_info.cast(),
    ) != 1
    {
        // One tangle per profile: a second launch passes its arguments to the
        // running one (on_already_running_app_relaunch there) and stops here.
        if get_exit_code() == sys::cef_resultcode_t::CEF_RESULT_CODE_NORMAL_EXIT_PROCESS_NOTIFIED as i32 {
            eprintln!("tangle: already running, passed this on to it");
            return 0;
        }
        eprintln!("tangle: CEF failed to initialize (see {})", data.join("cef.log").display());
        return 1;
    }

    // This process opens the window, so what others were asked for comes here.
    update::is_open();
    for asked in update::left_to_open() {
        browser::post_launch(&asked.args, &asked.cwd);
    }

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Tangle Browser")
        .with_app_id("tangle")
        .with_icon(std::sync::Arc::new(egui::IconData { rgba: icon::rgba(128), width: 128, height: 128 }))
        .with_inner_size([1440.0, 900.0])
        .with_min_inner_size([720.0, 480.0]);
    // The board is the whole window: no frame shows around it. The app's own
    // pieces move the window and carry its buttons (app/chrome.rs).
    if app::frameless() {
        viewport = if cfg!(target_os = "macos") {
            // The Mac keeps its frame and shows none of it: the board runs under a
            // see-through title bar with no title and no buttons. The frame still
            // gives the window its round corners, its shadow and its resizing.
            viewport
                .with_fullsize_content_view(true)
                .with_titlebar_shown(false)
                .with_title_shown(false)
                .with_titlebar_buttons_shown(false)
        } else {
            viewport.with_decorations(false)
        };
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    let result = eframe::run_native(
        "tangle",
        options,
        Box::new(|cc| Ok(Box::new(app::Tangle::new(cc)))),
    );

    update::stop();
    // Give the browsers closed in on_exit a moment to finish before shutdown.
    for _ in 0..40 {
        do_message_loop_work();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    cef::shutdown();
    // On a Mac, Cmd+Q never comes back here, so on_exit does it then.
    update::on_quit();

    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("tangle: {e}");
            1
        }
    }
}
