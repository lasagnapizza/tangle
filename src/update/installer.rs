//! Windows: the new version comes as an installer, which replaces the files
//! once Tangle has ended.
//!
//! Until it is done nobody may open Tangle: Windows doesn't let the files of a
//! running program be replaced, and an install that stops half way is a mix of
//! two versions. So a mutex exists for as long as an installer is at work. The
//! Tangle that starts the installer makes it, and ends once the installer has it.
//! One that is opened meanwhile sees it, asks the installer to open Tangle at its
//! end, and is gone again.
//!
//! What can be tried without Windows is compiled for tests everywhere.

use super::handover::{self, Asked};
#[cfg(any(windows, test))]
use super::{fetch::{self, Miss}, manifest::Release};
#[cfg(any(windows, test))]
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// packaging/windows/installer.iss has the same name in it.
#[cfg(any(windows, test))]
const MUTEX: &str = r"Local\TangleBrowserUpdate";
/// There while any installer of Tangle runs, also one that a person started.
#[cfg(any(windows, test))]
const ANY_SETUP: &str = r"Local\TangleBrowserSetup";

/// How long the installer gets to unpack itself, which takes it a second. A
/// virus scanner may want to read all of it first.
#[cfg(windows)]
const UNPACKING: Duration = Duration::from_secs(30);

/// The file that asks the installer to open Tangle.
fn wanted(updates: &Path) -> PathBuf {
    updates.join("wanted")
}

/// What became of a launch that found an installer at work.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Left {
    /// This process has to end at once, and the installer opens Tangle.
    ToIt,
    /// The install is over, and this launch goes on like any other.
    Over,
    /// The install is over, but only after a wait: the files are others by now.
    Waited,
    /// The installer is still there after all the time it was given.
    TooLong,
}

/// Leaves a launch to the installer that is at work.
///
/// The installer looks for the file, lets go of the mutex and looks once more. If
/// the mutex is still there after the file was written, one of the two looks
/// finds it. If not, the install is over, and this launch goes on like any other.
/// Both can open Tangle then, and Chromium hands the second to the first.
///
/// If the file can't be written, nobody would open Tangle. Then the installer is
/// waited for, but not for longer than `patience`.
pub fn leave_it_to(
    updates: &Path,
    asked: Asked,
    at_work: &dyn Fn() -> bool,
    patience: Duration,
    log: &dyn Fn(&str),
) -> Left {
    if let Err(error) = handover::leave(updates, asked) {
        log(&format!("could not pass on what to open: {error}"));
    }
    let wanted = wanted(updates);
    if let Err(error) = std::fs::write(&wanted, "") {
        handover::take_back(updates);
        if !at_work() {
            log("an update was installed just now");
            return Left::Over;
        }
        // Still not opening: that would be in the way of the installer.
        log(&format!("waiting for an update, which could not be asked to open Tangle: {error}"));
        let started = Instant::now();
        while started.elapsed() < patience {
            std::thread::sleep(Duration::from_millis(100));
            if !at_work() {
                return Left::Waited;
            }
        }
        log("the installer does not end");
        return Left::TooLong;
    }
    if at_work() {
        log("an update is being installed, which opens Tangle when it is done");
        return Left::ToIt;
    }
    let _ = std::fs::remove_file(&wanted);
    handover::take_back(updates);
    log("an update was installed just now");
    Left::Over
}

/// Opens the Tangle in `folder` with what this launch was asked for, in its
/// place. Only at a launch: it is handed all that this process was given.
pub fn open_with(folder: &Path, args: &[String]) -> std::io::Result<()> {
    std::process::Command::new(folder.join("tangle.exe")).args(args).spawn().map(drop)
}

/// Whether a launch has asked for Tangle to be opened. Asks once.
#[cfg(windows)]
pub fn was_asked(updates: &Path) -> bool {
    std::fs::remove_file(wanted(updates)).is_ok()
}

/// What the installer is told. The folder too: with two copies installed, it
/// would only know of the last.
#[cfg(any(windows, test))]
fn installer_args(folder: &Path, wanted: &Path, relaunch: bool) -> Vec<OsString> {
    let switches = ["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-", "/NOCANCEL", "/NOCLOSEAPPLICATIONS", "/update=1"];
    let mut args: Vec<OsString> = switches.map(OsString::from).into();
    for (name, path) in [("/DIR=", folder), ("/wanted=", wanted)] {
        let mut arg = OsString::from(name);
        arg.push(path);
        args.push(arg);
    }
    if relaunch {
        args.push("/relaunch=1".into());
    }
    args
}

/// A command line as Inno Setup reads one: quotes keep spaces together, and a
/// backslash is only ever a backslash. Most programs take one before a quote for
/// something else, and Rust writes it for them. No path on Windows has a quote.
#[cfg(any(windows, test))]
fn command_line(program: &Path, args: &[OsString]) -> OsString {
    let mut line = OsString::new();
    for part in std::iter::once(program.as_os_str()).chain(args.iter().map(OsString::as_os_str)) {
        if !line.is_empty() {
            line.push(" ");
        }
        let quote = if part.to_string_lossy().contains(char::is_whitespace) { "\"" } else { "" };
        for piece in [quote.as_ref(), part, quote.as_ref()] {
            line.push(piece);
        }
    }
    line
}

/// Waits until the installer has the mutex. An error if it has ended without.
/// After `limit` it is left to itself: it can't go on before Tangle has ended. A
/// Tangle that is opened before it has the mutex is then in its way, and it gives
/// up without having changed anything.
#[cfg(any(windows, test))]
fn hand_over(taken: &dyn Fn() -> bool, ended: &dyn Fn() -> Option<u32>, limit: Duration) -> Result<(), String> {
    let started = Instant::now();
    while !taken() {
        if let Some(code) = ended() {
            return Err(format!("the installer ended before it began, with {code}"));
        }
        if started.elapsed() >= limit {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

/// Opens the installer and sees that it is the signed file. On Windows nobody can
/// write to it, delete it or put another in its place for as long as it is open.
#[cfg(any(windows, test))]
fn hold(file: &Path, signed: &Release) -> Result<std::fs::File, Miss> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Others may read it, which is all that starting it needs.
        const FILE_SHARE_READ: u32 = 1;
        options.share_mode(FILE_SHARE_READ);
    }
    let unread = |e| format!("{} can't be read: {e}", file.display());
    let held = options.open(file).map_err(unread)?;
    if fetch::is_signed(held.try_clone().map_err(unread)?, signed)? {
        Ok(held)
    } else {
        Err(Miss::Wrong(fetch::NOT_SIGNED.into()))
    }
}

/// Why the installer is not at work.
#[cfg(windows)]
pub enum NotStarted {
    /// Another one is.
    Busy,
    Failed(Miss),
}

#[cfg(windows)]
impl From<String> for NotStarted {
    fn from(why: String) -> NotStarted {
        NotStarted::Failed(why.into())
    }
}

/// Starts the installer `file`, which has to be that of `signed`, on the copy in
/// `folder`. It goes on once this process has ended, and with `relaunch` it opens
/// Tangle at its end.
#[cfg(windows)]
pub fn start(file: &Path, folder: &Path, updates: &Path, relaunch: bool, signed: &Release) -> Result<(), NotStarted> {
    // It runs in another folder than this process.
    let whole = |path: &Path| std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let (file, wanted) = (whole(file), whole(&wanted(updates)));
    if at_work() || any_setup() {
        return Err(NotStarted::Busy);
    }
    // Until the installer has the mutex, and so has been read and started.
    let _held = hold(&file, signed).map_err(NotStarted::Failed)?;
    // Of an earlier one that was cut short. From here on, whoever writes it has
    // seen the mutex.
    let _ = std::fs::remove_file(&wanted);
    let mutex = system::Mutex::new().map_err(|e| format!("could not announce the installer: {e}"))?;
    let mutex = mutex.ok_or(NotStarted::Busy)?;
    let line = command_line(&file, &installer_args(folder, &wanted, relaunch));
    // Not in the folder it is about to fill, which is where the Start menu starts
    // Tangle.
    let installer = system::start(&file, line, Some(&std::env::temp_dir()))
        .map_err(|e| format!("could not start {}: {e}", file.display()))?;
    Ok(hand_over(&|| mutex.is_taken(), &|| installer.ended(), UNPACKING)?)
}

/// Opens the Tangle in `folder`, on its own.
#[cfg(windows)]
pub fn open(folder: &Path) -> Result<(), String> {
    if shutting_down() {
        return Err("Windows is shutting down".into());
    }
    let program = folder.join("tangle.exe");
    let started = system::start(&program, command_line(&program, &[]), None);
    started.map(drop).map_err(|e| format!("could not start {}: {e}", program.display()))
}

#[cfg(windows)]
pub use system::shutting_down;

/// Whether an installer is replacing files, or is about to.
#[cfg(windows)]
pub fn at_work() -> bool {
    system::exists(MUTEX)
}

/// Whether any installer of Tangle runs, also one that a person started. That one
/// closes Tangle, which must not start another beside it.
#[cfg(windows)]
pub fn any_setup() -> bool {
    system::exists(ANY_SETUP)
}

/// Whether an installer is replacing files, or is about to.
#[cfg(not(windows))]
pub fn at_work() -> bool {
    false
}

#[cfg(windows)]
mod system {
    use std::ffi::{OsStr, OsString};
    use std::io::{Error, Result};
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT,
    };
    use windows_sys::Win32::System::Threading::{
        CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CreateMutexW, CreateProcessW, DETACHED_PROCESS,
        GetExitCodeProcess, OpenMutexW, PROCESS_INFORMATION, ReleaseMutex, STARTUPINFOW,
        SYNCHRONIZATION_SYNCHRONIZE, WaitForSingleObject,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN};

    fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
        text.as_ref().encode_wide().chain([0]).collect()
    }

    pub fn exists(mutex: &str) -> bool {
        let name = wide(mutex);
        let mutex = unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, name.as_ptr()) };
        if mutex.is_null() {
            // One of an administrator is there, and not for everybody to open.
            return unsafe { GetLastError() } == ERROR_ACCESS_DENIED;
        }
        // At once: it exists for as long as anybody has it open.
        unsafe { CloseHandle(mutex) };
        true
    }

    pub fn shutting_down() -> bool {
        unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
    }

    /// There for as long as this value or the installer lives. Being there is
    /// what launches look for. Being owned is how the installer says that it has
    /// it open too.
    pub struct Mutex(HANDLE);

    impl Mutex {
        /// Nothing if it is there already: another installer is at work.
        pub fn new() -> Result<Option<Mutex>> {
            let name = wide(super::MUTEX);
            let mutex = unsafe { CreateMutexW(null(), 0, name.as_ptr()) };
            let error = Error::last_os_error();
            let is = |code: u32| error.raw_os_error() == Some(code as i32);
            if mutex.is_null() {
                return if is(ERROR_ACCESS_DENIED) { Ok(None) } else { Err(error) };
            }
            // Closes it again if it is not to be ours.
            let mutex = Mutex(mutex);
            Ok(if is(ERROR_ALREADY_EXISTS) { None } else { Some(mutex) })
        }

        /// Whether the installer owns it. Has to be asked by one thread only.
        pub fn is_taken(&self) -> bool {
            match unsafe { WaitForSingleObject(self.0, 0) } {
                WAIT_TIMEOUT => true,
                WAIT_OBJECT_0 | WAIT_ABANDONED => {
                    unsafe { ReleaseMutex(self.0) };
                    false
                }
                _ => false,
            }
        }
    }

    impl Drop for Mutex {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }

    pub struct Process(HANDLE);

    impl Process {
        /// What it ended with, if it has.
        pub fn ended(&self) -> Option<u32> {
            let mut code = 0;
            let ended = unsafe { WaitForSingleObject(self.0, 0) == WAIT_OBJECT_0 };
            (ended && unsafe { GetExitCodeProcess(self.0, &mut code) } != 0).then_some(code)
        }
    }

    impl Drop for Process {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }

    /// Starts a program that outlives this one and has nothing of it but the
    /// variables: no console, and no open file. Rust's own `Command` always hands
    /// down whatever this process was given to hand down, such as the file that a
    /// terminal sends its output to.
    pub fn start(program: &Path, line: OsString, folder: Option<&Path>) -> Result<Process> {
        let program = wide(program);
        let mut line = wide(line);
        let folder = folder.map(wide);
        let folder = folder.as_ref().map_or(null(), |folder| folder.as_ptr());
        let mut startup: STARTUPINFOW = unsafe { std::mem::zeroed() };
        startup.cb = size_of::<STARTUPINFOW>() as u32;
        let mut create = |flags| {
            let mut started: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
            let created = unsafe {
                CreateProcessW(
                    program.as_ptr(),
                    line.as_mut_ptr(),
                    null(),
                    null(),
                    0,
                    flags,
                    null_mut(),
                    folder,
                    &startup,
                    &mut started,
                )
            };
            if created == 0 {
                return Err(Error::last_os_error());
            }
            unsafe { CloseHandle(started.hThread) };
            Ok(Process(started.hProcess))
        };
        // Whatever started Tangle can have put it in a job, which ends all that is
        // in it when it is closed. Not every job lets go of anybody.
        let alone = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP;
        match create(alone | CREATE_BREAKAWAY_FROM_JOB) {
            Err(error) if error.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32) => create(alone),
            result => result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::check::tests::{Folder, NOW, release_of};
    use std::cell::{Cell, RefCell};

    const LIMIT: Duration = Duration::from_secs(20);

    fn asked(address: &str) -> Asked {
        Asked { args: vec![address.into()], cwd: "/".into(), at: NOW }
    }

    #[test]
    fn what_the_installer_is_told() {
        let folder = Path::new(r"C:\Users\Zoë Ñu\AppData\Local\Programs\Tangle Browser");
        let wanted = Path::new(r"C:\Users\Zoë Ñu\AppData\Roaming\tangle\updates\wanted");
        let always = [
            "/SILENT",
            "/SUPPRESSMSGBOXES",
            "/NORESTART",
            "/SP-",
            "/NOCANCEL",
            "/NOCLOSEAPPLICATIONS",
            "/update=1",
            r"/DIR=C:\Users\Zoë Ñu\AppData\Local\Programs\Tangle Browser",
            r"/wanted=C:\Users\Zoë Ñu\AppData\Roaming\tangle\updates\wanted",
        ];
        assert_eq!(installer_args(folder, wanted, false), always);
        assert_eq!(installer_args(folder, wanted, true), [&always[..], &["/relaunch=1"]].concat());
    }

    #[test]
    fn only_the_signed_installer_is_started_and_it_stays_that_one() {
        let folder = Folder::new("held");
        let file = folder.put("setup.exe");
        assert_eq!(hold(&file, &release_of("2.3.0", b"y")).err(), Some(Miss::Wrong(fetch::NOT_SIGNED.into())));
        assert!(matches!(hold(&folder.updates().join("gone"), &release_of("2.3.0", b"x")), Err(Miss::Later(_))));
        let held = hold(&file, &release_of("2.3.0", b"x")).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"x");
        #[cfg(windows)]
        {
            let other = folder.put("other.exe");
            assert!(std::fs::OpenOptions::new().write(true).open(&file).is_err());
            assert!(std::fs::rename(&other, &file).is_err() && std::fs::remove_file(&file).is_err());
        }
        drop(held);
        std::fs::remove_file(&file).unwrap();
    }

    /// Inno Setup reads its command line in its own way: quotes keep spaces
    /// together, and a backslash is only ever a backslash.
    #[test]
    fn spaces_do_not_break_the_command_line() {
        let args = ["/SILENT", r"/DIR=D:\", r"/wanted=C:\Zoë Ñu\", "/relaunch=1"].map(OsString::from);
        assert_eq!(
            command_line(Path::new(r"C:\Zoë Ñu\2.3.0-setup.exe"), &args),
            r#""C:\Zoë Ñu\2.3.0-setup.exe" /SILENT /DIR=D:\ "/wanted=C:\Zoë Ñu\" /relaunch=1"#
        );
    }

    #[test]
    fn the_installer_knows_the_same_names() {
        let script = include_str!("../../packaging/windows/installer.iss");
        assert!(script.contains(&format!("'{MUTEX}'")));
        assert!(script.contains(&format!("'{ANY_SETUP}'")));
        for arg in installer_args(Path::new("a"), Path::new("b"), true) {
            let arg = arg.into_string().unwrap();
            // Those in small letters are ours.
            if let Some((name, _)) = arg[1..].split_once('=').filter(|(name, _)| *name == name.to_lowercase()) {
                assert!(script.contains(&format!("{{param:{name}|")), "{name}");
            }
        }
    }

    /// The end of an installer that was not told to open Tangle, as
    /// `DeinitializeSetup` has it, one step at a time.
    struct Installer<'a> {
        wanted: &'a Path,
        step: Cell<u32>,
        open: Cell<bool>,
        opened: Cell<u32>,
    }

    impl Installer<'_> {
        const STEPS: u32 = 4;

        fn at_work(&self) -> bool {
            self.step.get() < 2
        }

        fn go_on(&self, steps: u32) {
            for _ in 0..steps {
                match self.step.replace(self.step.get() + 1) {
                    // Lets go of the mutex in between.
                    0 | 2 => self.open.set(self.open.get() || self.wanted.exists()),
                    1 => {}
                    _ => {
                        if self.open.get() {
                            let _ = std::fs::remove_file(self.wanted);
                            self.opened.set(self.opened.get() + 1);
                        }
                    }
                }
            }
        }
    }

    /// Every order in which the last steps of an installer and those of a launch
    /// can fall.
    #[test]
    fn somebody_opens_tangle_whatever_the_order() {
        let folder = Folder::new("orders");
        let updates = folder.updates();
        for before in 0..=1 {
            for between in 0..=Installer::STEPS - before {
                for after in 0..=Installer::STEPS - before - between {
                    let order = format!("{before}, {between}, {after}");
                    let wanted = wanted(&updates);
                    let installer =
                        Installer { wanted: &wanted, step: Cell::new(0), open: Cell::new(false), opened: Cell::new(0) };
                    installer.go_on(before);
                    // The first look, which a launch only gets past while there is one.
                    assert!(installer.at_work(), "{order}");
                    installer.go_on(between);
                    let second_look = || {
                        installer.go_on(after);
                        installer.at_work()
                    };
                    let left = leave_it_to(&updates, asked("https://a.example"), &second_look, LIMIT, &|_| {}) == Left::ToIt;
                    installer.go_on(Installer::STEPS - before - between - after);

                    let opened = installer.opened.get() + u32::from(!left);
                    assert!(opened >= 1, "nobody opens Tangle: {order}");
                    // Its address is left for the other, or it opens it itself.
                    assert_eq!(handover::collect(&updates, NOW).len(), usize::from(left), "{order}");
                    assert!(!wanted.exists(), "{order}");
                }
            }
        }
    }

    #[test]
    fn a_launch_during_an_install_leaves_it_all_to_the_installer() {
        let folder = Folder::new("during");
        let lines = RefCell::new(Vec::new());
        let log = |line: &str| lines.borrow_mut().push(line.to_string());
        assert_eq!(leave_it_to(&folder.updates(), asked("https://a.example"), &|| true, LIMIT, &log), Left::ToIt);
        assert!(wanted(&folder.updates()).exists());
        assert_eq!(handover::collect(&folder.updates(), NOW), [asked("https://a.example")]);
        assert_eq!(lines.borrow().len(), 1);
    }

    /// Nobody else would open Tangle then.
    #[test]
    fn a_launch_that_cannot_ask_waits_for_the_installer() {
        let folder = Folder::new("cannot-ask");
        let nowhere = folder.updates().join("not-there");
        let looks = Cell::new(0);
        let leave = |ends_at: u32, patience| {
            looks.set(0);
            let at_work = || looks.replace(looks.get() + 1) < ends_at;
            leave_it_to(&nowhere, asked("https://a.example"), &at_work, patience, &|_| {})
        };
        assert_eq!(leave(0, LIMIT), Left::Over);
        assert_eq!(leave(3, LIMIT), Left::Waited);
        assert_eq!(looks.get(), 4);
        assert_eq!(leave(u32::MAX, Duration::from_millis(250)), Left::TooLong);
    }

    #[test]
    fn tangle_waits_until_the_installer_has_it() {
        let left = Cell::new(3);
        let taken = || left.replace(left.get() - 1) == 0;
        assert_eq!(hand_over(&taken, &|| None, Duration::from_secs(20)), Ok(()));
        assert_eq!(left.get(), -1);
        // Blocked, or no program at all: the caller has to know.
        let ended = hand_over(&|| false, &|| Some(5), Duration::from_secs(20));
        assert!(ended.unwrap_err().contains('5'));
        // Still unpacking itself. Tangle's own files are in its way by now.
        let started = Instant::now();
        assert_eq!(hand_over(&|| false, &|| None, Duration::from_millis(120)), Ok(()));
        assert!(started.elapsed() >= Duration::from_millis(120));
    }
}
