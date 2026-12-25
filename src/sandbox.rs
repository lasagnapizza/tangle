//! Whether Chromium can keep pages in its sandbox here.
//!
//! The sandbox holds the processes that run what a page brings along, so that a
//! page that breaks into one of them still can't reach your files. Chromium
//! refuses to start when it is asked for a sandbox the system won't give, and
//! some Linux systems won't. There Tangle opens without it and says so.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};

/// What to do about a system that won't allow it.
pub const HELP: &str = "https://github.com/lasagnapizza/tangle/blob/master/docs/sandbox.md";

static ON: AtomicBool = AtomicBool::new(false);

/// Whether pages are in the sandbox. Known once `settle` has run.
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Finds out, before Chromium starts, whether to ask it for the sandbox. `info` is
/// what `tangle::start` was given.
pub fn settle(info: *mut c_void) -> bool {
    let on = possible(info);
    ON.store(on, Ordering::Relaxed);
    if !on {
        eprintln!("tangle: this system does not allow Chromium's sandbox, so pages run without it. See {HELP}");
    }
    on
}

/// Each helper of the Mac app puts itself in the sandbox (src/bin/tangle-helper.rs).
#[cfg(target_os = "macos")]
fn possible(_: *mut c_void) -> bool {
    true
}

/// Only Chromium's own small program can set the sandbox up, and it hands over
/// what it made (packaging/windows/dll).
#[cfg(windows)]
fn possible(info: *mut c_void) -> bool {
    !info.is_null()
}

#[cfg(target_os = "linux")]
fn possible(_: *mut c_void) -> bool {
    namespaces() || setuid_helper()
}

/// Chromium's older way in: its own small program beside this one, which has to
/// belong to root and run as root.
#[cfg(target_os = "linux")]
fn setuid_helper() -> bool {
    use std::os::unix::fs::MetadataExt;
    let exe = std::env::current_exe().unwrap_or_default();
    std::fs::metadata(exe.with_file_name("chrome-sandbox")).is_ok_and(|m| m.uid() == 0 && m.mode() & 0o4001 == 0o4001)
}

/// Tries what Chromium will do, in a process of its own: go into a new user
/// namespace, and use the rights that come with it. Making the namespace is not
/// enough to go by. Ubuntu allows that much and then withholds the rights.
#[cfg(target_os = "linux")]
fn namespaces() -> bool {
    // Made here, because the new process may do nothing but plain system calls.
    let uid_map = format!("{0} {0} 1", unsafe { libc::geteuid() });
    let gid_map = format!("{0} {0} 1", unsafe { libc::getegid() });
    let write = |file: &std::ffi::CStr, text: &str| unsafe {
        let fd = libc::open(file.as_ptr(), libc::O_WRONLY | libc::O_CLOEXEC);
        fd >= 0 && libc::write(fd, text.as_ptr().cast(), text.len()) == text.len() as isize
    };
    unsafe {
        let child = libc::fork();
        if child == 0 {
            let works = libc::unshare(libc::CLONE_NEWUSER) == 0
                && write(c"/proc/self/setgroups", "deny")
                && write(c"/proc/self/uid_map", &uid_map)
                && write(c"/proc/self/gid_map", &gid_map)
                && libc::unshare(libc::CLONE_NEWPID | libc::CLONE_NEWNET) == 0;
            libc::_exit(if works { 0 } else { 1 });
        }
        let mut status = 0;
        while child > 0 && libc::waitpid(child, &mut status, 0) == -1 {
            if std::io::Error::last_os_error().raw_os_error() != Some(libc::EINTR) {
                return false;
            }
        }
        child > 0 && libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0
    }
}
