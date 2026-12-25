// A release build on Windows is a desktop app: no console window behind it.
#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

use std::process::ExitCode;

// On Windows this is for building and testing only, and pages have no sandbox
// in it. The download is made from packaging/windows/dll.
fn main() -> ExitCode {
    ExitCode::from(tangle::start(std::ptr::null_mut()).clamp(0, 255) as u8)
}
