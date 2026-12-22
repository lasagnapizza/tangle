//! What is remembered about updates between launches, and what a launch does
//! with it.
//!
//! The record is what lets a copy recover: a new version that never draws a
//! frame cannot put itself right, so the count of its starts has to be on disk
//! before anything that could crash. The decisions here only change the record.
//! Moving files is somebody else's job.

use super::manifest::{Release, Version};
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
/// The log is for finding out what went wrong lately, not for keeping.
const LOG_LIMIT: usize = 64 * 1024;

/// A version that is downloaded and checked, ready to be switched to.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Waiting {
    pub release: Release,
    /// The AppImage, the extracted `.app` or `setup.exe`.
    pub file: PathBuf,
    pub since: u64,
}

/// A switch that has not yet been seen to work.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Attempt {
    pub version: String,
    /// Where the version from before is kept, once the files have been swapped.
    pub old: Option<PathBuf>,
    /// Launches of the new version that have not yet drawn a frame.
    pub starts: u8,
}

/// `record.json`. A field a later version adds is filled in when missing, so a
/// record written by either side of an update can still be read.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    pub last_try: u64,
    pub last_ok: u64,
    pub waiting: Option<Waiting>,
    pub attempt: Option<Attempt>,
    /// Switches begun, by version.
    pub tries: BTreeMap<String, u8>,
    pub last_note: u64,
    pub stuck_noted: String,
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
    /// Anything unreadable is a fresh record: the worst that loses is a check
    /// or a download done again.
    pub fn load(dir: &Path) -> Record {
        std::fs::read_to_string(dir.join("record.json"))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) {
        if let Ok(text) = serde_json::to_string_pretty(self) {
            store::write_atomic(&dir.join("record.json"), &text);
        }
    }

    /// Whether to look for a new version. A time in the future means the clock
    /// was moved, and waiting for it to catch up could take years.
    pub fn due(&self, now: u64) -> bool {
        let wait = if self.partial { RESUME_AFTER } else { CHECK_EVERY };
        self.last_try == 0 || self.last_try > now || now.saturating_sub(self.last_try) >= wait
    }

    pub fn given_up(&self, version: &str) -> bool {
        self.tries.get(version).is_some_and(|&tries| tries >= TRIES)
    }

    /// Called once, before Chromium loads. `alone` is false when another Tangle
    /// is open: this process then only hands it an address, which is not a start
    /// and no time to move files. The caller saves the record before acting.
    pub fn launch(&mut self, running: Version, enabled: bool, alone: bool) -> Launch {
        if !alone {
            return Launch::Open;
        }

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
                return Launch::PutBack(attempt);
            }
            attempt.starts = attempt.starts.saturating_add(1);
            self.attempt = Some(attempt);
            // Another switch now would lose the way back.
            return Launch::Open;
        }

        match self.begin() {
            Some(waiting) => Launch::Switch(waiting),
            None => Launch::Open,
        }
    }

    /// A switch starts, at a launch or on quitting. The try is counted before
    /// any file moves, so that one which dies half way is counted too.
    pub fn begin(&mut self) -> Option<Waiting> {
        let waiting = self.waiting.clone()?;
        let version = &waiting.release.version;
        if self.given_up(version) {
            return None;
        }
        *self.tries.entry(version.clone()).or_default() += 1;
        self.attempt = Some(Attempt { version: version.clone(), old: None, starts: 0 });
        Some(waiting)
    }

    /// The first frame is drawn, so the running version works. Returns it when
    /// this was its first time.
    pub fn opened(&mut self, running: Version) -> Option<Version> {
        self.drop_stale(running);
        let attempt = self.attempt.take_if(|attempt| attempt.version.parse() == Ok(running))?;
        self.tries.remove(&attempt.version);
        Some(running)
    }

    /// Forgets a waiting version there is no reason to switch to.
    fn drop_stale(&mut self, running: Version) {
        self.waiting.take_if(|waiting| !waiting.release.version.parse::<Version>().is_ok_and(|v| v > running));
    }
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

fn log_in(dir: &Path, line: &str) {
    let path = dir.join("log.txt");
    let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) else { return };
    let _ = writeln!(file, "{} {line}", store::now_secs());
    drop(file);

    let Ok(text) = std::fs::read_to_string(&path) else { return };
    if text.len() > LOG_LIMIT {
        // From the first line that starts inside the last half.
        let half = text.len() - text.len() / 2;
        let start = text.as_bytes()[half - 1..].iter().position(|&b| b == b'\n').map_or(text.len(), |at| half + at);
        store::write_atomic(&path, &text[start..]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::AppState;

    const HOUR: u64 = 3600;
    const NOW: u64 = 1_800_000_000;
    const RUNNING: Version = Version(2, 1, 0);

    fn waiting(version: &str) -> Waiting {
        let release = Release { version: version.into(), name: "tangle".into(), size: 1, sha256: "0".repeat(64) };
        Waiting { release, file: "tangle".into(), since: NOW }
    }

    /// A record with `version` downloaded and not yet installed.
    fn holding(version: &str) -> Record {
        Record { waiting: Some(waiting(version)), ..Record::default() }
    }

    /// A record left by a switch to the running version.
    fn switched(old: Option<&str>) -> Record {
        let attempt = Attempt { version: RUNNING.to_string(), old: old.map(PathBuf::from), starts: 0 };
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
        assert_eq!(record.launch(RUNNING, true, true), Launch::Switch(waiting("2.2.0")));
        assert_eq!(record.tries.get("2.2.0"), Some(&1));
        assert_eq!(record.attempt, Some(Attempt { version: "2.2.0".into(), old: None, starts: 0 }));
    }

    #[test]
    fn not_while_another_tangle_is_open() {
        for mut record in [holding("2.2.0"), switched(Some("old")), holding("2.0.0")] {
            let before = json(&record);
            assert_eq!(record.launch(RUNNING, true, false), Launch::Open);
            assert_eq!(json(&record), before);
        }
    }

    #[test]
    fn not_when_turned_off() {
        let mut record = holding("2.2.0");
        assert_eq!(record.launch(RUNNING, false, true), Launch::Open);
        assert_eq!(record.waiting, None);
        assert_eq!(record.attempt, None);

        // Turning updates off must not strand anyone on a broken version.
        let mut record = Record { waiting: Some(waiting("2.2.0")), ..switched(Some("old")) };
        assert_eq!(record.launch(RUNNING, false, true), Launch::Open);
        assert_eq!(record.waiting, None);
        assert_eq!(record.launch(RUNNING, false, true), Launch::Open);
        assert!(matches!(record.launch(RUNNING, false, true), Launch::PutBack(_)));
    }

    #[test]
    fn three_tries_and_no_more() {
        // The swap keeps failing: every launch is still the old version.
        let mut record = holding("2.2.0");
        for _ in 0..3 {
            assert!(matches!(record.launch(RUNNING, true, true), Launch::Switch(_)));
        }
        assert_eq!(record.launch(RUNNING, true, true), Launch::Open);
        assert_eq!(record.attempt, None);
        assert!(record.given_up("2.2.0"));
        assert_eq!(record.begin(), None);

        record.waiting = Some(waiting("2.3.0"));
        assert!(!record.given_up("2.3.0"));
        assert!(matches!(record.launch(RUNNING, true, true), Launch::Switch(_)));
        assert_eq!(record.tries.get("2.3.0"), Some(&1));
    }

    #[test]
    fn two_failed_starts_bring_the_old_one_back() {
        let mut record = switched(Some("old"));
        assert_eq!(record.launch(RUNNING, true, true), Launch::Open);
        assert_eq!(record.launch(RUNNING, true, true), Launch::Open);
        let attempt = Attempt { version: "2.1.0".into(), old: Some("old".into()), starts: 2 };
        assert_eq!(record.launch(RUNNING, true, true), Launch::PutBack(attempt));
        assert!(record.given_up("2.1.0"));
        assert_eq!(record.attempt, None);
        assert_eq!(record.waiting, None);
    }

    #[test]
    fn no_old_copy_no_way_back() {
        let mut record = switched(None);
        for _ in 0..300 {
            assert_eq!(record.launch(RUNNING, true, true), Launch::Open);
        }
        assert!(!record.given_up("2.1.0"));
    }

    #[test]
    fn a_drawn_frame_ends_the_attempt() {
        let mut record = switched(Some("old"));
        assert_eq!(record.opened(RUNNING), Some(RUNNING));
        assert_eq!(record.opened(RUNNING), None);
        assert_eq!(record.attempt, None);
        assert_eq!(record.waiting, None);
        assert_eq!(record.tries.get("2.1.0"), None);

        // Not an update: only what is of no use any more goes.
        let mut record = holding("2.0.0");
        assert_eq!(record.opened(RUNNING), None);
        assert_eq!(record.waiting, None);
        let mut record = holding("2.2.0");
        assert_eq!(record.opened(RUNNING), None);
        assert_eq!(record.waiting, Some(waiting("2.2.0")));
    }

    #[test]
    fn a_waiting_version_that_is_not_newer_is_dropped() {
        for version in ["2.1.0", "2.0.0", "not a version"] {
            let mut record = holding(version);
            assert_eq!(record.launch(RUNNING, true, true), Launch::Open);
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
}
