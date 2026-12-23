//! What is remembered about updates between launches, and what a launch does
//! with it.
//!
//! The record is what lets a copy recover: a new version that never draws a
//! frame cannot put itself right, so the count of its starts has to be on disk
//! before anything that could crash. The decisions here only change the record.
//! Moving files is somebody else's job.

use super::manifest::{Release, Signed, Version};
use crate::store;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

/// A check this often, in seconds.
const CHECK_EVERY: u64 = 24 * 60 * 60;
/// Sooner when a download broke off, so what has arrived is not left to rot.
const RESUME_AFTER: u64 = 60 * 60;
/// Switches to one version before it is left alone, so that a swap which cannot
/// work does not restart the app for ever.
const TRIES: u8 = 3;
/// Starts without a frame before the old version comes back. One can be a
/// crash of its own or a machine shutting down.
const FAILED_STARTS: u8 = 2;
/// How long the switch of one copy holds up others that share the data folder. A
/// copy that is never opened again must not do it for good.
const HOLDS_FOR: u64 = 7 * 24 * 60 * 60;
/// The log is for finding out what went wrong lately, not for keeping.
const LOG_LIMIT: usize = 64 * 1024;
/// One line of it, so that a long one cannot push out all the rest.
const LINE_LIMIT: usize = 2 * 1024;

/// A version that is downloaded and checked, ready to be switched to.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Waiting {
    pub release: Release,
    /// The AppImage, the extracted `.app` or `setup.exe`.
    pub file: PathBuf,
    pub since: u64,
    /// Not in records from before this was kept.
    #[serde(default)]
    pub signed: Signed,
}

/// A switch that has not yet been seen to work.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Attempt {
    pub version: String,
    /// The program that was switched, with links followed. Several can share one
    /// data folder, and the way back belongs to only one of them.
    #[serde(default, with = "any_path")]
    pub program: PathBuf,
    /// Where the version from before is kept, once the files have been swapped.
    pub old: Option<PathBuf>,
    /// Launches of the new version that have not yet drawn a frame.
    pub starts: u8,
    /// When it began. Not in records from before this was kept.
    #[serde(default)]
    pub at: u64,
}

/// A path as text, which is what nearly all are. JSON has no room for the bytes
/// of one that isn't, and a record that can't be saved is a copy that never
/// switches, so that one is written as a list of numbers.
mod any_path {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Written {
        Text(String),
        Bytes(OsString),
    }

    pub fn serialize<S: Serializer>(path: &Path, to: S) -> Result<S::Ok, S::Error> {
        match path.to_str() {
            Some(text) => text.serialize(to),
            None => path.as_os_str().serialize(to),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<PathBuf, D::Error> {
        Ok(match Written::deserialize(from)? {
            Written::Text(text) => text.into(),
            Written::Bytes(bytes) => bytes.into(),
        })
    }
}

/// `record.json`, written by one side of an update and read by the other. A
/// field missing from `Record` itself is filled in. `Attempt`, `Waiting` and
/// `Release` have no such default: a field added to one of them later needs its
/// own, or the whole record is unreadable right after an update.
#[derive(Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    /// When a check last began or ended.
    pub last_try: u64,
    /// One began and has not ended. After a launch, that is one cut short by
    /// quitting, to be made again without waiting for tomorrow.
    pub under_way: bool,
    /// When a check last worked, 0 if none ever has.
    pub last_ok: u64,
    /// Since when this copy has been looking: its first run, the last time
    /// updates were turned on, or its return from a month of being closed. Not having heard of a release for a month only
    /// means something from here on.
    pub watching_since: u64,
    pub waiting: Option<Waiting>,
    pub attempt: Option<Attempt>,
    /// Switches begun, by version.
    pub tries: BTreeMap<String, u8>,
    /// What the last check that got an answer said is the newest version.
    pub newest: String,
    pub last_note: u64,
    /// The version the person was told can't be put in place of this copy.
    pub stuck_noted: String,
    /// The version the person was told could not be installed.
    pub gave_up_noted: String,
    pub stale_noted: bool,
    /// A download was started and has not finished.
    pub partial: bool,
}

/// What a launch is to do before anything else.
#[derive(PartialEq, Debug)]
pub enum Launch {
    Open,
    Switch(Waiting),
    PutBack(Attempt),
}

impl Record {
    /// Anything unreadable is a fresh record. That loses what was waiting and
    /// the tries, and also an attempt under way with its way back to the old
    /// version.
    pub fn load(dir: &Path) -> Record {
        std::fs::read_to_string(dir.join("record.json"))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Tries and counted starts only exist once this has worked, so a caller
    /// about to move files must not go on when it has not. After a power cut the
    /// record has to be at least as new as the program, or nobody knows of the
    /// way back.
    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        let text = serde_json::to_string_pretty(self)?;
        store::write_synced(&dir.join("record.json"), &text, &std::fs::File::sync_all)
    }

    /// Whether to look for a new version. A time in the future means the clock
    /// was moved, and waiting for it to catch up could take years.
    pub fn due(&self, now: u64) -> bool {
        let wait = if self.partial { RESUME_AFTER } else { CHECK_EVERY };
        self.under_way || self.last_try == 0 || self.last_try > now || now.saturating_sub(self.last_try) >= wait
    }

    pub fn given_up(&self, version: &str) -> bool {
        self.tries.get(version).is_some_and(|&tries| tries >= TRIES)
    }

    /// Called once, before Chromium loads, by the one Tangle that has the data
    /// folder. The caller saves the record before acting.
    pub fn launch(&mut self, running: Version, program: &Path, enabled: bool, now: u64) -> Launch {
        if self.is_held(program, now) {
            // From the future: the clock went back. The wait starts here, or it
            // would last until the clock has caught up.
            self.attempt.iter_mut().for_each(|attempt| attempt.at = attempt.at.min(now));
            return Launch::Open;
        }
        self.attempt.take_if(|attempt| is_of_another(attempt, program));

        self.drop_stale(running);
        if !enabled {
            self.waiting = None;
        }

        // Whatever `enabled` says: turning updates off must not strand anyone on
        // a version that does not start. An attempt for another version is over,
        // its swap failed, and taking it here drops it.
        if let Some(mut attempt) = self.attempt.take()
            && attempt.version.parse() == Ok(running)
        {
            if attempt.starts >= FAILED_STARTS && attempt.old.is_some() {
                self.tries.insert(attempt.version.clone(), TRIES);
                self.waiting = None;
                // Kept until it has worked: putting back can fail or be cut
                // short, and the next launch must then ask for it again.
                self.attempt = Some(attempt.clone());
                return Launch::PutBack(attempt);
            }
            attempt.starts = attempt.starts.saturating_add(1);
            self.attempt = Some(attempt);
            // Another switch now would lose the way back.
            return Launch::Open;
        }

        match self.begin(program, now) {
            Some(waiting) => Launch::Switch(waiting),
            None => Launch::Open,
        }
    }

    /// A switch starts, at a launch or on quitting. The try is counted before
    /// any file moves, so that one which dies half way is counted too.
    pub fn begin(&mut self, program: &Path, now: u64) -> Option<Waiting> {
        let waiting = self.waiting.clone()?;
        let version = &waiting.release.version;
        if self.given_up(version) {
            return None;
        }
        *self.tries.entry(version.clone()).or_default() += 1;
        self.attempt =
            Some(Attempt { version: version.clone(), program: program.into(), old: None, starts: 0, at: now });
        Some(waiting)
    }

    /// Undoes `begin`, when something else was at work and no file was touched.
    pub fn not_begun(&mut self) {
        if let Some(attempt) = self.attempt.take()
            && let Some(tries) = self.tries.get_mut(&attempt.version)
        {
            *tries -= 1;
            if *tries == 0 {
                self.tries.remove(&attempt.version);
            }
        }
    }

    /// The first frame is drawn, so the running version works. Returns it when
    /// this was its first time.
    pub fn opened(&mut self, running: Version, program: &Path) -> Option<Version> {
        if self.attempt.as_ref().is_some_and(|attempt| is_of_another(attempt, program)) {
            return None;
        }
        self.drop_stale(running);
        let attempt = self.attempt.take_if(|attempt| attempt.version.parse() == Ok(running))?;
        self.tries.remove(&attempt.version);
        Some(running)
    }

    /// Whether this copy has to wait for another one that switched: there is room
    /// for one way back. Not for one that is gone, nor for longer than a week.
    pub fn is_held(&self, program: &Path, now: u64) -> bool {
        self.attempt.as_ref().is_some_and(|attempt| {
            is_of_another(attempt, program)
                && now.saturating_sub(attempt.at) < HOLDS_FOR
                && attempt.program.exists()
        })
    }

    /// Whether the last switch of this copy itself has not been seen to work yet.
    pub fn is_open(&self, program: &Path) -> bool {
        self.attempt.as_ref().is_some_and(|attempt| !is_of_another(attempt, program))
    }

    /// Forgets a waiting version there is no reason to switch to.
    fn drop_stale(&mut self, running: Version) {
        self.waiting.take_if(|waiting| !waiting.release.version.parse::<Version>().is_ok_and(|v| v > running));
    }
}

/// Whether the attempt was made by a copy in another place. One from a record
/// that didn't say yet is taken for this copy's.
fn is_of_another(attempt: &Attempt, program: &Path) -> bool {
    attempt.program != program && !attempt.program.as_os_str().is_empty()
}

/// Where downloads, the record and the log are kept.
pub fn dir() -> PathBuf {
    let dir = store::data_dir().join("updates");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Updating happens with nobody watching, so this is all there is to go by.
pub fn log(line: &str) {
    log_in(&dir(), line);
}

pub(super) fn log_in(dir: &Path, line: &str) {
    let path = dir.join("log.txt");
    let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) else { return };
    let mut end = line.len().min(LINE_LIMIT);
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    let _ = writeln!(file, "{} {}", store::now_secs(), &line[..end]);
    drop(file);

    let Ok(text) = std::fs::read_to_string(&path) else { return };
    if text.len() > LOG_LIMIT {
        // From the first line that starts inside the last half.
        let half = text.len() - text.len() / 2;
        let start = text.as_bytes()[half - 1..].iter().position(|&b| b == b'\n').map_or(text.len(), |at| half + at);
        // A log that could not be cut is cut at a later line.
        let _ = store::write_atomic(&path, &text[start..]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::AppState;

    const HOUR: u64 = 3600;
    const NOW: u64 = 1_800_000_000;
    const RUNNING: Version = Version(2, 1, 0);

    /// The program whose launches these are.
    fn here() -> &'static Path {
        Path::new("/here/Tangle.AppImage")
    }

    fn waiting(version: &str) -> Waiting {
        let release = Release { version: version.into(), name: "tangle".into(), size: 1, sha256: "0".repeat(64) };
        Waiting { release, file: "tangle".into(), since: NOW, signed: Signed::default() }
    }

    /// A record with `version` downloaded and not yet installed.
    fn holding(version: &str) -> Record {
        Record { waiting: Some(waiting(version)), ..Record::default() }
    }

    /// A record left by a switch to the running version.
    fn switched(old: Option<&str>) -> Record {
        let attempt = Attempt { version: RUNNING.to_string(), program: here().into(), old: old.map(PathBuf::from), starts: 0, at: NOW };
        Record { attempt: Some(attempt), tries: BTreeMap::from([(RUNNING.to_string(), 1)]), ..holding("2.1.0") }
    }

    fn json(record: &Record) -> String {
        serde_json::to_string(record).unwrap()
    }

    fn folder(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("tangle-record-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn checks_once_a_day() {
        let mut record = Record::default();
        assert!(record.due(NOW));
        record.last_try = NOW;
        assert!(record.due(NOW + 24 * HOUR));
        assert!(!record.due(NOW + 23 * HOUR));
        assert!(record.due(NOW - 1));
    }

    #[test]
    fn a_broken_download_goes_on_within_the_hour() {
        let record = Record { last_try: NOW, partial: true, ..Record::default() };
        assert!(record.due(NOW + HOUR));
        assert!(!record.due(NOW + 59 * 60));
    }

    #[test]
    fn an_update_left_waiting_switches_at_launch() {
        let mut record = holding("2.2.0");
        assert_eq!(record.tries.get("2.2.0"), None);
        assert_eq!(record.launch(RUNNING, here(), true, NOW), Launch::Switch(waiting("2.2.0")));
        assert_eq!(record.tries.get("2.2.0"), Some(&1));
        assert_eq!(record.attempt, Some(Attempt { version: "2.2.0".into(), program: here().into(), old: None, starts: 0, at: NOW }));
    }

    #[test]
    fn not_when_turned_off() {
        let mut record = holding("2.2.0");
        assert_eq!(record.launch(RUNNING, here(), false, NOW), Launch::Open);
        assert_eq!(record.waiting, None);
        assert_eq!(record.attempt, None);

        // Turning updates off must not strand anyone on a broken version.
        let mut record = Record { waiting: Some(waiting("2.2.0")), ..switched(Some("old")) };
        assert_eq!(record.launch(RUNNING, here(), false, NOW), Launch::Open);
        assert_eq!(record.waiting, None);
        assert_eq!(record.launch(RUNNING, here(), false, NOW), Launch::Open);
        assert!(matches!(record.launch(RUNNING, here(), false, NOW), Launch::PutBack(_)));
    }

    #[test]
    fn three_tries_and_no_more() {
        // The swap keeps failing: every launch is still the old version.
        let mut record = holding("2.2.0");
        for _ in 0..3 {
            assert!(matches!(record.launch(RUNNING, here(), true, NOW), Launch::Switch(_)));
        }
        assert_eq!(record.launch(RUNNING, here(), true, NOW), Launch::Open);
        assert_eq!(record.attempt, None);
        assert!(record.given_up("2.2.0"));
        assert_eq!(record.begin(here(), NOW), None);

        record.waiting = Some(waiting("2.3.0"));
        assert!(!record.given_up("2.3.0"));
        assert!(matches!(record.launch(RUNNING, here(), true, NOW), Launch::Switch(_)));
        assert_eq!(record.tries.get("2.3.0"), Some(&1));
    }

    #[test]
    fn two_failed_starts_bring_the_old_one_back() {
        let mut record = switched(Some("old"));
        assert_eq!(record.launch(RUNNING, here(), true, NOW), Launch::Open);
        assert_eq!(record.launch(RUNNING, here(), true, NOW), Launch::Open);
        let attempt = Attempt { version: "2.1.0".into(), program: here().into(), old: Some("old".into()), starts: 2, at: NOW };
        assert_eq!(record.launch(RUNNING, here(), true, NOW), Launch::PutBack(attempt.clone()));
        assert!(record.given_up("2.1.0"));
        // Kept until the old version is seen to run.
        assert_eq!(record.attempt, Some(attempt));
        assert_eq!(record.waiting, None);
    }

    #[test]
    fn a_failed_put_back_is_tried_again() {
        let mut record = switched(Some("old"));
        record.launch(RUNNING, here(), true, NOW);
        record.launch(RUNNING, here(), true, NOW);
        let attempt = Attempt { version: "2.1.0".into(), program: here().into(), old: Some("old".into()), starts: 2, at: NOW };
        for _ in 0..300 {
            assert_eq!(record.launch(RUNNING, here(), true, NOW), Launch::PutBack(attempt.clone()));
        }
    }

    #[test]
    fn the_old_version_is_left_alone_after_a_put_back() {
        let mut record = switched(Some("old"));
        for _ in 0..3 {
            record.launch(RUNNING, here(), true, NOW);
        }
        assert_eq!(record.launch(Version(2, 0, 0), here(), true, NOW), Launch::Open);
        assert_eq!(record.attempt, None);
        // Downloaded again, it is still not switched to.
        record.waiting = Some(waiting("2.1.0"));
        assert_eq!(record.launch(Version(2, 0, 0), here(), true, NOW), Launch::Open);
        assert_eq!(record.attempt, None);
    }

    #[test]
    fn no_old_copy_no_way_back() {
        let mut record = switched(None);
        for _ in 0..300 {
            assert_eq!(record.launch(RUNNING, here(), true, NOW), Launch::Open);
        }
        assert!(!record.given_up("2.1.0"));
    }

    /// Settled in more detail where files are involved, in `switch`.
    #[test]
    fn an_attempt_belongs_to_one_copy() {
        let there = std::env::current_exe().unwrap();
        for starts in [0, 2] {
            let mut record = switched(Some("old"));
            let attempt = record.attempt.as_mut().unwrap();
            (attempt.program, attempt.starts) = (there.clone(), starts);
            let before = json(&record);
            for running in [RUNNING, Version(2, 0, 0)] {
                assert_eq!(record.launch(running, here(), true, NOW), Launch::Open);
                assert_eq!(record.opened(running, here()), None);
            }
            assert_eq!(json(&record), before);
            // Deleted since, so nobody is left to go back.
            record.attempt.as_mut().unwrap().program = there.join("gone");
            record.launch(RUNNING, here(), true, NOW);
            assert_eq!(record.attempt, None);
        }
        // Written before the program was: taken for this one's, as it was then.
        let mut record = switched(Some("old"));
        record.attempt.as_mut().unwrap().program = PathBuf::new();
        assert_eq!(record.opened(RUNNING, here()), Some(RUNNING));
    }

    #[test]
    fn a_clock_that_went_back_holds_nothing_up_for_years() {
        let mut record = switched(Some("old"));
        let attempt = record.attempt.as_mut().unwrap();
        (attempt.program, attempt.at) = (std::env::current_exe().unwrap(), NOW + 10_000 * HOUR);
        record.waiting = Some(waiting("2.2.0"));
        // Its way back is not taken away at once either: the week starts here.
        assert_eq!(record.launch(RUNNING, here(), true, NOW), Launch::Open);
        assert_eq!(record.launch(RUNNING, here(), true, NOW + 167 * HOUR), Launch::Open);
        assert!(matches!(record.launch(RUNNING, here(), true, NOW + 168 * HOUR), Launch::Switch(_)));

        // One from before there were dates is old.
        let mut record = switched(Some("old"));
        let attempt = record.attempt.as_mut().unwrap();
        (attempt.program, attempt.at) = (std::env::current_exe().unwrap(), 0);
        record.launch(RUNNING, here(), true, NOW);
        assert_eq!(record.attempt, None);
    }

    /// This copy's own is another matter: it may be opened again after a year,
    /// and then need its way back.
    #[test]
    fn an_attempt_of_this_copy_never_gets_too_old() {
        let mut record = switched(Some("old"));
        let later = NOW + 10_000 * HOUR;
        assert_eq!(record.launch(RUNNING, here(), true, later), Launch::Open);
        assert_eq!(record.launch(RUNNING, here(), true, later), Launch::Open);
        assert!(matches!(record.launch(RUNNING, here(), true, later), Launch::PutBack(_)));
    }

    /// After a power cut, the record has to be at least as new as the program.
    #[test]
    fn a_save_reaches_the_disk_before_and_after_the_rename() {
        let dir = folder("synced");
        let path = dir.join("record.json");
        std::fs::write(&path, "before").unwrap();
        let seen = std::cell::RefCell::new(Vec::new());
        store::write_synced(&path, "after", &|file: &std::fs::File| {
            let is_folder = file.metadata()?.is_dir();
            seen.borrow_mut().push((is_folder, std::fs::read_to_string(&path)?));
            Ok(())
        })
        .unwrap();
        let mut expected = vec![(false, "before".to_string())];
        if cfg!(unix) {
            expected.push((true, "after".into()));
        }
        assert_eq!(*seen.borrow(), expected);

        // One that never got there is not in place either.
        let failed = store::write_synced(&path, "later", &|_| Err(std::io::ErrorKind::StorageFull.into()));
        assert!(failed.is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "after");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The numbers as they come from the system: Rust has no name of its own for
    /// a Mac's 45, which is what a network drive says there.
    #[cfg(unix)]
    #[test]
    fn a_disk_that_cannot_sync_is_no_failure() {
        use std::io::Error;
        for code in [libc::ENOTSUP, libc::EOPNOTSUPP, libc::EINVAL] {
            assert!(store::as_far_as_it_goes(|| Err(Error::from_raw_os_error(code))).is_ok(), "{code}");
        }
        let full = store::as_far_as_it_goes(|| Err(Error::from_raw_os_error(libc::ENOSPC)));
        assert_eq!(full.unwrap_err().raw_os_error(), Some(libc::ENOSPC));
        // A signal came in between. That says nothing about the disk.
        let asked = std::cell::Cell::new(0);
        let sync = || {
            asked.set(asked.get() + 1);
            if asked.get() < 3 { Err(Error::from_raw_os_error(libc::EINTR)) } else { Ok(()) }
        };
        assert!(store::as_far_as_it_goes(sync).is_ok());

        // Neither the file nor its folder.
        let dir = folder("cannot-sync");
        let path = dir.join("record.json");
        store::write_synced(&path, "new", &|_| Err(Error::from_raw_os_error(libc::ENOTSUP))).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_drawn_frame_ends_the_attempt() {
        let mut record = switched(Some("old"));
        assert_eq!(record.opened(RUNNING, here()), Some(RUNNING));
        assert_eq!(record.opened(RUNNING, here()), None);
        assert_eq!(record.attempt, None);
        assert_eq!(record.waiting, None);
        assert_eq!(record.tries.get("2.1.0"), None);

        // Not an update: only what is of no use any more goes.
        let mut record = holding("2.0.0");
        assert_eq!(record.opened(RUNNING, here()), None);
        assert_eq!(record.waiting, None);
        let mut record = holding("2.2.0");
        assert_eq!(record.opened(RUNNING, here()), None);
        assert_eq!(record.waiting, Some(waiting("2.2.0")));
    }

    #[test]
    fn a_waiting_version_that_is_not_newer_is_dropped() {
        for version in ["2.1.0", "2.0.0", "not a version"] {
            let mut record = holding(version);
            assert_eq!(record.launch(RUNNING, here(), true, NOW), Launch::Open);
            assert_eq!(record.waiting, None, "{version}");
        }
    }

    #[test]
    fn an_older_state_file_still_loads() {
        let state: AppState = serde_json::from_str(r#"{"board":1}"#).unwrap();
        assert!(state.updates);
        assert!(AppState::default().updates);
    }

    #[test]
    fn a_saved_record_loads_again() {
        let dir = folder("round-trip");
        let record = Record { last_try: NOW, partial: true, ..switched(Some("old")) };
        record.save(&dir).unwrap();
        assert_eq!(json(&Record::load(&dir)), json(&record));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// As the first Tangle that updates itself wrote it.
    const FIRST: &str = r#"{
  "last_try": 1800000000, "last_ok": 1799996400, "watching_since": 1790000000,
  "waiting": {
    "release": {
      "version": "2.2.0", "name": "tangle", "size": 1,
      "sha256": "0000000000000000000000000000000000000000000000000000000000000000"
    },
    "file": "tangle", "since": 1800000000
  },
  "attempt": { "version": "2.1.0", "program": "/here/Tangle.AppImage", "old": "old", "starts": 1 },
  "tries": { "2.1.0": 1 },
  "last_note": 1799990000, "stuck_noted": "2.0.9", "stale_noted": true, "partial": true
}"#;

    /// An update is written about by one version and read about by the other, in
    /// both directions: the old one can come back.
    #[test]
    fn the_first_record_still_loads() {
        let record: Record = serde_json::from_str(FIRST).unwrap();
        let attempt = Attempt { version: "2.1.0".into(), program: here().into(), old: Some("old".into()), starts: 1, at: 0 };
        let expected = Record {
            last_try: NOW,
            last_ok: NOW - HOUR,
            watching_since: 1_790_000_000,
            attempt: Some(attempt),
            tries: BTreeMap::from([("2.1.0".into(), 1)]),
            last_note: 1_799_990_000,
            stuck_noted: "2.0.9".into(),
            stale_noted: true,
            partial: true,
            ..holding("2.2.0")
        };
        assert_eq!(json(&record), json(&expected));
    }

    #[test]
    fn the_first_tangle_can_read_what_is_written_now() {
        /// Everything in `now` that is also in `then`. Fields it doesn't know are
        /// passed over there.
        fn as_then(now: &serde_json::Value, then: &serde_json::Value) -> serde_json::Value {
            let (Some(now), Some(then)) = (now.as_object(), then.as_object()) else { return now.clone() };
            then.iter().map(|(name, then)| (name.clone(), as_then(&now[name], then))).collect()
        }
        let then: serde_json::Value = serde_json::from_str(FIRST).unwrap();
        let mut record: Record = serde_json::from_str(FIRST).unwrap();
        record.under_way = true;
        (record.newest, record.gave_up_noted) = ("2.2.0".into(), "2.0.8".into());
        record.attempt.as_mut().unwrap().at = NOW;
        record.waiting.as_mut().unwrap().signed = Signed { list: "{}".into(), signature: "s".into() };
        let now = serde_json::to_value(&record).unwrap();
        // Nothing it needs is gone, or is written in another way.
        assert_eq!(as_then(&now, &then), then);
    }

    #[test]
    fn a_damaged_record_is_a_fresh_one() {
        let dir = folder("damaged");
        std::fs::write(dir.join("record.json"), r#"{"last_try":5,"#).unwrap();
        assert_eq!(json(&Record::load(&dir)), json(&Record::default()));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_record_with_fields_missing_still_loads() {
        let dir = folder("missing");
        std::fs::write(dir.join("record.json"), r#"{"last_try":5}"#).unwrap();
        assert_eq!(json(&Record::load(&dir)), json(&Record { last_try: 5, ..Record::default() }));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_save_that_fails_says_so() {
        let dir = folder("nowhere");
        assert!(Record::default().save(&dir.join("not-there")).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_log_is_cut_to_its_last_half() {
        let dir = folder("log");
        let line = "x".repeat(1000);
        for n in 0..200 {
            log_in(&dir, &format!("{n} {line}"));
        }
        let text = std::fs::read_to_string(dir.join("log.txt")).unwrap();
        assert!(text.len() <= 64 * 1024, "{}", text.len());
        assert!(text.len() >= 30 * 1024, "{}", text.len());
        // Every line is a whole one: a time, the number, the text.
        for kept in text.lines() {
            let words: Vec<&str> = kept.split(' ').collect();
            assert!(words[0].parse::<u64>().is_ok() && words[2] == line, "{kept}");
        }
        assert!(text.ends_with(&format!("199 {line}\n")));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn one_long_line_does_not_empty_the_log() {
        let dir = folder("long-line");
        log_in(&dir, "before");
        // Three bytes each, so 2 KB falls inside one.
        log_in(&dir, &"\u{20ac}".repeat(100_000));
        let text = std::fs::read_to_string(dir.join("log.txt")).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].ends_with(" before"));
        assert_eq!(lines[1].split_once(' ').unwrap().1, "\u{20ac}".repeat(682));
        let _ = std::fs::remove_dir_all(dir);
    }
}
