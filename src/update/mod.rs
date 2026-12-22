// Nothing calls this yet: the allow goes away once main.rs uses the module.
#![allow(dead_code)]

//! Looking for a newer version once a day, and having it ready for the next
//! launch without anybody waiting for it.
//!
//! One thread does everything that takes time. It shares a small state with the
//! window, which asks for it at every frame, so the lock is never held while
//! something is asked of a server, downloaded or checked. A check works on a
//! copy of the record, and only what a check decides is copied back.

pub mod fetch;
pub mod install;
pub mod manifest;
pub mod record;

use crate::store::now_secs;
use install::{Install, Stuck, Surroundings};
use manifest::{Refusal, Release, Version};
use record::{Record, Waiting};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

const RELEASES: &str = "https://github.com/lasagnapizza/tangle/releases";
/// How often the thread looks at the clock. The first look is this long after
/// the launch, which has better things to do with the line.
const WAKE: Duration = Duration::from_secs(60);
const DAY: u64 = 24 * 60 * 60;
/// How long an update waits for Tangle to be closed before anyone is asked to.
const PATIENCE: u64 = 2 * DAY;
/// No check having worked for this long is worth a note.
const STALE: u64 = 30 * DAY;

/// Where things stand, for Settings to say.
#[derive(Clone, PartialEq, Debug)]
pub enum Status {
    /// This copy is not updated by Tangle.
    ByHand,
    Off,
    /// Not in this session.
    NotYet,
    Newest,
    /// How much of it has arrived, in percent.
    Getting(Version, u8),
    Ready(Version),
    Stuck(Version, Stuck),
    /// Tried too often.
    GaveUp(Version),
    /// The last check did not work and nothing is waiting. `last_ok` is when one
    /// did, 0 if none ever has.
    Failed { last_ok: u64 },
}

/// Something worth interrupting for.
#[derive(Clone, PartialEq, Debug)]
pub enum Note {
    Updated(Version),
    Restart(Version),
    Stuck(Version, Stuck),
    Stale,
}

/// Empty in a copy that is updated by hand.
static UPDATER: OnceLock<Updater> = OnceLock::new();

/// Starts looking for updates, if this copy can do anything with one. Only one
/// Tangle to a data folder may call this: two would write over each other.
pub fn start(ctx: egui::Context, enabled: bool) {
    let install = install::which(&Surroundings::now());
    let keys = manifest::keys();
    if install == Install::ByHand || keys.is_empty() || UPDATER.get().is_some() {
        return;
    }
    let repaint = Box::new(move || ctx.request_repaint());
    let updater = Updater::new(record::dir(), install, Version::running(), enabled, now_secs(), repaint);
    let updater = UPDATER.get_or_init(|| updater);
    // For testing: a server of one's own, asked without waiting a day.
    let base = std::env::var("TANGLE_UPDATE_URL").ok().filter(|base| !base.is_empty());
    let thread = std::thread::Builder::new().name("update".into()).spawn(move || updater.run(base, keys));
    if let Err(error) = thread {
        updater.log(&format!("could not start looking for updates: {error}"));
    }
}

pub fn status() -> Status {
    UPDATER.get().map_or(Status::ByHand, Updater::status)
}

/// Off ends a download and deletes what was downloaded. On checks within a
/// minute.
pub fn set_enabled(on: bool) {
    if let Some(updater) = UPDATER.get() {
        updater.set_enabled(on, now_secs());
    }
}

/// What to tell the person now, if anything. It counts as told.
pub fn note(now: u64) -> Option<Note> {
    UPDATER.get()?.note(now)
}

/// The running version has drawn a frame, which proves that it works.
pub fn first_frame() {
    if let Some(updater) = UPDATER.get() {
        updater.first_frame();
    }
}

/// Tangle is closing. From here on the thread leaves the record and the files
/// alone, so that they can be used for a switch.
pub fn stop() {
    if let Some(updater) = UPDATER.get() {
        updater.stop();
    }
}

/// Where releases come from, so that a test can say what is there.
trait Source {
    /// The newest release, its signature checked.
    fn latest(&self) -> Result<Release, String>;
    /// Downloads it and makes it ready to be switched to.
    fn fetch(&self, release: &Release) -> Result<PathBuf, String>;
}

/// The releases on GitHub, or on a server laid out like it.
struct Releases<'a> {
    base: &'a str,
    keys: Vec<&'a str>,
    updater: &'a Updater,
    generation: u64,
}

impl Source for Releases<'_> {
    fn latest(&self) -> Result<Release, String> {
        let list = format!("{}/latest/download/update.json", self.base);
        let json = fetch::text(&list)?;
        let signature = fetch::text(&format!("{list}.minisig"))?;
        manifest::read(json.as_bytes(), &signature, &self.keys, manifest::system()).map_err(|refusal| {
            let why = match refusal {
                Refusal::Signature => "the list is not signed by a known key",
                Refusal::Unreadable => "the list makes no sense",
                Refusal::NotForThisSystem => "the release has nothing for this system",
            };
            why.into()
        })
    }

    fn fetch(&self, release: &Release) -> Result<PathBuf, String> {
        // By version and not `latest`, which can move on in the meantime.
        let url = format!("{}/download/v{}/{}", self.base, release.version, release.name);
        let progress = |bytes| self.updater.progress(self.generation, release, bytes);
        let go_on = || self.updater.listens_to(self.generation);
        prepare(fetch::file(&url, release, &self.updater.dir, &progress, &go_on)?)
    }
}

/// Turns a downloaded file into what gets switched to.
fn prepare(file: PathBuf) -> Result<PathBuf, String> {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("could not make it a program: {e}"))?;
    }
    Ok(file)
}

/// A source as one check of the updater uses it: every answer is logged, and a
/// download is on record before it starts.
struct Watched<'a> {
    updater: &'a Updater,
    source: &'a dyn Source,
    generation: u64,
}

impl Source for Watched<'_> {
    fn latest(&self) -> Result<Release, String> {
        let latest = self.source.latest();
        self.updater.log(&match &latest {
            Ok(release) => format!("checked: the newest version is {}", release.version),
            Err(why) => format!("could not check: {why}"),
        });
        latest
    }

    fn fetch(&self, release: &Release) -> Result<PathBuf, String> {
        self.updater.getting(self.generation, release)?;
        self.updater.log(&format!("getting {}", release.version));
        let file = self.source.fetch(release);
        self.updater.log(&match &file {
            Ok(_) => format!("downloaded {}", release.version),
            Err(why) => format!("could not get {}: {why}", release.version),
        });
        file
    }
}

/// What the thread and the window share.
struct State {
    record: Record,
    status: Status,
    /// The version that was just updated to, until the person has been told.
    updated: Option<Version>,
    enabled: bool,
    closing: bool,
    /// Goes up when what has been downloaded is let go of. A check that began
    /// under another number no longer counts.
    generation: u64,
}

impl State {
    /// Lets go of everything downloaded, and of a check that is under way.
    fn forget(&mut self) {
        self.generation += 1;
        self.record.waiting = None;
        self.record.partial = false;
    }
}

struct Updater {
    /// Holds the record, the log and the downloads.
    dir: PathBuf,
    install: Install,
    running: Version,
    state: Mutex<State>,
    repaint: Box<dyn Fn() + Send + Sync>,
}

impl Updater {
    fn new(
        dir: PathBuf,
        install: Install,
        running: Version,
        enabled: bool,
        now: u64,
        repaint: Box<dyn Fn() + Send + Sync>,
    ) -> Updater {
        let mut record = Record::load(&dir);
        let first_run = record.watching_since == 0;
        if first_run {
            record.watching_since = now;
        }
        let status = if enabled { before_a_check(&record, running) } else { Status::Off };
        let state = State { record, status, updated: None, enabled, closing: false, generation: 0 };
        let updater = Updater { dir, install, running, state: Mutex::new(state), repaint };
        if first_run {
            updater.save(&updater.lock().record);
        }
        updater
    }

    /// A panic in the thread must not become one in the window.
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn log(&self, line: &str) {
        record::log_in(&self.dir, line);
    }

    /// Whether it worked. Files the record on disk may still name must not be
    /// deleted when it did not.
    fn save(&self, record: &Record) -> bool {
        let saved = record.save(&self.dir);
        if let Err(error) = &saved {
            self.log(&format!("could not save the record: {error}"));
        }
        saved.is_ok()
    }

    /// The thread. It ends with the process.
    fn run(&self, base: Option<String>, keys: Vec<&str>) {
        let testing = base.is_some();
        let base = base.as_deref().unwrap_or(RELEASES).trim_end_matches('/');
        let mut wait = if testing { Duration::from_secs(1) } else { WAKE };
        loop {
            std::thread::sleep(wait);
            wait = WAKE;
            let generation = if testing { self.listening() } else { self.due(now_secs()) };
            if let Some(generation) = generation {
                let source = Releases { base, keys: keys.clone(), updater: self, generation };
                self.turn_or_log(generation, &source, &now_secs);
            }
        }
    }

    /// The generation a check would belong to, if one may be made.
    fn listening(&self) -> Option<u64> {
        let state = self.lock();
        (state.enabled && !state.closing).then_some(state.generation)
    }

    /// The same, if it is time for one.
    fn due(&self, now: u64) -> Option<u64> {
        self.listening().filter(|_| self.lock().record.due(now))
    }

    fn listens_to(&self, generation: u64) -> bool {
        self.lock().generation == generation
    }

    /// `turn`, with a panic in it taken for a check that failed. Otherwise the
    /// thread would be gone, and Settings would say "Getting 2.3.0, 40%" for good.
    fn turn_or_log(&self, generation: u64, source: &dyn Source, clock: &dyn Fn() -> u64) {
        // Safe to go on after: the lock is recovered, and a check works on a copy.
        let turned = catch_unwind(AssertUnwindSafe(|| self.turn(generation, source, clock)));
        let Err(panic) = turned else { return };
        let why = panic.downcast_ref::<String>().map(String::as_str).or(panic.downcast_ref::<&str>().copied());
        self.log(&format!("a check broke off: {}", why.unwrap_or("no reason given")));

        let mut state = self.lock();
        if state.generation != generation {
            return;
        }
        // Or it would be due again in a minute, and break off again.
        state.record.last_try = clock();
        self.save(&state.record);
        let status = after_a_failure(&state.record, self.running);
        drop(state);
        self.show(generation, status);
    }

    /// One check, with everything that follows from it.
    fn turn(&self, generation: u64, source: &dyn Source, clock: &dyn Fn() -> u64) {
        let before = {
            let state = self.lock();
            if state.generation != generation {
                return;
            }
            state.record.clone()
        };
        let mut after = before.clone();
        let watched = Watched { updater: self, source, generation };
        let status = check(&mut after, &self.install, self.running, clock(), &watched);
        let worked = !matches!(status, Status::Failed { .. });
        // A download can take hours, and every wait starts when it ends.
        let ended = clock();
        after.last_try = ended;
        if worked {
            after.last_ok = ended;
        }
        if let Some(waiting) = &mut after.waiting
            && before.waiting.as_ref() != Some(waiting)
        {
            waiting.since = ended;
        }
        match &status {
            Status::Stuck(version, why) => self.log(&format!("{version} is out, this copy can't be replaced: {why:?}")),
            Status::GaveUp(version) => self.log(&format!("{version} is out, and failed too often to try again")),
            _ => {}
        }

        let mut state = self.lock();
        if state.generation != generation {
            let closing = state.closing;
            drop(state);
            // On closing, what has arrived is kept for the next launch to go on
            // with. Otherwise it came too late to be deleted with the rest.
            if !closing {
                remove_parts(&self.dir);
                if let Some(fetched) = after.waiting.filter(|waiting| before.waiting.as_ref() != Some(waiting)) {
                    remove(&fetched.file);
                }
            }
            return;
        }
        merge(&mut state.record, &before, &after, worked);
        let saved = self.save(&state.record);
        // What can still be switched to matters more than what went wrong.
        let status = if worked { status } else { after_a_failure(&state.record, self.running) };
        drop(state);
        self.show(generation, status);

        if !saved {
            return;
        }
        if let Some(old) = before.waiting
            && after.waiting.is_none_or(|waiting| waiting.file != old.file)
        {
            remove(&old.file);
        }
        if !after.partial {
            remove_parts(&self.dir);
        }
    }

    /// A download is about to start. On record first, so that one cut short by
    /// quitting is known to be unfinished, and so that a file it takes the place
    /// of is no longer named by anything.
    fn getting(&self, generation: u64, release: &Release) -> Result<(), String> {
        let version = release.version.parse().map_err(|()| "the version makes no sense")?;
        let mut state = self.lock();
        if state.generation != generation {
            return Err("stopped".into());
        }
        state.record.partial = true;
        let dropped = state.record.waiting.take_if(|waiting| !stays_until(waiting, release));
        if !self.save(&state.record) {
            return Err("the record could not be saved".into());
        }
        // At once: nothing knows of it any more if this check is cut short.
        if let Some(dropped) = dropped {
            remove(&dropped.file);
        }
        drop(state);
        self.show(generation, Status::Getting(version, 0));
        Ok(())
    }

    fn progress(&self, generation: u64, release: &Release, bytes: u64) {
        if let Ok(version) = release.version.parse() {
            let percent = (bytes as f64 / release.size as f64 * 100.0).min(100.0) as u8;
            self.show(generation, Status::Getting(version, percent));
        }
    }

    /// Called for every bit that arrives, so the window is only woken when there
    /// is something else to read in it.
    fn show(&self, generation: u64, status: Status) {
        let mut state = self.lock();
        if state.generation != generation || state.status == status {
            return;
        }
        state.status = status;
        drop(state);
        (self.repaint)();
    }

    fn status(&self) -> Status {
        self.lock().status.clone()
    }

    fn set_enabled(&self, on: bool, now: u64) {
        let mut state = self.lock();
        if state.enabled == on {
            return;
        }
        state.enabled = on;
        if on {
            state.record.last_try = 0;
            state.record.watching_since = now;
            state.status = before_a_check(&state.record, self.running);
            self.save(&state.record);
        } else {
            let waiting = state.record.waiting.take();
            state.forget();
            state.status = Status::Off;
            if self.save(&state.record) {
                remove_parts(&self.dir);
                if let Some(waiting) = waiting {
                    remove(&waiting.file);
                }
            }
        }
        drop(state);
        self.log(if on { "updates turned on" } else { "updates turned off" });
        (self.repaint)();
    }

    fn note(&self, now: u64) -> Option<Note> {
        let mut state = self.lock();
        if !state.enabled {
            return None;
        }
        if let Some(version) = state.updated.take() {
            return Some(Note::Updated(version));
        }

        let State { record, status, .. } = &mut *state;
        let note = if let Status::Stuck(version, why) = status
            && record.stuck_noted != version.to_string()
        {
            record.stuck_noted = version.to_string();
            Note::Stuck(*version, *why)
        } else if let Some(version) = restart_wanted(record, self.running, now) {
            record.last_note = now;
            Note::Restart(version)
        } else if !record.stale_noted
            && record.last_try.saturating_sub(record.last_ok.max(record.watching_since)) >= STALE
        {
            // Up to the last check that failed and not to now: a Tangle that was
            // closed for a month has not failed at anything.
            record.stale_noted = true;
            Note::Stale
        } else {
            return None;
        };
        self.save(record);
        Some(note)
    }

    fn first_frame(&self) {
        self.log(&format!("first frame of {}", self.running));
        let mut state = self.lock();
        let waiting = state.record.waiting.clone();
        let opened = state.record.opened(self.running);
        if opened.is_some() {
            state.updated = opened;
            if state.record.waiting.is_some() || state.record.partial {
                // Something newer still goes with the rest. Look again soon.
                state.record.last_try = 0;
            }
            state.forget();
            if state.enabled && matches!(state.status, Status::Getting(..) | Status::Ready(_)) {
                state.status = Status::NotYet;
            }
        }
        if !self.save(&state.record) {
            return;
        }
        // Still under the lock, so that no download can start in between.
        if opened.is_some() {
            clear(&self.dir);
        } else if let Some(waiting) = waiting
            && state.record.waiting.is_none()
        {
            remove(&waiting.file);
        }
    }

    fn stop(&self) {
        let mut state = self.lock();
        state.closing = true;
        state.generation += 1;
    }
}

/// Looks for a newer version and gets it. Only the record is changed: a file
/// that `waiting` no longer names is for the caller to delete, once the record
/// is saved.
fn check(record: &mut Record, install: &Install, running: Version, now: u64, source: &dyn Source) -> Status {
    let found = look(record, install, running, now, source);
    record.last_try = now;
    match found {
        Ok(status) => {
            record.last_ok = now;
            record.stale_noted = false;
            status
        }
        // The source has logged why.
        Err(_) => Status::Failed { last_ok: record.last_ok },
    }
}

/// The part of `check` that can fail.
fn look(
    record: &mut Record,
    install: &Install,
    running: Version,
    now: u64,
    source: &dyn Source,
) -> Result<Status, String> {
    let release = source.latest()?;
    let version: Version = release.version.parse().map_err(|()| "the version makes no sense")?;

    // Nothing to switch to in any of these, so nothing is kept waiting either.
    let nothing_to_get = if version <= running {
        // Older is an unpublished release, or somebody replaying an old list.
        Some(Status::Newest)
    } else if let Some(why) = install::stuck(install) {
        Some(Status::Stuck(version, why))
    } else if record.given_up(&release.version) {
        Some(Status::GaveUp(version))
    } else {
        None
    };
    if let Some(status) = nothing_to_get {
        record.waiting = None;
        record.partial = false;
        return Ok(status);
    }

    if record.waiting.as_ref().is_some_and(|waiting| waiting.release == release && waiting.file.exists()) {
        record.partial = false;
        return Ok(Status::Ready(version));
    }
    record.waiting.take_if(|waiting| !stays_until(waiting, &release));
    record.partial = true;
    let file = source.fetch(&release)?;
    record.partial = false;
    record.waiting = Some(Waiting { release, file, since: now });
    Ok(Status::Ready(version))
}

/// Whether what is waiting can still be switched to while `release` downloads.
/// Only an older version can: a newer one was unpublished, and the same one is
/// about to be replaced.
fn stays_until(waiting: &Waiting, release: &Release) -> bool {
    let version = |release: &Release| release.version.parse::<Version>().ok();
    version(&waiting.release) < version(release) && waiting.file.exists()
}

/// Copies what a check decided into the record the window has been using in the
/// meantime. `before` is the record the check started from.
fn merge(shared: &mut Record, before: &Record, after: &Record, worked: bool) {
    shared.last_try = after.last_try;
    shared.last_ok = after.last_ok;
    shared.waiting = after.waiting.clone();
    shared.partial = after.partial;
    if worked {
        shared.stale_noted = false;
    }
    for (version, tries) in &after.tries {
        let added = tries.saturating_sub(before.tries.get(version).copied().unwrap_or(0));
        if added > 0 {
            let shared = shared.tries.entry(version.clone()).or_default();
            *shared = shared.saturating_add(added);
        }
    }
}

/// The version waiting to be switched to. One the running version has caught up
/// with is left over from the switch to it.
fn waiting_version(record: &Record, running: Version) -> Option<Version> {
    record.waiting.as_ref()?.release.version.parse().ok().filter(|version| *version > running)
}

/// What there is to say about the version waiting, if one is.
fn waiting_status(record: &Record, running: Version) -> Option<Status> {
    let version = waiting_version(record, running)?;
    Some(if record.given_up(&version.to_string()) { Status::GaveUp(version) } else { Status::Ready(version) })
}

/// What there is to say before a check in this session.
fn before_a_check(record: &Record, running: Version) -> Status {
    waiting_status(record, running).unwrap_or(Status::NotYet)
}

fn after_a_failure(record: &Record, running: Version) -> Status {
    waiting_status(record, running).unwrap_or(Status::Failed { last_ok: record.last_ok })
}

/// The version to ask for a restart for, at most once a day.
fn restart_wanted(record: &Record, running: Version, now: u64) -> Option<Version> {
    let version = waiting_version(record, running)?;
    let waited = now.saturating_sub(record.waiting.as_ref()?.since) >= PATIENCE;
    // A note from the future is a clock that was moved.
    let quiet = record.last_note <= now && now - record.last_note < DAY;
    (waited && !quiet && !record.given_up(&version.to_string())).then_some(version)
}

/// Deletes a file, or a Mac app, which is a folder. One that can't be deleted
/// takes up room and does no other harm.
fn remove(path: &Path) {
    let _ = if path.is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) };
}

fn remove_parts(dir: &Path) {
    remove_where(dir, |path| path.extension().is_some_and(|e| e == "part"));
}

/// Empties the folder but for what is kept between updates.
fn clear(dir: &Path) {
    remove_where(dir, |path| !path.ends_with("record.json") && !path.ends_with("log.txt"));
}

fn remove_where(dir: &Path, unwanted: impl Fn(&Path) -> bool) {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    entries.map(|entry| entry.path()).filter(|path| unwanted(path)).for_each(|path| remove(&path));
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::record::Attempt;
    use std::cell::{Cell, RefCell};
    use std::io::{BufRead, BufReader, Write};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const HOUR: u64 = 3600;
    const DAY: u64 = 24 * HOUR;
    const NOW: u64 = 1_800_000_000;
    const RUNNING: Version = Version(2, 2, 0);
    const NEWER: Version = Version(2, 3, 0);

    /// `updates/` of one test, next to the folder its AppImage would be in.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let path = std::env::temp_dir().join(format!("tangle-update-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(path.join("updates")).unwrap();
            Folder(path)
        }

        fn updates(&self) -> PathBuf {
            self.0.join("updates")
        }

        fn install(&self) -> Install {
            Install::AppImage(self.0.join("Tangle.AppImage"))
        }

        fn updater(&self) -> Updater {
            Updater::new(self.updates(), self.install(), RUNNING, true, NOW, Box::new(|| {}))
        }

        /// Puts a file in `updates/`, as a finished download would.
        fn put(&self, name: &str) -> PathBuf {
            let path = self.updates().join(name);
            std::fs::write(&path, "x").unwrap();
            path
        }

        /// `version` downloaded an hour ago.
        fn waiting(&self, version: &str) -> Waiting {
            Waiting { release: release(version), file: self.put(version), since: NOW - HOUR }
        }

        /// An updater that finds `version` downloaded.
        fn holding(&self, version: &str) -> Updater {
            let record = Record { waiting: Some(self.waiting(version)), last_ok: NOW - HOUR, ..Record::default() };
            record.save(&self.updates()).unwrap();
            self.updater()
        }

        fn saved(&self) -> Record {
            Record::load(&self.updates())
        }

        fn names(&self) -> Vec<String> {
            let entries = std::fs::read_dir(self.updates()).unwrap();
            let mut names: Vec<String> = entries.map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            names.sort();
            names
        }

        fn log(&self) -> String {
            std::fs::read_to_string(self.updates().join("log.txt")).unwrap_or_default()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn release(version: &str) -> Release {
        Release { version: version.into(), name: "app".into(), size: 200, sha256: "0".repeat(64) }
    }

    type Fetch<'a> = Box<dyn Fn(&Release) -> Result<PathBuf, String> + 'a>;

    /// Answers with what a test says, and counts the downloads.
    struct Fake<'a> {
        latest: Result<Release, String>,
        fetch: Fetch<'a>,
        fetched: Cell<u32>,
    }

    impl<'a> Fake<'a> {
        fn new(version: &str, fetch: impl Fn(&Release) -> Result<PathBuf, String> + 'a) -> Self {
            Fake { latest: Ok(release(version)), fetch: Box::new(fetch), fetched: Cell::new(0) }
        }

        /// A release whose download works.
        fn good(folder: &'a Folder, version: &str) -> Self {
            Fake::new(version, |release| Ok(folder.put(&release.version)))
        }

        fn unreachable() -> Self {
            Fake { latest: Err("a login page".into()), ..Fake::new("2.3.0", |_| panic!("nothing to fetch")) }
        }
    }

    impl Source for Fake<'_> {
        fn latest(&self) -> Result<Release, String> {
            self.latest.clone()
        }

        fn fetch(&self, release: &Release) -> Result<PathBuf, String> {
            self.fetched.set(self.fetched.get() + 1);
            (self.fetch)(release)
        }
    }

    fn turn(updater: &Updater, source: &dyn Source) {
        let generation = updater.lock().generation;
        updater.turn(generation, source, &|| NOW);
    }

    // One check on its own.

    #[test]
    fn nothing_newer() {
        let folder = Folder::new("nothing-newer");
        for version in ["2.2.0", "2.1.9"] {
            let source = Fake::good(&folder, version);
            let mut record = Record { stale_noted: true, ..Record::default() };
            assert_eq!(check(&mut record, &folder.install(), RUNNING, NOW, &source), Status::Newest);
            assert_eq!((record.last_ok, record.last_try, record.stale_noted), (NOW, NOW, false));
            assert_eq!(record.waiting, None);
            assert_eq!(source.fetched.get(), 0);
        }
    }

    #[test]
    fn a_newer_one_is_fetched_and_waits() {
        let folder = Folder::new("fetched");
        let mut record = Record::default();
        let status = check(&mut record, &folder.install(), RUNNING, NOW, &Fake::good(&folder, "2.3.0"));
        assert_eq!(status, Status::Ready(NEWER));
        let file = folder.updates().join("2.3.0");
        assert_eq!(record.waiting, Some(Waiting { release: release("2.3.0"), file, since: NOW }));
        assert_eq!((record.last_ok, record.partial), (NOW, false));
    }

    #[test]
    fn a_login_page_is_not_an_update() {
        let folder = Folder::new("login-page");
        let waiting = folder.waiting("2.3.0");
        let mut record = Record { last_ok: 5, waiting: Some(waiting.clone()), ..Record::default() };
        let status = check(&mut record, &folder.install(), RUNNING, NOW, &Fake::unreachable());
        assert_eq!(status, Status::Failed { last_ok: 5 });
        assert_eq!((record.last_ok, record.last_try), (5, NOW));
        assert_eq!(record.waiting, Some(waiting));
    }

    #[test]
    fn a_copy_that_cannot_be_replaced() {
        let folder = Folder::new("stuck");
        let source = Fake::good(&folder, "2.3.0");
        let install = Install::AppImage(folder.0.join("not-there/Tangle.AppImage"));
        let mut record = Record::default();
        let status = check(&mut record, &install, RUNNING, NOW, &source);
        assert_eq!(status, Status::Stuck(NEWER, Stuck::ReadOnly));
        assert_eq!(source.fetched.get(), 0);
    }

    #[test]
    fn given_up_is_not_fetched_again() {
        let folder = Folder::new("given-up");
        let source = Fake::good(&folder, "2.3.0");
        let mut record = Record { waiting: Some(folder.waiting("2.3.0")), ..Record::default() };
        record.tries.insert("2.3.0".into(), 3);
        assert_eq!(check(&mut record, &folder.install(), RUNNING, NOW, &source), Status::GaveUp(NEWER));
        assert_eq!(source.fetched.get(), 0);
        // It will never be switched to, so nobody is to be asked to restart.
        assert_eq!(record.waiting, None);
    }

    #[test]
    fn one_already_waiting_is_not_fetched_again() {
        let folder = Folder::new("already-waiting");
        let source = Fake::good(&folder, "2.3.0");
        let waiting = folder.waiting("2.3.0");
        let mut record = Record { waiting: Some(waiting.clone()), ..Record::default() };
        assert_eq!(check(&mut record, &folder.install(), RUNNING, NOW, &source), Status::Ready(NEWER));
        assert_eq!(source.fetched.get(), 0);
        assert_eq!(record.waiting, Some(waiting.clone()));

        // The same version with another file in it is another release.
        let source = Fake { latest: Ok(Release { size: 300, ..release("2.3.0") }), ..Fake::good(&folder, "2.3.0") };
        assert_eq!(check(&mut record, &folder.install(), RUNNING, NOW, &source), Status::Ready(NEWER));
        assert_eq!(source.fetched.get(), 1);
        assert_eq!(record.waiting.unwrap().release.size, 300);
    }

    #[test]
    fn a_missing_waiting_file_is_fetched_again() {
        let folder = Folder::new("missing-file");
        let updater = folder.holding("2.3.0");
        std::fs::remove_file(folder.updates().join("2.3.0")).unwrap();
        // While it downloads there is nothing to switch to.
        let source = Fake::new("2.3.0", |release| {
            assert_eq!(folder.saved().waiting, None);
            Ok(folder.put(&release.version))
        });
        turn(&updater, &source);
        assert_eq!(source.fetched.get(), 1);
        assert_eq!(updater.status(), Status::Ready(NEWER));
        assert_eq!(folder.saved().waiting.unwrap().since, NOW);
        assert_eq!(folder.names(), ["2.3.0", "log.txt", "record.json"]);
    }

    // Checks as the thread makes them.

    #[test]
    fn a_newer_one_replaces_the_one_waiting() {
        let folder = Folder::new("replaces");
        let updater = folder.holding("2.3.0");
        let source = Fake::new("2.4.0", |release| {
            // Quitting now still has the older one to switch to.
            assert_eq!(updater.status(), Status::Getting(Version(2, 4, 0), 0));
            assert_eq!(folder.saved().waiting.unwrap().release.version, "2.3.0");
            assert!(folder.updates().join("2.3.0").exists());
            Ok(folder.put(&release.version))
        });
        turn(&updater, &source);
        assert_eq!(updater.status(), Status::Ready(Version(2, 4, 0)));
        assert_eq!(folder.saved().waiting.unwrap().release.version, "2.4.0");
        assert_eq!(folder.names(), ["2.4.0", "log.txt", "record.json"]);
    }

    #[test]
    fn a_failed_download_keeps_the_one_waiting() {
        let folder = Folder::new("keeps");
        let updater = folder.holding("2.3.0");
        turn(&updater, &Fake::new("2.4.0", |_| Err("cut off".into())));
        // It can still be switched to, which matters more than what failed.
        assert_eq!(updater.status(), Status::Ready(NEWER));
        assert_eq!(folder.saved().last_ok, NOW - HOUR);
        assert_eq!(folder.saved().waiting.unwrap().release.version, "2.3.0");
        assert!(folder.updates().join("2.3.0").exists());
        assert!(folder.log().contains("cut off"), "{}", folder.log());
    }

    #[test]
    fn a_failed_check_does_not_hide_the_one_waiting() {
        let folder = Folder::new("not-hidden");
        let updater = folder.holding("2.3.0");
        updater.lock().record.stale_noted = true;
        turn(&updater, &Fake::unreachable());
        assert_eq!(updater.status(), Status::Ready(NEWER));
        let saved = folder.saved();
        assert_eq!((saved.last_ok, saved.last_try, saved.stale_noted), (NOW - HOUR, NOW, true));

        updater.lock().record.waiting = None;
        turn(&updater, &Fake::unreachable());
        assert_eq!(updater.status(), Status::Failed { last_ok: NOW - HOUR });
    }

    #[test]
    fn turning_off_leaves_nothing_of_a_dropped_one() {
        let folder = Folder::new("dropped-then-off");
        let updater = folder.holding("2.4.0");
        turn(&updater, &Fake::new("2.3.0", |_| {
            assert!(!folder.updates().join("2.4.0").exists());
            updater.set_enabled(false, NOW);
            Err("stopped".into())
        }));
        assert_eq!(folder.names(), ["log.txt", "record.json"]);
    }

    #[test]
    fn times_count_from_the_end_of_a_check() {
        let folder = Folder::new("times");
        let updater = folder.updater();
        let clock = Cell::new(NOW);
        updater.turn(0, &Fake::good(&folder, "2.3.0"), &|| clock.replace(NOW + 2 * HOUR));
        let end = NOW + 2 * HOUR;
        let saved = folder.saved();
        assert_eq!((saved.last_ok, saved.last_try, saved.waiting.unwrap().since), (end, end, end));

        // One that was waiting already has been waiting since then.
        turn(&updater, &Fake::good(&folder, "2.3.0"));
        assert_eq!(folder.saved().waiting.unwrap().since, end);
    }

    #[test]
    fn a_check_that_panics_is_a_failed_one() {
        let folder = Folder::new("panicking-check");
        let updater = folder.updater();
        let source = Fake::new("2.3.0", |release| {
            updater.progress(0, release, 80);
            panic!("on purpose");
        });
        updater.turn_or_log(0, &source, &|| NOW);
        assert_eq!(updater.status(), Status::Failed { last_ok: 0 });
        assert!(folder.log().contains("on purpose"), "{}", folder.log());
        // Not again in a minute.
        assert_eq!(folder.saved().last_try, NOW);
        assert_eq!(updater.due(NOW + 60), None);

        // The next one works as if nothing had happened.
        updater.turn_or_log(0, &Fake::good(&folder, "2.3.0"), &|| NOW);
        assert_eq!(updater.status(), Status::Ready(NEWER));
        updater.turn_or_log(0, &Fake::new("2.4.0", |_| panic!("on purpose")), &|| NOW);
        assert_eq!(updater.status(), Status::Ready(NEWER));
    }

    #[test]
    fn unpublished_means_dropped() {
        let folder = Folder::new("unpublished");
        let updater = folder.holding("2.3.0");
        // Half of something is of no use either once nothing is newer.
        folder.put("2.3.1-app.part");
        turn(&updater, &Fake::good(&folder, "2.2.0"));
        assert_eq!(updater.status(), Status::Newest);
        assert_eq!(folder.saved().waiting, None);
        assert_eq!(folder.names(), ["log.txt", "record.json"]);
    }

    #[test]
    fn an_unpublished_one_does_not_wait_for_the_one_before_it() {
        let folder = Folder::new("back-one");
        let updater = folder.holding("2.4.0");
        turn(&updater, &Fake::new("2.3.0", |_| {
            assert_eq!(folder.saved().waiting, None);
            Err("cut off".into())
        }));
        assert_eq!(folder.saved().waiting, None);
        assert!(!folder.updates().join("2.4.0").exists());
    }

    #[test]
    fn a_file_the_saved_record_names_is_not_deleted() {
        let folder = Folder::new("unsaved");
        let updater = folder.holding("2.3.0");
        // Nothing can be renamed over a folder, so saving fails from here on.
        let record = folder.updates().join("record.json");
        std::fs::remove_file(&record).unwrap();
        std::fs::create_dir(&record).unwrap();

        turn(&updater, &Fake::good(&folder, "2.2.0"));
        assert!(folder.updates().join("2.3.0").exists());
        updater.set_enabled(false, NOW);
        assert!(folder.updates().join("2.3.0").exists());
        assert!(folder.log().contains("could not save"), "{}", folder.log());
    }

    #[test]
    fn a_download_is_remembered_before_it_starts() {
        let folder = Folder::new("partial");
        let updater = folder.updater();
        let source = Fake::new("2.3.0", |_| {
            let saved = folder.saved();
            assert_eq!((saved.partial, saved.last_try), (true, 0));
            Err("cut off".into())
        });
        // It took two hours to fail, and the hour counts from there.
        let clock = Cell::new(NOW);
        let generation = updater.lock().generation;
        updater.turn(generation, &source, &|| clock.replace(NOW + 2 * HOUR));

        let saved = folder.saved();
        assert_eq!((saved.partial, saved.last_try), (true, NOW + 2 * HOUR));
        assert_eq!(updater.due(NOW + 2 * HOUR + 60), None);
        assert!(updater.due(NOW + 3 * HOUR).is_some());

        turn(&updater, &Fake::good(&folder, "2.3.0"));
        assert!(!folder.saved().partial);
        assert_eq!(updater.due(NOW + HOUR), None);
    }

    #[test]
    fn a_window_change_during_a_check_survives() {
        let folder = Folder::new("window-change");
        let updater = folder.holding("2.3.0");
        updater.lock().record.last_ok = NOW - 31 * DAY;
        updater.lock().record.watching_since = 0;
        updater.lock().record.last_try = NOW - HOUR;
        let source = Fake::new("2.4.0", |_| {
            // Not held while the outside is asked, or the window would stop.
            let mut state = updater.state.try_lock().expect("the lock is free");
            state.record.last_note = 7;
            state.record.stuck_noted = "2.3.9".into();
            state.record.tries.insert("2.3.0".into(), 2);
            state.record.attempt = Some(Attempt { version: "2.3.0".into(), old: None, starts: 1 });
            drop(state);
            assert_eq!(updater.note(NOW), Some(Note::Stale));
            Err("cut off".into())
        });
        turn(&updater, &source);
        let saved = folder.saved();
        assert_eq!((saved.last_note, saved.stuck_noted.as_str(), saved.stale_noted), (7, "2.3.9", true));
        assert_eq!(saved.tries.get("2.3.0"), Some(&2));
        assert_eq!(saved.attempt.unwrap().starts, 1);
        assert_eq!(saved.last_try, NOW);
    }

    #[test]
    fn tries_of_a_check_are_added_to_the_windows() {
        let mut before = Record::default();
        before.tries.insert("2.3.0".into(), 1);
        let (mut shared, mut after) = (before.clone(), before.clone());
        shared.tries.insert("2.3.0".into(), 2);
        shared.tries.insert("2.4.0".into(), 1);
        after.tries.insert("2.3.0".into(), 2);
        after.tries.insert("2.5.0".into(), 1);
        merge(&mut shared, &before, &after, true);
        let tries: Vec<_> = shared.tries.iter().map(|(version, n)| (version.as_str(), *n)).collect();
        assert_eq!(tries, [("2.3.0", 3), ("2.4.0", 1), ("2.5.0", 1)]);
    }

    #[test]
    fn nothing_is_kept_after_turning_off() {
        let folder = Folder::new("turned-off");
        // Turned back on at once, too: the check from before still doesn't count.
        for back_on in [false, true] {
            let updater = folder.holding("2.3.0");
            let source = Fake::new("2.4.0", |release| {
                let generation = updater.lock().generation;
                assert!(updater.listens_to(generation));
                folder.put("2.4.0-app.part");
                updater.set_enabled(false, NOW);
                assert_eq!(updater.status(), Status::Off);
                assert_eq!(folder.names(), ["log.txt", "record.json"]);
                assert!(!updater.listens_to(generation));
                if back_on {
                    updater.set_enabled(true, NOW);
                }
                folder.put("2.4.0-app.part");
                Ok(folder.put(&release.version))
            });
            turn(&updater, &source);
            assert_eq!(updater.status(), if back_on { Status::NotYet } else { Status::Off });
            let saved = folder.saved();
            assert_eq!((saved.waiting, saved.partial), (None, false));
            assert_eq!(folder.names(), ["log.txt", "record.json"]);
            assert_eq!(updater.due(NOW).is_some(), back_on);

            // Nor is a check begun that was due before it.
            let late = Fake::new("2.4.0", |_| panic!("nothing to fetch"));
            updater.turn(0, &late, &|| NOW);
            assert_eq!(folder.saved().last_ok, NOW - HOUR);
        }
    }

    #[test]
    fn off_makes_no_requests() {
        let folder = Folder::new("off");
        let updater = Updater::new(folder.updates(), folder.install(), RUNNING, false, NOW, Box::new(|| {}));
        assert_eq!(updater.status(), Status::Off);
        assert_eq!(updater.due(NOW), None);
        updater.set_enabled(true, NOW);
        assert_eq!(updater.status(), Status::NotYet);
        assert!(updater.due(NOW).is_some());
    }

    #[test]
    fn closing_drops_the_check_and_keeps_the_part() {
        let folder = Folder::new("closing");
        let updater = folder.holding("2.3.0");
        let source = Fake::new("2.4.0", |_| {
            folder.put("2.4.0-app.part");
            let generation = updater.lock().generation;
            updater.stop();
            assert!(!updater.listens_to(generation));
            Err("stopped".into())
        });
        turn(&updater, &source);
        let saved = folder.saved();
        // No `last_try`, so the next launch goes on with it.
        assert_eq!((saved.partial, saved.last_try), (true, 0));
        assert_eq!(saved.waiting.unwrap().release.version, "2.3.0");
        assert_eq!(folder.names(), ["2.3.0", "2.4.0-app.part", "log.txt", "record.json"]);
        assert_eq!(updater.due(NOW), None);
    }

    #[test]
    fn repaints_only_for_something_new_to_show() {
        let folder = Folder::new("repaints");
        let count = Arc::new(AtomicUsize::new(0));
        let counter = count.clone();
        let repaint = Box::new(move || {
            counter.fetch_add(1, Ordering::Relaxed);
        });
        let updater = Updater::new(folder.updates(), folder.install(), RUNNING, true, NOW, repaint);
        let shown = RefCell::new(Vec::new());
        let source = Fake::new("2.3.0", |release| {
            let generation = updater.lock().generation;
            for bytes in [0, 1, 80, 81, 200] {
                updater.progress(generation, release, bytes);
                shown.borrow_mut().push(updater.status());
            }
            Ok(folder.put(&release.version))
        });
        turn(&updater, &source);
        assert_eq!(*shown.borrow(), [0, 0, 40, 40, 100].map(|percent| Status::Getting(NEWER, percent)));
        // 0, 40, 100 and ready.
        assert_eq!(count.load(Ordering::Relaxed), 4);
        turn(&updater, &Fake::good(&folder, "2.3.0"));
        assert_eq!(count.load(Ordering::Relaxed), 4);
    }

    #[test]
    fn a_panic_does_not_reach_the_window() {
        let folder = Folder::new("panic");
        let updater = folder.updater();
        std::thread::scope(|scope| {
            let thread = scope.spawn(|| {
                let _state = updater.lock();
                panic!("on purpose");
            });
            assert!(thread.join().is_err());
        });
        assert_eq!(updater.status(), Status::NotYet);
    }

    // What the app is told.

    #[test]
    fn before_any_check() {
        let folder = Folder::new("before");
        assert_eq!(folder.updater().status(), Status::NotYet);
        // The month before a note counts from the first launch, which is not a
        // check that worked.
        assert_eq!((folder.saved().last_ok, folder.saved().watching_since), (0, NOW));
        turn(&folder.updater(), &Fake::unreachable());
        assert_eq!(folder.saved().last_ok, 0);
        assert_eq!(folder.holding("2.3.0").status(), Status::Ready(NEWER));
        // Left over from the switch to the running version.
        assert_eq!(folder.holding("2.2.0").status(), Status::NotYet);
    }

    #[test]
    fn a_copy_updated_by_hand_is_left_alone() {
        // The program running the tests is such a copy.
        start(egui::Context::default(), true);
        first_frame();
        set_enabled(false);
        stop();
        assert_eq!(status(), Status::ByHand);
        assert_eq!(note(NOW), None);
    }

    #[test]
    fn notes() {
        let folder = Folder::new("notes");
        let updater = folder.holding("2.3.0");
        let since = NOW - HOUR;
        assert_eq!(updater.note(since + 2 * DAY - 1), None);
        assert_eq!(updater.note(since + 2 * DAY), Some(Note::Restart(NEWER)));
        assert_eq!(updater.note(since + 3 * DAY - 1), None);
        // Remembered by the next session too.
        assert_eq!(folder.updater().note(since + 3 * DAY - 1), None);
        assert_eq!(updater.note(since + 3 * DAY), Some(Note::Restart(NEWER)));
        updater.lock().record.waiting = None;

        for version in [NEWER, Version(2, 4, 0)] {
            updater.lock().status = Status::Stuck(version, Stuck::ReadOnly);
            assert_eq!(updater.note(NOW), Some(Note::Stuck(version, Stuck::ReadOnly)));
            assert_eq!(updater.note(NOW), None);
            assert_eq!(folder.saved().stuck_noted, version.to_string());
        }

        let failed_after = |days: u64| {
            let mut state = updater.lock();
            state.record.last_try = NOW + days * DAY;
        };
        failed_after(29);
        assert_eq!(updater.note(NOW + 30 * DAY), None);
        failed_after(30);
        assert_eq!(updater.note(NOW + 30 * DAY), Some(Note::Stale));
        assert!(folder.saved().stale_noted);
        failed_after(60);
        assert_eq!(updater.note(NOW + 60 * DAY), None);
        turn(&updater, &Fake::good(&folder, "2.2.0"));
        failed_after(30);
        assert_eq!(updater.note(NOW + 90 * DAY), Some(Note::Stale));
    }

    #[test]
    fn not_opened_for_a_month_is_not_stale() {
        let folder = Folder::new("not-opened");
        let long_ago = NOW - 40 * DAY;
        let record = Record { last_ok: long_ago, last_try: long_ago, watching_since: long_ago, ..Record::default() };
        record.save(&folder.updates()).unwrap();
        let updater = folder.updater();
        assert_eq!(updater.note(NOW), None);
        turn(&updater, &Fake::unreachable());
        assert_eq!(updater.note(NOW), Some(Note::Stale));
    }

    #[test]
    fn stale_counts_from_the_first_run_when_nothing_ever_worked() {
        let folder = Folder::new("never-worked");
        let updater = folder.updater();
        for (days, note) in [(0, None), (29, None), (30, Some(Note::Stale))] {
            updater.turn(0, &Fake::unreachable(), &|| NOW + days * DAY);
            assert_eq!(updater.note(NOW + days * DAY), note, "{days}");
        }
    }

    #[test]
    fn off_for_a_month_is_not_stale() {
        let folder = Folder::new("off-for-a-month");
        let updater = folder.updater();
        turn(&updater, &Fake::good(&folder, "2.2.0"));
        updater.set_enabled(false, NOW);
        let back = NOW + 40 * DAY;
        updater.set_enabled(true, back);
        assert_eq!(folder.saved().watching_since, back);
        for (days, note) in [(0, None), (29, None), (30, Some(Note::Stale))] {
            let now = back + days * DAY;
            updater.turn(updater.listening().unwrap(), &Fake::unreachable(), &|| now);
            // The last time it worked stays what it was.
            assert_eq!(updater.status(), Status::Failed { last_ok: NOW });
            assert_eq!(updater.note(now), note, "{days}");
        }
    }

    #[test]
    fn notes_come_one_at_a_time_and_not_while_off() {
        let folder = Folder::new("order");
        let updater = folder.holding("2.3.0");
        {
            let mut state = updater.lock();
            state.updated = Some(RUNNING);
            state.status = Status::Stuck(Version(2, 4, 0), Stuck::ReadOnly);
            state.record.last_try = NOW + 40 * DAY;
            state.enabled = false;
        }
        let later = NOW + 40 * DAY;
        assert_eq!(updater.note(later), None);
        updater.lock().enabled = true;
        let shown: Vec<Note> = std::iter::from_fn(|| updater.note(later)).collect();
        let stuck = Note::Stuck(Version(2, 4, 0), Stuck::ReadOnly);
        assert_eq!(shown, [Note::Updated(RUNNING), stuck, Note::Restart(NEWER), Note::Stale]);
    }

    #[test]
    fn a_first_frame_after_an_update_clears_up() {
        let folder = Folder::new("clears-up");
        let mut record = Record { waiting: Some(folder.waiting("2.2.0")), last_ok: NOW, ..Record::default() };
        record.begin();
        (record.last_try, record.partial) = (NOW, true);
        record.save(&folder.updates()).unwrap();
        folder.put("old");
        folder.put("2.3.0-app.part");
        std::fs::create_dir_all(folder.updates().join("Tangle.app/Contents")).unwrap();
        let updater = folder.updater();

        updater.first_frame();
        assert_eq!(folder.names(), ["log.txt", "record.json"]);
        let saved = folder.saved();
        assert_eq!((saved.attempt, saved.waiting, saved.tries.len()), (None, None, 0));
        assert!(folder.log().contains("2.2.0"), "{}", folder.log());
        assert_eq!(updater.note(NOW), Some(Note::Updated(RUNNING)));
        assert_eq!(updater.note(NOW), None);
        // The half that went with the rest is asked for again, and not in a day.
        assert!(updater.due(NOW).is_some());
    }

    #[test]
    fn a_first_frame_that_clears_up_ends_a_check_under_way() {
        let folder = Folder::new("ends-check");
        let attempt = Attempt { version: "2.2.0".into(), old: None, starts: 1 };
        Record { attempt: Some(attempt), last_ok: NOW, ..Record::default() }.save(&folder.updates()).unwrap();
        let updater = folder.updater();
        turn(&updater, &Fake::new("2.3.0", |release| {
            updater.first_frame();
            Ok(folder.put(&release.version))
        }));
        assert_eq!(updater.status(), Status::NotYet);
        assert_eq!(folder.saved().waiting, None);
        assert_eq!(folder.names(), ["log.txt", "record.json"]);
        assert!(updater.due(NOW).is_some());
    }

    #[test]
    fn an_ordinary_first_frame_keeps_what_is_waiting() {
        let folder = Folder::new("ordinary");
        let updater = folder.holding("2.3.0");
        folder.put("2.4.0-app.part");
        updater.first_frame();
        assert_eq!(updater.status(), Status::Ready(NEWER));
        assert_eq!(folder.saved().waiting.unwrap().release.version, "2.3.0");
        assert_eq!(folder.names(), ["2.3.0", "2.4.0-app.part", "log.txt", "record.json"]);
        assert!(folder.log().contains("2.2.0"), "{}", folder.log());
        assert_eq!(updater.note(NOW), None);
    }

    // The real source, against a server on this machine.

    #[test]
    fn a_signed_release_is_found_and_fetched() {
        const BODY: &[u8] = b"the new program";
        const SHA: &str = "cb7fbcc757ef13dcbd37dbfbf0a4e0aface09c74da509a7169b18d9a25d97208";
        let pair = minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519).unwrap();
        let list = format!(
            r#"{{"version":"2.3.0","files":{{"{}":{{"name":"app","size":{},"sha256":"{SHA}"}}}}}}"#,
            manifest::system(),
            BODY.len()
        );
        let signature = minisign::sign(Some(&pair.pk), &pair.sk, list.as_bytes(), None, None).unwrap().into_string();

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut head = String::new();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                while !head.ends_with("\r\n\r\n") && reader.read_line(&mut head).unwrap() > 0 {}
                let (status, body) = match head.split(' ').nth(1).unwrap() {
                    "/latest/download/update.json" => ("200 OK", list.as_bytes()),
                    "/latest/download/update.json.minisig" => ("200 OK", signature.as_bytes()),
                    "/download/v2.3.0/app" => ("200 OK", BODY),
                    _ => ("404 Not Found", &b""[..]),
                };
                let _ = write!(stream, "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n", body.len());
                let _ = stream.write_all(body);
            }
        });

        let folder = Folder::new("real");
        let updater = folder.updater();
        let key = pair.pk.to_base64();
        let mut source = Releases { base: &base, keys: vec![], updater: &updater, generation: 0 };
        turn(&updater, &source);
        assert_eq!(updater.status(), Status::Failed { last_ok: 0 });

        source.keys = vec![&key];
        turn(&updater, &source);
        assert_eq!(updater.status(), Status::Ready(NEWER));
        let file = folder.saved().waiting.unwrap().file;
        assert_eq!(std::fs::read(&file).unwrap(), BODY);
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o755);
        }
    }
}
