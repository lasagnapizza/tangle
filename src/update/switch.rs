//! Switching: the new version takes the place of the running one on disk, and
//! is opened. Also the way back.
//!
//! The files are only moved once the record on disk says how to undo it, and
//! the program at the path people start is a whole one at every moment.

use super::install::{self, Install};
use super::manifest::Version;
use super::record::{Launch, Record, Waiting, log_in};
use super::updater::remove;
use std::path::Path;
#[cfg(target_os = "linux")]
use std::{fs, path::PathBuf, process::{Child, Command}};

/// Puts one version in the place of another: the new one, and where to keep the
/// old one if it is to be kept.
pub type Swap<'a> = dyn Fn(&Path, Option<&Path>) -> Result<(), String> + 'a;

/// Beside the program, because only a rename within one folder is never seen
/// half done.
#[cfg(target_os = "linux")]
const BESIDE: &str = ".tangle-update";

/// Puts `new` where this copy is, after copying this copy to `keep_old`. On a
/// put-back there is nothing to keep: what runs is the version that does not
/// work, and it would overwrite the only good copy. When this fails, the
/// installed copy is as it was.
pub fn replace(install: &Install, new: &Path, keep_old: Option<&Path>) -> Result<(), String> {
    match install {
        #[cfg(target_os = "linux")]
        Install::AppImage(file) => replace_file(file, new, keep_old),
        _ => {
            let _ = (new, keep_old);
            Err("not on this system yet".into())
        }
    }
}

/// Starts the copy that is installed now, on its own: it outlives this process
/// and holds on to nothing of it.
pub fn open_again(install: &Install) -> Result<(), String> {
    match install {
        #[cfg(target_os = "linux")]
        Install::AppImage(file) => start_alone(file),
        _ => Err("not on this system yet".into()),
    }
}

/// Deletes what a switch that was cut short left beside the program.
pub fn tidy(install: &Install) {
    #[cfg(target_os = "linux")]
    if let Install::AppImage(file) = install
        && let Ok(file) = file.canonicalize()
    {
        remove(&file.with_file_name(BESIDE));
    }
    #[cfg(not(target_os = "linux"))]
    let _ = install;
}

/// Moves the files for a switch that `record` has begun. The way back goes on
/// record first: a new version that doesn't start can only be undone by a
/// record from before it.
pub fn switch(dir: &Path, record: &mut Record, waiting: &Waiting, swap: &Swap) -> Result<(), String> {
    // The Windows installer replaces the program itself and keeps nothing.
    let old = cfg!(not(windows)).then(|| dir.join("old"));
    if let Some(attempt) = &mut record.attempt {
        attempt.old = old.clone();
    }
    record.save(dir).map_err(|e| format!("could not save the record: {e}"))?;
    swap(&waiting.file, old.as_deref())
}

/// What a launch does about updates before it opens, for a copy that updates
/// itself and has the data folder to itself. True when the files were swapped,
/// so that this process is no longer the version installed.
///
/// `closing` tells whoever is started meanwhile to wait, and with `false` that
/// this one stays open after all.
pub fn settle(
    dir: &Path,
    install: &Install,
    running: Version,
    enabled: bool,
    swap: &Swap,
    closing: &dyn Fn(bool),
) -> bool {
    let log = |line: &str| log_in(dir, &format!("at launch of {running}: {line}"));
    let mut record = Record::load(dir);
    let waiting = record.waiting.clone();
    // Kept out of sight where nothing can be replaced, or its tries would be
    // used up on a folder that may be opened again tomorrow.
    let held = record.waiting.take_if(|_| install::stuck(install).is_some());
    let launch = record.launch(running, enabled, true);
    if enabled && launch == Launch::Open && record.waiting.is_none() {
        record.waiting = held;
    }

    // Before acting on it: a crash from here on has to find it counted.
    let saved = record.save(dir);
    if let Err(error) = &saved {
        log(&format!("could not save the record: {error}"));
    } else {
        tidy(install);
        // What the record on disk no longer names, nobody will come back for.
        let old = dir.join("old");
        if record.attempt.as_ref().is_none_or(|attempt| attempt.old.as_ref() != Some(&old)) {
            remove(&old);
        }
        if let Some(waiting) = waiting
            && record.waiting.is_none()
        {
            remove(&waiting.file);
        }
    }

    let (what, swapped) = match launch {
        Launch::Open => {
            log("opening");
            return false;
        }
        Launch::Switch(waiting) => {
            closing(true);
            (format!("switching to {}", waiting.release.version), switch(dir, &mut record, &waiting, swap))
        }
        // Even when the record could not be saved: staying on a version that
        // doesn't start is worse than anything a second try could do.
        Launch::PutBack(attempt) => {
            closing(true);
            let old = attempt.old.ok_or_else(|| "it was not kept".to_string());
            ("putting the version before back".into(), old.and_then(|old| swap(&old, None)))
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
fn replace_file(file: &Path, new: &Path, keep_old: Option<&Path>) -> Result<(), String> {
    // Through a link to what it points at, or the link would be replaced and
    // the program behind it stay old. It also has to exist.
    let file = file.canonicalize().map_err(|e| format!("{} can't be found: {e}", file.display()))?;
    let permissions = fs::metadata(&file).map_err(|e| format!("{} can't be read: {e}", file.display()))?.permissions();
    if !new.is_file() {
        return Err(format!("{} is not there", new.display()));
    }
    if let Some(keep) = keep_old {
        remove(keep);
        copy(&file, keep, &permissions)?;
    }
    let put = put_over(&file, new, &permissions);
    // Of no use when nothing was replaced, and the disk may be full.
    if put.is_err()
        && let Some(keep) = keep_old
    {
        remove(keep);
    }
    put
}

/// Puts a copy of `new` at `file` in one step, or leaves `file` as it is.
#[cfg(target_os = "linux")]
fn put_over(file: &Path, new: &Path, permissions: &fs::Permissions) -> Result<(), String> {
    let beside = file.with_file_name(BESIDE);
    copy(new, &beside, permissions)?;
    fs::rename(&beside, file).map_err(|e| {
        remove(&beside);
        format!("could not put it at {}: {e}", file.display())
    })
}

/// Copies a file and waits until it is on the disk. One that fails leaves
/// nothing behind, and one that is there already is somebody else's.
#[cfg(target_os = "linux")]
fn copy(from: &Path, to: &Path, permissions: &fs::Permissions) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("could not copy {} to {}: {e}", from.display(), to.display());
    let mut out = fs::File::create_new(to).map_err(failed)?;
    let copied = fs::File::open(from).and_then(|mut file| {
        std::io::copy(&mut file, &mut out)?;
        out.set_permissions(permissions.clone())?;
        out.sync_all()
    });
    copied.map_err(|error| {
        remove(to);
        failed(error)
    })
}

/// Runs an AppImage as if from the desktop: without what the one running now
/// was told about itself. AppImageLauncher's two would make another file start
/// this one.
#[cfg(target_os = "linux")]
pub fn appimage(file: &Path) -> Command {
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
#[cfg(target_os = "linux")]
pub fn spawn(command: &mut Command) -> std::io::Result<Child> {
    let mut left = 40;
    loop {
        match command.spawn() {
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy && left > 0 => {
                left -= 1;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            result => return result,
        }
    }
}

#[cfg(target_os = "linux")]
fn start_alone(file: &Path) -> Result<(), String> {
    use std::os::unix::process::CommandExt;

    let mut command = appimage(file);
    // Safe: only system calls between the fork and the start of the program.
    unsafe {
        command.pre_exec(|| {
            // A session of its own, so that closing the terminal this one was
            // started from does not close it.
            libc::setsid();
            close_the_rest();
            Ok(())
        });
    }
    // Never waited for: this process ends first.
    spawn(&mut command).map(drop).map_err(|e| format!("could not start {}: {e}", file.display()))
}

/// Has everything but the three standard ones closed when the program starts.
/// An AppImage stays mounted for as long as anyone holds the pipe it was given,
/// so the old version would stay for as long as the new one runs. Closing them
/// at once would also cut off how `spawn` hears that the start failed.
#[cfg(target_os = "linux")]
fn close_the_rest() {
    // Straight to the kernel, since older C libraries have no function for it.
    let done = unsafe { libc::syscall(libc::SYS_close_range, 3u32, u32::MAX, libc::CLOSE_RANGE_CLOEXEC) };
    if done == 0 {
        return;
    }
    // Before Linux 5.11: one after the other.
    let most = unsafe { libc::sysconf(libc::_SC_OPEN_MAX) }.clamp(1024, 1 << 20) as i32;
    for fd in 3..most {
        unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crate::update::check::tests::{Folder, NEWER, NOW, RUNNING};
    use crate::update::record::{Attempt, Record};
    use std::os::unix::fs::PermissionsExt;

    /// The folder of an AppImage on its own, so that anything left in it shows.
    struct Apps {
        folder: Folder,
        target: PathBuf,
    }

    impl Apps {
        fn new(name: &str) -> Apps {
            let folder = Folder::new(name);
            let apps = folder.updates().with_file_name("apps");
            fs::create_dir(&apps).unwrap();
            Apps { folder, target: apps.join("Tangle.AppImage") }
        }

        /// With the old version in it.
        fn holding_old(name: &str) -> Apps {
            let apps = Apps::new(name);
            fs::write(&apps.target, "old").unwrap();
            fs::set_permissions(&apps.target, fs::Permissions::from_mode(0o750)).unwrap();
            apps
        }

        fn install(&self) -> Install {
            Install::AppImage(self.target.clone())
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

    #[test]
    fn the_new_file_takes_the_same_path() {
        let apps = Apps::holding_old("same-path");
        let (new, old) = (apps.folder.put("new"), apps.folder.updates().join("old"));
        replace(&apps.install(), &new, Some(&old)).unwrap();
        assert_eq!(apps.target(), "x");
        assert_eq!(fs::metadata(&apps.target).unwrap().permissions().mode() & 0o777, 0o750);
        assert_eq!(fs::read_to_string(&old).unwrap(), "old");
        assert_eq!(apps.names(), ["Tangle.AppImage"]);
        assert!(new.exists());
    }

    #[test]
    fn a_link_to_the_file_stays_a_link() {
        let apps = Apps::holding_old("link");
        let link = apps.folder.updates().join("link");
        std::os::unix::fs::symlink(&apps.target, &link).unwrap();
        replace(&Install::AppImage(link.clone()), &apps.folder.put("new"), None).unwrap();
        assert_eq!(apps.target(), "x");
        assert!(link.is_symlink());
    }

    #[test]
    fn a_missing_target_is_not_created() {
        let apps = Apps::new("missing-target");
        let old = apps.folder.updates().join("old");
        assert!(replace(&apps.install(), &apps.folder.put("new"), Some(&old)).is_err());
        assert!(apps.names().is_empty());
        assert!(!old.exists());
    }

    #[test]
    fn a_failed_copy_leaves_the_old_one() {
        let apps = Apps::holding_old("failed-copy");
        let old = apps.folder.updates().join("old");
        // Not there, and there but not to be read as a file.
        for new in [apps.folder.updates().join("not-there"), apps.folder.updates()] {
            assert!(replace(&apps.install(), &new, Some(&old)).is_err());
            assert_eq!(apps.target(), "old");
            assert_eq!(apps.names(), ["Tangle.AppImage"]);
        }
        // Another one is at it: its file is left alone, and no second copy of
        // the old version stays on a disk that may be full.
        fs::write(apps.target.with_file_name(BESIDE), "half").unwrap();
        assert!(replace(&apps.install(), &apps.folder.put("new"), Some(&old)).is_err());
        assert_eq!((apps.target().as_str(), apps.names().len(), old.exists()), ("old", 2, false));
    }

    #[test]
    fn putting_back_keeps_the_only_good_copy() {
        let apps = Apps::holding_old("put-back");
        let good = apps.folder.put("old");
        replace(&apps.install(), &good, None).unwrap();
        assert_eq!(apps.target(), "x");
        assert_eq!(fs::read_to_string(&good).unwrap(), "x");
    }

    #[test]
    fn what_a_dead_switch_left_is_cleared_up() {
        let apps = Apps::holding_old("leftover");
        fs::write(apps.target.with_file_name(BESIDE), "half").unwrap();
        tidy(&apps.install());
        assert_eq!(apps.names(), ["Tangle.AppImage"]);
    }

    // The record and the files together.

    fn begun(apps: &Apps) -> (Record, Waiting) {
        let mut record = Record { waiting: Some(apps.folder.waiting("2.3.0")), ..Record::default() };
        let waiting = record.begin().unwrap();
        (record, waiting)
    }

    #[test]
    fn the_way_back_is_on_record_before_a_file_moves() {
        let apps = Apps::holding_old("swap-order");
        let (mut record, waiting) = begun(&apps);
        let old = apps.folder.updates().join("old");
        let asked = std::cell::Cell::new(0);
        let swap = |new: &Path, keep: Option<&Path>| {
            asked.set(asked.get() + 1);
            let saved = apps.folder.saved();
            assert_eq!(saved.attempt, Some(Attempt { version: "2.3.0".into(), old: Some(old.clone()), starts: 0 }));
            assert_eq!(saved.tries.get("2.3.0"), Some(&1));
            assert_eq!((new, keep), (waiting.file.as_path(), Some(old.as_path())));
            Ok(())
        };
        switch(&apps.folder.updates(), &mut record, &waiting, &swap).unwrap();
        assert_eq!(asked.get(), 1);
    }

    #[test]
    fn nothing_moves_when_the_record_cannot_be_saved() {
        let apps = Apps::holding_old("unsaved-switch");
        let (mut record, waiting) = begun(&apps);
        // Nothing can be renamed over a folder.
        fs::create_dir(apps.folder.updates().join("record.json")).unwrap();
        let swap = |_: &Path, _: Option<&Path>| -> Result<(), String> { panic!("moved") };
        assert!(switch(&apps.folder.updates(), &mut record, &waiting, &swap).is_err());
    }

    /// The whole way there and back, one launch after another.
    #[test]
    fn a_version_that_never_draws_is_put_back() {
        let apps = Apps::holding_old("there-and-back");
        let (updates, install) = (apps.folder.updates(), apps.install());
        let old = updates.join("old");
        let launch = |running| settle(&updates, &install, running, true, &|new, keep| replace(&install, new, keep), &|_| {});
        Record { waiting: Some(apps.folder.waiting("2.3.0")), ..Record::default() }.save(&updates).unwrap();

        assert!(launch(RUNNING));
        assert_eq!(apps.target(), "x");
        assert!(!launch(NEWER));
        assert!(!launch(NEWER));
        assert_eq!(fs::read_to_string(&old).unwrap(), "old");
        assert!(launch(NEWER));
        assert_eq!(apps.target(), "old");
        // Nobody will ask for the one that doesn't start again.
        assert!(!updates.join("2.3.0").exists());
        // The copy is still there in case that did not work out either.
        assert!(old.exists());
        assert!(!launch(RUNNING));
        assert!(!old.exists());
        assert!(apps.folder.saved().given_up("2.3.0"));
        assert_eq!(apps.folder.saved().attempt, None);
    }

    #[test]
    fn a_launch_deletes_only_what_the_record_lets_go_of() {
        let apps = Apps::holding_old("lets-go");
        let updates = apps.folder.updates();
        let swap = |_: &Path, _: Option<&Path>| Err("no room".to_string());
        let waiting = |enabled| {
            Record { waiting: Some(apps.folder.waiting("2.3.0")), ..Record::default() }.save(&updates).unwrap();
            assert!(!settle(&updates, &apps.install(), RUNNING, enabled, &swap, &|_| {}));
            updates.join("2.3.0").exists()
        };
        assert!(waiting(true));
        assert!(!waiting(false));
    }

    #[test]
    fn a_failed_put_back_opens_and_is_tried_again() {
        let apps = Apps::holding_old("put-back-fails");
        let attempt = Attempt { version: "2.2.0".into(), old: Some(apps.folder.put("old")), starts: 2 };
        Record { attempt: Some(attempt), ..Record::default() }.save(&apps.folder.updates()).unwrap();
        for _ in 0..2 {
            let words = std::cell::RefCell::new(Vec::new());
            let swap = |_: &Path, keep: Option<&Path>| {
                assert_eq!(keep, None);
                Err("no room".to_string())
            };
            let closing = |on| words.borrow_mut().push(on);
            assert!(!settle(&apps.folder.updates(), &apps.install(), RUNNING, true, &swap, &closing));
            // Whoever is started meanwhile waits, and then is told that this one stays.
            assert_eq!(*words.borrow(), [true, false]);
            assert!(apps.folder.updates().join("old").exists());
        }
        assert!(apps.folder.log().contains("no room"), "{}", apps.folder.log());
    }

    #[test]
    fn a_launch_that_cannot_save_does_not_switch() {
        let apps = Apps::holding_old("launch-unsaved");
        let updates = apps.folder.updates();
        Record { waiting: Some(apps.folder.waiting("2.3.0")), ..Record::default() }.save(&updates).unwrap();
        // The record can be read and not replaced.
        fs::create_dir(updates.join("record.tmp")).unwrap();
        let swap = |_: &Path, _: Option<&Path>| -> Result<(), String> { panic!("moved") };
        assert!(!settle(&updates, &apps.install(), RUNNING, true, &swap, &|_| {}));
        assert!(apps.folder.log().contains("could not save"), "{}", apps.folder.log());
    }

    #[test]
    fn a_copy_that_cannot_be_replaced_keeps_its_tries() {
        let apps = Apps::holding_old("stuck-launch");
        let updates = apps.folder.updates();
        Record { waiting: Some(apps.folder.waiting("2.3.0")), ..Record::default() }.save(&updates).unwrap();
        let nowhere = Install::AppImage(updates.join("not-there/Tangle.AppImage"));
        let swap = |_: &Path, _: Option<&Path>| -> Result<(), String> { panic!("moved") };
        assert!(!settle(&updates, &nowhere, RUNNING, true, &swap, &|_| {}));
        let saved = apps.folder.saved();
        assert_eq!((saved.tries.len(), saved.attempt), (0, None));
        assert_eq!(saved.waiting.unwrap().release.version, "2.3.0");
    }

    #[test]
    fn quitting_switches_only_when_it_should() {
        let apps = Apps::holding_old("quitting");
        let updater = apps.folder.holding("2.3.0");
        let count = std::cell::Cell::new(0);
        let swap = |_: &Path, _: Option<&Path>| {
            count.set(count.get() + 1);
            Err("no room".to_string())
        };
        updater.set_enabled(false, NOW);
        updater.switch(&swap);
        assert_eq!((count.get(), apps.folder.saved().tries.len()), (0, 0));

        let updater = apps.folder.holding("2.3.0");
        updater.switch(&swap);
        assert_eq!((count.get(), apps.folder.saved().tries.get("2.3.0")), (1, Some(&1)));
        // Not again while that one is on record.
        updater.switch(&swap);
        apps.folder.updater().switch(&swap);
        assert_eq!(count.get(), 1);
        assert!(apps.folder.log().contains("no room"), "{}", apps.folder.log());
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
