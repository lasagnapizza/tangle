//! Looking for a newer version once a day, and having it ready for the next
//! launch without anybody waiting for it.
//!
//! One thread does everything that takes time. It shares a small state with the
//! window, which asks for it at every frame, so the lock is never held while
//! something is asked of a server, downloaded or checked. A check works on a
//! copy of the record, and only what a check decides is copied back.

mod check;
pub mod fetch;
mod handover;
pub mod install;
pub mod manifest;
pub mod record;
mod switch;
mod updater;

pub use check::RELEASES;

use crate::store::{self, now_secs};
use handover::{Asked, Lock, Place, Word};
use install::{Install, Stuck, Surroundings};
use manifest::Version;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;
use updater::Updater;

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

/// Whether Tangle opens again once it has closed.
static RESTART: AtomicBool = AtomicBool::new(false);

/// Held by the one Tangle that may move files and look for updates.
static LOCK: Mutex<Option<Lock>> = Mutex::new(None);

/// How long a launch waits for a Tangle that is closing. Copying two versions
/// to a slow disk takes a while.
const PATIENCE: Duration = Duration::from_secs(30);

fn lock() -> MutexGuard<'static, Option<Lock>> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn lock_file() -> PathBuf {
    store::data_dir().join("running.lock")
}

/// Before Chromium loads. Finishes what the last session could not: a switch
/// that was still waiting, or the way back from a version that doesn't start.
/// True: another copy is taking over with these arguments, so stop here.
pub fn at_launch(args: &[String]) -> bool {
    let install = install::which(&Surroundings::now());
    let by_hand = install == Install::ByHand;
    let running = Version::running();
    let log = |line: &str| {
        if !by_hand {
            record::log(&format!("at launch of {running}: {line}"));
        }
    };
    let (ours, late) = match handover::take(&lock_file(), PATIENCE) {
        Ok(Place::Ours(ours)) => (Some(ours), false),
        Ok(Place::Late(ours)) => (ours, true),
        Ok(Place::Taken) => {
            log("another Tangle is open");
            return false;
        }
        Err(error) => {
            log(&format!("no updates, the data folder can't be locked: {error}"));
            return false;
        }
    };
    let closing = |on| {
        if let Some(ours) = &ours {
            ours.say(if on { Word::Closing } else { Word::Opening });
        }
    };
    if by_hand {
        closing(false);
        *lock() = ours;
        return false;
    }

    let gone = if late {
        // This is the version from before a switch, if there was one. Opening it
        // now would put it beside the new one, so whatever is installed opens.
        // If a window is open by then, that one passes this on to it.
        log("waited for a Tangle that was closing");
        true
    } else {
        let swap = |new: &Path, keep_old: Option<&Path>| switch::replace(&install, new, keep_old);
        let enabled = store::load_state().updates;
        switch::settle(&record::dir(), &install, running, enabled, &swap, &closing)
    };
    if !gone {
        *lock() = ours;
        return false;
    }

    let cwd = std::env::current_dir().unwrap_or_default();
    let asked = Asked { args: args.to_vec(), cwd, at: now_secs() };
    if let Err(error) = handover::leave(&record::dir(), asked.clone()) {
        log(&format!("could not pass on what to open: {error}"));
    }
    drop(ours);
    match switch::open_again(&install) {
        Ok(()) => {
            log("opened what is installed now");
            true
        }
        // An old Tangle is better than none. The record still has the switch,
        // and the next launch goes on from there.
        Err(error) => {
            log(&format!("opening this one instead: {error}"));
            handover::take_back(&record::dir(), &asked);
            hold_lock();
            false
        }
    }
}

/// Takes the lock if this process doesn't have it and nobody else does by now.
/// Whether this process has it.
fn hold_lock() -> bool {
    let mut lock = lock();
    if lock.is_none()
        && let Ok(Place::Ours(ours)) = handover::take(&lock_file(), Duration::ZERO)
    {
        *lock = Some(ours);
    }
    lock.is_some()
}

fn say(word: Word) {
    if let Some(lock) = &*lock() {
        lock.say(word);
    }
}

/// Chromium is up, so a Tangle that is started from here on reaches this one.
pub fn is_open() {
    say(Word::Open);
}

/// What launches that stopped in favour of another were asked to open. For the
/// one with the window: when it opens, and when a later launch reaches it.
pub fn left_to_open() -> Vec<Asked> {
    if install::which(&Surroundings::now()) == Install::ByHand {
        return Vec::new();
    }
    handover::collect(&record::dir(), now_secs())
}

/// Starts looking for updates, if this copy can do anything with one. Only one
/// Tangle to a data folder may call this: two would write over each other.
pub fn start(ctx: egui::Context, enabled: bool) {
    let install = install::which(&Surroundings::now());
    let keys = manifest::keys();
    if install == Install::ByHand || keys.is_empty() || UPDATER.get().is_some() {
        return;
    }
    // The Tangle that had it at launch can have closed since.
    if !hold_lock() {
        record::log("not looking for updates, another Tangle has the data folder");
        return;
    }
    is_open();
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

/// Open Tangle again after the quit that is about to happen.
pub fn restart_after_quit() {
    RESTART.store(true, Ordering::Relaxed);
}

/// The window is gone. From here on the thread leaves the record and the files
/// alone, so that they can be used for a switch, and a Tangle that is started
/// waits until this one has ended.
pub fn stop() {
    if let Some(updater) = UPDATER.get() {
        updater.stop();
    }
    say(Word::Closing);
}

/// The last thing Tangle does, once everything is saved and Chromium has let go
/// of its profile: a new Tangle would otherwise hand itself over to this one.
pub fn on_quit() {
    stop();
    let install = install::which(&Surroundings::now());
    if let Some(updater) = UPDATER.get() {
        updater.switch(&|new, keep_old| switch::replace(&install, new, keep_old));
    }
    drop(lock().take());
    // Whatever became of the switch: the person asked for a Tangle.
    if RESTART.load(Ordering::Relaxed) {
        let running = Version::running();
        record::log(&match switch::open_again(&install) {
            Ok(()) => format!("on quitting {running}: opened Tangle again"),
            Err(error) => format!("on quitting {running}: could not open Tangle again: {error}"),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_updated_by_hand_is_left_alone() {
        // The program running the tests is such a copy.
        start(egui::Context::default(), true);
        first_frame();
        set_enabled(false);
        stop();
        assert_eq!(status(), Status::ByHand);
        assert_eq!(note(0), None);
    }
}
