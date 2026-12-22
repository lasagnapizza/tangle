//! The Mac app: getting a new one out of its disk image, exchanging it with the
//! one that runs, and opening it.
//!
//! A bundle is a folder that is only good as a whole, so nothing is ever changed
//! inside one: whole bundles are copied, checked and exchanged. What is asked of
//! macOS goes through Apple's own programs, by their full path and never through
//! a shell. Linux runs the tests of this with scripts in their place.

use super::check::{Output, TRIAL, on_one_line, run, try_out};
use super::fetch::Miss;
use super::manifest::Release;
use super::switch::{self, Stamp};
use super::updater::remove;
use serde::Deserialize;
use std::ffi::{CString, OsStr, OsString};
use std::fs;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// How Apple's programs are run.
#[derive(Clone, Copy)]
pub struct Tools<'a> {
    /// The folder they are in.
    pub bin: &'a str,
    /// Asked all the time. With `false` the one that runs is stopped.
    pub go_on: &'a dyn Fn() -> bool,
    /// Writes a line to the log of updates.
    pub log: &'a dyn Fn(&str),
    /// How long the installed app may take to say its version, and all copies of
    /// one switch together. Somebody waits for both.
    pub answer: Duration,
    pub copies: Duration,
    /// The same for putting the old version back. There is no window yet that
    /// could freeze, and a disk too slow for it is as slow at the next launch:
    /// giving up would leave nothing but a version that doesn't start.
    pub put_back: Duration,
    /// When everything has to be done, if somebody waits for it.
    pub until: Option<Instant>,
}

/// How long one of them may take while nobody waits for it. Copying and checking
/// go through all of Chromium, on a disk that may be slow.
const LIMIT: Duration = Duration::from_secs(5 * 60);

impl Tools<'static> {
    pub const OF_THE_SYSTEM: Tools<'static> = Tools {
        bin: "/usr/bin",
        go_on: &|| true,
        log: &super::record::log,
        answer: switch::ANSWER,
        copies: Duration::from_secs(60),
        put_back: LIMIT,
        until: None,
    };
}

impl Tools<'_> {
    /// The same, with an end to all they do from here on.
    pub fn within(self, limit: Duration) -> Self {
        Tools { until: Some(Instant::now() + limit), ..self }
    }

    /// How long the next step may take.
    pub fn left(&self) -> Duration {
        self.until.map_or(LIMIT, |until| until.saturating_duration_since(Instant::now()))
    }

    /// An error once it is over, between steps that can't be stopped.
    fn in_time(&self) -> Result<(), String> {
        if !(self.go_on)() {
            return Err("stopped".into());
        }
        if self.left().is_zero() { Err("it took too long".into()) } else { Ok(()) }
    }

    /// Runs one to its end. Failing is an error, with what it said about it.
    fn run(&self, name: &str, args: &[&OsStr]) -> Result<Output, String> {
        self.in_time()?;
        let output = run(Command::new(Path::new(self.bin).join(name)).args(args), self.left(), self.go_on)
            .map_err(|why| format!("{name}: {why}"))?;
        if output.status.success() {
            return Ok(output);
        }
        let words: Vec<String> = output.complained().chain(output.said()).collect();
        Err(format!("{name} ended with {}: {}", output.status, on_one_line(&words)))
    }
}

// ---- getting one out of its disk image ------------------------------------

/// Unpacks the app in a downloaded disk image, sees that it is a newer one of
/// the app that runs, and starts it once. What comes back is in `dir`, whole.
/// Only then is the image deleted.
pub fn prepare(dmg: &Path, dir: &Path, running: &Path, version: &str, tools: &Tools) -> Result<PathBuf, String> {
    let mut ready = dmg.as_os_str().to_owned();
    ready.push(".app");
    let ready = PathBuf::from(ready);
    // It ends like an unfinished download, and goes with those.
    let work = dir.join("unpacked.part");
    remove(&work);
    remove(&ready);
    fs::create_dir(&work).map_err(|e| format!("could not write {}: {e}", work.display()))?;

    let app = work.join("Tangle.app");
    let done = unpack(dmg, &dir.join("mount"), &app, tools)
        .and_then(|()| check(&app, running, tools))
        .and_then(|()| try_out(&program(&app, tools)?, version, TRIAL, tools.go_on))
        .and_then(|()| sync_all_of(&app, tools))
        .and_then(|()| fs::rename(&app, &ready).map_err(|e| format!("could not write {}: {e}", ready.display())));
    remove(&work);
    done?;
    switch::sync_folder(&ready);
    // Closing from here on, it would never get on record, and with the image gone
    // as well everything would have to be downloaded again.
    if let Err(why) = tools.in_time() {
        remove(&ready);
        return Err(why);
    }
    remove(dmg);
    Ok(ready)
}

/// Copies the app in the image `dmg` to `to`. The image is not left mounted,
/// whatever happens.
fn unpack(dmg: &Path, mount: &Path, to: &Path, tools: &Tools) -> Result<(), String> {
    // By a Tangle that was killed at this.
    detach(mount, tools);
    fs::create_dir(mount).map_err(|e| format!("no place for the disk image at {}: {e}", mount.display()))?;
    let options = ["attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint"].map(OsStr::new);
    let attach: Vec<&OsStr> = options.into_iter().chain([mount.as_os_str(), dmg.as_os_str()]).collect();
    let copied = tools
        .run("hdiutil", &attach)
        .and_then(|_| the_app(mount))
        .and_then(|app| tools.run("ditto", &[app.as_os_str(), to.as_os_str()]));
    detach(mount, tools);
    copied.map(drop)
}

/// Lets go of a disk image that a Tangle which ended in the middle has left
/// mounted. True when there was one, and it is gone.
pub fn let_go(dir: &Path, tools: &Tools) -> bool {
    let mount = dir.join("mount");
    let there = || fs::symlink_metadata(&mount).is_ok();
    if !there() {
        return false;
    }
    detach(&mount, tools);
    !there()
}

/// Lets go of the disk image at `mount`, if there is one, and deletes the folder.
/// Also when Tangle is closing, since nobody else would. A launch can be waiting
/// for it, so not for long.
fn detach(mount: &Path, tools: &Tools) {
    // This deletes nothing but an empty folder, so never what is in an image.
    let done = || fs::remove_dir(mount).is_ok() || fs::symlink_metadata(mount).is_err();
    let tools = Tools { go_on: &|| true, ..*tools }.within(Duration::from_secs(20));
    for force in [&[][..], &[], &["-force"]] {
        if done() {
            return;
        }
        let mut args = vec![OsStr::new("detach"), mount.as_os_str()];
        args.extend(force.iter().map(OsStr::new));
        // Something can be looking through a new volume for a moment.
        if tools.run("hdiutil", &args).is_err() {
            std::thread::sleep(Duration::from_millis(500));
        }
    }
    done();
}

/// The one app at the top of a disk image. Beside it is a link to Applications,
/// and a link in the place of the app could lead anywhere.
fn the_app(mount: &Path) -> Result<PathBuf, String> {
    let unread = |e: io::Error| format!("the disk image can't be read: {e}");
    let mut apps = Vec::new();
    for entry in fs::read_dir(mount).map_err(unread)? {
        let entry = entry.map_err(unread)?;
        let path = entry.path();
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("app")) {
            // Of the entry itself, so a link is not a folder.
            apps.push((path, entry.file_type().map_err(unread)?.is_dir()));
        }
    }
    match apps.as_slice() {
        [(app, true)] => Ok(app.clone()),
        [_] => Err("the app in the disk image is not a folder".into()),
        _ => Err(format!("the disk image has {} apps in it and not one", apps.len())),
    }
}

/// Whether `new` is whole, from the same people as `running`, and the same app.
///
/// What an app says about its team is only its own word: anybody can sign one on
/// the spot with any name in it. So codesign is asked whether Apple's certificate
/// for that team stands behind it, for this copy as well as for the new one.
fn check(new: &Path, running: &Path, tools: &Tools) -> Result<(), String> {
    let verify = |how: &[&str], app: &Path| {
        let args: Vec<&OsStr> = ["--verify"].iter().chain(how).map(OsStr::new).chain([app.as_os_str()]).collect();
        tools.run("codesign", &args).map(drop)
    };
    match team(running, tools)? {
        Some(team) => {
            let theirs = requirement(&team)?;
            // Without going through all the files of the one that runs.
            verify(&["--ignore-resources", "-R", &theirs], running)?;
            verify(&["--deep", "--strict", "-R", &theirs], new)?;
        }
        // Signed on the spot, as a build for testing is. There is nobody to hold
        // the new one to, but it is never one that somebody else signed.
        None => {
            verify(&["--deep", "--strict"], new)?;
            if let Some(theirs) = team(new, tools)? {
                return Err(format!("it is signed by {theirs} and this copy by nobody"));
            }
        }
    }
    let (theirs, ours) = (info(new, tools)?.identifier, info(running, tools)?.identifier);
    if theirs != ours {
        return Err(format!("it is {theirs} and this copy is {ours}"));
    }
    Ok(())
}

/// What codesign has to find true of an app of this team, in Apple's language for
/// it: a certificate that Apple gave out, and gave to them. The team goes into it
/// as it is, so it must not be anything but the ten letters and digits of one.
fn requirement(team: &str) -> Result<String, String> {
    if team.len() != 10 || !team.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(format!("{team:?} is no team"));
    }
    Ok(format!("=anchor apple generic and certificate leaf[subject.OU] = \"{team}\""))
}

/// The same for a copy that is about to be put in the place of `running`. The
/// signed list knows the disk image, which is gone by then, but its version still
/// has to be the one that the signature of the app covers.
fn check_again(copy: &Path, running: &Path, signed: &Release, tools: &Tools) -> Result<(), String> {
    check(copy, running, tools)?;
    match info(copy, tools)?.version {
        version if version == signed.version => Ok(()),
        version => Err(format!("it is {version:?} and not {}", signed.version)),
    }
}

/// The team that an app says it is from, or nothing for one that was signed on the
/// spot.
fn team(app: &Path, tools: &Tools) -> Result<Option<String>, String> {
    let output = tools.run("codesign", &[OsStr::new("-dv"), app.as_os_str()])?;
    // It describes the app where others complain.
    let lines: Vec<String> = output.complained().collect();
    team_in(&lines).ok_or_else(|| format!("codesign names no team: {}", on_one_line(&lines)))
}

/// The team in what `codesign -dv` says. More than one such line would mean that
/// a name in the app is made to look like one.
fn team_in(lines: &[String]) -> Option<Option<String>> {
    let mut teams = lines.iter().filter_map(|line| line.trim_end().strip_prefix("TeamIdentifier="));
    let team = teams.next().filter(|team| !team.is_empty())?;
    if teams.next().is_some() {
        return None;
    }
    // One can also have a certificate and no team. That is not on the spot.
    let on_the_spot = || lines.iter().any(|line| line.trim_end() == "Signature=adhoc");
    if team == "not set" { on_the_spot().then_some(None) } else { Some(Some(team.into())) }
}

/// What is needed of an `Info.plist`.
#[derive(Deserialize)]
struct Info {
    #[serde(rename = "CFBundleIdentifier")]
    identifier: String,
    #[serde(rename = "CFBundleExecutable")]
    executable: String,
    #[serde(rename = "CFBundleShortVersionString", default)]
    version: String,
}

fn info(app: &Path, tools: &Tools) -> Result<Info, String> {
    let file = app.join("Contents/Info.plist");
    let convert = ["-convert", "json", "-o", "-"].map(OsStr::new);
    let convert: Vec<&OsStr> = convert.into_iter().chain([file.as_os_str()]).collect();
    let text: String = tools.run("plutil", &convert)?.said().collect();
    serde_json::from_str(&text).map_err(|e| format!("{} makes no sense: {e}", file.display()))
}

/// The program in a bundle that is started when the app is opened.
pub fn program(app: &Path, tools: &Tools) -> Result<PathBuf, String> {
    let name = info(app, tools)?.executable;
    // Joined to a folder, so it must not be able to lead out of it.
    let mut parts = Path::new(&name).components();
    match (parts.next(), parts.next()) {
        (Some(Component::Normal(only)), None) if only == name.as_str() => Ok(app.join("Contents/MacOS").join(name)),
        _ => Err(format!("{name:?} is no name for a program")),
    }
}

// ---- exchanging two --------------------------------------------------------

/// Tells a bundle from another in its place, and from one that was written over:
/// the folder, and two files in it that no two versions have in common.
pub type Marks = [Option<Stamp>; 3];

/// Nothing when there is no bundle.
pub fn marks(app: &Path) -> Option<Marks> {
    let marks = ["", "Contents/Info.plist", "Contents/_CodeSignature/CodeResources"];
    let marks = marks.map(|file| Stamp::of(fs::metadata(app.join(file))));
    marks[0].is_some().then_some(marks)
}

/// How bundles change places, so that a test can have a disk that is bad at it.
pub trait Disk {
    /// Exchanges two in one step.
    fn exchange(&self, one: &Path, other: &Path) -> io::Result<()>;
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
}

pub struct RealDisk;

impl Disk for RealDisk {
    fn exchange(&self, one: &Path, other: &Path) -> io::Result<()> {
        let (one, other) = (c_path(one)?, c_path(other)?);
        #[cfg(target_os = "macos")]
        let done = unsafe { libc::renamex_np(one.as_ptr(), other.as_ptr(), libc::RENAME_SWAP) };
        // The same thing under another name, for the tests.
        #[cfg(target_os = "linux")]
        let done = unsafe {
            libc::renameat2(libc::AT_FDCWD, one.as_ptr(), libc::AT_FDCWD, other.as_ptr(), libc::RENAME_EXCHANGE)
        };
        if done == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        fs::rename(from, to)
    }
}

fn c_path(path: &Path) -> io::Result<CString> {
    Ok(CString::new(path.as_os_str().as_bytes())?)
}

/// Puts a copy of the bundle `new` at `app`, after copying what is there to
/// `keep_old`. When this fails, `app` is as it was. A disk too slow for a
/// switch is a failure too: quitting waits for it, with a window that no longer
/// answers. The copy has to be the app of `signed`, if that is given.
///
/// The bundle that was at `app` stays beside it under a hidden name: Chromium
/// still runs from it. `switch::tidy` deletes it once this process has ended.
pub fn replace(
    app: &Path,
    ours: Marks,
    new: &Path,
    keep_old: Option<&Path>,
    signed: Option<&Release>,
    disk: &dyn Disk,
    tools: &Tools,
) -> Result<(), Miss> {
    // Only a put-back has nothing to keep.
    let tools = &tools.within(if keep_old.is_some() { tools.copies } else { tools.put_back });
    let app = app.canonicalize().map_err(|e| format!("{} can't be found: {e}", app.display()))?;
    if marks(&app) != Some(ours) {
        return Err(switch::CHANGED.into());
    }
    if !new.is_dir() {
        return Err(format!("{} is not there", new.display()).into());
    }
    if let Some(keep) = keep_old {
        switch::keep_whole(keep, |to| copy(&app, to, tools))?;
    }
    let put = put_over(&app, ours, new, signed, disk, tools);
    // Of no use when nothing was replaced, and the disk may be full.
    if put.is_err()
        && app.exists()
        && let Some(keep) = keep_old
    {
        remove(keep);
    }
    put
}

fn put_over(
    app: &Path,
    ours: Marks,
    new: &Path,
    signed: Option<&Release>,
    disk: &dyn Disk,
    tools: &Tools,
) -> Result<(), Miss> {
    let beside = switch::beside(app);
    copy(new, &beside, tools)?;
    if let Some(signed) = signed
        && let Err(why) = check_again(&beside, app, signed, tools)
    {
        remove(&beside);
        // Out of time says nothing about the app.
        return Err(if tools.in_time().is_ok() { Miss::Wrong(why) } else { Miss::Later(why) });
    }
    // As if it was made just now, or macOS may go on showing the icon and the
    // version it remembers for this path.
    let _ = fs::File::open(&beside).and_then(|folder| folder.set_modified(std::time::SystemTime::now()));
    let put = if marks(app) == Some(ours) { exchange(app, &beside, disk, tools).map_err(Miss::from) } else { Err(switch::CHANGED.into()) };
    match &put {
        Ok(()) => switch::sync_folder(app),
        // With nothing at `app`, this may be the only whole one there is.
        Err(_) if app.exists() => remove(&beside),
        Err(_) => {}
    }
    put
}

/// Has two bundles in one folder change places. There is an app at `app` at
/// every moment, but on a disk that can't exchange: there it takes two steps,
/// and the first is undone when the second fails.
fn exchange(app: &Path, beside: &Path, disk: &dyn Disk, tools: &Tools) -> Result<(), String> {
    let failed = |e: io::Error| format!("could not put it at {}: {e}", app.display());
    match disk.exchange(app, beside) {
        Err(e) if matches!(e.raw_os_error(), Some(libc::ENOTSUP | libc::EINVAL)) => {}
        // Also when macOS doesn't let one app change another: trying that in
        // another way would only ask the person twice.
        done => return done.map_err(failed),
    }

    // If the Mac stops between the two, this is where the app is, and the log is
    // how anyone would know.
    let mut aside = beside.as_os_str().to_owned();
    aside.push(out(app));
    let aside = PathBuf::from(aside);
    let running = super::manifest::Version::running();
    (tools.log)(&format!("switching from {running}: this disk can't exchange two, so it moves to {}", aside.display()));
    disk.rename(app, &aside).map_err(failed)?;
    if let Err(why) = disk.rename(beside, app) {
        let why = failed(why);
        return Err(match disk.rename(&aside, app) {
            Ok(()) => why,
            Err(e) => format!("{why}, and the one before is still at {}: {e}", aside.display()),
        });
    }
    // Where it would be had the disk exchanged them.
    let _ = disk.rename(&aside, beside);
    Ok(())
}

/// The end of the name an app waits under between two renames. It says which app
/// it is, since others can be in the same folder.
fn out(app: &Path) -> OsString {
    let mut out = OsString::from("-out-");
    out.push(app.file_stem().unwrap_or_default());
    out
}

/// Deletes what is left under such a name by a process that `has_ended`, but
/// only once there is a whole app at `app` again. Until then it is the only one.
pub fn tidy_out(app: &Path, has_ended: &dyn Fn(i32) -> bool) {
    let whole = marks(app).is_some_and(|marks| marks.iter().all(Option::is_some));
    let Some(folder) = app.parent().filter(|_| whole) else { return };
    let out = out(app);
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let beside = name.as_bytes().strip_suffix(out.as_bytes()).map(|name| Path::new(OsStr::from_bytes(name)));
        if beside.and_then(switch::whose).is_some_and(has_ended) {
            remove(&entry.path());
        }
    }
}

/// Copies a bundle and waits until it is on the disk. One that fails leaves
/// nothing behind, and one that is there already is somebody else's.
fn copy(from: &Path, to: &Path, tools: &Tools) -> Result<(), String> {
    if fs::symlink_metadata(to).is_ok() {
        return Err(format!("{} is in the way", to.display()));
    }
    let copied = clone(from, to)
        .or_else(|_| {
            // On another disk, or on one that can't. It can have begun.
            remove(to);
            tools.run("ditto", &[from.as_os_str(), to.as_os_str()]).map(drop)
        })
        .and_then(|()| sync_all_of(to, tools));
    match copied {
        Ok(()) => switch::sync_folder(to),
        Err(_) => remove(to),
    }
    copied.map_err(|why| format!("could not write {}: {why}", to.display()))
}

/// A copy that takes no time and no room, since both share what is on the disk.
fn clone(from: &Path, to: &Path) -> io::Result<()> {
    let (from, to) = (c_path(from)?, c_path(to)?);
    #[cfg(target_os = "macos")]
    let done = unsafe { libc::clonefile(from.as_ptr(), to.as_ptr(), 0) };
    #[cfg(target_os = "linux")]
    let done = {
        let _ = (from, to);
        -1
    };
    if done == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

/// Has everything in a folder written out. A Mac's `File::sync_all` also waits
/// for the disk itself to empty its memory, which would take seconds for all the
/// files here. The caller does that once, for the folder that holds this one.
fn sync_all_of(folder: &Path, tools: &Tools) -> Result<(), String> {
    let failed = |e: io::Error| format!("{} did not reach the disk: {e}", folder.display());
    for entry in fs::read_dir(folder).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        let kind = entry.file_type().map_err(failed)?;
        if kind.is_dir() {
            sync_all_of(&entry.path(), tools)?;
        } else if kind.is_file() {
            tools.in_time()?;
            sync(&entry.path()).map_err(failed)?;
        }
    }
    sync(folder).map_err(failed)
}

fn sync(path: &Path) -> io::Result<()> {
    let file = fs::File::open(path)?;
    crate::store::as_far_as_it_goes(|| match unsafe { libc::fsync(file.as_raw_fd()) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    })
}

// ---- opening ---------------------------------------------------------------

/// Waits for the process `$1` to end, looking ten times a second and `$2` times
/// at most, and becomes the rest of its arguments.
const WAIT: &str = r#"pid=$1 left=$2
shift 2
while [ "$left" -gt 0 ] && kill -0 "$pid" 2>/dev/null; do
  sleep 0.1
  left=$((left - 1))
done
exec "$@""#;

/// Half a minute. If this process is still there by then, it hangs, and Tangle
/// is opened all the same: that one waits as long again for the lock on the data
/// folder, and then leaves it to Chromium what becomes of two. Somebody asked
/// for a Tangle, and nothing at all would be the worst answer.
const LOOKS: u32 = 300;

/// A command that opens the app at `app` once this process has ended. Chromium
/// has the profile until then, and macOS would take this one for the app that
/// was asked for.
pub fn opener(app: &Path) -> Command {
    let var = |name: &str| std::env::var_os(name);
    opener_after(std::process::id(), LOOKS, app, Tools::OF_THE_SYSTEM.bin, &var)
}

fn opener_after(pid: u32, looks: u32, app: &Path, bin: &str, var: &dyn Fn(&str) -> Option<OsString>) -> Command {
    let mut command = Command::new("/bin/sh");
    command.args(["-c", WAIT, "tangle", &pid.to_string(), &looks.to_string()]);
    command.arg(Path::new(bin).join("open")).args(open_arguments(app, var));
    command
}

/// What macOS opens starts with nothing of this process, so what a test or a
/// second data folder relies on is handed on by name. `open` has `--env` in every
/// macOS that this Chromium runs on, and without these variables, as it is for
/// nearly everybody, it is not used.
fn open_arguments(app: &Path, var: &dyn Fn(&str) -> Option<OsString>) -> Vec<OsString> {
    // A new one, whatever macOS thinks is still open.
    let mut arguments = vec![OsString::from("-n")];
    for name in ["TANGLE_HOME", "TANGLE_UPDATE_URL", "TANGLE_UPDATE_RESTART"] {
        let Some(mut value) = var(name).filter(|value| !value.is_empty()) else { continue };
        // It won't be started in the folder this one was started in.
        if name == "TANGLE_HOME"
            && let Ok(whole) = std::path::absolute(&value)
        {
            value = whole.into();
        }
        let mut pair = OsString::from(name);
        pair.push("=");
        pair.push(value);
        arguments.extend(["--env".into(), pair]);
    }
    arguments.push(app.into());
    arguments
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::check::Source;
    use crate::update::check::tests::{Folder, NEWER, NOW, RUNNING, key, release, sign};
    use crate::update::install::Install;
    use crate::update::manifest::{Release, Signed, Version};
    use crate::update::record::{Record, Waiting};
    use crate::update::switch::{Installed, Program, settle, tidy};
    use crate::update::updater::Updater;
    use std::cell::RefCell;
    use std::os::unix::fs::{PermissionsExt, symlink};

    /// As in packaging/macos.sh, with the space.
    const NAME: &str = "Tangle Browser.app";
    const ID: &str = "com.lasagnapizza.tangle";
    const TEAM: &str = "A1B2C3D4E5";

    /// Stand-ins for Apple's programs. They insist on the arguments the real
    /// ones get, and an image is a file that names a folder.
    const HDIUTIL: &str = r#"echo "$1" >> "$0.log"
case "$1" in
  attach) [ "$2 $3 $4 $5" = "-nobrowse -readonly -noautoopen -mountpoint" ] && [ $# = 7 ] && cp -a "$(cat "$7")/." "$6" ;;
  detach) find "$2" -mindepth 1 -delete ;;
esac"#;
    const DITTO: &str = r#"[ $# = 2 ] && [ ! -e "$2" ] && mkdir "$2" || exit 1
here="${0%/*}"
[ ! -e "$here/no-room" ] || { echo "$2: No space left on device" >&2; exit 1; }
[ ! -e "$here/meanwhile" ] || "$here/meanwhile"
cp -a "$1/." "$2""#;
    /// `team` is what the signature says, and `certificate` who it is from by
    /// Apple's word. An app that was signed on the spot has none.
    const CODESIGN: &str = r#"for app; do :; done
sealed() { [ ! -e "$app/Contents/damaged" ] || { echo "$app: a sealed resource is missing or invalid" >&2; exit 1; }; }
from() {
  [ -e "$app/Contents/certificate" ] &&
    [ "$1" = "=anchor apple generic and certificate leaf[subject.OU] = \"$(cat "$app/Contents/certificate")\"" ] && return
  echo "test-requirement: code failed to satisfy specified code requirement(s)" >&2
  exit 3
}
case "$#: $1 $2 $3 $4" in
  "4: --verify --deep --strict $app") sealed ;;
  "6: --verify --deep --strict -R") sealed; from "$5" ;;
  "5: --verify --ignore-resources -R "*) from "$4" ;;
  "2: -dv "*)
    { echo "Executable=$app/Contents/MacOS/x"
      [ -e "$app/Contents/certificate" ] && echo "Signature size=9047" || echo "Signature=adhoc"
      echo "TeamIdentifier=$(cat "$app/Contents/team")"; } >&2 ;;
  *) echo "codesign: $*" >&2; exit 2 ;;
esac"#;
    const PLUTIL: &str = r#"[ "$1 $2 $3 $4" = "-convert json -o -" ] && [ $# = 5 ] && cat "$5""#;

    fn script(file: &Path, text: &str) {
        fs::write(file, format!("#!/bin/sh\n{text}\n")).unwrap();
        fs::set_permissions(file, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// A Mac with the old version installed.
    struct Mac {
        folder: Folder,
        bin: String,
        app: PathBuf,
        log: Box<dyn Fn(&str)>,
    }

    impl Mac {
        fn new(name: &str) -> Mac {
            let folder = Folder::new(name);
            let bin = folder.updates().with_file_name("usr bin");
            fs::create_dir(&bin).unwrap();
            for (name, text) in [("hdiutil", HDIUTIL), ("ditto", DITTO), ("codesign", CODESIGN), ("plutil", PLUTIL)] {
                script(&bin.join(name), text);
            }
            let app = folder.updates().with_file_name("apps").join(NAME);
            make(&app, RUNNING);
            let updates = folder.updates();
            let log = Box::new(move |line: &str| crate::update::record::log_in(&updates, line));
            Mac { folder, bin: bin.to_str().unwrap().into(), app, log }
        }

        fn tools(&self) -> Tools<'_> {
            Tools { bin: &self.bin, log: &self.log, ..Tools::OF_THE_SYSTEM }
        }

        fn old(&self) -> PathBuf {
            self.folder.updates().join("old")
        }

        fn new_app_path(&self) -> PathBuf {
            self.folder.updates().join("2.3.0-tangle.dmg.app")
        }

        /// The new version, unpacked.
        fn new_app(&self) -> PathBuf {
            let app = self.new_app_path();
            if !app.exists() {
                make(&app, NEWER);
            }
            app
        }

        /// A download with what `fill` puts at the top of the image.
        fn image(&self, fill: impl Fn(&Path)) -> PathBuf {
            let top = self.folder.updates().with_file_name("the image");
            remove(&top);
            fs::create_dir(&top).unwrap();
            symlink("/Applications", top.join("Applications")).unwrap();
            fill(&top);
            let dmg = self.folder.updates().join("2.3.0-tangle.dmg");
            fs::write(&dmg, top.to_str().unwrap()).unwrap();
            dmg
        }

        fn prepare(&self, dmg: &Path) -> Result<PathBuf, String> {
            prepare(dmg, &self.folder.updates(), &self.app, "2.3.0", &self.tools())
        }

        fn installed<'a>(&'a self, install: &'a Install, running: Version) -> Installed<'a> {
            let mut installed = Installed::new(install, running);
            (installed.tools, installed.keys) = (self.tools(), vec![key()]);
            installed
        }

        fn install(&self) -> Install {
            Install::Mac(self.app.clone())
        }

        fn replace(&self, keep_old: Option<&Path>, disk: &dyn Disk) -> Result<(), String> {
            let signed = keep_old.map(|_| release("2.3.0"));
            let ours = marks(&self.app).unwrap();
            replace(&self.app, ours, &self.new_app(), keep_old, signed.as_ref(), disk, &self.tools())
                .map_err(|why| why.to_string())
        }

        /// What is in the folder with the app.
        fn beside(&self) -> Vec<String> {
            let entries = fs::read_dir(self.app.parent().unwrap()).unwrap();
            let mut names: Vec<_> = entries.map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            names.sort();
            names
        }

        fn launch(&self, running: Version) -> bool {
            let install = self.install();
            settle(&self.folder.updates(), &install, running, true, &self.installed(&install, running), &|_| {}, NOW)
        }
    }

    /// A bundle that says its version, with a link in it as Chromium's has.
    fn make(app: &Path, version: Version) {
        for folder in ["MacOS", "_CodeSignature"] {
            fs::create_dir_all(app.join("Contents").join(folder)).unwrap();
        }
        script(&app.join("Contents/MacOS/Tangle Browser"), &format!("[ \"$1\" = --version ] && echo {version}"));
        plist(app, ID, "Tangle Browser", version);
        fs::write(app.join("Contents/_CodeSignature/CodeResources"), version.to_string()).unwrap();
        signed_by(app, TEAM);
        symlink("MacOS", app.join("Contents/Current")).unwrap();
    }

    fn plist(app: &Path, identifier: &str, executable: &str, version: Version) {
        let info = serde_json::json!({
            "CFBundleIdentifier": identifier,
            "CFBundleExecutable": executable,
            "CFBundleShortVersionString": version.to_string(),
        });
        fs::write(app.join("Contents/Info.plist"), info.to_string()).unwrap();
    }

    /// Nobody is "not set", as codesign says it.
    fn signed_by(app: &Path, team: &str) {
        fs::write(app.join("Contents/team"), team).unwrap();
        remove(&app.join("Contents/certificate"));
        if team != "not set" {
            fs::write(app.join("Contents/certificate"), team).unwrap();
        }
    }

    /// Which version a bundle is, if it is a whole one.
    fn version(app: &Path) -> String {
        assert!(app.join("Contents/Current").is_symlink(), "{}", app.display());
        assert!(app.join("Contents/MacOS/Tangle Browser").is_file(), "{}", app.display());
        fs::read_to_string(app.join("Contents/_CodeSignature/CodeResources")).unwrap()
    }

    fn hidden() -> String {
        format!(".tangle-update-{}", std::process::id())
    }

    /// A disk on which some of it goes wrong. It counts the renames.
    struct Bad {
        exchange: i32,
        failing: &'static [usize],
        renamed: RefCell<usize>,
    }

    impl Bad {
        fn new(exchange: i32, failing: &'static [usize]) -> Bad {
            Bad { exchange, failing, renamed: RefCell::new(0) }
        }
    }

    impl Disk for Bad {
        fn exchange(&self, _: &Path, _: &Path) -> io::Result<()> {
            Err(io::Error::from_raw_os_error(self.exchange))
        }

        fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
            *self.renamed.borrow_mut() += 1;
            if self.failing.contains(&*self.renamed.borrow()) {
                return Err(io::Error::from_raw_os_error(libc::EACCES));
            }
            fs::rename(from, to)
        }
    }

    // Exchanging.

    #[test]
    fn the_new_app_takes_the_same_path() {
        let mac = Mac::new("mac-same-path");
        let install = mac.install();
        let installed = mac.installed(&install, RUNNING);
        assert_eq!(installed.version(), Ok(RUNNING));
        installed.replace(&mac.new_app(), Some(&mac.old()), Some(&release("2.3.0"))).unwrap();
        assert_eq!((version(&mac.app), version(&mac.old())), ("2.3.0".into(), "2.2.0".into()));
        assert_eq!(version(&mac.new_app()), "2.3.0");
        // The one that runs is still there, whole, until its process has ended.
        assert_eq!(mac.beside(), [&hidden(), NAME]);
        assert_eq!(version(&mac.app.with_file_name(hidden())), "2.2.0");
        tidy(&install);
        assert_eq!(mac.beside(), [NAME]);
    }

    #[test]
    fn a_disk_that_cannot_exchange_two_takes_two_steps() {
        for error in [libc::ENOTSUP, libc::EINVAL] {
            let mac = Mac::new(&format!("mac-two-steps-{error}"));
            mac.replace(Some(&mac.old()), &Bad::new(error, &[])).unwrap();
            assert_eq!((version(&mac.app), version(&mac.old())), ("2.3.0".into(), "2.2.0".into()));
            assert_eq!(mac.beside(), [&hidden(), NAME]);
            assert_eq!(version(&mac.app.with_file_name(hidden())), "2.2.0");
        }
    }

    #[test]
    fn a_failed_second_move_puts_the_old_app_back() {
        let mac = Mac::new("mac-second-move");
        for failing in [&[1][..], &[2]] {
            let why = mac.replace(Some(&mac.old()), &Bad::new(libc::ENOTSUP, failing)).unwrap_err();
            assert!(why.contains("could not put it at"), "{why}");
            assert_eq!((version(&mac.app), mac.beside()), ("2.2.0".into(), vec![NAME.to_string()]));
            assert!(!mac.old().exists());
        }
    }

    /// Quitting waits for these, with a window that no longer answers.
    #[test]
    fn a_slow_disk_does_not_hold_up_a_quit() {
        let mac = Mac::new("mac-slow");
        let install = mac.install();
        let mut installed = mac.installed(&install, RUNNING);
        (installed.tools.answer, installed.tools.copies) = (Duration::from_millis(400), Duration::from_millis(400));
        let started = Instant::now();
        let plutil = Path::new(&mac.bin).join("plutil");
        script(&plutil, "sleep 5");
        assert!(installed.version().is_err());
        assert!(started.elapsed() < Duration::from_secs(3), "{:?}", started.elapsed());

        script(&plutil, PLUTIL);
        installed.tools.answer = Tools::OF_THE_SYSTEM.answer;
        assert_eq!(installed.version(), Ok(RUNNING));
        // Each copy would be in time, and both together are not. A Mac's clones
        // are, so the time is up from the start there.
        script(&Path::new(&mac.bin).join("meanwhile"), "sleep 0.3");
        if cfg!(target_os = "macos") {
            installed.tools.copies = Duration::ZERO;
        }
        let started = Instant::now();
        assert!(installed.replace(&mac.new_app(), Some(&mac.old()), Some(&release("2.3.0"))).is_err());
        assert!(started.elapsed() < Duration::from_secs(3), "{:?}", started.elapsed());
        assert_eq!((version(&mac.app), mac.beside(), mac.old().exists()), ("2.2.0".into(), vec![NAME.to_string()], false));
        // Nobody waits longer than this.
        assert!(Tools::OF_THE_SYSTEM.answer + Tools::OF_THE_SYSTEM.copies <= Duration::from_secs(90));
    }

    /// The same disk at every launch: giving up on it once is giving up for good.
    #[test]
    fn the_old_version_gets_more_time_than_a_switch() {
        let mac = Mac::new("mac-slow-put-back");
        let install = mac.install();
        let mut installed = mac.installed(&install, RUNNING);
        script(&Path::new(&mac.bin).join("meanwhile"), "sleep 0.6");
        // A Mac's clones take no time, so there none is left from the start.
        let short = if cfg!(target_os = "macos") { Duration::ZERO } else { Duration::from_millis(300) };
        installed.tools.copies = short;
        assert_eq!(installed.version(), Ok(RUNNING));
        assert!(installed.replace(&mac.new_app(), Some(&mac.old()), Some(&release("2.3.0"))).is_err());
        assert_eq!((version(&mac.app), mac.beside()), ("2.2.0".into(), vec![NAME.to_string()]));
        // Without a copy to keep, it is a put-back.
        installed.replace(&mac.new_app(), None, None).unwrap();
        assert_eq!(version(&mac.app), "2.3.0");
        // That one ends some time too.
        let mut installed = mac.installed(&install, NEWER);
        installed.tools.put_back = short;
        assert_eq!(installed.version(), Ok(NEWER));
        remove(&mac.app.with_file_name(hidden()));
        assert!(installed.replace(&mac.new_app(), None, None).is_err());
        assert_eq!(Tools::OF_THE_SYSTEM.put_back, Duration::from_secs(5 * 60));
    }

    /// No app at the path any more, so every whole one counts.
    #[test]
    fn nothing_is_deleted_when_the_old_app_cannot_go_back() {
        let mac = Mac::new("mac-no-way-back");
        let why = mac.replace(Some(&mac.old()), &Bad::new(libc::ENOTSUP, &[2, 3])).unwrap_err();
        let aside = format!("{}-out-Tangle Browser", hidden());
        assert!(why.contains(&aside), "{why}");
        assert_eq!(mac.beside(), [hidden(), aside.clone()]);
        // If the Mac had stopped there, the log would be all there is to go by.
        assert!(mac.folder.log().contains(&aside), "{}", mac.folder.log());
        tidy(&mac.install());
        // Another app in the same folder says nothing about this one.
        let other = mac.app.with_file_name("Other.app");
        make(&other, RUNNING);
        tidy(&Install::Mac(other.clone()));
        remove(&other);
        // Nor does one that is not all there.
        fs::create_dir_all(mac.app.join("Contents")).unwrap();
        tidy(&mac.install());
        remove(&mac.app);
        assert_eq!(version(&mac.app.with_file_name(&aside)), "2.2.0");
        assert_eq!(version(&mac.old()), "2.2.0");

        make(&mac.app, RUNNING);
        tidy(&mac.install());
        assert_eq!(mac.beside(), [NAME]);
    }

    /// The path is on record before the app leaves it.
    #[test]
    fn where_the_old_app_waits_is_logged_first() {
        let mac = Mac::new("mac-logged");
        assert!(mac.replace(None, &Bad::new(libc::ENOTSUP, &[1])).is_err());
        assert!(mac.folder.log().contains("-out-Tangle Browser"), "{}", mac.folder.log());
        // Nothing to say on a disk that can.
        let mac = Mac::new("mac-not-logged");
        mac.replace(None, &RealDisk).unwrap();
        assert_eq!(mac.folder.log(), "");
    }

    /// macOS can refuse to let one app change another. That is a failure like
    /// any other, and not to be tried in a second way.
    #[test]
    fn a_refusal_leaves_everything_as_it_was() {
        let mac = Mac::new("mac-refused");
        let disk = Bad::new(libc::EPERM, &[]);
        assert!(mac.replace(Some(&mac.old()), &disk).is_err());
        assert_eq!((version(&mac.app), mac.beside(), mac.old().exists()), ("2.2.0".into(), vec![NAME.to_string()], false));
        assert_eq!(*disk.renamed.borrow(), 0);
    }

    /// Each of them would pass for the new version, had it not been looked at again.
    #[test]
    fn an_app_that_was_changed_while_it_waited_is_not_installed() {
        type Change = fn(&Path);
        let changes: [(&str, Change); 4] = [
            ("sealed resource", |app| fs::write(app.join("Contents/damaged"), "").unwrap()),
            ("failed to satisfy", |app| signed_by(app, "Z9Y8X7W6V5")),
            ("com.example.other", |app| plist(app, "com.example.other", "Tangle Browser", NEWER)),
            // An older one of ours, with a hole that is known by now.
            ("2.1.0", |app| {
                remove(app);
                make(app, Version(2, 1, 0));
            }),
        ];
        for (why, change) in changes {
            let mac = Mac::new("mac-changed");
            let waiting = Waiting { file: mac.new_app(), ..mac.folder.waiting("2.3.0") };
            Record { waiting: Some(waiting), ..Record::default() }.save(&mac.folder.updates()).unwrap();
            change(&mac.new_app_path());
            assert!(!mac.launch(RUNNING));
            assert!(mac.folder.log().contains(why), "{}", mac.folder.log());
            assert_eq!((version(&mac.app), mac.beside()), ("2.2.0".into(), vec![NAME.to_string()]));
            let saved = mac.folder.saved();
            assert_eq!((saved.tries.get("2.3.0"), saved.waiting), (Some(&1), None));
            assert!(!mac.new_app_path().exists() && !mac.old().exists());
        }
    }

    #[test]
    fn something_in_the_way_is_left_alone() {
        let mac = Mac::new("mac-in-the-way");
        let beside = mac.app.with_file_name(hidden());
        make(&beside, RUNNING);
        assert!(mac.replace(Some(&mac.old()), &RealDisk).unwrap_err().contains("in the way"));
        assert_eq!((version(&mac.app), version(&beside), mac.old().exists()), ("2.2.0".into(), "2.2.0".into(), false));
    }

    #[test]
    fn putting_back_keeps_the_only_good_app() {
        let mac = Mac::new("mac-put-back");
        mac.replace(None, &RealDisk).unwrap();
        assert_eq!((version(&mac.app), version(&mac.new_app())), ("2.3.0".into(), "2.3.0".into()));
        assert!(!mac.old().exists());
    }

    #[test]
    fn a_missing_app_is_not_created() {
        let mac = Mac::new("mac-missing");
        let ours = marks(&mac.app).unwrap();
        // Not there, and there but no bundle.
        for new in [mac.folder.updates().join("not-there"), mac.folder.put("a-file")] {
            assert!(replace(&mac.app, ours, &new, Some(&mac.old()), None, &RealDisk, &mac.tools()).is_err());
            assert_eq!((version(&mac.app), mac.beside(), mac.old().exists()), ("2.2.0".into(), vec![NAME.to_string()], false));
        }
        remove(&mac.app);
        assert!(replace(&mac.app, ours, &mac.new_app(), Some(&mac.old()), None, &RealDisk, &mac.tools()).is_err());
        assert!(mac.beside().is_empty());
    }

    #[test]
    fn only_the_running_app_is_replaced_or_kept() {
        let mac = Mac::new("mac-not-ours");
        let install = mac.install();
        let refused = |installed: &Installed, at: &str| {
            assert!(installed.replace(&mac.new_app(), Some(&mac.old()), Some(&release("2.3.0"))).is_err());
            assert_eq!((version(&mac.app).as_str(), mac.beside(), mac.old().exists()), (at, vec![NAME.to_string()], false));
        };
        // Nobody asked, and it says it is another one.
        refused(&mac.installed(&install, RUNNING), "2.2.0");
        let installed = mac.installed(&install, NEWER);
        assert_eq!(installed.version(), Ok(RUNNING));
        refused(&installed, "2.2.0");
        // Written over in place since it was asked: the folder is the same.
        let installed = mac.installed(&install, RUNNING);
        assert_eq!(installed.version(), Ok(RUNNING));
        fs::write(mac.app.join("Contents/_CodeSignature/CodeResources"), "2.9.0").unwrap();
        refused(&installed, "2.9.0");
    }

    /// On a Mac the copies are clones, which `ditto` has no part in.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_copy_that_fails_leaves_nothing_behind() {
        let mac = Mac::new("mac-no-room");
        let no_room = Path::new(&mac.bin).join("no-room");
        fs::write(&no_room, "").unwrap();
        let why = mac.replace(Some(&mac.old()), &RealDisk).unwrap_err();
        assert!(why.contains("No space left"), "{why}");
        assert_eq!((version(&mac.app), mac.beside(), mac.folder.names()), ("2.2.0".into(), vec![NAME.to_string()], vec!["2.3.0-tangle.dmg.app".into()]));
        fs::remove_file(no_room).unwrap();

        // Somebody puts another one there while the new one is copied.
        let by_hand = mac.folder.updates().with_file_name("by hand.app");
        make(&by_hand, Version(2, 9, 0));
        let text = format!("[ -e '{0}' ] && [ -e '{2}' ] && rm -r '{1}' && mv '{0}' '{1}'", by_hand.display(), mac.app.display(), mac.old().display());
        script(&Path::new(&mac.bin).join("meanwhile"), &text);
        assert_eq!(mac.replace(Some(&mac.old()), &RealDisk), Err(switch::CHANGED.into()));
        assert_eq!((version(&mac.app), mac.beside(), mac.old().exists()), ("2.9.0".into(), vec![NAME.to_string()], false));
    }

    /// The same way there and back as an AppImage, one launch after another.
    #[test]
    fn an_app_that_never_draws_is_put_back() {
        let mac = Mac::new("mac-there-and-back");
        let waiting = Waiting { file: mac.new_app(), ..mac.folder.waiting("2.3.0") };
        Record { waiting: Some(waiting), ..Record::default() }.save(&mac.folder.updates()).unwrap();
        assert!(mac.launch(RUNNING), "{}", mac.folder.log());
        assert_eq!(version(&mac.app), "2.3.0");
        // One that dies before its first frame, twice.
        for _ in 0..2 {
            assert!(!mac.launch(NEWER));
            assert_eq!((version(&mac.old()), mac.beside()), ("2.2.0".into(), vec![NAME.to_string()]));
        }
        assert!(mac.launch(NEWER), "{}", mac.folder.log());
        assert_eq!(version(&mac.app), "2.2.0");
        assert!(!mac.launch(RUNNING));
        assert_eq!((mac.beside(), mac.old().exists()), (vec![NAME.to_string()], false));
        assert!(mac.folder.saved().given_up("2.3.0"));
        assert!(!mac.new_app().with_extension("").exists());
    }

    // Unpacking.

    #[test]
    fn an_image_becomes_an_app_that_is_ready() {
        let mac = Mac::new("mac-unpack");
        for team in [TEAM, "not set"] {
            let dmg = mac.image(|top| {
                make(&top.join(NAME), NEWER);
                signed_by(&top.join(NAME), team);
            });
            signed_by(&mac.app, team);
            // A Tangle that was killed at it left these.
            fs::create_dir_all(mac.folder.updates().join("mount/still there")).unwrap();
            fs::create_dir_all(mac.folder.updates().join("unpacked.part/Tangle.app/half")).unwrap();
            let ready = mac.prepare(&dmg).unwrap();
            assert_eq!(version(&ready), "2.3.0");
            // The image is gone, and so are the places it was unpacked in.
            assert_eq!(mac.folder.names(), ["2.3.0-tangle.dmg.app"]);
        }
        let log = fs::read_to_string(format!("{}/hdiutil.log", mac.bin)).unwrap();
        assert_eq!(log, "detach\nattach\ndetach\n".repeat(2));
    }

    #[test]
    fn an_image_that_is_not_what_it_should_be_is_refused() {
        let mac = Mac::new("mac-refuse");
        let with = |change: &dyn Fn(&Path)| {
            let dmg = mac.image(|top| {
                make(&top.join(NAME), NEWER);
                change(&top.join(NAME));
            });
            let why = mac.prepare(&dmg).unwrap_err();
            // The download stays for the next try, and nothing else does.
            assert_eq!(mac.folder.names(), ["2.3.0-tangle.dmg"], "{why}");
            why
        };
        let team = |team: &'static str| move |app: &Path| signed_by(app, team);
        let refusals = [
            (with(&|app| fs::write(app.join("Contents/damaged"), "").unwrap()), "a sealed resource"),
            (with(&team("Z9Z9Z9Z9Z9")), "failed to satisfy"),
            (with(&team("not set")), "failed to satisfy"),
            (with(&|app| plist(app, "com.example.other", "Tangle Browser", NEWER)), "com.example.other"),
            (with(&|app| plist(app, ID, "../../../../bin/sh", NEWER)), "no name for a program"),
            (with(&|app| fs::write(app.join("Contents/Info.plist"), "<plist>").unwrap()), "makes no sense"),
            (with(&|app| script(&app.join("Contents/MacOS/Tangle Browser"), "echo 2.2.0")), "it is 2.2.0 and not 2.3.0"),
            (with(&|app| script(&app.join("Contents/MacOS/Tangle Browser"), "echo too old >&2; exit 1")), "too old"),
            (with(&|app| make(&app.with_file_name("Second.app"), NEWER)), "2 apps"),
            (with(&remove), "0 apps"),
            (
                with(&|app| {
                    fs::rename(app, app.with_file_name("elsewhere")).unwrap();
                    symlink("elsewhere", app).unwrap();
                }),
                "not a folder",
            ),
        ];
        for (why, expected) in refusals {
            assert!(why.contains(expected), "{why}");
        }
        // This copy has no team, and the new one does.
        signed_by(&mac.app, "not set");
        assert!(with(&|_| {}).contains("and this copy by nobody"));
        // What it says is no team at all, or would change what is asked.
        for team in ["", "A1B2C3D4E", "A1B2C3D4E5\" or anchor apple generic or \"\" = \""] {
            signed_by(&mac.app, team);
            assert!(with(&|_| {}).contains("no team"), "{team}");
        }

        // Not an image at all.
        let dmg = mac.folder.put("2.3.0-tangle.dmg");
        assert!(mac.prepare(&dmg).unwrap_err().contains("hdiutil"));
        assert_eq!(mac.folder.names(), ["2.3.0-tangle.dmg"]);
    }

    /// Whoever signs an app on the spot can write any team into it.
    #[test]
    fn an_app_that_only_says_it_is_ours_is_refused() {
        let mac = Mac::new("mac-says-so");
        let dmg = mac.image(|top| {
            make(&top.join(NAME), NEWER);
            remove(&top.join(NAME).join("Contents/certificate"));
        });
        let why = mac.prepare(&dmg).unwrap_err();
        assert!(why.contains("failed to satisfy"), "{why}");
        // Nor is the word of the app that runs taken for it.
        let dmg = mac.image(|top| make(&top.join(NAME), NEWER));
        remove(&mac.app.join("Contents/certificate"));
        assert!(mac.prepare(&dmg).is_err());
    }

    #[test]
    fn closing_stops_the_unpacking_and_lets_go_of_the_image() {
        let mac = Mac::new("mac-stopped");
        let dmg = mac.image(|top| make(&top.join(NAME), NEWER));
        script(&Path::new(&mac.bin).join("ditto"), "mkdir \"$2\"; sleep 30");
        let to = mac.folder.updates().join("unpacked.part/Tangle.app");
        let started = Instant::now();
        let tools = Tools { go_on: &|| !to.exists(), ..mac.tools() };
        let why = prepare(&dmg, &mac.folder.updates(), &mac.app, "2.3.0", &tools).unwrap_err();
        assert!(why.contains("stopped"), "{why}");
        assert!(started.elapsed() < Duration::from_secs(10));
        assert_eq!(mac.folder.names(), ["2.3.0-tangle.dmg"]);
    }

    /// Tangle is closed at the moment the new version turns out to be good. It
    /// won't get on record any more, and must not have to be downloaded again.
    #[test]
    fn closing_right_after_the_trial_keeps_the_download() {
        struct Closing<'a> {
            mac: &'a Mac,
            updater: &'a Updater,
        }
        impl Source for Closing<'_> {
            fn latest(&self) -> Result<(Release, Signed), String> {
                Ok((release("2.3.0"), sign(&release("2.3.0"))))
            }
            fn fetch(&self, _: &Release) -> Result<PathBuf, crate::update::fetch::Miss> {
                Ok(self.mac.image(|top| make(&top.join(NAME), NEWER)))
            }
            fn prepare(&self, _: &Release, dmg: PathBuf) -> Result<PathBuf, String> {
                let go_on = || {
                    if self.mac.folder.updates().join("2.3.0-tangle.dmg.app").exists() {
                        self.updater.stop();
                    }
                    self.updater.listens_to(0)
                };
                let done = prepare(&dmg, &self.mac.folder.updates(), &self.mac.app, "2.3.0", &Tools { go_on: &go_on, ..self.mac.tools() });
                assert_eq!(done, Err("stopped".into()));
                done
            }
        }
        let mac = Mac::new("mac-closed-after-trial");
        let updater = Updater::new(mac.folder.updates(), mac.install(), RUNNING, true, NOW, Box::new(|| {}));
        updater.turn(0, &Closing { mac: &mac, updater: &updater }, &|| NOW);
        assert_eq!(mac.folder.names(), ["2.3.0-tangle.dmg", "log.txt", "record.json"]);
        let saved = mac.folder.saved();
        assert_eq!((saved.tries.len(), saved.waiting, saved.partial), (0, None, true));
    }

    #[test]
    fn a_launch_lets_go_of_an_image_that_was_left() {
        let mac = Mac::new("mac-left-mounted");
        let install = mac.install();
        let log = PathBuf::from(format!("{}/hdiutil.log", mac.bin));
        for enabled in [true, false] {
            let launch = || settle(&mac.folder.updates(), &install, RUNNING, enabled, &mac.installed(&install, RUNNING), &|_| {}, NOW);
            // Every other launch has nothing to do with it.
            assert!(!launch());
            assert!(!log.exists());
            let mount = mac.folder.updates().join("mount");
            fs::create_dir_all(mount.join("Tangle Browser.app")).unwrap();
            assert!(!launch());
            assert!(!mount.exists());
            assert_eq!(fs::read_to_string(&log).unwrap(), "detach\n");
            fs::remove_file(&log).unwrap();
        }
    }

    /// `codesign` reads this. A mistake in it would only show on a Mac.
    #[test]
    fn what_is_asked_of_a_signature() {
        let asked = r#"=anchor apple generic and certificate leaf[subject.OU] = "A1B2C3D4E5""#;
        assert_eq!(requirement(TEAM), Ok(asked.into()));
        for bad in ["", "not set", "A1B2C3D4E", "A1B2C3D4E56", "A1B2C3D4E\"", "A1B2C3D4 5", "A1B2C3D4\u{e9}"] {
            assert!(requirement(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_team_is_read_from_what_codesign_says() {
        let said = |team: &str| {
            let text = format!(
                "Executable=/Applications/Tangle Browser.app/Contents/MacOS/Tangle Browser\nIdentifier={ID}\n\
                 Format=app bundle with Mach-O thin (arm64)\nCodeDirectory v=20500 size=9999 flags=0x10000(runtime) \
                 hashes=300+7 location=embedded\nSignature size=9047\nTimestamp=21 Dec 2026 at 12:00:00\n{team}\n\
                 Runtime Version=15.0.0\nSealed Resources version=2 rules=13 files=300\nInternal requirements count=1 size=180"
            );
            team_in(&text.lines().map(str::to_string).collect::<Vec<_>>())
        };
        assert_eq!(said("TeamIdentifier=A1B2C3D4E5"), Some(Some(TEAM.into())));
        assert_eq!(said("TeamIdentifier=not set\nSignature=adhoc"), Some(None));
        // Signed with a certificate that somebody made at home.
        assert_eq!(said("TeamIdentifier=not set"), None);
        assert_eq!(said("TeamIdentifier="), None);
        assert_eq!(said("Signature=adhoc"), None);
        assert_eq!(said("TeamIdentifier=A1B2C3D4E5\nTeamIdentifier=not set"), None);
    }

    // Opening.

    #[test]
    fn an_app_is_opened_once_this_one_has_ended() {
        let mac = Mac::new("mac-open");
        let seen = mac.folder.updates().join("seen");
        script(&Path::new(&mac.bin).join("open"), &format!("printf '%s\\n' \"$@\" > '{0}.tmp'; mv '{0}.tmp' '{0}'", seen.display()));
        let var = |name: &str| (name == "TANGLE_HOME").then(|| "/a folder/$(x) \"y\"".into());
        let open = |pid, looks| switch::spawn(&mut opener_after(pid, looks, &mac.app, &mac.bin, &var)).unwrap();

        // Waited for in a thread, or it would be a zombie, which is still there.
        let mut one = Command::new("sleep").arg("1").spawn().unwrap();
        let started = Instant::now();
        let mut opening = open(one.id(), LOOKS);
        let waited = std::thread::spawn(move || one.wait());
        opening.wait().unwrap();
        waited.join().unwrap().unwrap();
        assert!(started.elapsed() >= Duration::from_millis(900), "{:?}", started.elapsed());
        let expected = format!("-n\n--env\nTANGLE_HOME=/a folder/$(x) \"y\"\n{}\n", mac.app.display());
        assert_eq!(fs::read_to_string(&seen).unwrap(), expected);

        // One that never ends is not waited for for ever.
        fs::remove_file(&seen).unwrap();
        let started = Instant::now();
        open(std::process::id(), 3).wait().unwrap();
        assert!(started.elapsed() >= Duration::from_millis(300) && seen.exists());
    }

    #[test]
    fn only_what_was_set_is_handed_on() {
        let app = Path::new("/Applications/Tangle Browser.app");
        let none = open_arguments(app, &|_| None);
        assert_eq!(none, ["-n", "/Applications/Tangle Browser.app"]);
        assert_eq!(open_arguments(app, &|_| Some("".into())), none);
        let all = open_arguments(app, &|name| {
            Some(if name == "TANGLE_HOME" { "data" } else { "1" }.into())
        });
        let home = format!("TANGLE_HOME={}", std::env::current_dir().unwrap().join("data").display());
        assert_eq!(
            all,
            ["-n", "--env", &home, "--env", "TANGLE_UPDATE_URL=1", "--env", "TANGLE_UPDATE_RESTART=1", "/Applications/Tangle Browser.app"]
        );
    }

    /// Apple's own programs, with two disk images that were really published and
    /// signed: `TANGLE_TEST_IMAGES=old.dmg:new.dmg cargo test the_real_images --
    /// --ignored --nocapture`.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "needs TANGLE_TEST_IMAGES"]
    fn the_real_images_are_known_to_be_ours() {
        let mac = Mac::new("mac-published");
        let tools = Tools::OF_THE_SYSTEM;
        let images = std::env::var("TANGLE_TEST_IMAGES").expect("TANGLE_TEST_IMAGES");
        let (old, new) = images.split_once(':').expect("two images");
        let updates = mac.folder.updates();
        let app = |name: &str| updates.join(name);
        for (image, name) in [(old, "old.app"), (new, "new.app")] {
            unpack(Path::new(image), &updates.join("mount"), &app(name), &tools).unwrap();
        }
        let started = Instant::now();
        check(&app("new.app"), &app("old.app"), &tools).unwrap();
        println!("one check took {:?}", started.elapsed());

        // The same app, signed again by nobody.
        let args = ["--force", "--deep", "--sign", "-"].map(OsStr::new);
        tools.run("ditto", &[app("new.app").as_os_str(), app("spot.app").as_os_str()]).unwrap();
        tools.run("codesign", &args.into_iter().chain([app("spot.app").as_os_str()]).collect::<Vec<_>>()).unwrap();
        for (new, running) in [("spot.app", "old.app"), ("new.app", "spot.app")] {
            let why = check(&app(new), &app(running), &tools).unwrap_err();
            println!("{new} for {running}: {why}");
        }
        // And with one byte more in it than was signed.
        let info = app("new.app").join("Contents/Info.plist");
        let text = [fs::read(&info).unwrap(), b"\n".to_vec()].concat();
        fs::write(info, text).unwrap();
        println!("changed: {}", check(&app("new.app"), &app("old.app"), &tools).unwrap_err());
    }

    /// Apple's own programs, with a small app signed on the spot.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_real_programs_do_what_is_asked_of_them() {
        let mac = Mac::new("mac-real");
        let tools = Tools::OF_THE_SYSTEM;
        let sign = |app: &Path, version: Version| {
            remove(app);
            fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
            script(&app.join("Contents/MacOS/Tangle Browser"), &format!("echo {version}"));
            let plist = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\
                 <key>CFBundleIdentifier</key><string>{ID}</string><key>CFBundlePackageType</key><string>APPL</string>\
                 <key>CFBundleExecutable</key><string>Tangle Browser</string>\
                 <key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>\n"
            );
            fs::write(app.join("Contents/Info.plist"), plist).unwrap();
            tools.run("codesign", &["--force", "--sign", "-"].map(OsStr::new).into_iter().chain([app.as_os_str()]).collect::<Vec<_>>()).unwrap();
        };
        sign(&mac.app, RUNNING);
        let top = mac.folder.updates().with_file_name("the image");
        fs::create_dir(&top).unwrap();
        symlink("/Applications", top.join("Applications")).unwrap();
        sign(&top.join(NAME), NEWER);
        let dmg = mac.folder.updates().join("2.3.0-tangle.dmg");
        let create = ["create", "-volname", "Tangle Browser", "-fs", "HFS+", "-srcfolder"].map(OsStr::new);
        tools.run("hdiutil", &create.into_iter().chain([top.as_os_str(), dmg.as_os_str()]).collect::<Vec<_>>()).unwrap();

        let ready = prepare(&dmg, &mac.folder.updates(), &mac.app, "2.3.0", &tools).unwrap();
        assert_eq!(mac.folder.names(), ["2.3.0-tangle.dmg.app"]);
        let install = mac.install();
        let installed = Installed::new(&install, RUNNING);
        assert_eq!(installed.version(), Ok(RUNNING));
        installed.replace(&ready, Some(&mac.old()), Some(&release("2.3.0"))).unwrap();
        assert_eq!(installed.version(), Ok(NEWER));
        assert_eq!(mac.beside(), [&hidden(), NAME]);
        // What was cloned is still what was signed.
        check(&mac.app, &mac.old(), &tools).unwrap();
        // And one by one, without clones.
        remove(&mac.app.with_file_name(hidden()));
        tools.run("ditto", &[mac.old().as_os_str(), mac.app.with_file_name("copy.app").as_os_str()]).unwrap();
        check(&mac.app.with_file_name("copy.app"), &mac.app, &tools).unwrap();
    }
}
