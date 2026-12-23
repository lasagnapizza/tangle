//! Switching: the new version takes the place of the running one on disk, and
//! is opened. Also the way back.
//!
//! The files are only moved once the record on disk says how to undo it, and
//! the program at the path people start is a whole one at every moment. It is
//! replaced only if it is the running version: it can have been replaced since
//! this process started, and then it is neither the old one nor ours to touch.

use super::fetch::Miss;
#[cfg(target_os = "linux")]
use super::fetch::{Hashed, NOT_SIGNED};
use super::install::{self, Install};
use super::manifest::{self, Release, Version};
use super::record::{Launch, Record, Waiting, log_in};
use super::updater::{clear_leftovers, remove, waiting_version};
#[cfg(windows)]
use super::installer::{self, NotStarted};
#[cfg(any(target_os = "macos", all(test, target_os = "linux")))]
use super::bundle::{self, Marks, RealDisk, Tools};
#[cfg(target_os = "linux")]
use std::io::Read;
use std::cell::Cell;
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::{
    fs,
    os::unix::fs::MetadataExt,
    process::{Child, Command},
    time::Duration,
};

/// The program at the path that people start, as far as a switch goes.
pub trait Program {
    /// Which version is there now. It need not be the running one.
    fn version(&self) -> Result<Version, String>;
    /// Puts `new` there, after copying what is there to `keep_old`. On a
    /// put-back there is nothing to keep: what runs is the version that does not
    /// work, and it would overwrite the only good copy. When this fails, the
    /// installed copy is as it was. It does when `version` has not been asked, or
    /// was not the running one, or the file is another by now. It also does when
    /// `new` is not the file of `signed`. There is no list for a put-back.
    fn replace(&self, new: &Path, keep_old: Option<&Path>, signed: Option<&Release>) -> Result<(), Miss>;
    /// Whose signature on a list counts.
    fn keys(&self) -> Vec<&str> {
        manifest::keys()
    }
    /// Whether an installer does the replacing, once this process has ended. It
    /// keeps nothing of the old version, and opens Tangle itself.
    fn by_installer(&self) -> bool {
        false
    }
    /// Why nothing may be replaced at this moment, if anything is in the way.
    /// Asked before a try is counted.
    fn not_now(&self) -> Option<&'static str> {
        None
    }
    /// After `replace` failed: whether that was because of something else at work,
    /// before anything was tried.
    fn never_began(&self) -> bool {
        false
    }
    /// Lets go of what a check that was cut short left behind in `dir` and that
    /// can't just be deleted: a mounted disk image, on a Mac. True when it did.
    fn let_go(&self, dir: &Path) -> bool {
        let _ = dir;
        false
    }
}

/// The real one.
pub struct Installed<'a> {
    install: &'a Install,
    running: Version,
    /// Whether to open Tangle again once this process is done. An installer that
    /// was started does it itself, so then this is false.
    pub restart: Cell<bool>,
    never_began: Cell<bool>,
    /// The file that said it is the running version.
    #[cfg(target_os = "linux")]
    ours: Cell<Option<Stamp>>,
    /// The same for a Mac app.
    #[cfg(any(target_os = "macos", all(test, target_os = "linux")))]
    our_bundle: Cell<Option<Marks>>,
    #[cfg(any(target_os = "macos", all(test, target_os = "linux")))]
    pub tools: Tools<'a>,
    pub keys: Vec<&'a str>,
}

impl Installed<'_> {
    pub fn new(install: &Install, running: Version) -> Installed<'_> {
        Installed {
            install,
            running,
            restart: Cell::new(false),
            never_began: Cell::new(false),
            #[cfg(target_os = "linux")]
            ours: Cell::new(None),
            #[cfg(any(target_os = "macos", all(test, target_os = "linux")))]
            our_bundle: Cell::new(None),
            #[cfg(any(target_os = "macos", all(test, target_os = "linux")))]
            tools: Tools::OF_THE_SYSTEM,
            keys: manifest::keys(),
        }
    }
}

impl Program for Installed<'_> {
    fn version(&self) -> Result<Version, String> {
        match self.install {
            #[cfg(target_os = "linux")]
            Install::AppImage(file) => {
                self.ours.set(None);
                let before = Stamp::of(fs::metadata(file));
                let version = super::check::version_of(file, ANSWER, &|| true)?;
                if version == self.running && Stamp::of(fs::metadata(file)) == before {
                    self.ours.set(before);
                }
                Ok(version)
            }
            #[cfg(any(target_os = "macos", all(test, target_os = "linux")))]
            Install::Mac(app) => {
                self.our_bundle.set(None);
                let before = bundle::marks(app);
                let tools = self.tools.within(self.tools.answer);
                let program = bundle::program(app, &tools)?;
                let version = super::check::version_of(&program, tools.left(), &|| true)?;
                if version == self.running && bundle::marks(app) == before {
                    self.our_bundle.set(before);
                }
                Ok(version)
            }
            _ => Ok(self.running),
        }
    }

    fn replace(&self, new: &Path, keep_old: Option<&Path>, signed: Option<&Release>) -> Result<(), Miss> {
        match self.install {
            #[cfg(target_os = "linux")]
            Install::AppImage(file) => {
                replace_file(file, self.ours.get().ok_or(UNKNOWN)?, new, keep_old, signed)
            }
            #[cfg(any(target_os = "macos", all(test, target_os = "linux")))]
            Install::Mac(app) => {
                let ours = self.our_bundle.get().ok_or(UNKNOWN)?;
                bundle::replace(app, ours, new, keep_old, signed, &RealDisk, &self.tools)
            }
            #[cfg(windows)]
            Install::Windows(folder) => {
                let updates = super::record::dir();
                let signed = signed.ok_or("there is no signed list for it")?;
                let started = installer::start(new, folder, &updates, self.restart.get(), signed);
                match started {
                    Ok(()) => {
                        self.restart.set(false);
                        Ok(())
                    }
                    Err(NotStarted::Busy) => {
                        self.never_began.set(true);
                        Err("another installer of Tangle is at work".into())
                    }
                    Err(NotStarted::Failed(why)) => {
                        // A launch that saw it at work has left it to open Tangle.
                        if installer::was_asked(&updates) {
                            self.restart.set(true);
                        }
                        Err(why)
                    }
                }
            }
            _ => {
                let _ = (new, keep_old, signed);
                Err("not on this system".into())
            }
        }
    }

    fn keys(&self) -> Vec<&str> {
        self.keys.clone()
    }

    fn by_installer(&self) -> bool {
        matches!(self.install, Install::Windows(_))
    }

    fn never_began(&self) -> bool {
        self.never_began.get()
    }

    #[cfg(windows)]
    fn not_now(&self) -> Option<&'static str> {
        if installer::shutting_down() {
            Some("not switching, Windows is shutting down")
        } else if installer::at_work() {
            // Of a copy with another data folder. Two at once would write over
            // each other.
            Some("not switching, another update is being installed")
        } else if installer::any_setup() {
            Some("not switching, somebody is installing Tangle")
        } else {
            None
        }
    }

    #[cfg(any(target_os = "macos", all(test, target_os = "linux")))]
    fn let_go(&self, dir: &Path) -> bool {
        matches!(self.install, Install::Mac(_)) && bundle::let_go(dir, &self.tools)
    }
}

#[cfg(unix)]
const UNKNOWN: &str = "the installed one is not known to be the running version";

/// How long the installed program may take to say its version. Nobody sees a
/// window until it has.
#[cfg(unix)]
pub const ANSWER: Duration = Duration::from_secs(20);

/// Tells one file from another that took its name, or that was written over it.
#[cfg(unix)]
#[derive(Clone, Copy, PartialEq)]
pub struct Stamp([i64; 5]);

#[cfg(unix)]
impl Stamp {
    pub fn of(file: std::io::Result<fs::Metadata>) -> Option<Stamp> {
        let file = file.ok()?;
        Some(Stamp([file.dev() as i64, file.ino() as i64, file.size() as i64, file.mtime(), file.mtime_nsec()]))
    }
}

/// Beside the program, because only a rename within one folder is never seen
/// half done. The number of the process follows: Tangles with other data
/// folders can be at it at the same time.
#[cfg(unix)]
const BESIDE: &str = ".tangle-update-";

#[cfg(unix)]
pub fn beside(file: &Path) -> PathBuf {
    file.with_file_name(format!("{BESIDE}{}", std::process::id()))
}

/// The process a file or bundle beside the program belongs to.
#[cfg(unix)]
pub fn whose(file: &Path) -> Option<i32> {
    file.file_name()?.to_str()?.strip_prefix(BESIDE)?.parse().ok().filter(|&pid| pid > 0)
}

/// Whether a process has ended. One that may not be asked is somebody else's
/// and still there.
#[cfg(unix)]
fn has_ended(pid: i32) -> bool {
    let asked = unsafe { libc::kill(pid, 0) };
    asked != 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

/// Starts the copy that is installed now, on its own: it outlives this process
/// and holds on to nothing of it.
pub fn open_again(install: &Install) -> Result<(), String> {
    match install {
        #[cfg(target_os = "linux")]
        Install::AppImage(file) => start_alone(from_outside(file)),
        #[cfg(any(target_os = "macos", all(test, target_os = "linux")))]
        Install::Mac(app) => start_alone(bundle::opener(&install::real(app))),
        #[cfg(windows)]
        Install::Windows(folder) => installer::open(folder),
        _ => Err("not on this system".into()),
    }
}

/// Deletes what a switch left beside the program: a copy that was cut short, or
/// the Mac app from before, which its process still ran from. Called before this
/// process has made one: something with its number is a leftover too. One that
/// belongs to somebody else and can't be deleted stays.
pub fn tidy(install: &Install) {
    #[cfg(unix)]
    if let Install::AppImage(file) | Install::Mac(file) = install
        && let Some(folder) = install::real(file).parent()
    {
        let entries = fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path());
        let of_the_dead = |pid| pid as u32 == std::process::id() || has_ended(pid);
        entries.filter(|path| whose(path).is_some_and(of_the_dead)).for_each(|path| remove(&path));
        #[cfg(any(target_os = "macos", all(test, target_os = "linux")))]
        if let Install::Mac(app) = install {
            bundle::tidy_out(&install::real(app), &of_the_dead);
        }
    }
    #[cfg(not(unix))]
    let _ = install;
}

/// Moves the files for a switch that `record` has begun. The way back goes on
/// record first: a new version that doesn't start can only be undone by a
/// record from before it.
///
/// What waits was good when it arrived, but that can be days ago, in a folder
/// that other programs can write to. So everything is asked of the signed list
/// again. A file that is not the signed one goes, and the try stays counted.
pub fn switch(dir: &Path, record: &mut Record, waiting: &Waiting, program: &dyn Program) -> Result<(), String> {
    if !waiting.signed.is_kept() {
        // Downloaded by a Tangle that didn't keep the list. Nobody is at fault.
        record.not_begun();
        throw_away(dir, record, waiting);
        return Err("its signed list was not kept, so it is to be fetched again".into());
    }
    let signed = waiting.signed.read(&program.keys()).ok().filter(|signed| *signed == waiting.release);
    let Some(signed) = signed else {
        throw_away(dir, record, waiting);
        return Err("it is not what the signed list says".into());
    };

    let old = (!program.by_installer()).then(|| dir.join("old"));
    if let Some(attempt) = &mut record.attempt {
        attempt.old = old.clone();
    }
    record.save(dir).map_err(|e| format!("could not save the record: {e}"))?;
    let put = program.replace(&waiting.file, old.as_deref(), Some(&signed));
    if let Err(Miss::Wrong(_)) = &put {
        throw_away(dir, record, waiting);
    } else if put.is_err() && program.never_began() {
        record.not_begun();
        // Should this fail, it only stays counted.
        let _ = record.save(dir);
    }
    put.map_err(|why| why.to_string())
}

/// Deletes what was waiting, once the record no longer names it. The switch to it
/// is over, and nothing has moved. The next check is due at once, to fetch it again
/// as long as it has tries left.
fn throw_away(dir: &Path, record: &mut Record, waiting: &Waiting) {
    (record.waiting, record.attempt, record.last_try) = (None, None, 0);
    if record.save(dir).is_ok() {
        remove(&waiting.file);
    }
}

/// What a launch does about updates before it opens, for a copy that updates
/// itself and has the data folder to itself. True when this process is not, or no
/// longer, the version installed.
///
/// `closing` tells whoever is started meanwhile to wait, and with `false` that
/// this one stays open after all.
pub fn settle(
    dir: &Path,
    install: &Install,
    running: Version,
    enabled: bool,
    program: &dyn Program,
    closing: &dyn Fn(bool),
    now: u64,
) -> bool {
    let log = |line: &str| log_in(dir, &format!("at launch of {running}: {line}"));
    let mut record = Record::load(dir);
    let before = record.clone();
    // This version is still here, so the installer that was to replace it failed.
    // It may have opened this one. Starting it again at once could make three
    // failures of one, with no window in between, so that waits for the next time.
    let failed = record.attempt.as_ref().filter(|attempt| {
        let newer = attempt.version.parse::<Version>().is_ok_and(|version| version > running);
        program.by_installer() && newer && attempt.program == install.program()
    });
    let failed = failed.map(|attempt| attempt.version.clone());
    let not_now = waiting_version(&record, running).and_then(|_| program.not_now());
    // Kept out of sight where nothing can be replaced, or its tries would be
    // used up on a folder that may be opened again tomorrow.
    let held =
        record.waiting.take_if(|_| failed.is_some() || not_now.is_some() || install::stuck(install).is_some());
    let launch = record.launch(running, &install.program(), enabled, now);
    if enabled && launch == Launch::Open && record.waiting.is_none() {
        record.waiting = held;
    }

    // Only when there is something to do or to delete, as it takes a moment.
    // This can't go round: the installed one is opened instead, and that one
    // finds itself there, since it runs the version it said it was.
    if launch != Launch::Open || record != before {
        closing(true);
        match program.version() {
            Ok(version) if version == running => closing(false),
            Ok(version) => {
                log(&format!("leaving it to {version}, which is installed by now"));
                return true;
            }
            Err(why) => {
                log(&format!("opening, the installed one doesn't say its version: {why}"));
                closing(false);
                return false;
            }
        }
    }

    // Before acting on it: a crash from here on has to find it counted.
    let saved = record.save(dir);
    if let Err(error) = &saved {
        log(&format!("could not save the record: {error}"));
    } else {
        tidy(install);
        let old = dir.join("old");
        remove(&unfinished(&old));
        // What the record on disk no longer names, nobody will come back for. It
        // can name it through another link than the one this launch came by.
        let kept = record.attempt.as_ref().and_then(|attempt| attempt.old.as_deref());
        if kept.is_none_or(|kept| install::real(kept) != install::real(&old)) {
            remove(&old);
        }
        if let Some(waiting) = before.waiting
            && record.waiting.is_none()
        {
            remove(&waiting.file);
        }
        // The installer was still running when the version it installed drew its
        // first frame, and a program that runs can't be deleted.
        if program.by_installer() && record.attempt.is_none() {
            clear_leftovers(dir, &record);
        }
    }

    if program.let_go(dir) {
        log("let go of a disk image that was left");
    }
    if let Some(version) = failed {
        log(&format!("switching to {version} did not work"));
    }
    if let Some(why) = not_now {
        log(why);
    }

    let (what, swapped) = match launch {
        Launch::Open => {
            log("opening");
            return false;
        }
        Launch::Switch(waiting) => {
            closing(true);
            (format!("switching to {}", waiting.release.version), switch(dir, &mut record, &waiting, program))
        }
        // Even when the record could not be saved: staying on a version that
        // doesn't start is worse than anything a second try could do.
        Launch::PutBack(attempt) => {
            closing(true);
            let old = attempt.old.ok_or_else(|| "it was not kept".to_string());
            let put = old.and_then(|old| {
                program.replace(&old, None, None).map_err(|why| why.to_string())?;
                // Once is enough. Should the one put back be no better, it
                // would be put back at every launch, for ever.
                record.attempt = None;
                if let Err(error) = record.save(dir) {
                    log(&format!("could not save the record: {error}"));
                    remove(&old);
                }
                Ok(())
            });
            ("putting the version before back".into(), put)
        }
    };
    match swapped {
        Ok(()) => log(&format!("{what} worked")),
        Err(why) => {
            log(&format!("{what} failed, opening this one: {why}"));
            closing(false);
            return false;
        }
    }
    true
}

#[cfg(target_os = "linux")]
fn replace_file(
    file: &Path,
    ours: Stamp,
    new: &Path,
    keep_old: Option<&Path>,
    signed: Option<&Release>,
) -> Result<(), Miss> {
    // Through a link to what it points at, or the link would be replaced and
    // the program behind it stay old. It also has to exist.
    let file = file.canonicalize().map_err(|e| format!("{} can't be found: {e}", file.display()))?;
    let unread = |e| format!("{} can't be read: {e}", file.display());
    // Opened once, so that what is copied is what was looked at.
    let mut old = fs::File::open(&file).map_err(unread)?;
    let looked_at = old.metadata().map_err(unread)?;
    let permissions = looked_at.permissions();
    if Stamp::of(Ok(looked_at)) != Some(ours) {
        return Err(CHANGED.into());
    }
    if !new.is_file() {
        return Err(format!("{} is not there", new.display()).into());
    }
    if let Some(keep) = keep_old {
        keep_whole(keep, |to| copy(&mut old, to, &permissions))?;
    }
    let put = put_over(&file, ours, new, signed, &permissions);
    // Of no use when nothing was replaced, and the disk may be full.
    if put.is_err()
        && let Some(keep) = keep_old
    {
        remove(keep);
    }
    put
}

/// Copies the version from before to `keep`, where a put-back looks for it. It
/// gets that name once it is whole: the record already says that it is there,
/// and one cut short would be put back as if it were good.
#[cfg(unix)]
pub fn keep_whole(keep: &Path, copy: impl FnOnce(&Path) -> Result<(), String>) -> Result<(), String> {
    let unfinished = unfinished(keep);
    remove(&unfinished);
    copy(&unfinished)?;
    // From an earlier switch, if at all. A bundle can't be renamed over another.
    remove(keep);
    let kept = fs::rename(&unfinished, keep);
    match &kept {
        Ok(()) => sync_folder(keep),
        Err(_) => remove(&unfinished),
    }
    kept.map_err(|e| format!("could not write {}: {e}", keep.display()))
}

/// What the old version is called until all of it is there.
fn unfinished(old: &Path) -> PathBuf {
    old.with_extension("tmp")
}

#[cfg(unix)]
pub const CHANGED: &str = "the installed one was replaced meanwhile";

/// Puts a copy of `new` at `file` in one step, or leaves `file` as it is. The
/// bytes that are copied are the ones that are checked.
#[cfg(target_os = "linux")]
fn put_over(
    file: &Path,
    ours: Stamp,
    new: &Path,
    signed: Option<&Release>,
    permissions: &fs::Permissions,
) -> Result<(), Miss> {
    let beside = beside(file);
    let new = fs::File::open(new).map_err(|e| format!("{} can't be read: {e}", new.display()))?;
    let mut new = Hashed::new(new);
    copy(&mut new, &beside, permissions)?;
    // Copying takes seconds. What is left between this and the rename does not.
    let put = if signed.is_some_and(|signed| !new.is(signed)) {
        Err(Miss::Wrong(NOT_SIGNED.into()))
    } else if Stamp::of(fs::metadata(file)) == Some(ours) {
        fs::rename(&beside, file).map_err(|e| format!("could not put it at {}: {e}", file.display()).into())
    } else {
        Err(CHANGED.into())
    };
    match &put {
        Ok(()) => sync_folder(file),
        Err(_) => remove(&beside),
    }
    put
}

/// Copies a file and waits until it is on the disk. One that fails leaves
/// nothing behind, and one that is there already is somebody else's.
#[cfg(target_os = "linux")]
fn copy(from: &mut impl Read, to: &Path, permissions: &fs::Permissions) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("could not write {}: {e}", to.display());
    let mut out = fs::File::create_new(to).map_err(failed)?;
    let copied = std::io::copy(from, &mut out)
        .and_then(|_| out.set_permissions(permissions.clone()))
        .and_then(|()| out.sync_all());
    match copied {
        Ok(()) => sync_folder(to),
        Err(_) => remove(to),
    }
    copied.map_err(failed)
}

/// Has the name of a file on the disk too. A folder that can't be synced is no
/// reason to undo what is done.
#[cfg(unix)]
pub fn sync_folder(of: &Path) {
    if let Some(folder) = of.parent() {
        let _ = fs::File::open(folder).and_then(|folder| folder.sync_all());
    }
}

/// Runs a Tangle as if from the desktop: without what an AppImage running now
/// was told about itself. AppImageLauncher's two would make another file start
/// this one. A Mac has none of these.
#[cfg(unix)]
pub fn from_outside(file: &Path) -> Command {
    let mut command = Command::new(file);
    for name in ["APPIMAGE", "APPDIR", "ARGV0", "OWD", "TARGET_APPIMAGE", "REDIRECT_APPIMAGE"] {
        command.env_remove(name);
    }
    // One that was unpacked to run, for want of FUSE, needs that again. It may
    // have been asked for with an argument, which is not passed on.
    let folder = std::env::var_os("APPDIR").map(PathBuf::from).unwrap_or_default();
    if folder.file_name().is_some_and(|name| name.to_string_lossy().starts_with("appimage_extracted_")) {
        command.env("APPIMAGE_EXTRACT_AND_RUN", "1");
    }
    command
}

/// Starts a program that was written a moment ago. Another thread starting one
/// at that moment holds on to the file for an instant, and until it lets go the
/// system refuses to run it.
#[cfg(unix)]
pub fn spawn(command: &mut Command) -> std::io::Result<Child> {
    let mut left = 40;
    loop {
        match command.spawn() {
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy && left > 0 => {
                left -= 1;
                std::thread::sleep(Duration::from_millis(50));
            }
            result => return result,
        }
    }
}

#[cfg(unix)]
fn start_alone(mut command: Command) -> Result<(), String> {
    use std::os::unix::process::CommandExt;

    // Safe: only system calls between the fork and the start of the program.
    unsafe {
        command.pre_exec(|| {
            // A session of its own, so that closing the terminal this one was
            // started from does not close it. Of an app, macOS also ends what is
            // left in its group when it is gone.
            libc::setsid();
            close_the_rest();
            Ok(())
        });
    }
    // Never waited for: this process ends first.
    spawn(&mut command).map(drop).map_err(|e| format!("could not start {}: {e}", command.get_program().display()))
}

/// Has everything but the three standard ones closed when the program starts.
/// An AppImage stays mounted for as long as anyone holds the pipe it was given,
/// so the old version would stay for as long as the new one runs. Closing them
/// at once would also cut off how `spawn` hears that the start failed.
#[cfg(unix)]
fn close_the_rest() {
    // Straight to the kernel, since older C libraries have no function for it.
    #[cfg(target_os = "linux")]
    if unsafe { libc::syscall(libc::SYS_close_range, 3u32, u32::MAX, libc::CLOSE_RANGE_CLOEXEC) } == 0 {
        return;
    }
    // On a Mac, and before Linux 5.11: one after the other.
    let most = unsafe { libc::sysconf(libc::_SC_OPEN_MAX) }.clamp(1024, 1 << 20) as i32;
    for fd in 3..most {
        unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crate::update::check::tests::{Folder, NEWER, NOW, RUNNING, key, release_of, sign};
    use crate::update::Status;
    use crate::update::record::{Attempt, Record};
    use crate::update::updater::Updater;
    use std::cell::Cell;
    use std::os::unix::fs::PermissionsExt;

    /// The folder of an AppImage on its own, so that anything left in it shows.
    /// The programs in it are scripts that say their version.
    struct Apps {
        folder: Folder,
        target: PathBuf,
    }

    fn installed(install: &Install, running: Version) -> Installed<'_> {
        Installed { keys: vec![key()], ..Installed::new(install, running) }
    }

    fn says(version: impl std::fmt::Display) -> String {
        format!("#!/bin/sh\necho {version}\n")
    }

    fn write(file: &Path, text: &str) {
        fs::write(file, text).unwrap();
        fs::set_permissions(file, fs::Permissions::from_mode(0o750)).unwrap();
    }

    impl Apps {
        fn new(name: &str) -> Apps {
            let folder = Folder::new(name);
            let apps = folder.updates().with_file_name("apps");
            Apps { folder, target: apps.join("Tangle.AppImage") }
        }

        /// With the old version in it.
        fn holding_old(name: &str) -> Apps {
            let apps = Apps::new(name);
            write(&apps.target, &says(RUNNING));
            apps
        }

        fn install(&self) -> Install {
            Install::AppImage(self.target.clone())
        }

        fn old(&self) -> PathBuf {
            self.folder.updates().join("old")
        }

        /// The new version, downloaded.
        fn new_file(&self) -> PathBuf {
            let file = self.folder.put("2.3.0");
            write(&file, &says(NEWER));
            file
        }

        fn waiting(&self) -> Waiting {
            let release = release_of("2.3.0", says(NEWER).as_bytes());
            Waiting { file: self.new_file(), since: NOW, signed: sign(&release), release }
        }

        /// The same, on record.
        fn waits(&self) {
            let waiting = self.waiting();
            Record { waiting: Some(waiting), ..Record::default() }.save(&self.folder.updates()).unwrap();
        }

        /// A switch to `version` of this copy that nobody has seen work.
        fn attempt(&self, version: Version, starts: u8) -> Attempt {
            Attempt { version: version.to_string(), program: self.install().program(), old: Some(self.old()), starts, at: NOW }
        }

        /// Asks and replaces, as every caller does.
        fn replace(&self, new: &Path, keep_old: Option<&Path>) -> Result<(), Miss> {
            let install = self.install();
            let program = installed(&install, RUNNING);
            program.version()?;
            let signed = keep_old.map(|_| release_of("2.3.0", says(NEWER).as_bytes()));
            program.replace(new, keep_old, signed.as_ref())
        }

        /// A launch of `running` from this path. True when it hands over.
        fn launch(&self, running: Version) -> bool {
            let install = self.install();
            settle(&self.folder.updates(), &install, running, true, &installed(&install, running), &|_| {}, NOW)
        }

        /// What a person who starts it gets: launches until one stays. None of
        /// them draws a frame.
        fn start(&self) -> Version {
            for _ in 0..4 {
                let running = self.target().trim().rsplit(' ').next().unwrap().parse().unwrap();
                if !self.launch(running) {
                    return running;
                }
            }
            panic!("it goes round: {}", self.folder.log());
        }

        fn record(&self) -> String {
            fs::read_to_string(self.folder.updates().join("record.json")).unwrap()
        }

        fn names(&self) -> Vec<String> {
            let entries = fs::read_dir(self.target.parent().unwrap()).unwrap();
            let mut names: Vec<_> = entries.map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            names.sort();
            names
        }

        fn target(&self) -> String {
            fs::read_to_string(&self.target).unwrap()
        }
    }

    /// A program for tests of what happens around it.
    struct Fake<'a> {
        version: Result<Version, String>,
        asked: Cell<u32>,
        replace: Box<Swap<'a>>,
        /// As on Windows.
        by_installer: bool,
        not_now: Option<&'static str>,
        never_began: bool,
    }

    type Swap<'a> = dyn Fn(&Path, Option<&Path>) -> Result<(), String> + 'a;

    impl<'a> Fake<'a> {
        fn new(replace: impl Fn(&Path, Option<&Path>) -> Result<(), String> + 'a) -> Fake<'a> {
            let replace = Box::new(replace);
            Fake { version: Ok(RUNNING), asked: Cell::new(0), replace, by_installer: false, not_now: None, never_began: false }
        }
    }

    impl Program for Fake<'_> {
        fn version(&self) -> Result<Version, String> {
            self.asked.set(self.asked.get() + 1);
            self.version.clone()
        }

        fn replace(&self, new: &Path, keep_old: Option<&Path>, signed: Option<&Release>) -> Result<(), Miss> {
            // A switch, unlike a put-back, always says what it has to be.
            assert_eq!(signed.is_some(), keep_old.is_some() || self.by_installer);
            (self.replace)(new, keep_old).map_err(Miss::Later)
        }

        fn keys(&self) -> Vec<&str> {
            vec![key()]
        }

        fn by_installer(&self) -> bool {
            self.by_installer
        }

        fn not_now(&self) -> Option<&'static str> {
            self.not_now
        }

        fn never_began(&self) -> bool {
            self.never_began
        }
    }

    #[test]
    fn the_new_file_takes_the_same_path() {
        let apps = Apps::holding_old("same-path");
        let new = apps.new_file();
        apps.replace(&new, Some(&apps.old())).unwrap();
        assert_eq!(apps.target(), says(NEWER));
        assert_eq!(fs::metadata(&apps.target).unwrap().permissions().mode() & 0o777, 0o750);
        assert_eq!(fs::read_to_string(apps.old()).unwrap(), says(RUNNING));
        assert_eq!(apps.names(), ["Tangle.AppImage"]);
        assert!(new.exists());
    }

    /// Calls `seen` before every piece, which is where a kill could come, and
    /// breaks off after `left` of them.
    struct Pieces<'a> {
        seen: &'a dyn Fn(),
        left: u32,
        breaks: bool,
    }

    impl Read for Pieces<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            (self.seen)();
            if self.left == 0 {
                return if self.breaks { Err(std::io::ErrorKind::StorageFull.into()) } else { Ok(0) };
            }
            self.left -= 1;
            buffer[0] = b'x';
            Ok(1)
        }
    }

    /// The record names `updates/old` before it is written. Whatever is there
    /// would be put back.
    #[test]
    fn the_old_version_is_kept_whole_or_not_at_all() {
        let apps = Apps::holding_old("kept-whole");
        let permissions = fs::metadata(&apps.target).unwrap().permissions();
        let seen = || assert!(!apps.old().exists(), "there before it was whole");
        for breaks in [true, false] {
            let mut pieces = Pieces { seen: &seen, left: 3, breaks };
            let kept = keep_whole(&apps.old(), |to| copy(&mut pieces, to, &permissions));
            assert_eq!(kept.is_err(), breaks);
            let names: &[&str] = if breaks { &[] } else { &["old"] };
            assert_eq!(apps.folder.names(), names);
        }
        assert_eq!(fs::read_to_string(apps.old()).unwrap(), "xxx");
    }

    #[test]
    fn a_copy_that_was_cut_short_goes_at_the_next_launch() {
        let apps = Apps::holding_old("cut-short");
        for attempt in [None, Some(apps.attempt(NEWER, 0))] {
            Record { attempt, ..Record::default() }.save(&apps.folder.updates()).unwrap();
            apps.folder.put("old.tmp");
            assert!(!apps.launch(RUNNING));
            assert!(!apps.folder.updates().join("old.tmp").exists());
        }
    }

    /// The data folder has two names, and the launches don't use the same one.
    #[test]
    fn a_link_to_the_data_folder_keeps_the_way_back() {
        let apps = Apps::holding_old("linked-data");
        apps.waits();
        let link = apps.folder.updates().with_file_name("link");
        std::os::unix::fs::symlink(apps.folder.updates(), &link).unwrap();
        let install = apps.install();
        assert!(settle(&link, &install, RUNNING, true, &installed(&install, RUNNING), &|_| {}, NOW));
        assert_eq!([apps.start(), apps.start(), apps.start()], [NEWER, NEWER, RUNNING]);
        assert_eq!(apps.target(), says(RUNNING));
    }

    /// Linux takes any bytes for a name.
    #[test]
    fn a_path_that_is_not_text_switches_too() {
        use std::os::unix::ffi::OsStrExt;
        let mut apps = Apps::new("not-text");
        apps.target.set_file_name(std::ffi::OsStr::from_bytes(b"Tangle-\xff.AppImage"));
        write(&apps.target, &says(RUNNING));
        apps.waits();
        assert!(apps.launch(RUNNING), "{}", apps.folder.log());
        assert_eq!(apps.folder.saved().attempt, Some(apps.attempt(NEWER, 0)));
        assert_eq!([apps.start(), apps.start(), apps.start()], [NEWER, NEWER, RUNNING]);
    }

    #[test]
    fn a_link_to_the_file_stays_a_link() {
        let mut apps = Apps::holding_old("link");
        let (file, link) = (apps.target.clone(), apps.folder.updates().join("link"));
        std::os::unix::fs::symlink(&file, &link).unwrap();
        apps.target = link.clone();
        apps.replace(&apps.new_file(), None).unwrap();
        assert_eq!(fs::read_to_string(file).unwrap(), says(NEWER));
        assert!(link.is_symlink());
    }

    #[test]
    fn a_missing_target_is_not_created() {
        let apps = Apps::new("missing-target");
        assert!(apps.replace(&apps.new_file(), Some(&apps.old())).is_err());
        assert!(apps.names().is_empty());
        assert!(!apps.old().exists());
    }

    #[test]
    fn a_failed_copy_leaves_the_old_one() {
        let apps = Apps::holding_old("failed-copy");
        // Not there, and there but not to be read as a file.
        for new in [apps.folder.updates().join("not-there"), apps.folder.updates()] {
            assert!(apps.replace(&new, Some(&apps.old())).is_err());
            assert_eq!(apps.target(), says(RUNNING));
            assert_eq!(apps.names(), ["Tangle.AppImage"]);
        }
        // Something is in the way: it is left alone, and no second copy of the
        // old version stays on a disk that may be full.
        fs::write(beside(&apps.target), "half").unwrap();
        assert!(apps.replace(&apps.new_file(), Some(&apps.old())).is_err());
        assert_eq!((apps.target(), apps.names().len(), apps.old().exists()), (says(RUNNING), 2, false));
    }

    #[test]
    fn putting_back_keeps_the_only_good_copy() {
        let apps = Apps::holding_old("put-back");
        let good = apps.new_file();
        apps.replace(&good, None).unwrap();
        assert_eq!(apps.target(), says(NEWER));
        assert_eq!(fs::read_to_string(&good).unwrap(), says(NEWER));
    }

    /// Two Tangles with a data folder each can share one program, and each one
    /// only knows of its own.
    #[test]
    fn only_what_a_dead_switch_left_is_cleared_up() {
        let apps = Apps::holding_old("leftover");
        let mut dead = Command::new("true").spawn().unwrap();
        dead.wait().unwrap();
        // The test itself stands in for the other one, which is at work.
        let (gone, busy) = (format!(".tangle-update-{}", dead.id()), format!(".tangle-update-{}", std::os::unix::process::parent_id()));
        for name in [&gone, &busy, ".tangle-update-notes"] {
            fs::write(apps.target.with_file_name(name), "half").unwrap();
        }
        tidy(&apps.install());
        assert_eq!(apps.names(), [busy.as_str(), ".tangle-update-notes", "Tangle.AppImage"]);
        // Nor does it stand in the way.
        apps.replace(&apps.new_file(), None).unwrap();
        assert_eq!(fs::read_to_string(apps.target.with_file_name(&busy)).unwrap(), "half");
    }

    // What is at the path is not always the version that is running.

    #[test]
    fn only_the_running_version_is_replaced_or_kept() {
        let apps = Apps::holding_old("not-ours");
        let install = apps.install();
        let new = apps.new_file();

        // Nobody asked, it is another one, it doesn't say, it changed since.
        assert!(installed(&install, RUNNING).replace(&new, Some(&apps.old()), None).is_err());
        for other in [says(NEWER), "#!/bin/sh\nexit 1\n".into()] {
            write(&apps.target, &other);
            let program = installed(&install, RUNNING);
            let _ = program.version();
            assert!(program.replace(&new, Some(&apps.old()), None).is_err());
            assert_eq!((apps.target(), apps.old().exists()), (other, false));
        }
        write(&apps.target, &says(RUNNING));
        let program = installed(&install, RUNNING);
        assert_eq!(program.version(), Ok(RUNNING));
        let by_hand = apps.target.with_file_name("by-hand");
        write(&by_hand, &says(NEWER));
        fs::rename(&by_hand, &apps.target).unwrap();
        assert!(program.replace(&new, Some(&apps.old()), None).is_err());
        assert_eq!((apps.target(), apps.old().exists()), (says(NEWER), false));
    }

    /// Started from the old file just before the rename, and given the lock just
    /// after it.
    #[test]
    fn a_launch_overtaken_by_a_switch_leaves_the_way_back_alone() {
        let apps = Apps::holding_old("overtaken");
        apps.waits();
        assert!(apps.launch(RUNNING));
        let before = apps.record();
        assert!(apps.launch(RUNNING));
        assert_eq!(apps.record(), before);
        assert_eq!(fs::read_to_string(apps.old()).unwrap(), says(RUNNING));
        // The new version never draws, and the old one is still there for it.
        assert_eq!([apps.start(), apps.start(), apps.start()], [NEWER, NEWER, RUNNING]);
        assert_eq!(apps.target(), says(RUNNING));
    }

    #[test]
    fn one_put_there_by_hand_is_not_kept_as_the_old_one() {
        // At a launch, and on quitting.
        for quitting in [false, true] {
            let apps = Apps::holding_old("by-hand");
            apps.waits();
            let updater = apps.folder.updater();
            write(&apps.target, &says(NEWER));
            let before = apps.record();
            if quitting {
                let install = apps.install();
                updater.switch(&installed(&install, RUNNING), NOW);
            } else {
                assert!(apps.launch(RUNNING));
            }
            assert_eq!(apps.record(), before);
            assert!(!apps.old().exists());
            // It never draws, and stays all the same: the person put it there.
            for _ in 0..6 {
                assert_eq!(apps.start(), NEWER);
            }
            assert_eq!(apps.target(), says(NEWER));
        }
    }

    #[test]
    fn a_program_that_does_not_answer_changes_nothing() {
        let apps = Apps::holding_old("silent");
        let good = apps.folder.put("old");
        for attempt in [None, Some(apps.attempt(RUNNING, 2)), Some(apps.attempt(NEWER, 0))] {
            let waiting = Some(apps.folder.waiting("2.3.0"));
            Record { waiting, attempt, ..Record::default() }.save(&apps.folder.updates()).unwrap();
            let before = apps.record();
            let program = Fake { version: Err("no answer".into()), ..Fake::new(|_, _| panic!("moved")) };
            assert!(!settle(&apps.folder.updates(), &apps.install(), RUNNING, true, &program, &|_| {}, NOW));
            assert_eq!((apps.record(), good.exists()), (before, true));
        }
        assert!(apps.folder.log().contains("no answer"), "{}", apps.folder.log());
    }

    #[test]
    fn an_ordinary_launch_asks_nothing() {
        let apps = Apps::holding_old("ordinary-launch");
        let program = Fake::new(|_, _| panic!("moved"));
        Record { last_ok: NOW, ..Record::default() }.save(&apps.folder.updates()).unwrap();
        assert!(!settle(&apps.folder.updates(), &apps.install(), RUNNING, true, &program, &|_| {}, NOW));
        assert_eq!(program.asked.get(), 0);
    }

    #[test]
    fn a_put_back_happens_once() {
        let apps = Apps::holding_old("once");
        let updates = apps.folder.updates();
        let broken = |starts| {
            write(&apps.target, &says(NEWER));
            write(&apps.old(), &says(RUNNING));
            Record { attempt: Some(apps.attempt(NEWER, starts)), ..Record::default() }.save(&updates).unwrap();
        };
        broken(2);
        assert!(apps.launch(NEWER));
        let saved = apps.folder.saved();
        assert_eq!((saved.given_up("2.3.0"), saved.attempt), (true, None));

        // Nor again when that could not be written down.
        broken(2);
        fs::create_dir(updates.join("record.tmp")).unwrap();
        assert!(apps.launch(NEWER));
        assert_eq!(apps.target(), says(RUNNING));
        write(&apps.target, &says(NEWER));
        assert!(!apps.launch(NEWER));
    }

    // Copies that share a data folder.

    #[test]
    fn another_copy_leaves_a_switch_alone() {
        let apps = Apps::holding_old("two-copies");
        let updates = apps.folder.updates();
        let other = apps.target.with_file_name("Other.AppImage");
        let install = Install::AppImage(other.clone());
        // On the version before the switch, on the same one, and on a later one.
        for running in [RUNNING, NEWER, Version(2, 4, 0)] {
            for starts in [0, 2] {
                write(&apps.target, &says(NEWER));
                write(&other, &says(running));
                write(&apps.old(), &says(RUNNING));
                let waiting = Some(apps.folder.waiting("2.4.0"));
                Record { waiting, attempt: Some(apps.attempt(NEWER, starts)), ..Record::default() }.save(&updates).unwrap();
                let before = apps.record();
                assert!(!settle(&updates, &install, running, true, &installed(&install, running), &|_| {}, NOW));
                assert_eq!(apps.record(), before, "{running}");

                let updater = Updater::new(updates.clone(), install.clone(), running, true, NOW, Box::new(|| {}));
                updater.first_frame();
                updater.switch(&Fake::new(|_, _| panic!("moved")), NOW);
                assert_eq!(apps.folder.saved().attempt, Some(apps.attempt(NEWER, starts)));
                assert_eq!(fs::read_to_string(apps.old()).unwrap(), says(RUNNING));
                assert_eq!(fs::read_to_string(&other).unwrap(), says(running));
            }
        }

        // Its own way back is still good.
        assert!(apps.launch(NEWER));
        assert_eq!(apps.target(), says(RUNNING));

        // A copy that was deleted must not hold up the others for ever.
        write(&other, &says(RUNNING));
        write(&apps.target, &says(NEWER));
        Record { waiting: Some(apps.waiting()), attempt: Some(apps.attempt(NEWER, 1)), ..Record::default() }.save(&updates).unwrap();
        fs::remove_file(&apps.target).unwrap();
        assert!(settle(&updates, &install, RUNNING, true, &installed(&install, RUNNING), &|_| {}, NOW));
        assert_eq!(fs::read_to_string(&other).unwrap(), says(NEWER));
    }

    /// One copy switched on quitting, and its file stays where it is.
    #[test]
    fn a_copy_that_is_never_opened_again_holds_up_the_others_for_a_week() {
        const DAY: u64 = 24 * 60 * 60;
        // The other one is opened every day, or stays open.
        for stays_open in [false, true] {
            let apps = Apps::holding_old("never-opened");
            apps.waits();
            let updates = apps.folder.updates();
            let first = apps.install();
            apps.folder.updater().switch(&installed(&first, RUNNING), NOW);
            assert_eq!(apps.target(), says(NEWER), "{}", apps.folder.log());

            let other = apps.target.with_file_name("Other.AppImage");
            write(&other, &says(RUNNING));
            let install = Install::AppImage(other.clone());
            let open = |now| {
                assert!(!settle(&updates, &install, RUNNING, true, &installed(&install, RUNNING), &|_| {}, now));
                let updater = Updater::new(updates.clone(), install.clone(), RUNNING, true, now, Box::new(|| {}));
                updater.first_frame();
                updater
            };
            let updater = open(NOW + 60);
            for day in 0..7 {
                let now = NOW + day * DAY + 60;
                let updater = if stays_open { &updater } else { &open(now) };
                // Nothing would come of it, so nothing is promised.
                assert_eq!((updater.status(), updater.note(now)), (Status::Held(NEWER), None), "{day}");
                if !stays_open {
                    updater.switch(&installed(&install, RUNNING), now);
                }
                assert_eq!(fs::read_to_string(&other).unwrap(), says(RUNNING), "{day}");
                assert_eq!(fs::read_to_string(apps.old()).unwrap(), says(RUNNING), "{day}");
            }
            let program = installed(&install, RUNNING);
            if stays_open {
                updater.switch(&program, NOW + 7 * DAY);
            } else {
                assert!(settle(&updates, &install, RUNNING, true, &program, &|_| {}, NOW + 7 * DAY));
            }
            assert_eq!(fs::read_to_string(&other).unwrap(), says(NEWER), "{}", apps.folder.log());
            let attempt = apps.folder.saved().attempt.unwrap();
            assert_eq!((attempt.program, attempt.at), (install.program(), NOW + 7 * DAY));
        }
    }

    #[test]
    fn a_link_and_its_file_are_one_copy() {
        let mut apps = Apps::holding_old("one-copy");
        apps.waits();
        assert!(apps.launch(RUNNING));
        let link = apps.target.with_file_name("link");
        std::os::unix::fs::symlink(&apps.target, &link).unwrap();
        apps.target = link;
        assert_eq!([apps.start(), apps.start(), apps.start()], [NEWER, NEWER, RUNNING]);
    }

    // The record and the files together.

    fn begun(apps: &Apps) -> (Record, Waiting) {
        let mut record = Record { waiting: Some(apps.folder.waiting("2.3.0")), ..Record::default() };
        let waiting = record.begin(&apps.install().program(), NOW).unwrap();
        (record, waiting)
    }

    #[test]
    fn the_way_back_is_on_record_before_a_file_moves() {
        let apps = Apps::holding_old("swap-order");
        let (mut record, waiting) = begun(&apps);
        let asked = Cell::new(0);
        let program = Fake::new(|new, keep| {
            asked.set(asked.get() + 1);
            let saved = apps.folder.saved();
            assert_eq!(saved.attempt, Some(apps.attempt(NEWER, 0)));
            assert_eq!(saved.tries.get("2.3.0"), Some(&1));
            assert_eq!((new, keep), (waiting.file.as_path(), Some(apps.old().as_path())));
            Ok(())
        });
        switch(&apps.folder.updates(), &mut record, &waiting, &program).unwrap();
        assert_eq!(asked.get(), 1);
    }

    #[test]
    fn nothing_moves_when_the_record_cannot_be_saved() {
        let apps = Apps::holding_old("unsaved-switch");
        let (mut record, waiting) = begun(&apps);
        // Nothing can be renamed over a folder.
        fs::create_dir(apps.folder.updates().join("record.json")).unwrap();
        let program = Fake::new(|_, _| panic!("moved"));
        assert!(switch(&apps.folder.updates(), &mut record, &waiting, &program).is_err());
    }

    /// It can wait for days, in a folder that other programs can write to.
    #[test]
    fn a_file_that_was_changed_while_it_waited_is_not_installed() {
        for quitting in [true, false] {
            let apps = Apps::holding_old("changed");
            let install = apps.install();
            for tries in 1..=3 {
                apps.waits();
                Record { tries: [("2.3.0".to_string(), tries - 1)].into(), ..apps.folder.saved() }
                    .save(&apps.folder.updates())
                    .unwrap();
                write(&apps.folder.updates().join("2.3.0"), &says("6.6.6"));
                if quitting {
                    apps.folder.updater().switch(&installed(&install, RUNNING), NOW);
                } else {
                    assert!(!apps.launch(RUNNING));
                }
                assert_eq!((apps.target(), apps.names().len()), (says(RUNNING), 1));
                assert!(apps.folder.log().contains("not the one that was signed"), "{}", apps.folder.log());
                let saved = apps.folder.saved();
                assert_eq!((saved.tries.get("2.3.0"), saved.waiting, saved.attempt), (Some(&tries), None, None));
                assert_eq!(apps.folder.names(), ["log.txt", "record.json"]);
            }
            assert!(apps.folder.saved().given_up("2.3.0"));
        }
    }

    /// The record can be written to by others just as well as the file.
    #[test]
    fn what_waits_has_to_be_what_the_signed_list_says() {
        let apps = Apps::holding_old("list");
        let install = apps.install();
        let good = apps.waiting();
        let other = release_of("2.3.0", b"another");
        let pair = minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519).unwrap();
        let by_another = minisign::sign(Some(&pair.pk), &pair.sk, good.signed.list.as_bytes(), None, None).unwrap();
        let mut forged = good.signed.clone();
        forged.signature = by_another.into_string();
        for waiting in [
            Waiting { release: other.clone(), ..good.clone() },
            Waiting { signed: sign(&other), ..good.clone() },
            Waiting { signed: forged, ..good.clone() },
        ] {
            apps.new_file();
            Record { waiting: Some(waiting), last_try: NOW, last_ok: NOW, ..Record::default() }
                .save(&apps.folder.updates())
                .unwrap();
            apps.folder.updater().switch(&installed(&install, RUNNING), NOW);
            let saved = apps.folder.saved();
            // Fetched again at the next launch, not tomorrow.
            assert!(saved.due(NOW));
            assert_eq!((saved.tries.get("2.3.0"), saved.waiting, saved.attempt), (Some(&1), None, None));
            assert_eq!((apps.target(), apps.folder.names().len()), (says(RUNNING), 2), "{}", apps.folder.log());
        }
    }

    #[test]
    fn one_without_its_list_is_fetched_again() {
        let apps = Apps::holding_old("no-list");
        // As an earlier Tangle wrote it.
        let waiting = Waiting { signed: Default::default(), ..apps.waiting() };
        Record { waiting: Some(waiting), last_try: NOW, last_ok: NOW, ..Record::default() }
            .save(&apps.folder.updates())
            .unwrap();
        assert!(!apps.launch(RUNNING));
        let saved = apps.folder.saved();
        assert_eq!((apps.target(), saved.tries.len(), &saved.waiting, &saved.attempt), (says(RUNNING), 0, &None, &None));
        assert!(saved.due(NOW));
        assert_eq!(apps.folder.names(), ["log.txt", "record.json"]);
    }

    /// The whole way there and back, one launch after another.
    #[test]
    fn a_version_that_never_draws_is_put_back() {
        let apps = Apps::holding_old("there-and-back");
        apps.waits();
        assert!(apps.launch(RUNNING));
        assert_eq!(apps.target(), says(NEWER));
        assert!(!apps.launch(NEWER));
        assert!(!apps.launch(NEWER));
        assert_eq!(fs::read_to_string(apps.old()).unwrap(), says(RUNNING));
        assert!(apps.launch(NEWER));
        assert_eq!(apps.target(), says(RUNNING));
        // Nobody will ask for the one that doesn't start again.
        assert!(!apps.folder.updates().join("2.3.0").exists());
        assert!(!apps.launch(RUNNING));
        assert!(!apps.old().exists());
        assert!(apps.folder.saved().given_up("2.3.0"));
        assert_eq!(apps.folder.saved().attempt, None);
    }

    #[test]
    fn a_launch_deletes_only_what_the_record_lets_go_of() {
        let apps = Apps::holding_old("lets-go");
        let updates = apps.folder.updates();
        let waiting = |enabled| {
            apps.waits();
            let program = Fake::new(|_, _| Err("no room".into()));
            assert!(!settle(&updates, &apps.install(), RUNNING, enabled, &program, &|_| {}, NOW));
            updates.join("2.3.0").exists()
        };
        assert!(waiting(true));
        assert!(!waiting(false));
    }

    #[test]
    fn a_failed_put_back_opens_and_is_tried_again() {
        let apps = Apps::holding_old("put-back-fails");
        apps.folder.put("old");
        Record { attempt: Some(apps.attempt(RUNNING, 2)), ..Record::default() }.save(&apps.folder.updates()).unwrap();
        for _ in 0..2 {
            let words = std::cell::RefCell::new(Vec::new());
            let program = Fake::new(|_, keep| {
                assert_eq!(keep, None);
                Err("no room".into())
            });
            let closing = |on| words.borrow_mut().push(on);
            assert!(!settle(&apps.folder.updates(), &apps.install(), RUNNING, true, &program, &closing, NOW));
            // Whoever is started meanwhile waits, and then is told that this one stays.
            assert_eq!((words.borrow().first(), words.borrow().last()), (Some(&true), Some(&false)));
            assert!(apps.old().exists());
        }
        assert!(apps.folder.log().contains("no room"), "{}", apps.folder.log());
    }

    #[test]
    fn a_launch_that_cannot_save_does_not_switch() {
        let apps = Apps::holding_old("launch-unsaved");
        let updates = apps.folder.updates();
        apps.waits();
        // The record can be read and not replaced.
        fs::create_dir(updates.join("record.tmp")).unwrap();
        let program = Fake::new(|_, _| panic!("moved"));
        assert!(!settle(&updates, &apps.install(), RUNNING, true, &program, &|_| {}, NOW));
        assert!(apps.folder.log().contains("could not save"), "{}", apps.folder.log());
    }

    #[test]
    fn a_copy_that_cannot_be_replaced_keeps_its_tries() {
        let apps = Apps::holding_old("stuck-launch");
        let updates = apps.folder.updates();
        apps.waits();
        let nowhere = Install::AppImage(updates.join("not-there/Tangle.AppImage"));
        let program = Fake::new(|_, _| panic!("moved"));
        assert!(!settle(&updates, &nowhere, RUNNING, true, &program, &|_| {}, NOW));
        let saved = apps.folder.saved();
        assert_eq!((saved.tries.len(), saved.attempt), (0, None));
        assert_eq!(saved.waiting.unwrap().release.version, "2.3.0");
    }

    #[test]
    fn quitting_switches_only_when_it_should() {
        let apps = Apps::holding_old("quitting");
        let updater = apps.folder.holding("2.3.0");
        let count = Cell::new(0);
        let program = Fake::new(|_, _| {
            count.set(count.get() + 1);
            Err("no room".into())
        });
        updater.set_enabled(false, NOW);
        updater.switch(&program, NOW);
        assert_eq!((count.get(), apps.folder.saved().tries.len()), (0, 0));

        let updater = apps.folder.holding("2.3.0");
        updater.switch(&program, NOW);
        assert_eq!((count.get(), apps.folder.saved().tries.get("2.3.0")), (1, Some(&1)));
        // Not again while that one is on record.
        updater.switch(&program, NOW);
        apps.folder.updater().switch(&program, NOW);
        assert_eq!(count.get(), 1);
        assert!(apps.folder.log().contains("no room"), "{}", apps.folder.log());
    }

    // On Windows an installer does it, after this process has ended.

    /// Counts the installers that were started. What they do is up to the test.
    fn installer(started: &Cell<u32>) -> Fake<'_> {
        let replace = |_: &Path, keep: Option<&Path>| {
            assert_eq!(keep, None);
            started.set(started.get() + 1);
            Ok(())
        };
        Fake { by_installer: true, ..Fake::new(replace) }
    }

    /// The old version is there again after each of them.
    #[test]
    fn an_installer_that_fails_is_tried_three_times() {
        let apps = Apps::holding_old("installer-fails");
        let updates = apps.folder.updates();
        apps.waits();
        let started = Cell::new(0);
        let program = installer(&started);
        let launch = || settle(&updates, &apps.install(), RUNNING, true, &program, &|_| {}, NOW);
        for tries in 1..=3 {
            // On quitting, or at a launch when nobody got to quit.
            if tries == 2 {
                assert!(launch());
            } else {
                apps.folder.updater().switch(&program, NOW);
            }
            assert_eq!(started.get(), tries);
            let saved = apps.folder.saved();
            assert_eq!(saved.tries.get("2.3.0"), Some(&(tries as u8)));
            assert_eq!(saved.attempt, Some(Attempt { old: None, ..apps.attempt(NEWER, 0) }));

            // Opened after it, this one stays open: one failure is not to become
            // three in a row without a window.
            assert!(!launch(), "{}", apps.folder.log());
            assert_eq!((started.get(), apps.folder.saved().attempt), (tries, None));
            assert!(updates.join("2.3.0").exists());
        }
        assert_eq!(apps.folder.updater().status(), Status::GaveUp(NEWER));
        apps.folder.updater().switch(&program, NOW);
        assert!(!launch());
        assert_eq!(started.get(), 3);
    }

    #[test]
    fn an_installed_version_that_never_draws_goes_nowhere() {
        let apps = Apps::holding_old("installed-broken");
        let updates = apps.folder.updates();
        apps.waits();
        let started = Cell::new(0);
        apps.folder.updater().switch(&installer(&started), NOW);
        let program = Fake { version: Ok(NEWER), ..installer(&started) };
        for _ in 0..6 {
            assert!(!settle(&updates, &apps.install(), NEWER, true, &program, &|_| {}, NOW));
        }
        assert_eq!(started.get(), 1);
        assert!(!apps.folder.log().contains("back"), "{}", apps.folder.log());
    }

    /// Windows is shutting down, or somebody else's installer is at work.
    #[test]
    fn a_bad_moment_is_not_a_try() {
        let apps = Apps::holding_old("bad-moment");
        apps.waits();
        let started = Cell::new(0);
        let program = Fake { not_now: Some("not switching, a bad moment"), ..installer(&started) };
        apps.folder.updater().switch(&program, NOW);
        assert!(!settle(&apps.folder.updates(), &apps.install(), RUNNING, true, &program, &|_| {}, NOW));
        assert_eq!(started.get(), 0);
        let saved = apps.folder.saved();
        assert_eq!((saved.tries.len(), saved.attempt), (0, None));
        assert_eq!(saved.waiting.unwrap().release.version, "2.3.0");
        assert_eq!(apps.folder.log().matches("a bad moment").count(), 2, "{}", apps.folder.log());

        // The one that waited is this one by now, and its installer just ending.
        let program = Fake { version: Ok(NEWER), ..program };
        assert!(!settle(&apps.folder.updates(), &apps.install(), NEWER, true, &program, &|_| {}, NOW));
        assert_eq!(apps.folder.log().matches("a bad moment").count(), 2, "{}", apps.folder.log());
        assert!(apps.folder.saved().waiting.is_none());
    }

    /// Another installer came between the question and the start of this one.
    #[test]
    fn a_switch_that_never_began_is_not_a_try() {
        let apps = Apps::holding_old("never-began");
        apps.waits();
        let busy = Fake::new(|_, _| Err("another update is being installed".into()));
        let program = Fake { by_installer: true, never_began: true, ..busy };
        for _ in 0..4 {
            apps.folder.updater().switch(&program, NOW);
            assert!(!settle(&apps.folder.updates(), &apps.install(), RUNNING, true, &program, &|_| {}, NOW));
            let saved = apps.folder.saved();
            assert_eq!((saved.tries.len(), saved.attempt), (0, None));
            assert_eq!(saved.waiting.unwrap().release.version, "2.3.0");
        }
        assert_eq!(apps.folder.log().matches("another update is being installed").count(), 8);

        // One that failed before stays counted.
        let failing = Fake { by_installer: true, ..Fake::new(|_, _| Err("no room".into())) };
        apps.folder.updater().switch(&failing, NOW);
        settle(&apps.folder.updates(), &apps.install(), RUNNING, true, &program, &|_| {}, NOW);
        apps.folder.updater().switch(&program, NOW);
        assert_eq!(apps.folder.saved().tries.get("2.3.0"), Some(&1));
    }

    /// It opened the new version and was still running at its first frame, so it
    /// could not be deleted then.
    #[test]
    fn an_installer_that_was_left_goes_at_a_later_launch() {
        let apps = Apps::holding_old("installer-left");
        let updates = apps.folder.updates();
        let started = Cell::new(0);
        let program = installer(&started);
        let launch = || settle(&updates, &apps.install(), RUNNING, true, &program, &|_| {}, NOW);
        apps.folder.put("2.2.0-setup.exe");
        // Half of the next one is still of use.
        apps.folder.put("2.3.0-setup.exe.part");
        Record { partial: true, ..Record::default() }.save(&updates).unwrap();
        assert!(!launch());
        assert_eq!(apps.folder.names(), ["2.3.0-setup.exe.part", "log.txt", "record.json"]);

        apps.folder.put("2.2.0-setup.exe");
        apps.waits();
        Record { attempt: Some(apps.attempt(NEWER, 0)), ..apps.folder.saved() }.save(&updates).unwrap();
        assert!(!launch());
        assert!(updates.join("2.3.0").exists() && !updates.join("2.2.0-setup.exe").exists());
    }

    // Opening.

    /// A stand-in for the AppImage: writes what it was given to `seen`.
    fn script(apps: &Apps, body: &str) -> PathBuf {
        let seen = apps.folder.updates().join("seen");
        fs::write(&apps.target, format!("#!/bin/sh\n{{ {body}; }} > '{0}.tmp'; mv '{0}.tmp' '{0}'\n", seen.display())).unwrap();
        fs::set_permissions(&apps.target, fs::Permissions::from_mode(0o755)).unwrap();
        seen
    }

    fn wait_for(file: &Path) -> String {
        for _ in 0..500 {
            if let Ok(text) = fs::read_to_string(file) {
                return text;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("{} never came", file.display());
    }

    #[test]
    fn nothing_open_is_handed_down() {
        use std::os::fd::{AsRawFd, FromRawFd};
        let apps = Apps::new("handed-down");
        let seen = script(&apps, "readlink /proc/$$/fd/* ; cut -d' ' -f1,6 /proc/$$/stat");
        // Without the flag that closes it, as the AppImage's own pipe is.
        let left_open = fs::File::create(apps.folder.updates().join("left-open")).unwrap();
        let copy = unsafe { libc::dup(left_open.as_raw_fd()) };
        let _copy = unsafe { fs::File::from_raw_fd(copy) };
        open_again(&apps.install()).unwrap();
        let text = wait_for(&seen);
        assert!(text.contains("seen.tmp") && !text.contains("left-open"), "{text}");
        // The process leads a session of its own.
        let (pid, session) = text.lines().last().unwrap().split_once(' ').unwrap();
        assert_eq!(pid, session);
    }

    #[test]
    fn a_program_that_is_not_there_is_an_error() {
        assert!(open_again(&Apps::new("nothing-to-open").install()).is_err());
    }
}
