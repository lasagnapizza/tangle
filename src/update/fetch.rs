//! Getting the small list of a release and the big file it names.
//!
//! The file is big enough that the line will drop on some people, so what has
//! arrived is kept in a `.part` and asked for from there next time. None of it
//! is trusted until the whole of it has the signed size and digest.

use super::manifest::Release;
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use ureq::http::{HeaderMap, Response, header};

const CONNECT: Duration = Duration::from_secs(20);
/// How long the list and its signature may take together. They are so small that
/// only a server that means to keep us waiting needs longer.
const LIST: Duration = Duration::from_secs(2 * 60);
/// The list and its signature are far smaller than this.
const TEXT_LIMIT: u64 = 64 * 1024;
const TELL_EVERY: Duration = Duration::from_millis(100);

/// How slow a download may be. There is no limit on the whole of it: a slow line
/// gets there in the end.
struct Pace {
    /// How long a server may send nothing.
    quiet: Duration,
    /// At least so many bytes have to come in every stretch of this length. A
    /// byte now and then would otherwise go on for years, without a word to anyone.
    least: u64,
    stretch: Duration,
}

/// 3 KB a second, over three minutes.
const PACE: Pace = Pace { quiet: Duration::from_secs(60), least: 3 * 1024 * 180, stretch: Duration::from_secs(180) };

/// Why there is no file, or why it was not put in place.
#[derive(Clone, PartialEq, Debug)]
pub enum Miss {
    /// The line, the disk or the server. Another time it may work.
    Later(String),
    /// The file is there, and it is no good. Getting it again and again would
    /// cost people their line for nothing.
    Wrong(String),
}

impl From<String> for Miss {
    fn from(why: String) -> Miss {
        Miss::Later(why)
    }
}

impl From<&str> for Miss {
    fn from(why: &str) -> Miss {
        Miss::Later(why.into())
    }
}

impl std::fmt::Display for Miss {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (Miss::Later(why) | Miss::Wrong(why)) = self;
        f.write_str(why)
    }
}

pub const NOT_SIGNED: &str = "the file is not the one that was signed";

/// The list of a release at `url`, and its signature beside it.
pub fn list(url: &str) -> Result<(String, String), String> {
    list_within(url, LIST)
}

fn list_within(url: &str, limit: Duration) -> Result<(String, String), String> {
    let until = Instant::now() + limit;
    Ok((text(url, until)?, text(&format!("{url}.minisig"), until)?))
}

/// The text at `url`, at most 64 KB of it.
fn text(url: &str, until: Instant) -> Result<String, String> {
    let response = get(url, 0, PACE.quiet, Some(until.saturating_duration_since(Instant::now())))?;
    if response.status() != 200 {
        return Err(format!("the server answered {}", response.status()));
    }
    let mut bytes = Vec::new();
    // One more than allowed, to tell a file at the limit from one over it.
    let mut body = response.into_body().into_reader().take(TEXT_LIMIT + 1);
    body.read_to_end(&mut bytes).map_err(|e| format!("cut off: {e}"))?;
    if bytes.len() as u64 > TEXT_LIMIT {
        return Err("the file is too long".into());
    }
    String::from_utf8(bytes).map_err(|_| "the file is not text".into())
}

/// Ends with `dir/<version>-<name>`, checked. Gives up when `go_on` says false;
/// what arrived stays for next time.
pub fn file(
    url: &str,
    release: &Release,
    dir: &Path,
    progress: &dyn Fn(u64),
    go_on: &dyn Fn() -> bool,
) -> Result<PathBuf, Miss> {
    fetch(url, release, dir, progress, go_on, &PACE)
}

/// `file`, with the pace as a parameter so that a test does not have to sit
/// through minutes of it.
fn fetch(
    url: &str,
    release: &Release,
    dir: &Path,
    progress: &dyn Fn(u64),
    go_on: &dyn Fn() -> bool,
    pace: &Pace,
) -> Result<PathBuf, Miss> {
    let whole = dir.join(format!("{}-{}", release.version, release.name));
    let part = dir.join(format!("{}-{}.part", release.version, release.name));
    std::fs::create_dir_all(dir).map_err(disk)?;
    drop_other_parts(dir, &part);

    if whole.exists() {
        if check(&whole, release)? {
            progress(release.size);
            return Ok(whole);
        }
        std::fs::remove_file(&whole).map_err(disk)?;
    }

    let mut have = match std::fs::metadata(&part) {
        Ok(found) => found.len(),
        // Taking any other trouble for "nothing yet" would start over on top of it.
        Err(error) if error.kind() == ErrorKind::NotFound => 0,
        Err(error) => return Err(disk(error).into()),
    };
    if have > release.size {
        std::fs::remove_file(&part).map_err(disk)?;
        have = 0;
    }
    if have < release.size {
        download(url, release, &part, have, progress, go_on, pace)?;
    } else {
        progress(have);
    }

    if !check(&part, release)? {
        let _ = std::fs::remove_file(&part);
        return Err(Miss::Wrong(NOT_SIGNED.into()));
    }
    // On disk before it gets the name that says it is whole. Windows only
    // flushes a file opened for writing.
    OpenOptions::new().write(true).open(&part).and_then(|file| file.sync_all()).map_err(disk)?;
    std::fs::rename(&part, &whole).map_err(disk)?;
    Ok(whole)
}

/// Fills `part`, which holds `have` bytes, up to the size of the release. An
/// answer that is turned down before any of it is written leaves `part` as it
/// was: a network's sign-in page must not cost what has already arrived.
fn download(
    url: &str,
    release: &Release,
    part: &Path,
    mut have: u64,
    progress: &dyn Fn(u64),
    go_on: &dyn Fn() -> bool,
    pace: &Pace,
) -> Result<(), Miss> {
    let later = |why: &str| Err(Miss::Later(why.into()));
    if !go_on() {
        return later("stopped");
    }

    let mut response = get(url, have, pace.quiet, None)?;
    // A server that cannot go on from there is asked once for the whole file.
    let unusable = match response.status().as_u16() {
        416 => true,
        206 => content_range(response.headers()).is_none_or(|(start, _)| start != have),
        _ => false,
    };
    if have > 0 && unusable {
        std::fs::remove_file(part).map_err(disk)?;
        have = 0;
        response = get(url, have, pace.quiet, None)?;
    }

    let total = match response.status().as_u16() {
        // The whole file, whether or not only the rest was asked for.
        200 => {
            have = 0;
            header_text(response.headers(), header::CONTENT_LENGTH).and_then(|length| length.parse().ok())
        }
        206 => match content_range(response.headers()) {
            Some((start, total)) if start == have => total,
            _ => return later("the server sent another part of the file"),
        },
        _ => return later(&format!("the server answered {}", response.status())),
    };
    // A network's sign-in page answers 200 as if it were the file.
    let kind = header_text(response.headers(), header::CONTENT_TYPE).unwrap_or("").to_ascii_lowercase();
    if kind.starts_with("text/html") {
        return later("got a web page instead of the file");
    }
    if total.is_some_and(|total: u64| total != release.size) {
        return later("the server has a file of another size");
    }

    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .append(have > 0)
        .truncate(have == 0)
        .open(part)
        .map_err(disk)?;
    let mut body = response.into_body().into_reader();
    let mut buffer = vec![0; 64 * 1024];
    progress(have);
    let mut told = Instant::now();
    let mut stretch = (Instant::now(), have);
    loop {
        if !go_on() {
            return later("stopped");
        }
        if stretch.0.elapsed() >= pace.stretch {
            if have - stretch.1 < pace.least {
                return later("too slow to go on now");
            }
            stretch = (Instant::now(), have);
        }
        let n = body.read(&mut buffer).map_err(|e| format!("cut off: {e}"))?;
        if n == 0 {
            break;
        }
        if have + n as u64 > release.size {
            // Whatever this is, it is not the file. Nobody can tell which part of
            // it is wrong, so what came in earlier goes too.
            let _ = std::fs::remove_file(part);
            return Err(Miss::Wrong("the server sent more than the file".into()));
        }
        file.write_all(&buffer[..n]).map_err(disk)?;
        have += n as u64;
        if have == release.size || told.elapsed() >= TELL_EVERY {
            progress(have);
            told = Instant::now();
        }
    }
    if have < release.size {
        return later("cut off before the end");
    }
    Ok(())
}

/// Asks for `url` from byte `from` on, following redirects. Every status comes
/// back as a response, for the caller to judge. Nothing is sent that says who
/// is asking or which version they have. Each read may take `quiet`, and all of
/// it `limit`, if there is one.
fn get(url: &str, from: u64, quiet: Duration, limit: Option<Duration>) -> Result<Response<ureq::Body>, String> {
    let mut request = agent(url, quiet, limit).get(url);
    if from > 0 {
        request = request.header(header::RANGE, format!("bytes={from}-"));
    }
    request.call().map_err(|e| e.to_string())
}

fn agent(url: &str, quiet: Duration, limit: Option<Duration>) -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent("Tangle")
        .http_status_as_error(false)
        // Redirects too. Only a server of one's own, for testing, goes without.
        .https_only(url.starts_with("https://"))
        .timeout_global(limit)
        .timeout_connect(Some(CONNECT))
        // The head of an answer is as small as the list.
        .timeout_recv_response(Some(LIST))
        // Each read on its own. `timeout_recv_body` would limit the whole body.
        .timeout_per_read(Some(quiet))
        .build()
        .into()
}

fn header_text(headers: &HeaderMap, name: header::HeaderName) -> Option<&str> {
    headers.get(name)?.to_str().ok()
}

/// Where a partial answer starts and how long the whole file is, if it says:
/// `bytes 100-199/200`.
fn content_range(headers: &HeaderMap) -> Option<(u64, Option<u64>)> {
    let (range, total) = header_text(headers, header::CONTENT_RANGE)?.strip_prefix("bytes ")?.split_once('/')?;
    let start = range.split_once('-')?.0.parse().ok()?;
    Some((start, total.parse().ok()))
}

/// Whether the file is the signed one, read back from disk so that one which
/// took several goes is checked as a whole. An `Err` is a file that could not be
/// read, which says nothing about what is in it.
fn check(path: &Path, release: &Release) -> Result<bool, String> {
    is_signed(File::open(path).map_err(disk)?, release)
}

/// The same for a file that is open, from where it is to its end.
pub fn is_signed(file: File, release: &Release) -> Result<bool, String> {
    let mut file = Hashed::new(file);
    let mut buffer = vec![0; 64 * 1024];
    while file.read(&mut buffer).map_err(disk)? > 0 {}
    Ok(file.is(release))
}

/// Reads and hashes in one go, for a copy that is to be known to be the signed
/// file without being read again.
pub struct Hashed<R> {
    from: R,
    hasher: Sha256,
    size: u64,
}

impl<R: Read> Hashed<R> {
    pub fn new(from: R) -> Hashed<R> {
        Hashed { from, hasher: Sha256::new(), size: 0 }
    }

    /// Whether what was read is the file of `release`.
    pub fn is(self, release: &Release) -> bool {
        self.size == release.size && hex(&self.hasher.finalize()) == release.sha256
    }
}

impl<R: Read> Read for Hashed<R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let n = self.from.read(buffer)?;
        self.hasher.update(&buffer[..n]);
        self.size += n as u64;
        Ok(n)
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Unfinished downloads of anything else will never be finished. The folder
/// holds other things, which are left alone.
fn drop_other_parts(dir: &Path, ours: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path != ours && path.extension().is_some_and(|e| e == "part") {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn disk(error: std::io::Error) -> String {
    format!("could not use the download folder: {error}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::io::{BufRead, BufReader};
    use std::net::{TcpListener, TcpStream};
    use std::sync::{Arc, Mutex};
    use std::thread::sleep;

    /// Long enough to arrive in several reads.
    const SIZE: usize = 300_000;

    fn body() -> Vec<u8> {
        (0..SIZE).map(|i| (i % 251) as u8).collect()
    }

    fn release() -> Release {
        Release { version: "2.2.0".into(), name: "app".into(), size: SIZE as u64, sha256: digest(&body()) }
    }

    fn digest(bytes: &[u8]) -> String {
        hex(&Sha256::digest(bytes))
    }

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let path = std::env::temp_dir().join(format!("tangle-fetch-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Folder(path)
        }

        fn part(&self) -> PathBuf {
            self.0.join("2.2.0-app.part")
        }

        fn whole(&self) -> PathBuf {
            self.0.join("2.2.0-app")
        }

        fn names(&self) -> Vec<String> {
            let entries = std::fs::read_dir(&self.0).unwrap();
            let mut names: Vec<String> = entries.map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            names.sort();
            names
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    struct Server {
        url: String,
        /// The head of every request, in lower case.
        requests: Arc<Mutex<Vec<String>>>,
    }

    impl Server {
        fn requests(&self) -> Vec<String> {
            self.requests.lock().unwrap().clone()
        }
    }

    /// Answers one connection after another with `answer`, then closes it.
    fn serve(answer: impl Fn(&str, &mut TcpStream) + Send + 'static) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = requests.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut head = String::new();
                while !head.ends_with("\r\n\r\n") && reader.read_line(&mut head).unwrap() > 0 {}
                let head = head.to_lowercase();
                seen.lock().unwrap().push(head.clone());
                answer(&head, &mut stream);
            }
        });
        Server { url, requests }
    }

    /// A client that has heard enough hangs up, so a failed write is no news.
    fn send(stream: &mut TcpStream, status: &str, headers: &str, body: &[u8]) {
        let _ = write!(stream, "HTTP/1.1 {status}\r\nConnection: close\r\n{headers}\r\n");
        let _ = stream.write_all(body);
    }

    fn range_start(head: &str) -> Option<usize> {
        let line = head.lines().find_map(|line| line.strip_prefix("range: bytes="))?;
        line.trim_end_matches('-').parse().ok()
    }

    /// A server that can resume, and drops the line after `limit` bytes of an answer.
    fn give(head: &str, stream: &mut TcpStream, body: &[u8], limit: usize) {
        let (status, start, range) = match range_start(head) {
            Some(start) => {
                let range = format!("Content-Range: bytes {start}-{}/{}\r\n", body.len() - 1, body.len());
                ("206 Partial Content", start, range)
            }
            None => ("200 OK", 0, String::new()),
        };
        let rest = &body[start..];
        let headers = format!("{range}Content-Length: {}\r\n", rest.len());
        send(stream, status, &headers, &rest[..rest.len().min(limit)]);
    }

    fn fetch_from(server: &Server, folder: &Folder) -> Result<PathBuf, Miss> {
        file(&server.url, &release(), &folder.0, &|_| {}, &|| true)
    }

    #[test]
    fn a_whole_file() {
        let server = serve(|head, stream| give(head, stream, &body(), SIZE));
        let folder = Folder::new("whole");
        for other in ["2.1.0-app.part", "2.2.0-other.part", "record.json", "log.txt", "2.1.0-app"] {
            std::fs::write(folder.0.join(other), "x").unwrap();
        }
        let in_hand = Cell::new(0);

        let got = file(&server.url, &release(), &folder.0, &|n| in_hand.set(n), &|| true);

        assert_eq!(got, Ok(folder.whole()));
        assert_eq!(std::fs::read(folder.whole()).unwrap(), body());
        assert_eq!(folder.names(), ["2.1.0-app", "2.2.0-app", "log.txt", "record.json"]);
        assert_eq!(in_hand.get(), SIZE as u64);
        let head = &server.requests()[0];
        assert!(head.contains("user-agent: tangle\r\n"), "{head}");
        assert!(!head.contains("cookie") && !head.contains("range"), "{head}");
    }

    #[test]
    fn goes_on_where_it_stopped() {
        let cut = Mutex::new(true);
        // Sends the client on first, as GitHub does.
        let server = serve(move |head, stream| {
            if head.starts_with("get /release ") {
                return send(stream, "302 Found", "Location: /elsewhere\r\nContent-Length: 0\r\n", b"");
            }
            let limit = if std::mem::replace(&mut *cut.lock().unwrap(), false) { SIZE / 2 } else { SIZE };
            give(head, stream, &body(), limit);
        });
        let folder = Folder::new("goes-on");
        let url = format!("{}/release", server.url);

        assert!(file(&url, &release(), &folder.0, &|_| {}, &|| true).is_err());
        assert_eq!(std::fs::read(folder.part()).unwrap(), body()[..SIZE / 2]);

        let told = Mutex::new(Vec::new());
        let progress = |n| told.lock().unwrap().push(n);
        assert_eq!(file(&url, &release(), &folder.0, &progress, &|| true), Ok(folder.whole()));
        assert_eq!(std::fs::read(folder.whole()).unwrap(), body());
        assert_eq!(told.lock().unwrap().first(), Some(&(SIZE as u64 / 2)));
        let requests = server.requests();
        let asked = format!("range: bytes={}-\r\n", SIZE / 2);
        assert!(requests[3].starts_with("get /elsewhere ") && requests[3].contains(&asked), "{requests:?}");
    }

    #[test]
    fn starts_over_when_the_server_cannot_resume() {
        // What a server might say to `Range` that is no use: the whole file, the
        // wrong part of it, or that there is no such part.
        for answer in ["200", "206", "416"] {
            let server = serve(move |head, stream| match (range_start(head), answer) {
                (Some(_), "206") => {
                    let headers = format!("Content-Range: bytes 0-{}/{SIZE}\r\nContent-Length: {SIZE}\r\n", SIZE - 1);
                    send(stream, "206 Partial Content", &headers, &body());
                }
                (Some(_), "416") => send(stream, "416 Range Not Satisfiable", "Content-Length: 0\r\n", b""),
                _ => send(stream, "200 OK", &format!("Content-Length: {SIZE}\r\n"), &body()),
            });
            let folder = Folder::new(&format!("starts-over-{answer}"));
            std::fs::write(folder.part(), &body()[..1000]).unwrap();

            assert_eq!(fetch_from(&server, &folder), Ok(folder.whole()), "{answer}");
            assert_eq!(std::fs::read(folder.whole()).unwrap(), body(), "{answer}");
            assert_eq!(server.requests().len(), if answer == "200" { 1 } else { 2 }, "{answer}");
        }
    }

    #[test]
    fn wrong_bytes_are_thrown_away() {
        const PAGE: &[u8] = b"<html>Sign in to the network</html>";
        let answers: [(&str, String, Vec<u8>); 4] = [
            ("changed", format!("Content-Length: {SIZE}\r\n"), vec![0; SIZE]),
            ("page", format!("Content-Type: text/html\r\nContent-Length: {}\r\n", PAGE.len()), PAGE.to_vec()),
            ("page-of-unknown-length", "Content-Type: Text/HTML; charset=utf-8\r\n".into(), PAGE.to_vec()),
            ("another-size", format!("Content-Length: {}\r\n", PAGE.len()), PAGE.to_vec()),
        ];
        for (name, headers, bytes) in answers {
            let server = serve(move |_, stream| send(stream, "200 OK", &headers, &bytes));
            let folder = Folder::new(name);

            // Only what arrived in full is known to be wrong and not the line's fault.
            let miss = fetch_from(&server, &folder).unwrap_err();
            assert_eq!(matches!(miss, Miss::Wrong(_)), name == "changed", "{name}: {miss}");
            assert_eq!(folder.names(), [""; 0], "{name}");
        }
    }

    #[test]
    fn too_much_is_cut_off() {
        // No length given, so only counting what arrives can tell.
        let server = serve(|_, stream| send(stream, "200 OK", "", &[body(), body()].concat()));
        let folder = Folder::new("too-much");
        let most = Cell::new(0);
        let go_on = || {
            most.set(most.get().max(std::fs::metadata(folder.part()).map_or(0, |m| m.len())));
            true
        };

        assert!(file(&server.url, &release(), &folder.0, &|_| {}, &go_on).is_err());
        assert!(most.get() > 0 && most.get() <= SIZE as u64, "{}", most.get());
        assert_eq!(folder.names(), [""; 0]);
    }

    #[test]
    fn stops_when_told() {
        let server = serve(|head, stream| give(head, stream, &body(), SIZE));
        let folder = Folder::new("stops");
        let go_on = || std::fs::metadata(folder.part()).map_or(true, |m| m.len() == 0);

        assert!(file(&server.url, &release(), &folder.0, &|_| {}, &go_on).is_err());

        let kept = std::fs::read(folder.part()).unwrap();
        assert!(!kept.is_empty() && kept.len() < SIZE, "{}", kept.len());
        assert_eq!(kept, body()[..kept.len()]);
        assert!(!folder.whole().exists());
    }

    #[test]
    fn a_file_already_there_is_checked_not_fetched() {
        let server = serve(|head, stream| give(head, stream, &body(), SIZE));
        let folder = Folder::new("already-there");
        for there in [folder.whole(), folder.part()] {
            std::fs::write(&there, body()).unwrap();
            let in_hand = Cell::new(0);
            let got = file(&server.url, &release(), &folder.0, &|n| in_hand.set(n), &|| true);
            assert_eq!(got, Ok(folder.whole()));
            assert_eq!(in_hand.get(), SIZE as u64);
            assert_eq!(folder.names(), ["2.2.0-app"]);
            std::fs::remove_file(folder.whole()).unwrap();
        }
        assert_eq!(server.requests().len(), 0);

        // One that does not check out is fetched again.
        std::fs::write(folder.whole(), "damaged").unwrap();
        assert_eq!(fetch_from(&server, &folder), Ok(folder.whole()));
        assert_eq!(std::fs::read(folder.whole()).unwrap(), body());
    }

    #[test]
    fn a_sign_in_page_leaves_the_part_alone() {
        const PAGE: &str = "<html>Sign in to the network</html>";
        let half = SIZE / 2;
        for (name, status, headers) in [
            ("portal", "200 OK", "Content-Type: text/html\r\n".to_string()),
            ("portal-size", "200 OK", format!("Content-Length: {}\r\n", PAGE.len())),
            ("portal-range", "206 Partial Content", format!("Content-Range: bytes {half}-{half}/{}\r\n", half + 1)),
        ] {
            let first = Mutex::new(true);
            let server = serve(move |head, stream| {
                if std::mem::replace(&mut *first.lock().unwrap(), false) {
                    send(stream, status, &headers, PAGE.as_bytes());
                } else {
                    give(head, stream, &body(), SIZE);
                }
            });
            let folder = Folder::new(name);
            std::fs::write(folder.part(), &body()[..half]).unwrap();

            assert!(fetch_from(&server, &folder).is_err(), "{name}");
            assert_eq!(std::fs::read(folder.part()).unwrap(), body()[..half], "{name}");

            assert_eq!(fetch_from(&server, &folder), Ok(folder.whole()), "{name}");
            assert!(server.requests()[1].contains(&format!("range: bytes={half}-\r\n")), "{name}");
        }
    }

    #[test]
    fn an_error_status_keeps_the_part() {
        let server = serve(|_, stream| send(stream, "500 Internal Server Error", "Content-Length: 0\r\n", b""));
        let folder = Folder::new("error-status");
        std::fs::write(folder.part(), &body()[..1000]).unwrap();

        assert!(fetch_from(&server, &folder).is_err());
        assert_eq!(std::fs::read(folder.part()).unwrap(), body()[..1000]);
    }

    #[test]
    fn a_part_that_cannot_be_right_is_thrown_away() {
        let server = serve(|head, stream| give(head, stream, &body(), SIZE));

        // Longer than the release: nothing to go on from.
        let folder = Folder::new("oversized");
        std::fs::write(folder.part(), vec![0; SIZE + 1]).unwrap();
        assert_eq!(fetch_from(&server, &folder), Ok(folder.whole()));
        assert_eq!(std::fs::read(folder.whole()).unwrap(), body());
        assert!(!server.requests()[0].contains("range"));

        // All there, and wrong.
        let folder = Folder::new("full-and-wrong");
        std::fs::write(folder.part(), vec![0; SIZE]).unwrap();
        assert!(fetch_from(&server, &folder).is_err());
        assert_eq!(folder.names(), [""; 0]);
        assert_eq!(server.requests().len(), 1);
    }

    /// Permissions do not stop root, so this needs an ordinary user.
    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_be_used_is_kept() {
        use std::os::unix::fs::PermissionsExt;
        let allow = |path: &Path, mode| std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
        let server = serve(|head, stream| give(head, stream, &body(), SIZE));
        let folder = Folder::new("locked");

        // Unreadable when finished or complete, unwritable when half done.
        for (path, length, mode) in [(folder.whole(), SIZE, 0), (folder.part(), SIZE, 0), (folder.part(), 1000, 0o400)] {
            std::fs::write(&path, &body()[..length]).unwrap();
            allow(&path, mode);
            assert!(fetch_from(&server, &folder).is_err(), "{length} {mode:o}");
            allow(&path, 0o600);
            assert_eq!(std::fs::read(&path).unwrap(), body()[..length], "{length} {mode:o}");
            std::fs::remove_file(&path).unwrap();
        }
    }

    /// `/dev/full` takes no byte, like a disk with no room.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_full_disk_leaves_the_part() {
        let server = serve(|head, stream| give(head, stream, &body(), SIZE));
        let folder = Folder::new("full-disk");
        std::os::unix::fs::symlink("/dev/full", folder.part()).unwrap();

        assert!(fetch_from(&server, &folder).is_err());
        assert_eq!(folder.names(), ["2.2.0-app.part"]);
    }

    #[test]
    fn silence_ends_a_call_and_slowness_does_not() {
        let quiet = Duration::from_millis(250);
        // Longer than `quiet` from start to end, never that long without a byte.
        let slow = serve(|_, stream| {
            send(stream, "200 OK", &format!("Content-Length: {SIZE}\r\n"), b"");
            for piece in body().chunks(SIZE / 8) {
                sleep(Duration::from_millis(50));
                let _ = stream.write_all(piece);
            }
        });
        let folder = Folder::new("slow");
        let pace = Pace { quiet, ..PACE };
        let got = fetch(&slow.url, &release(), &folder.0, &|_| {}, &|| true, &pace);
        assert_eq!(got, Ok(folder.whole()));

        let silent = serve(|_, stream| {
            send(stream, "200 OK", &format!("Content-Length: {SIZE}\r\n"), &body()[..1000]);
            sleep(Duration::from_secs(5));
        });
        let folder = Folder::new("silent");
        let began = Instant::now();
        assert!(fetch(&silent.url, &release(), &folder.0, &|_| {}, &|| true, &pace).is_err());
        assert!(began.elapsed() < Duration::from_secs(3));
        assert_eq!(std::fs::read(folder.part()).unwrap(), body()[..1000]);
    }

    #[test]
    fn a_small_text_file_has_a_limit() {
        let server = serve(|head, stream| {
            let length = if head.starts_with("get /big ") { TEXT_LIMIT as usize + 1 } else { TEXT_LIMIT as usize };
            let status = if head.starts_with("get /gone ") { "404 Not Found" } else { "200 OK" };
            send(stream, status, &format!("Content-Length: {length}\r\n"), &vec![b'a'; length]);
        });
        let text = |path| text(&format!("{}{path}", server.url), Instant::now() + LIST);
        assert_eq!(text("/").map(|t| t.len() as u64), Ok(TEXT_LIMIT));
        assert!(text("/big").is_err());
        assert!(text("/gone").is_err());
    }

    /// Sends a byte every now and then, for five seconds: never quiet for long.
    fn drip(stream: &mut TcpStream) {
        for _ in 0..100 {
            sleep(Duration::from_millis(50));
            if stream.write_all(b"x").is_err() {
                break;
            }
        }
    }

    #[test]
    fn a_server_that_drips_does_not_hold_up_a_check() {
        // The list, its signature, or already the head of the answer.
        for slow in ["get /list ", "get /list.minisig ", "head"] {
            let server = serve(move |head, stream| {
                if slow == "head" {
                    let _ = write!(stream, "HTTP/1.1 200 OK\r\nX: ");
                    drip(stream);
                } else if head.starts_with(slow) {
                    send(stream, "200 OK", "Content-Length: 100\r\n", b"");
                    drip(stream);
                } else {
                    send(stream, "200 OK", "Content-Length: 1\r\n", b"x");
                }
            });
            let began = Instant::now();
            assert!(list_within(&format!("{}/list", server.url), Duration::from_millis(600)).is_err(), "{slow}");
            assert!(began.elapsed() < Duration::from_secs(3), "{slow}: {:?}", began.elapsed());
        }
    }

    #[test]
    fn a_download_that_hardly_moves_is_left_for_later() {
        let server = serve(|_, stream| {
            send(stream, "200 OK", &format!("Content-Length: {SIZE}\r\n"), &vec![b'x'; 1000]);
            drip(stream);
        });
        let folder = Folder::new("drips");
        let pace = Pace { least: 100, stretch: Duration::from_millis(400), ..PACE };
        let began = Instant::now();
        let why = fetch(&server.url, &release(), &folder.0, &|_| {}, &|| true, &pace).unwrap_err();
        assert!(matches!(&why, Miss::Later(why) if why.contains("slow")), "{why}");
        assert!(began.elapsed() < Duration::from_secs(3), "{:?}", began.elapsed());
        // What came is as good as any, and the next try goes on from there.
        let kept = std::fs::read(folder.part()).unwrap().len();
        assert!((1000..SIZE).contains(&kept), "{kept}");
    }

    /// Also after a redirect, which is how a download could be led off to one.
    #[test]
    fn a_safe_address_never_leads_to_an_unsafe_one() {
        let server = serve(|head, stream| give(head, stream, &body(), SIZE));
        let ask = |base| agent(base, PACE.quiet, None).get(&server.url).call().is_ok();
        assert!(!ask("https://github.com/x"));
        assert_eq!(server.requests().len(), 0);
        assert!(ask(&server.url));
    }
}
