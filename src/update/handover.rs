//! One Tangle to a data folder, and what one leaves for the next.
//!
//! Chromium has a lock of its own, but it only takes it once it is loaded, and
//! lets go of it before the files are swapped.

use crate::store;
use serde::{Deserialize, Serialize};
use std::fs::{File, TryLockError};
use std::io::{Seek, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long one that is opening is waited for. Chromium takes well under a
/// second to start, and one that hangs must not keep everybody out.
const OPENING: Duration = Duration::from_secs(5);
/// Addresses are for the launch right after. Hours later nobody expects them.
const FRESH: u64 = 5 * 60;

/// `running.lock`, held for as long as this value lives.
pub struct Lock {
    held: File,
    /// What the word is written into, where that is another file: Windows lets
    /// nobody read what somebody else has locked.
    word: Option<File>,
}

/// What the holder of the lock writes into it, for those started meanwhile.
#[derive(Clone, Copy)]
pub enum Word {
    /// Not yet to be reached through Chromium.
    Opening,
    /// Has a window, or is about to.
    Open,
    /// On the way out, and maybe swapping the files.
    Closing,
}

impl Word {
    /// All of one length, so that each covers the one before and the file never
    /// has to be emptied: read at that moment, it would say nothing.
    fn text(self) -> &'static str {
        match self {
            Word::Opening => "opening",
            Word::Open => "open   ",
            Word::Closing => "closing",
        }
    }
}

impl Lock {
    pub fn say(&self, word: Word) {
        // Without the word, others take this one for an open Tangle, some at
        // once and some after a while.
        let mut file = self.word.as_ref().unwrap_or(&self.held);
        let _ = file.rewind();
        let _ = file.write_all(word.text().as_bytes());
    }
}

pub enum Place {
    /// Nobody else has the data folder open.
    Ours(Lock),
    /// Another Tangle was closing, and may have swapped the files since this
    /// process was started from them. Its lock, still saying so, or nothing if
    /// yet another Tangle has opened by now.
    Late(Option<Lock>),
    /// Another Tangle is open.
    Taken,
}

/// Takes the lock. A holder that is opening gets the time to, so that Chromium
/// can pass this launch on to it. One that is closing is waited for, but not for
/// longer than `patience`. An error is a folder that can't be locked.
pub fn take(file: &Path, patience: Duration) -> std::io::Result<Place> {
    take_on(file, patience, OPENING, cfg!(windows))
}

fn take_on(file: &Path, patience: Duration, opening: Duration, windows: bool) -> std::io::Result<Place> {
    let open = |file: &Path| File::options().create(true).truncate(false).read(true).write(true).open(file);
    let word_file = if windows { file.with_extension("word") } else { file.to_path_buf() };
    let lock = Lock { held: open(file)?, word: if windows { Some(open(&word_file)?) } else { None } };
    let started = Instant::now();
    let mut late = false;
    let mut last: Option<(Vec<u8>, Instant)> = None;
    loop {
        match lock.held.try_lock() {
            // The word stays: this one won't stay open either, and others that
            // wait must not take it for one that does.
            Ok(()) if late => return Ok(Place::Late(Some(lock))),
            Ok(()) => {
                lock.say(Word::Opening);
                return Ok(Place::Ours(lock));
            }
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(error)) => return Err(error),
        }
        let word = std::fs::read(&word_file).unwrap_or_else(|_| Word::Open.text().into());
        let is = |other: Word| word == other.text().as_bytes();
        // Since when it says so. One that opens after a long close gets as much
        // time as any other.
        let since = match &last {
            Some((before, since)) if *before == word => *since,
            _ => Instant::now(),
        };
        let (waited, limit) = if is(Word::Closing) {
            // On Windows the installer replaces nothing before every Tangle has
            // ended. What this process was started from is still what is installed,
            // and it opens like any other launch.
            late = !windows;
            (started.elapsed(), patience)
        } else if late {
            return Ok(Place::Late(None));
        } else if is(Word::Open) {
            return Ok(Place::Taken);
        } else {
            // Opening, or locked just now and with no word in it yet.
            (since.elapsed(), patience.min(opening))
        };
        if waited >= limit {
            return Ok(Place::Taken);
        }
        last = Some((word, since));
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// What a launch was asked to open, with the folder it was asked in: a file can
/// be named from there.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Asked {
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub at: u64,
}

/// Flags are for this program and not for a page.
fn addresses(asked: &Asked) -> Vec<String> {
    asked.args.iter().filter(|arg| !arg.starts_with('-') && !arg.trim().is_empty()).cloned().collect()
}

/// Whether a file in the updates folder is what a launch left, for the next one
/// with a window to read and delete.
pub fn is_left(file: &Path) -> bool {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    name.starts_with("launch-") && name.ends_with(".json")
}

/// One for each launch, since several can leave something at the same moment.
fn file_of(dir: &Path, pid: u32) -> PathBuf {
    dir.join(format!("launch-{pid}.json"))
}

/// Leaves what this launch was asked for to the next one that opens a window.
/// Nothing asked is nothing left.
pub fn leave(dir: &Path, asked: Asked) -> std::io::Result<()> {
    leave_as(dir, std::process::id(), asked)
}

fn leave_as(dir: &Path, pid: u32, mut asked: Asked) -> std::io::Result<()> {
    asked.args = addresses(&asked);
    if asked.args.is_empty() {
        return Ok(());
    }
    store::write_atomic(&file_of(dir, pid), &serde_json::to_string(&asked)?)
}

/// Undoes `leave`, for a launch that opens a window itself after all.
pub fn take_back(dir: &Path) {
    let _ = std::fs::remove_file(file_of(dir, std::process::id()));
}

/// What was left, once, in the order it was asked for.
pub fn collect(dir: &Path, now: u64) -> Vec<Asked> {
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|entry| entry.path());
    let mut all = Vec::new();
    for file in files.filter(|file| is_left(file)) {
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let _ = std::fs::remove_file(&file);
        all.extend(serde_json::from_str(&text).ok().filter(|asked: &Asked| asked.at.abs_diff(now) <= FRESH));
    }
    all.sort_by_key(|asked| asked.at);
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::check::tests::{Folder, NOW};

    const LONG: Duration = Duration::from_secs(20);

    /// Takes a lock that nobody has. Not always at once: a program that another
    /// test starts holds on to everything open here until it runs.
    fn lock(file: &Path) -> Lock {
        for _ in 0..500 {
            if let Place::Ours(lock) = take(file, Duration::ZERO).unwrap() {
                return lock;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("somebody has it");
    }

    #[test]
    fn the_second_one_knows_it_is_not_alone() {
        let folder = Folder::new("second");
        let file = folder.updates().join("running.lock");
        let first = lock(&file);
        first.say(Word::Open);
        assert!(matches!(take(&file, LONG).unwrap(), Place::Taken));
        drop(first);
        lock(&file);
    }

    /// Not on Windows, as the next few: nobody comes late there. What does hold
    /// there is tried further down, on every system.
    #[cfg(unix)]
    #[test]
    fn one_that_is_closing_is_waited_for() {
        let folder = Folder::new("closing-word");
        let file = folder.updates().join("running.lock");
        let first = lock(&file);
        first.say(Word::Closing);
        assert!(matches!(take(&file, Duration::from_millis(120)).unwrap(), Place::Taken));
        // It stayed open after all.
        first.say(Word::Open);
        let started = Instant::now();
        assert!(matches!(take(&file, LONG).unwrap(), Place::Taken));
        assert!(started.elapsed() < LONG / 2);

        first.say(Word::Closing);
        std::thread::scope(|scope| {
            let second = scope.spawn(|| take(&file, LONG).unwrap());
            std::thread::sleep(Duration::from_millis(150));
            drop(first);
            let Place::Late(Some(second)) = second.join().unwrap() else { panic!("did not wait") };
            // Still there: this one won't stay either, and must not be taken for
            // an open Tangle by the others that wait.
            assert_eq!(std::fs::read_to_string(&file).unwrap(), "closing");
            drop(second);
        });
    }

    /// Chromium's lock comes later than ours. Two started at once would each get
    /// one of them, and the one that counted its start would never draw.
    #[cfg(unix)]
    #[test]
    fn one_that_is_opening_gets_the_time_to() {
        let folder = Folder::new("opening-word");
        let file = folder.updates().join("running.lock");
        let first = lock(&file);
        std::thread::scope(|scope| {
            let second = scope.spawn(|| (take(&file, LONG).unwrap(), Instant::now()));
            std::thread::sleep(Duration::from_millis(150));
            let open = Instant::now();
            first.say(Word::Open);
            let (place, done) = second.join().unwrap();
            assert!(matches!(place, Place::Taken) && done >= open);
        });
        // One that fails to open leaves the place to the next, as if it had never been.
        first.say(Word::Opening);
        std::thread::scope(|scope| {
            let second = scope.spawn(|| take(&file, LONG).unwrap());
            std::thread::sleep(Duration::from_millis(150));
            drop(first);
            assert!(matches!(second.join().unwrap(), Place::Ours(_)));
        });
    }

    /// Three launches during one switch. None of them may open: they are all the
    /// version from before it.
    #[cfg(unix)]
    #[test]
    fn nobody_who_waited_takes_another_for_an_open_one() {
        let folder = Folder::new("many-waiting");
        let file = folder.updates().join("running.lock");
        let first = lock(&file);
        first.say(Word::Closing);
        std::thread::scope(|scope| {
            let hold = || {
                let place = take(&file, LONG).unwrap();
                std::thread::sleep(Duration::from_millis(120));
                matches!(place, Place::Late(Some(_)))
            };
            let waiting: Vec<_> = (0..3).map(|_| scope.spawn(hold)).collect();
            std::thread::sleep(Duration::from_millis(150));
            drop(first);
            assert!(waiting.into_iter().all(|one| one.join().unwrap()));
        });

        // The new version was quicker, and has it now.
        let first = lock(&file);
        first.say(Word::Closing);
        std::thread::scope(|scope| {
            let late = scope.spawn(|| take(&file, LONG).unwrap());
            std::thread::sleep(Duration::from_millis(150));
            first.say(Word::Open);
            assert!(matches!(late.join().unwrap(), Place::Late(None)));
        });
    }

    /// Whoever reads while a word is written gets a word, or it would take one
    /// that is closing for one with a window.
    #[cfg(unix)]
    #[test]
    fn a_word_is_never_seen_half_written() {
        let folder = Folder::new("whole-word");
        let file = folder.updates().join("running.lock");
        let holder = lock(&file);
        holder.say(Word::Closing);
        let done = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for _ in 0..20_000 {
                    holder.say(Word::Closing);
                }
                done.store(true, std::sync::atomic::Ordering::Relaxed);
            });
            while !done.load(std::sync::atomic::Ordering::Relaxed) {
                assert_eq!(std::fs::read_to_string(&file).unwrap(), "closing");
            }
        });
        // The lock is taken an instant before the first word is there.
        std::fs::write(&file, "").unwrap();
        std::thread::scope(|scope| {
            let second = scope.spawn(|| take(&file, LONG).unwrap());
            std::thread::sleep(Duration::from_millis(150));
            holder.say(Word::Closing);
            std::thread::sleep(Duration::from_millis(150));
            drop(holder);
            assert!(matches!(second.join().unwrap(), Place::Late(Some(_))));
        });
    }

    /// Windows lets nobody read what another has locked, so the word has a file of
    /// its own there. And the installer waits for every Tangle to end: a launch
    /// that waited still is what is installed, and opens.
    #[test]
    fn on_windows_one_that_waited_opens_itself() {
        let folder = Folder::new("windows-word");
        let file = folder.updates().join("running.lock");
        let first = loop {
            if let Place::Ours(first) = take_on(&file, Duration::ZERO, OPENING, true).unwrap() {
                break first;
            }
        };
        let word = || std::fs::read_to_string(folder.updates().join("running.word")).unwrap();
        assert_eq!((word().as_str(), std::fs::metadata(&file).unwrap().len()), ("opening", 0));
        first.say(Word::Closing);
        std::thread::scope(|scope| {
            let second = scope.spawn(|| take_on(&file, LONG, OPENING, true).unwrap());
            std::thread::sleep(Duration::from_millis(150));
            assert!(!second.is_finished());
            drop(first);
            let Place::Ours(second) = second.join().unwrap() else { panic!("did not wait, or left") };
            assert_eq!(word(), "opening");
            // Another one was quicker: it is given the time to open.
            second.say(Word::Closing);
            let third = scope.spawn(|| take_on(&file, LONG, OPENING, true).unwrap());
            std::thread::sleep(Duration::from_millis(150));
            second.say(Word::Opening);
            std::thread::sleep(Duration::from_millis(150));
            assert!(!third.is_finished());
            second.say(Word::Open);
            assert!(matches!(third.join().unwrap(), Place::Taken));
        });
    }

    /// Several launches wait for a slow close, and the quickest of them gets the
    /// lock first. The others give it all of the time to open.
    #[test]
    fn a_long_close_takes_nothing_from_the_time_to_open() {
        const SHORT: Duration = Duration::from_millis(600);
        let folder = Folder::new("long-close");
        let file = folder.updates().join("running.lock");
        let first = loop {
            if let Place::Ours(first) = take_on(&file, Duration::ZERO, SHORT, true).unwrap() {
                break first;
            }
        };
        std::thread::scope(|scope| {
            first.say(Word::Closing);
            let second = scope.spawn(|| take_on(&file, LONG, SHORT, true).unwrap());
            std::thread::sleep(SHORT + Duration::from_millis(200));
            first.say(Word::Opening);
            std::thread::sleep(Duration::from_millis(200));
            drop(first);
            let Place::Ours(second) = second.join().unwrap() else { panic!("left without waiting") };

            // One that hangs while opening still keeps nobody out for long.
            second.say(Word::Closing);
            let third = scope.spawn(|| {
                let started = Instant::now();
                (take_on(&file, LONG, SHORT, true).unwrap(), started.elapsed())
            });
            std::thread::sleep(SHORT);
            second.say(Word::Opening);
            let (third, took) = third.join().unwrap();
            assert!(matches!(third, Place::Taken));
            assert!(took >= SHORT * 2 && took < LONG, "{took:?}");
        });
    }

    #[test]
    fn a_word_left_by_a_dead_one_means_nothing() {
        let folder = Folder::new("dead-word");
        let file = folder.updates().join("running.lock");
        let word = if cfg!(windows) { file.with_extension("word") } else { file.clone() };
        std::fs::write(&word, "closing").unwrap();
        let ours = lock(&file);
        assert_eq!(std::fs::read_to_string(&word).unwrap(), "opening");
        ours.say(Word::Open);
        drop(ours);
        assert_eq!(std::fs::read_to_string(&word).unwrap().trim(), "open");
    }

    fn asked(args: &[&str], cwd: &str, at: u64) -> Asked {
        Asked { args: args.iter().map(|a| a.to_string()).collect(), cwd: cwd.into(), at }
    }

    #[test]
    fn addresses_survive_a_switch() {
        let folder = Folder::new("addresses");
        let updates = folder.updates();
        // Two started during one switch, and the later one was quicker to write.
        let first = asked(&["https://a.example", "notes/page.html"], "/home/me", NOW);
        let second = asked(&["b.html"], "/tmp", NOW + 1);
        leave_as(&updates, 7, second.clone()).unwrap();
        leave_as(&updates, 8, first.clone()).unwrap();
        assert_eq!(collect(&updates, NOW + 5), [first, second]);
        assert_eq!(collect(&updates, NOW + 5), []);
        assert!(folder.names().is_empty());
    }

    /// Those that waited all find the new version open at the same moment.
    #[test]
    fn addresses_left_at_the_same_moment_all_arrive() {
        let folder = Folder::new("same-moment");
        let updates = folder.updates();
        for _ in 0..20 {
            let start = std::sync::Barrier::new(8);
            std::thread::scope(|scope| {
                for pid in 0..8 {
                    let (updates, start) = (&updates, &start);
                    scope.spawn(move || {
                        start.wait();
                        leave_as(updates, pid, asked(&[&pid.to_string()], "/", NOW)).unwrap();
                    });
                }
            });
            assert_eq!(collect(&updates, NOW).len(), 8);
        }
    }

    #[test]
    fn addresses_from_long_ago_are_not_opened() {
        let folder = Folder::new("old-addresses");
        for now in [NOW + 3600, NOW - 3600] {
            leave(&folder.updates(), Asked { args: vec!["a".into()], cwd: "/".into(), at: NOW }).unwrap();
            assert_eq!(collect(&folder.updates(), now), []);
            assert!(folder.names().is_empty());
        }
        std::fs::write(folder.updates().join("launch-7.json"), "{").unwrap();
        assert_eq!(collect(&folder.updates(), NOW), []);
        assert!(folder.names().is_empty());
    }

    #[test]
    fn a_launch_without_addresses_leaves_nothing() {
        let folder = Folder::new("no-addresses");
        leave(&folder.updates(), Asked { args: vec!["--flag".into()], cwd: "/".into(), at: NOW }).unwrap();
        assert!(folder.names().is_empty());
    }

    #[test]
    fn a_launch_that_opens_after_all_takes_its_own_back() {
        let folder = Folder::new("take-back");
        let updates = folder.updates();
        leave_as(&updates, 7, asked(&["a"], "/", NOW)).unwrap();
        leave(&updates, asked(&["b"], "/", NOW)).unwrap();
        take_back(&updates);
        assert_eq!(collect(&updates, NOW), [asked(&["a"], "/", NOW)]);
    }
}
