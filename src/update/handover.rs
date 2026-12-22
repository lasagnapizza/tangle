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
pub struct Lock(File);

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
    fn text(self) -> &'static str {
        match self {
            Word::Opening => "opening",
            Word::Open => "",
            Word::Closing => "closing",
        }
    }
}

impl Lock {
    pub fn say(&self, word: Word) {
        // Without the word, others take this one for an open Tangle.
        let _ = self.0.set_len(0);
        let _ = (&self.0).rewind();
        let _ = (&self.0).write_all(word.text().as_bytes());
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
    let lock = Lock(File::options().create(true).truncate(false).read(true).write(true).open(file)?);
    let started = Instant::now();
    let mut late = false;
    loop {
        match lock.0.try_lock() {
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
        // Windows lets nobody else read a locked file, so there it never waits.
        let word = std::fs::read_to_string(file).unwrap_or_default();
        let limit = if word == Word::Closing.text() {
            late = true;
            patience
        } else if late {
            return Ok(Place::Late(None));
        } else if word == Word::Opening.text() {
            patience.min(OPENING)
        } else {
            return Ok(Place::Taken);
        };
        if started.elapsed() >= limit {
            return Ok(Place::Taken);
        }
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

fn asked_file(dir: &Path) -> PathBuf {
    dir.join("launch.json")
}

fn read(dir: &Path, now: u64) -> Vec<Asked> {
    let text = std::fs::read_to_string(asked_file(dir)).unwrap_or_default();
    let mut all: Vec<Asked> = serde_json::from_str(&text).unwrap_or_default();
    all.retain(|asked| asked.at.abs_diff(now) <= FRESH);
    all
}

fn write(dir: &Path, all: &[Asked]) -> std::io::Result<()> {
    store::write_atomic(&asked_file(dir), &serde_json::to_string(all)?)
}

/// Leaves what this launch was asked for to the next one that opens a window,
/// after what others have left there. Nothing asked is nothing left.
pub fn leave(dir: &Path, mut asked: Asked) -> std::io::Result<()> {
    asked.args = addresses(&asked);
    if asked.args.is_empty() {
        return Ok(());
    }
    let mut all = read(dir, asked.at);
    all.push(asked);
    write(dir, &all)
}

/// Undoes `leave`, for a launch that opens a window itself after all.
pub fn take_back(dir: &Path, asked: &Asked) {
    let (mut all, args) = (read(dir, asked.at), addresses(asked));
    if let Some(ours) = all.iter().rposition(|other| other.args == args && other.cwd == asked.cwd) {
        all.remove(ours);
        let _ = if all.is_empty() { std::fs::remove_file(asked_file(dir)) } else { write(dir, &all) };
    }
}

/// What was left, once.
pub fn collect(dir: &Path, now: u64) -> Vec<Asked> {
    let all = read(dir, now);
    let _ = std::fs::remove_file(asked_file(dir));
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::check::tests::{Folder, NOW};

    const LONG: Duration = Duration::from_secs(20);

    fn lock(place: std::io::Result<Place>) -> Lock {
        match place.unwrap() {
            Place::Ours(lock) => lock,
            _ => panic!("not at once"),
        }
    }

    #[test]
    fn the_second_one_knows_it_is_not_alone() {
        let folder = Folder::new("second");
        let file = folder.updates().join("running.lock");
        let first = lock(take(&file, LONG));
        first.say(Word::Open);
        assert!(matches!(take(&file, LONG).unwrap(), Place::Taken));
        drop(first);
        lock(take(&file, LONG));
    }

    /// Windows lets nobody else read a file that is locked.
    #[cfg(unix)]
    #[test]
    fn one_that_is_closing_is_waited_for() {
        let folder = Folder::new("closing-word");
        let file = folder.updates().join("running.lock");
        let first = lock(take(&file, LONG));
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
        let first = lock(take(&file, LONG));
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
        let first = lock(take(&file, LONG));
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
        let first = lock(take(&file, LONG));
        first.say(Word::Closing);
        std::thread::scope(|scope| {
            let late = scope.spawn(|| take(&file, LONG).unwrap());
            std::thread::sleep(Duration::from_millis(150));
            first.say(Word::Open);
            assert!(matches!(late.join().unwrap(), Place::Late(None)));
        });
    }

    #[test]
    fn a_word_left_by_a_dead_one_means_nothing() {
        let folder = Folder::new("dead-word");
        let file = folder.updates().join("running.lock");
        std::fs::write(&file, "closing").unwrap();
        let ours = lock(take(&file, LONG));
        #[cfg(unix)]
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "opening");
        ours.say(Word::Open);
        drop(ours);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "");
    }

    #[test]
    fn addresses_survive_a_switch() {
        let folder = Folder::new("addresses");
        let updates = folder.updates();
        let asked = |args: &[&str], cwd: &str| {
            Asked { args: args.iter().map(|a| a.to_string()).collect(), cwd: cwd.into(), at: NOW }
        };
        leave(&updates, asked(&["https://a.example", "notes/page.html"], "/home/me")).unwrap();
        // Two started during one switch.
        leave(&updates, asked(&["b.html"], "/tmp")).unwrap();
        let both = [asked(&["https://a.example", "notes/page.html"], "/home/me"), asked(&["b.html"], "/tmp")];
        assert_eq!(collect(&updates, NOW + 5), both);
        assert_eq!(collect(&updates, NOW + 5), []);
        assert!(folder.names().is_empty());
    }

    #[test]
    fn addresses_from_long_ago_are_not_opened() {
        let folder = Folder::new("old-addresses");
        for now in [NOW + 3600, NOW - 3600] {
            leave(&folder.updates(), Asked { args: vec!["a".into()], cwd: "/".into(), at: NOW }).unwrap();
            assert_eq!(collect(&folder.updates(), now), []);
            assert!(folder.names().is_empty());
        }
        std::fs::write(folder.updates().join("launch.json"), "{").unwrap();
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
        let asked = |arg: &str| Asked { args: vec!["--flag".into(), arg.into()], cwd: "/".into(), at: NOW };
        leave(&updates, asked("a")).unwrap();
        leave(&updates, asked("b")).unwrap();
        take_back(&updates, &asked("b"));
        assert_eq!(collect(&updates, NOW), [Asked { args: vec!["a".into()], ..asked("a") }]);
    }
}
