//! Sharing: one record and one status between the window and the thread that
//! checks, and the files that belong to them.

use super::check::{RELEASES, Releases, Source, check, stays_until};
use super::fetch::Miss;
use super::install::{self, Install};
use super::manifest::{Release, Signed, Version};
use super::record::{self, Record};
use super::switch::{self, Program};
use super::{Note, Status, handover};
use crate::store::now_secs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How often the thread looks at the clock. The first look is this long after
/// the launch, which has better things to do with the line.
const WAKE: Duration = Duration::from_secs(60);
const DAY: u64 = 24 * 60 * 60;
/// How long an update waits for Tangle to be closed before anyone is asked to.
const PATIENCE: u64 = 2 * DAY;
/// No check having worked for this long is worth a note.
const STALE: u64 = 30 * DAY;

/// A source as one check of the updater uses it: every answer is logged, and a
/// download is on record before it starts.
struct Watched<'a> {
    updater: &'a Updater,
    source: &'a dyn Source,
    generation: u64,
}

impl Source for Watched<'_> {
    fn latest(&self) -> Result<(Release, Signed), String> {
        let latest = self.source.latest();
        self.updater.log(&match &latest {
            Ok((release, _)) => format!("checked: the newest version is {}", release.version),
            Err(why) => format!("could not check: {why}"),
        });
        latest
    }

    fn fetch(&self, release: &Release) -> Result<PathBuf, Miss> {
        self.updater.getting(self.generation, release)?;
        self.updater.log(&format!("getting {}", release.version));
        let file = self.source.fetch(release);
        self.updater.log(&match &file {
            Ok(_) => format!("downloaded {}", release.version),
            Err(why) => format!("could not get {}: {why}", release.version),
        });
        file
    }

    fn prepare(&self, release: &Release, file: PathBuf) -> Result<PathBuf, String> {
        let file = self.source.prepare(release, file);
        self.updater.log(&match &file {
            Ok(_) => format!("{} is ready", release.version),
            Err(why) => format!("{} does not run here: {why}", release.version),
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
    /// A check is being made by this process. It is neither one that worked nor
    /// one that failed yet.
    checking: bool,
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

pub(super) struct Updater {
    /// Holds the record, the log and the downloads.
    pub(super) dir: PathBuf,
    pub(super) install: Install,
    running: Version,
    state: Mutex<State>,
    /// Outside the lock, which `switch` holds for as long as it copies: a check
    /// has to hear at once that it is to stop.
    closing: AtomicBool,
    repaint: Box<dyn Fn() + Send + Sync>,
}

impl Updater {
    pub(super) fn new(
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
        let status = if enabled { before_a_check(&record, running, &install, now) } else { Status::Off };
        let state = State { record, status, updated: None, enabled, checking: false, generation: 0 };
        let updater = Updater { dir, install, running, state: Mutex::new(state), closing: AtomicBool::new(false), repaint };
        if first_run {
            updater.save(&updater.lock().record);
        }
        updater
    }

    /// A panic in the thread must not become one in the window.
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn log(&self, line: &str) {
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
    pub(super) fn run(&self, base: Option<String>, keys: Vec<&str>) {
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
        (state.enabled && !self.closing.load(Ordering::Relaxed)).then_some(state.generation)
    }

    /// The same, if it is time for one.
    fn due(&self, now: u64) -> Option<u64> {
        self.listening().filter(|_| self.lock().record.due(now))
    }

    pub(super) fn listens_to(&self, generation: u64) -> bool {
        !self.closing.load(Ordering::Relaxed) && self.lock().generation == generation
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
        state.checking = false;
        if state.generation != generation {
            return;
        }
        // Or it would be due again in a minute, and break off again.
        state.record.last_try = clock();
        state.record.under_way = false;
        self.save(&state.record);
        let status = self.after_a_failure(&state.record, clock());
        drop(state);
        self.show(generation, status);
    }

    /// One check, with everything that follows from it.
    pub(super) fn turn(&self, generation: u64, source: &dyn Source, clock: &dyn Fn() -> u64) {
        let before = {
            let mut state = self.lock();
            if state.generation != generation {
                return;
            }
            // On disk now, since whoever has Tangle open for a minute at a time
            // may never see one end.
            state.checking = true;
            let (now, record) = (clock(), &mut state.record);
            // Closed for a month, with nothing that failed before that: the month
            // without a check that worked begins here.
            if record.last_try <= record.last_ok && now.saturating_sub(record.last_ok.max(record.watching_since)) >= STALE {
                record.watching_since = now;
            }
            record.last_try = now;
            state.record.under_way = true;
            self.save(&state.record);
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

        // Nothing to go on with, so nothing to be back for in an hour.
        after.partial &= has_part(&self.dir);

        let mut state = self.lock();
        state.checking = false;
        if state.generation != generation {
            let closing = self.closing.load(Ordering::Relaxed);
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
        let status = match status {
            Status::Ready(version) if state.record.is_held(&self.install.program(), ended) => Status::Held(version),
            Status::Failed { .. } => self.after_a_failure(&state.record, ended),
            status => status,
        };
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
        state.record.newest = release.version.clone();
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

    pub(super) fn progress(&self, generation: u64, release: &Release, bytes: u64) {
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

    fn after_a_failure(&self, record: &Record, now: u64) -> Status {
        waiting_status(record, self.running, &self.install, now).unwrap_or(Status::Failed { last_ok: record.last_ok })
    }

    pub(super) fn status(&self) -> Status {
        self.lock().status.clone()
    }

    pub(super) fn set_enabled(&self, on: bool, now: u64) {
        let mut state = self.lock();
        if state.enabled == on {
            return;
        }
        state.enabled = on;
        if on {
            state.record.last_try = 0;
            state.record.watching_since = now;
            state.status = before_a_check(&state.record, self.running, &self.install, now);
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

    pub(super) fn note(&self, now: u64) -> Option<Note> {
        let mut state = self.lock();
        if !state.enabled {
            return None;
        }
        if let Some(version) = state.updated.take() {
            return Some(Note::Updated(version));
        }

        let State { record, status, checking, .. } = &mut *state;
        let note = if let Status::Stuck(version, why) = status
            && record.stuck_noted != version.to_string()
        {
            record.stuck_noted = version.to_string();
            Note::Stuck(*version, *why)
        } else if let Status::GaveUp(version) = status
            && record.gave_up_noted != version.to_string()
        {
            record.gave_up_noted = version.to_string();
            Note::GaveUp(*version)
        } else if let Some(version) = restart_wanted(record, self.running, now)
            && !record.is_held(&self.install.program(), now)
        {
            record.last_note = now;
            Note::Restart(version)
        } else if !(record.stale_noted || *checking)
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

    pub(super) fn first_frame(&self) {
        self.log(&format!("first frame of {}", self.running));
        let mut state = self.lock();
        let waiting = state.record.waiting.clone();
        let opened = state.record.opened(self.running, &self.install.program());
        if opened.is_some() {
            state.updated = opened;
            if state.record.waiting.is_some() || state.record.partial {
                // Something newer still goes with the rest. Look again soon.
                state.record.last_try = 0;
            }
            state.forget();
            if state.enabled && matches!(state.status, Status::Getting(..) | Status::Ready(_) | Status::Held(_)) {
                state.status = before_a_check(&state.record, self.running, &self.install, now_secs());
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

    pub(super) fn stop(&self) {
        // Under the lock, so that whoever hears of it finds the number changed
        // too, and doesn't take a check that was stopped for one that failed.
        let mut state = self.lock();
        self.closing.store(true, Ordering::Relaxed);
        state.generation += 1;
    }

    /// Puts what is waiting in the place of the running version, if anything is
    /// and may be. For the end of a session, after `stop`.
    pub(super) fn switch(&self, program: &dyn Program, now: u64) {
        let log = |line: &str| self.log(&format!("on quitting {}: {line}", self.running));
        let mut state = self.lock();
        let record = &mut state.record;
        let not_now = if waiting_version(record, self.running).is_none() {
            Some("nothing to switch to")
        } else if record.is_held(&self.install.program(), now) {
            Some("not switching, another copy has switched and was not opened since")
        } else if record.is_open(&self.install.program()) {
            // Another switch now would lose the way back from the last one.
            Some("not switching, the last switch is still open")
        } else if install::stuck(&self.install).is_some() {
            Some("not switching, this copy can't be replaced")
        } else {
            program.not_now()
        };
        if let Some(why) = not_now {
            return log(why);
        }
        if !state.enabled {
            return log("not switching, updates are off");
        }
        // Whatever else is there was put there by hand or by a Tangle with
        // another data folder. It is not the old version, and not to be replaced.
        match program.version() {
            Ok(version) if version == self.running => {}
            Ok(version) => return log(&format!("not switching, {version} is installed by now")),
            Err(why) => return log(&format!("not switching, the installed one doesn't say its version: {why}")),
        }
        let Some(waiting) = state.record.begin(&self.install.program(), now) else {
            return log("not switching, that version failed too often");
        };
        let started = Instant::now();
        let version = &waiting.release.version;
        log(&match switch::switch(&self.dir, &mut state.record, &waiting, program) {
            Ok(()) => {
                let done = if program.by_installer() { ", as soon as the installer is done" } else { "" };
                format!("switched to {version} in {} ms{done}", started.elapsed().as_millis())
            }
            Err(why) => format!("could not switch to {version}: {why}"),
        });
    }
}

/// Copies what a check decided into the record the window has been using in the
/// meantime. `before` is the record the check started from.
fn merge(shared: &mut Record, before: &Record, after: &Record, worked: bool) {
    shared.last_try = after.last_try;
    shared.under_way = after.under_way;
    shared.last_ok = after.last_ok;
    shared.newest = after.newest.clone();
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
pub(super) fn waiting_version(record: &Record, running: Version) -> Option<Version> {
    record.waiting.as_ref()?.release.version.parse().ok().filter(|version| *version > running)
}

/// What there is to say about the version waiting, if one is.
fn waiting_status(record: &Record, running: Version, install: &Install, now: u64) -> Option<Status> {
    let version = waiting_version(record, running)?;
    Some(if record.given_up(&version.to_string()) {
        Status::GaveUp(version)
    } else if record.is_held(&install.program(), now) {
        Status::Held(version)
    } else {
        Status::Ready(version)
    })
}

/// What there is to say before a check in this session: what the last one found,
/// as far as it still holds for the version that runs now.
fn before_a_check(record: &Record, running: Version, install: &Install, now: u64) -> Status {
    if let Some(status) = waiting_status(record, running, install, now) {
        return status;
    }
    // One that was cut short has found nothing, and has not failed either.
    if !record.under_way && record.last_try > record.last_ok {
        return Status::Failed { last_ok: record.last_ok };
    }
    let Ok(newest) = record.newest.parse::<Version>() else { return Status::NotYet };
    if newest <= running {
        Status::Newest
    } else if let Some(why) = install::stuck(install) {
        Status::Stuck(newest, why)
    } else if record.given_up(&record.newest) {
        Status::GaveUp(newest)
    } else {
        Status::NotYet
    }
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
pub(super) fn remove(path: &Path) {
    let _ = if path.is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) };
}

fn is_part(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "part")
}

fn has_part(dir: &Path) -> bool {
    std::fs::read_dir(dir).into_iter().flatten().flatten().any(|entry| is_part(&entry.path()))
}

fn remove_parts(dir: &Path) {
    remove_where(dir, is_part);
}

/// Empties the folder but for what is kept between updates, and what another
/// launch has left a moment ago for this one to open.
fn clear(dir: &Path) {
    remove_where(dir, |path| {
        !path.ends_with("record.json") && !path.ends_with("log.txt") && !handover::is_left(path)
    });
}

/// Deletes what is left of an update that is over, for a launch that finds
/// nothing under way. What `record` still names stays.
pub(super) fn clear_leftovers(dir: &Path, record: &Record) {
    remove_where(dir, |path| {
        let kept = ["record.json", "log.txt"].iter().any(|name| path.ends_with(name));
        let waiting = record.waiting.as_ref().is_some_and(|waiting| waiting.file.file_name() == path.file_name());
        let unfinished = record.partial && is_part(path);
        !kept && !waiting && !unfinished && !handover::is_left(path)
    });
}

fn remove_where(dir: &Path, unwanted: impl Fn(&Path) -> bool) {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    entries.map(|entry| entry.path()).filter(|path| unwanted(path)).for_each(|path| remove(&path));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::check::tests::{Fake, Folder, HOUR, NEWER, NOW, RUNNING};
    use crate::update::install::Stuck;
    use crate::update::record::Attempt;
    use std::cell::{Cell, RefCell};
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;

    const DAY: u64 = 24 * HOUR;

    fn turn(updater: &Updater, source: &dyn Source) {
        let generation = updater.lock().generation;
        updater.turn(generation, source, &|| NOW);
    }

    // Checks as the thread makes them.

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
            assert_eq!((saved.partial, saved.last_try, saved.under_way), (true, NOW, true));
            folder.put("2.3.0-app.part");
            Err("cut off".into())
        });
        // It took two hours to fail, and the hour counts from there.
        let clock = Cell::new(NOW);
        let generation = updater.lock().generation;
        updater.turn(generation, &source, &|| clock.replace(NOW + 2 * HOUR));

        let saved = folder.saved();
        assert_eq!((saved.partial, saved.last_try, saved.under_way), (true, NOW + 2 * HOUR, false));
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
            state.record.attempt = Some(Attempt { version: "2.3.0".into(), program: folder.install().program(), old: None, starts: 1, at: NOW });
            drop(state);
            assert_eq!(updater.note(NOW), None);
            updater.lock().record.stale_noted = true;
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

    /// `switch` has the lock for as long as it copies. What runs meanwhile has to
    /// hear that it is to stop, or it outlives Tangle.
    #[test]
    fn closing_is_heard_during_a_switch() {
        let folder = Folder::new("heard");
        let updater = Arc::new(folder.updater());
        assert!(updater.listens_to(0));
        updater.stop();
        let held = updater.lock();
        let (sender, answer) = std::sync::mpsc::channel();
        let asking = updater.clone();
        std::thread::spawn(move || sender.send(asking.listens_to(0)));
        assert_eq!(answer.recv_timeout(Duration::from_secs(2)), Ok(false));
        drop(held);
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
        // The next launch goes on with it, without waiting for the hour.
        assert!(saved.partial && saved.due(NOW + 60));
        assert_eq!(saved.waiting.unwrap().release.version, "2.3.0");
        assert_eq!(folder.names(), ["2.3.0", "2.4.0-app.part", "log.txt", "record.json"]);
        assert_eq!(updater.due(NOW), None);
    }

    /// Somebody who only ever has Tangle open for a minute may never see a check
    /// end. That has to become the note after a month as well.
    #[test]
    fn a_check_that_never_ends_is_one_that_failed() {
        let folder = Folder::new("never-ends");
        let last = NOW - 29 * DAY;
        let record = Record { last_ok: last, last_try: last, watching_since: last, ..Record::default() };
        record.save(&folder.updates()).unwrap();
        for day in 0..2 {
            let updater = folder.updater();
            let now = NOW + day * DAY;
            assert_eq!(updater.note(now), None);
            assert!(updater.due(now).is_some());
            let source = Fake::new("2.3.0", |_| {
                assert_eq!(folder.saved().last_try, now);
                // It may still work, so nobody is told that it can't.
                assert_eq!(updater.note(now), None);
                updater.stop();
                Err("stopped".into())
            });
            updater.turn(0, &source, &|| now);
        }
        assert_eq!(folder.updater().note(NOW + 2 * DAY), Some(Note::Stale));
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
        for (days, note) in [(0, None), (29, None), (30, Some(Note::Stale))] {
            let now = NOW + days * DAY;
            assert_eq!(updater.note(now), None);
            updater.turn(0, &Fake::unreachable(), &|| now);
            assert_eq!(updater.note(now), note, "{days}");
        }
    }

    #[test]
    fn a_check_cut_short_after_a_month_away_is_not_stale() {
        let folder = Folder::new("cut-short-after-a-month");
        let long_ago = NOW - 40 * DAY;
        let record = Record { last_ok: long_ago, last_try: long_ago, watching_since: long_ago, ..Record::default() };
        record.save(&folder.updates()).unwrap();
        // It quits while the new version arrives, and that is what's on disk.
        let cut_short = Cell::new(None);
        let source = Fake::new("2.3.0", |_| {
            cut_short.set(Some(folder.saved()));
            Err("cut off".into())
        });
        turn(&folder.updater(), &source);
        cut_short.take().unwrap().save(&folder.updates()).unwrap();

        assert_eq!(folder.updater().note(NOW + HOUR), None);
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
    fn a_version_that_could_not_be_installed_is_told_once() {
        // Three switches that failed, a release that doesn't run here, and one
        // that was put back: all of them end like this.
        let folder = Folder::new("gave-up-note");
        let record = Record { waiting: Some(folder.waiting("2.3.0")), last_ok: NOW, last_try: NOW, ..Record::default() };
        Record { tries: [("2.3.0".to_string(), 3)].into(), ..record }.save(&folder.updates()).unwrap();
        // Before the next check, and after it when nothing is waiting any more.
        let updater = folder.updater();
        assert_eq!(updater.note(NOW), Some(Note::GaveUp(NEWER)));
        assert_eq!(folder.saved().gave_up_noted, "2.3.0");
        for day in 1..60 {
            let updater = folder.updater();
            updater.turn(0, &Fake::good(&folder, "2.3.0"), &|| NOW + day * DAY);
            assert_eq!((updater.status(), updater.note(NOW + day * DAY)), (Status::GaveUp(NEWER), None), "{day}");
        }
        // The one after it is another matter.
        let updater = folder.updater();
        updater.lock().record.tries.insert("2.4.0".into(), 3);
        turn(&updater, &Fake::good(&folder, "2.4.0"));
        assert_eq!(updater.note(NOW), Some(Note::GaveUp(Version(2, 4, 0))));
        assert_eq!(updater.note(NOW), None);
    }

    #[test]
    fn what_the_last_check_found_is_there_after_a_relaunch() {
        let folder = Folder::new("relaunch");
        let relaunched = |install: Install, running| {
            Updater::new(folder.updates(), install, running, true, NOW + HOUR, Box::new(|| {})).status()
        };
        turn(&folder.updater(), &Fake::good(&folder, "2.2.0"));
        assert_eq!(relaunched(folder.install(), RUNNING), Status::Newest);

        // A check that found nothing out. What it says goes for the next launch
        // too, and one that was cut short says nothing.
        folder.updater().turn(0, &Fake::unreachable(), &|| NOW + 1);
        assert_eq!(relaunched(folder.install(), RUNNING), Status::Failed { last_ok: NOW });
        let updater = folder.updater();
        turn(&updater, &Fake::good(&folder, "2.2.0"));
        (updater.lock().record.under_way, updater.lock().record.last_try) = (true, NOW + 1);
        updater.save(&updater.lock().record);
        assert_eq!(relaunched(folder.install(), RUNNING), Status::Newest);
        // Cut short with half of a newer one there.
        updater.turn(0, &Fake::new("2.3.0", |_| { updater.stop(); Err("stopped".into()) }), &|| NOW + 1);
        assert_eq!(relaunched(folder.install(), RUNNING), Status::NotYet);

        let updater = folder.updater();
        updater.lock().record.tries.insert("2.3.0".into(), 3);
        turn(&updater, &Fake::good(&folder, "2.3.0"));
        assert_eq!(relaunched(folder.install(), RUNNING), Status::GaveUp(NEWER));
        // Installed by hand since.
        assert_eq!(relaunched(folder.install(), NEWER), Status::Newest);

        let nowhere = Install::AppImage(folder.updates().join("not-there/Tangle.AppImage"));
        let updater = Updater::new(folder.updates(), nowhere.clone(), RUNNING, true, NOW, Box::new(|| {}));
        turn(&updater, &Fake::good(&folder, "2.4.0"));
        assert_eq!(relaunched(nowhere, RUNNING), Status::Stuck(Version(2, 4, 0), Stuck::ReadOnly));
        // It can be replaced by now, and the next check will see to it.
        assert_eq!(relaunched(folder.install(), RUNNING), Status::NotYet);
    }

    #[test]
    fn a_first_frame_after_an_update_clears_up() {
        let folder = Folder::new("clears-up");
        let mut record = Record { waiting: Some(folder.waiting("2.2.0")), last_ok: NOW, ..Record::default() };
        record.begin(&folder.install().program(), NOW);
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

    /// A launch that waited for the switch can leave its address as late as this.
    #[test]
    fn a_first_frame_leaves_what_others_asked_for() {
        let folder = Folder::new("keeps-addresses");
        let install = folder.install();
        let attempt = Attempt { version: "2.2.0".into(), program: install.program(), old: None, starts: 1, at: NOW };
        let updater = folder.updater();
        updater.lock().record.attempt = Some(attempt);
        let left = handover::Asked { args: vec!["https://a.example".into()], cwd: "/".into(), at: NOW };
        handover::leave(&folder.updates(), left.clone()).unwrap();
        folder.put("old");
        updater.first_frame();
        assert!(!folder.updates().join("old").exists());
        assert_eq!(handover::collect(&folder.updates(), NOW), [left]);
    }

    #[test]
    fn a_first_frame_that_clears_up_ends_a_check_under_way() {
        let folder = Folder::new("ends-check");
        let attempt = Attempt { version: "2.2.0".into(), program: folder.install().program(), old: None, starts: 1, at: NOW };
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
}
