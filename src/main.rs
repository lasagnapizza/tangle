mod app;
mod browser;
mod icon;
mod keys;
mod store;

use cef::{args::Args, *};
use std::process::ExitCode;

fn main() -> ExitCode {
    // `tangle --write-icon icon.png` writes the app icon, for installers.
    let argv: Vec<String> = std::env::args().collect();
    if argv.get(1).map(String::as_str) == Some("--write-icon") {
        let path = argv.get(2).map(String::as_str).unwrap_or("tangle.png");
        return match icon::write_png(std::path::Path::new(path), 256) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("tangle: {e}");
                ExitCode::FAILURE
            }
        };
    }

    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);

    let args = Args::new();
    let Some(cmd) = args.as_cmd_line() else {
        eprintln!("tangle: could not read the command line");
        return ExitCode::FAILURE;
    };

    // Chromium runs its renderer, GPU and utility processes from this same
    // executable. Those child processes stop here.
    let is_browser_process = cmd.has_switch(Some(&CefString::from("type"))) != 1;
    let mut cef_app = browser::build_app();
    let code = execute_process(
        Some(args.as_main_args()),
        Some(&mut cef_app),
        std::ptr::null_mut(),
    );
    if !is_browser_process {
        return ExitCode::from(code.max(0) as u8);
    }

    let data = store::data_dir();
    let profile = data.join("profile");
    let settings = Settings {
        no_sandbox: 1,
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
        std::ptr::null_mut(),
    ) != 1
    {
        eprintln!("tangle: CEF failed to initialize (see {})", data.join("cef.log").display());
        return ExitCode::FAILURE;
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("tangle")
            .with_app_id("tangle")
            .with_icon(std::sync::Arc::new(egui::IconData { rgba: icon::rgba(128), width: 128, height: 128 }))
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([720.0, 480.0]),
        ..Default::default()
    };
    let result = eframe::run_native(
        "tangle",
        options,
        Box::new(|cc| Ok(Box::new(app::Tangle::new(cc)))),
    );

    // Give the browsers closed in on_exit a moment to finish before shutdown.
    for _ in 0..40 {
        do_message_loop_work();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    cef::shutdown();

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("tangle: {e}");
            ExitCode::FAILURE
        }
    }
}
