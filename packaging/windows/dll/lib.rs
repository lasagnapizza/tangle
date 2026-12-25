//! Tangle on Windows, in the shape Chromium's sandbox needs.
//!
//! There the sandbox has to be set up by a program built together with Chromium.
//! CEF ships that program as bootstrap.exe: it prepares the sandbox, loads the
//! DLL that has its own name and calls the function below. packaging/windows.sh
//! puts it in the download as tangle.exe, with this beside it as tangle.dll.
#![cfg(windows)]

use std::ffi::c_void;

/// `sandbox_info` is the only part Tangle needs. The rest is what Windows gives
/// a program at its start, and which Chromium this is. CEF's
/// include/cef_sandbox_win.h has the declaration.
#[unsafe(no_mangle)]
pub extern "C" fn RunWinMain(
    _instance: *mut c_void,
    _command_line: *mut u16,
    _show: i32,
    sandbox_info: *mut c_void,
    _version: *mut c_void,
) -> i32 {
    tangle::start(sandbox_info)
}
