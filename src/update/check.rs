//! Deciding: what the newest release is, whether to get it, and getting it.
//!
//! A check is handed the record and the source, and changes only that record.
//! Whose record it is and what becomes of the files is `updater`'s business.

use super::install::{self, Install};
use super::manifest::{Refusal, Release, Signed, Version};
use super::record::{Record, Waiting};
use super::updater::Updater;
use super::fetch::Miss;
use super::{Status, fetch};
use std::path::PathBuf;
#[cfg(unix)]
use std::{
    io::{BufRead, BufReader, Read},
    os::unix::process::CommandExt,
    path::Path,
    process::{Command, ExitStatus, Stdio},
    sync::atomic::{AtomicU32, Ordering},
    sync::mpsc::Receiver,
    time::{Duration, Instant},
};

pub const RELEASES: &str = "https://github.com/lasagnapizza/tangle/releases";

/// Where releases come from, so that a test can say what is there.
pub(super) trait Source {
    /// The newest release, its signature checked, and the list that says so.
    fn latest(&self) -> Result<(Release, Signed), String>;
    /// Downloads it.
    fn fetch(&self, release: &Release) -> Result<PathBuf, Miss>;
    /// Makes what was downloaded ready to be switched to, and sees that it runs
    /// on this system.
    fn prepare(&self, release: &Release, file: PathBuf) -> Result<PathBuf, String>;
}

/// The releases on GitHub, or on a server laid out like it.
pub(super) struct Releases<'a> {
    pub(super) base: &'a str,
    pub(super) keys: Vec<&'a str>,
    pub(super) updater: &'a Updater,
    pub(super) generation: u64,
}

impl Source for Releases<'_> {
    fn latest(&self) -> Result<(Release, Signed), String> {
        let (list, signature) = fetch::list(&format!("{}/latest/download/update.json", self.base))?;
        let signed = Signed { list, signature };
        let release = signed.read(&self.keys).map_err(|refusal| match refusal {
            Refusal::Signature => "the list is not signed by a known key",
            Refusal::Unreadable => "the list makes no sense",
            Refusal::NotForThisSystem => "the release has nothing for this system",
        })?;
        Ok((release, signed))
    }

    fn fetch(&self, release: &Release) -> Result<PathBuf, Miss> {
        // By version and not `latest`, which can move on in the meantime.
        let url = format!("{}/download/v{}/{}", self.base, release.version, release.name);
        let progress = |bytes| self.updater.progress(self.generation, release, bytes);
        let go_on = || self.updater.listens_to(self.generation);
        fetch::file(&url, release, &self.updater.dir, &progress, &go_on)
    }

    #[cfg(unix)]
    fn prepare(&self, release: &Release, file: PathBuf) -> Result<PathBuf, String> {
        let go_on = || self.updater.listens_to(self.generation);
        let ready = match &self.updater.install {
            #[cfg(target_os = "macos")]
            Install::Mac(app) => {
                let tools = super::bundle::Tools { go_on: &go_on, ..super::bundle::Tools::OF_THE_SYSTEM };
                super::bundle::prepare(&file, &self.updater.dir, app, &release.version, &tools)
            }
            _ => make_runnable(&file)
                .and_then(|()| try_out(&file, &release.version, TRIAL, &go_on))
                .map(|()| file.clone()),
        };
        if ready.is_err() {
            // Back to a finished download that nothing has looked at. The next
            // try then needs no server, and it goes when the others like it go.
            let mut part = file.clone().into_os_string();
            part.push(".part");
            let _ = std::fs::rename(&file, part);
        }
        ready
    }

    #[cfg(not(unix))]
    fn prepare(&self, _release: &Release, file: PathBuf) -> Result<PathBuf, String> {
        Ok(file)
    }
}

/// How long a new version may take to say its version. It has to load all of
/// Chromium's library for it, on a machine that may be busy.
#[cfg(unix)]
pub(super) const TRIAL: Duration = Duration::from_secs(60);

#[cfg(unix)]
fn make_runnable(file: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755))
        .map_err(|e| format!("could not make it a program: {e}"))
}

/// Starts the new version once, only to say its version. A system too old for
/// it shows here, while the working copy is still in place.
#[cfg(unix)]
pub(super) fn try_out(file: &Path, version: &str, limit: Duration, go_on: &dyn Fn() -> bool) -> Result<(), String> {
    match version_of(file, limit, go_on)? {
        said if said.to_string() == version => Ok(()),
        other => Err(format!("it says it is {other} and not {version}")),
    }
}

/// Asks a Tangle on disk for its version by starting it.
///
/// It can be one from before `--version`, which would open as usual. Without a
/// screen it can't, and it is given a folder other than the real one to fill. A
/// Mac has no way to take the screen away: there it opens until time is up.
#[cfg(unix)]
pub(super) fn version_of(file: &Path, limit: Duration, go_on: &dyn Fn() -> bool) -> Result<Version, String> {
    let mut command = super::switch::from_outside(file);
    // Or AppImageLauncher would ask what to do with a new AppImage.
    command.arg("--version").env("APPIMAGELAUNCHER_DISABLE", "1");
    for name in ["DISPLAY", "WAYLAND_DISPLAY", "WAYLAND_SOCKET", "XDG_RUNTIME_DIR"] {
        command.env_remove(name);
    }
    static ASKED: AtomicU32 = AtomicU32::new(0);
    let count = ASKED.fetch_add(1, Ordering::Relaxed);
    let home = std::env::temp_dir().join(format!("tangle-asked-{}-{count}", std::process::id()));
    command.env("TANGLE_HOME", &home);
    let ended = run(&mut command, limit, go_on);
    super::updater::remove(&home);
    let output = ended?;

    let mut words = Vec::new();
    for line in output.said() {
        if output.status.success()
            && let Some(version) = a_version(&line)
        {
            return Ok(version);
        }
        words.push(line);
    }
    words.extend(output.complained());
    Err(format!("--version ended with {} and no version: {}", output.status, on_one_line(&words)))
}

/// What a program that has ended left behind.
#[cfg(unix)]
pub(super) struct Output {
    pub status: ExitStatus,
    said: Receiver<String>,
    complained: Receiver<String>,
    until: Instant,
}

#[cfg(unix)]
impl Output {
    /// The lines it wrote. All of it is written by now, but the end may not
    /// come: an AppImage's mount can hold on to the other side. So line by line,
    /// and not for ever.
    pub fn said(&self) -> impl Iterator<Item = String> {
        self.lines(&self.said)
    }

    /// The same for what it wrote about errors.
    pub fn complained(&self) -> impl Iterator<Item = String> {
        self.lines(&self.complained)
    }

    fn lines(&self, output: &Receiver<String>) -> impl Iterator<Item = String> {
        std::iter::from_fn(|| output.recv_timeout(self.until.saturating_duration_since(Instant::now())).ok())
    }
}

/// For a log that has one line for each step.
#[cfg(unix)]
pub(super) fn on_one_line(lines: &[String]) -> String {
    lines.iter().flat_map(|line| line.split_whitespace()).collect::<Vec<_>>().join(" ")
}

/// Runs a program to its end. One that takes too long, or that nobody waits for
/// any more, is stopped together with what it started.
#[cfg(unix)]
pub(super) fn run(command: &mut Command, limit: Duration, go_on: &dyn Fn() -> bool) -> Result<Output, String> {
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    // A group of its own, to be stopped as one.
    let mut child = super::switch::spawn(command.process_group(0)).map_err(|e| format!("it does not start: {e}"))?;
    let said = read_aside(child.stdout.take());
    let complained = read_aside(child.stderr.take());

    let started = Instant::now();
    let ended = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if !go_on() => break Err("stopped".to_string()),
            Ok(None) if started.elapsed() >= limit => break Err(format!("no answer in {} s", limit.as_secs())),
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(e) => break Err(format!("it can't be waited for: {e}")),
        }
    };
    if ended.is_err() {
        unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL) };
        let _ = child.wait();
    }
    Ok(Output { status: ended?, said, complained, until: Instant::now() + Duration::from_secs(5) })
}

/// The version a line consists of, written as Tangle writes it.
#[cfg(unix)]
fn a_version(line: &str) -> Option<Version> {
    line.trim().parse().ok().filter(|version: &Version| version.to_string() == line.trim())
}

/// Reads what a program writes, so that it never waits for room to write more,
/// and passes on each line as it comes.
#[cfg(unix)]
fn read_aside(output: Option<impl Read + Send + 'static>) -> Receiver<String> {
    let (sender, receiver) = std::sync::mpsc::channel();
    let Some(output) = output else { return receiver };
    std::thread::spawn(move || {
        let mut output = BufReader::new(output.take(16 * 1024));
        let mut line = Vec::new();
        while output.read_until(b'\n', &mut line).is_ok_and(|read| read > 0) {
            if sender.send(String::from_utf8_lossy(&line).into_owned()).is_err() {
                break;
            }
            line.clear();
        }
    });
    receiver
}

/// Looks for a newer version and gets it. Only the record is changed: a file
/// that `waiting` no longer names is for the caller to delete, once the record
/// is saved.
pub(super) fn check(record: &mut Record, install: &Install, running: Version, now: u64, source: &dyn Source) -> Status {
    let found = look(record, install, running, now, source);
    record.last_try = now;
    record.under_way = false;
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
    let (release, signed) = source.latest()?;
    let version: Version = release.version.parse().map_err(|()| "the version makes no sense")?;
    record.newest = release.version.clone();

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

    if let Some(waiting) = &mut record.waiting
        && waiting.release == release
        && waiting.file.exists()
    {
        // From a Tangle that didn't keep the list yet.
        if !waiting.signed.is_kept() {
            waiting.signed = signed;
        }
        record.partial = false;
        return Ok(Status::Ready(version));
    }
    record.waiting.take_if(|waiting| !stays_until(waiting, &release));
    record.partial = true;
    let ready = source.fetch(&release).and_then(|file| source.prepare(&release, file).map_err(Miss::Wrong));
    let file = match ready {
        Ok(file) => file,
        Err(Miss::Later(why)) => return Err(why),
        Err(Miss::Wrong(why)) => {
            // As much a try as a switch that failed, so that it ends some time.
            let tries = record.tries.entry(release.version.clone()).or_default();
            *tries = tries.saturating_add(1);
            if !record.given_up(&release.version) {
                return Err(why);
            }
            record.waiting = None;
            record.partial = false;
            return Ok(Status::GaveUp(version));
        }
    };
    record.partial = false;
    record.waiting = Some(Waiting { release, file, since: now, signed });
    Ok(Status::Ready(version))
}

/// Whether what is waiting can still be switched to while `release` downloads.
/// Only an older version can: a newer one was unpublished, and the same one is
/// about to be replaced.
pub(super) fn stays_until(waiting: &Waiting, release: &Release) -> bool {
    let version = |release: &Release| release.version.parse::<Version>().ok();
    version(&waiting.release) < version(release) && waiting.file.exists()
}

/// The folder and the source made up here serve the tests of `updater` too.
#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::update::install::Stuck;
    use crate::update::manifest;
    use std::cell::Cell;
    use std::io::{BufRead, BufReader, Write};

    pub const HOUR: u64 = 3600;
    pub const NOW: u64 = 1_800_000_000;
    pub const RUNNING: Version = Version(2, 2, 0);
    pub const NEWER: Version = Version(2, 3, 0);

    /// `updates/` of one test, next to the folder its AppImage would be in.
    pub struct Folder(PathBuf);

    impl Folder {
        pub fn new(name: &str) -> Folder {
            let path = std::env::temp_dir().join(format!("tangle-update-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(path.join("updates")).unwrap();
            std::fs::create_dir_all(path.join("apps")).unwrap();
            Folder(path)
        }

        pub fn updates(&self) -> PathBuf {
            self.0.join("updates")
        }

        pub fn install(&self) -> Install {
            Install::AppImage(self.0.join("apps/Tangle.AppImage"))
        }

        pub fn updater(&self) -> Updater {
            Updater::new(self.updates(), self.install(), RUNNING, true, NOW, Box::new(|| {}))
        }

        /// Puts a file in `updates/`, as a finished download would.
        pub fn put(&self, name: &str) -> PathBuf {
            let path = self.updates().join(name);
            std::fs::write(&path, "x").unwrap();
            path
        }

        /// `version` downloaded an hour ago.
        pub fn waiting(&self, version: &str) -> Waiting {
            let release = release(version);
            Waiting { signed: sign(&release), release, file: self.put(version), since: NOW - HOUR }
        }

        /// An updater that finds `version` downloaded.
        pub fn holding(&self, version: &str) -> Updater {
            let record = Record { waiting: Some(self.waiting(version)), last_ok: NOW - HOUR, ..Record::default() };
            record.save(&self.updates()).unwrap();
            self.updater()
        }

        pub fn saved(&self) -> Record {
            Record::load(&self.updates())
        }

        pub fn names(&self) -> Vec<String> {
            let entries = std::fs::read_dir(self.updates()).unwrap();
            let mut names: Vec<String> = entries.map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            names.sort();
            names
        }

        pub fn log(&self) -> String {
            std::fs::read_to_string(self.updates().join("log.txt")).unwrap_or_default()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    pub fn release(version: &str) -> Release {
        Release { version: version.into(), name: "app".into(), size: 200, sha256: "0".repeat(64) }
    }

    /// The release that a file with these bytes is.
    pub fn release_of(version: &str, bytes: &[u8]) -> Release {
        use sha2::Digest;
        let sha256 = sha2::Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect();
        Release { size: bytes.len() as u64, sha256, ..release(version) }
    }

    fn pair() -> &'static minisign::KeyPair {
        static PAIR: std::sync::OnceLock<minisign::KeyPair> = std::sync::OnceLock::new();
        PAIR.get_or_init(|| {
            minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519).unwrap()
        })
    }

    /// The one that every copy in a test trusts.
    pub fn key() -> &'static str {
        static KEY: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        KEY.get_or_init(|| pair().pk.to_base64())
    }

    /// The signed list of a release that has only this one file.
    pub fn sign(release: &Release) -> Signed {
        let Release { version, name, size, sha256 } = release;
        let file = serde_json::json!({ "name": name, "size": size, "sha256": sha256 });
        let list = serde_json::json!({ "version": version, "files": { manifest::system(): file } }).to_string();
        let signature = minisign::sign(Some(&pair().pk), &pair().sk, list.as_bytes(), None, None).unwrap();
        Signed { list, signature: signature.into_string() }
    }

    pub type Fetch<'a> = Box<dyn Fn(&Release) -> Result<PathBuf, String> + 'a>;

    /// Answers with what a test says, and counts the downloads.
    pub struct Fake<'a> {
        latest: Result<Release, String>,
        fetch: Fetch<'a>,
        /// What the trial run says.
        pub runs: Result<(), String>,
        pub fetched: Cell<u32>,
    }

    impl<'a> Fake<'a> {
        pub fn new(version: &str, fetch: impl Fn(&Release) -> Result<PathBuf, String> + 'a) -> Self {
            Fake { latest: Ok(release(version)), fetch: Box::new(fetch), runs: Ok(()), fetched: Cell::new(0) }
        }

        /// A release whose download works.
        pub fn good(folder: &'a Folder, version: &str) -> Self {
            Fake::new(version, |release| Ok(folder.put(&release.version)))
        }

        pub fn unreachable() -> Self {
            Fake { latest: Err("a login page".into()), ..Fake::new("2.3.0", |_| panic!("nothing to fetch")) }
        }
    }

    impl Source for Fake<'_> {
        fn latest(&self) -> Result<(Release, Signed), String> {
            self.latest.clone().map(|release| (release.clone(), sign(&release)))
        }

        fn fetch(&self, release: &Release) -> Result<PathBuf, Miss> {
            self.fetched.set(self.fetched.get() + 1);
            (self.fetch)(release).map_err(Miss::Later)
        }

        fn prepare(&self, _release: &Release, file: PathBuf) -> Result<PathBuf, String> {
            self.runs.clone().map(|()| file)
        }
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
        let waiting = record.waiting.unwrap();
        assert_eq!((&waiting.release, &waiting.file, waiting.since), (&release("2.3.0"), &file, NOW));
        assert_eq!(waiting.signed.read(&[key()]), Ok(release("2.3.0")));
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

        // One from a Tangle that didn't keep the list is good once that is there.
        record.waiting.as_mut().unwrap().signed = Signed::default();
        assert_eq!(check(&mut record, &folder.install(), RUNNING, NOW, &source), Status::Ready(NEWER));
        assert_eq!((source.fetched.get(), record.waiting.as_ref().unwrap().signed.is_kept()), (0, true));

        // The same version with another file in it is another release.
        let source = Fake { latest: Ok(Release { size: 300, ..release("2.3.0") }), ..Fake::good(&folder, "2.3.0") };
        assert_eq!(check(&mut record, &folder.install(), RUNNING, NOW, &source), Status::Ready(NEWER));
        assert_eq!(source.fetched.get(), 1);
        assert_eq!(record.waiting.unwrap().release.size, 300);
    }

    #[test]
    fn one_that_does_not_run_here_is_given_up_after_three_tries() {
        let folder = Folder::new("does-not-run");
        let source = Fake { runs: Err("too old a system".into()), ..Fake::good(&folder, "2.3.0") };
        let mut record = Record::default();
        for tries in 1..3 {
            assert_eq!(check(&mut record, &folder.install(), RUNNING, NOW, &source), Status::Failed { last_ok: 0 });
            assert_eq!((record.tries.get("2.3.0"), &record.waiting), (Some(&tries), &None));
        }
        assert_eq!(check(&mut record, &folder.install(), RUNNING, NOW, &source), Status::GaveUp(NEWER));
        assert_eq!((record.waiting.clone(), record.partial), (None, false));
        assert_eq!(check(&mut record, &folder.install(), RUNNING, NOW, &source), Status::GaveUp(NEWER));
        assert_eq!(source.fetched.get(), 3);
    }

    #[cfg(unix)]
    fn try_script(name: &str, body: &str, limit: Duration, go_on: &dyn Fn() -> bool) -> Result<(), String> {
        let folder = Folder::new(name);
        let file = folder.put("app");
        std::fs::write(&file, format!("#!/bin/sh\n{body}\n")).unwrap();
        make_runnable(&file).unwrap();
        try_out(&file, "2.3.0", limit, go_on)
    }

    #[cfg(unix)]
    #[test]
    fn a_trial_run_has_to_say_its_version() {
        let limit = Duration::from_secs(20);
        let run = |body| try_script("trial", body, limit, &|| true);
        assert_eq!(run("[ \"$*\" = --version ] && echo noise && echo 2.3.0"), Ok(()));
        assert_eq!(run("[ \"$APPIMAGELAUNCHER_DISABLE\" = 1 ] && echo 2.3.0"), Ok(()));
        assert!(run("echo 2.3.01").unwrap_err().contains("2.3.01"));
        assert!(run("echo 2.4.0").unwrap_err().contains("2.4.0"));
        // One from before `--version` can neither open nor touch the real folder.
        let folder = Folder::new("trial-home");
        let home = folder.updates().join("home");
        let old = format!(
            "[ -z \"$DISPLAY$WAYLAND_DISPLAY\" ] && mkdir \"$TANGLE_HOME\" && echo \"$TANGLE_HOME\" > '{}' && echo 2.3.0",
            home.display()
        );
        assert_eq!(run(&old), Ok(()));
        let home = std::fs::read_to_string(home).unwrap();
        assert!(home.contains("tangle-asked-") && !std::path::Path::new(home.trim()).exists());
        assert!(run("echo 2.3.0; echo no such library >&2; exit 1").unwrap_err().contains("no such library"));
    }

    /// An AppImage's mount can outlive the program and hold on to its output.
    #[cfg(unix)]
    #[test]
    fn a_trial_run_is_over_when_the_version_is_said() {
        let started = Instant::now();
        let answer = try_script("held-pipe", "sleep 15 & echo 2.3.0", Duration::from_secs(20), &|| true);
        assert_eq!(answer, Ok(()));
        assert!(started.elapsed() < Duration::from_secs(4), "{:?}", started.elapsed());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_trial_run_that_hangs_is_stopped_with_what_it_started() {
        let folder = Folder::new("hangs");
        let pid = folder.updates().join("pid");
        let body = format!("sleep 300 & echo $! > '{}'; wait", pid.display());
        let gone = || {
            let pid = std::fs::read_to_string(&pid).unwrap();
            // A killed one can be a zombie for a moment.
            (0..200).any(|_| {
                std::thread::sleep(Duration::from_millis(10));
                let stat = std::fs::read_to_string(format!("/proc/{}/stat", pid.trim())).unwrap_or_default();
                stat.is_empty() || stat.contains(") Z ")
            })
        };
        let why = try_script("hangs-1", &body, Duration::from_secs(1), &|| true).unwrap_err();
        assert!(why.contains("no answer"), "{why}");
        assert!(gone());
        // Tangle is closed in the middle of it.
        std::fs::remove_file(&pid).unwrap();
        let started = std::time::Instant::now();
        let go_on = || !pid.exists() || std::fs::read_to_string(&pid).unwrap().is_empty();
        assert_eq!(try_script("hangs-2", &body, Duration::from_secs(60), &go_on), Err("stopped".into()));
        assert!(started.elapsed() < Duration::from_secs(20) && gone());
    }

    // The real source, against a server on this machine.

    const BODY: &[u8] = b"#!/bin/sh\necho 2.3.0\n";

    /// Serves a signed release of 2.3.0 whose file is `BODY`, but gives out
    /// `file`. Returns the address.
    fn publish(file: &'static [u8]) -> String {
        let Signed { list, signature } = sign(&release_of("2.3.0", BODY));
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
                    "/download/v2.3.0/app" => ("200 OK", file),
                    _ => ("404 Not Found", &b""[..]),
                };
                let _ = write!(stream, "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n", body.len());
                let _ = stream.write_all(body);
            }
        });
        base
    }

    #[test]
    fn a_signed_release_is_found_and_fetched() {
        let base = publish(BODY);
        let folder = Folder::new("real");
        let updater = folder.updater();
        let mut source = Releases { base: &base, keys: vec![], updater: &updater, generation: 0 };
        updater.turn(0, &source, &|| NOW);
        assert_eq!(updater.status(), Status::Failed { last_ok: 0 });

        source.keys = vec![key()];
        updater.turn(0, &source, &|| NOW);
        assert_eq!(updater.status(), Status::Ready(NEWER));
        let file = folder.saved().waiting.unwrap().file;
        assert_eq!(std::fs::read(&file).unwrap(), BODY);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o755);
        }
    }

    #[test]
    fn a_file_with_the_wrong_bytes_ends_in_giving_up() {
        // As long as the right one, or it would be turned down unread.
        let base = publish(b"#!/bin/sh\necho 6.6.6\n");
        let folder = Folder::new("wrong-bytes");
        let updater = folder.updater();
        let source = Releases { base: &base, keys: vec![key()], updater: &updater, generation: 0 };
        for tries in 1..=3 {
            updater.turn(0, &source, &|| NOW);
            let saved = folder.saved();
            // Nothing is there to go on with, so it is not all fetched again in an hour.
            assert_eq!((saved.tries.get("2.3.0"), saved.partial), (Some(&tries), false));
            assert!(!saved.due(NOW + 2 * HOUR) && saved.due(NOW + 24 * HOUR));
            assert_eq!(folder.names(), ["log.txt", "record.json"]);
        }
        assert_eq!(updater.status(), Status::GaveUp(NEWER));
        updater.turn(0, &source, &|| NOW);
        assert_eq!(folder.log().matches("getting 2.3.0").count(), 3, "{}", folder.log());
    }
}
