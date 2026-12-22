// Nothing calls this yet: the allow goes away once main.rs uses the module.
#![allow(dead_code)]

//! Looking for a newer version once a day, and having it ready for the next
//! launch without anybody waiting for it.
//!
//! One thread does everything that takes time. It shares a small state with the
//! window, which asks for it at every frame, so the lock is never held while
//! something is asked of a server, downloaded or checked. A check works on a
//! copy of the record, and only what a check decides is copied back.

mod check;
pub mod fetch;
pub mod install;
pub mod manifest;
pub mod record;
mod updater;

pub use check::RELEASES;

use crate::store::now_secs;
use install::{Install, Stuck, Surroundings};
use manifest::Version;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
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

/// Open Tangle again after the quit that is about to happen.
pub fn restart_after_quit() {
    RESTART.store(true, Ordering::Relaxed);
}

/// Tangle is closing. From here on the thread leaves the record and the files
/// alone, so that they can be used for a switch.
pub fn stop() {
    if let Some(updater) = UPDATER.get() {
        updater.stop();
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
