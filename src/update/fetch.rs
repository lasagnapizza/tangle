//! Getting the small list of a release and the big file it names.
//!
//! The file is big enough that the line will drop on some people, so what has
//! arrived is kept in a `.part` and asked for from there next time. None of it
//! is trusted until the whole of it has the signed size and digest.

use super::manifest::Release;
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use ureq::http::{HeaderMap, Response, header};

const CONNECT: Duration = Duration::from_secs(20);
/// How long a server may send nothing. There is no limit on the whole: a slow
/// line gets there in the end.
const QUIET: Duration = Duration::from_secs(60);
/// The list and its signature are far smaller than this.
const TEXT_LIMIT: u64 = 64 * 1024;
const TELL_EVERY: Duration = Duration::from_millis(100);

/// The text at `url`, at most 64 KB of it.
pub fn text(url: &str) -> Result<String, String> {
    let response = get(url, 0, QUIET)?;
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
) -> Result<PathBuf, String> {
    fetch(url, release, dir, progress, go_on, QUIET)
}

/// `file`, with the silence it puts up with as a parameter so that a test does
/// not have to sit through a minute of it.
fn fetch(
    url: &str,
    release: &Release,
    dir: &Path,
    progress: &dyn Fn(u64),
    go_on: &dyn Fn() -> bool,
    quiet: Duration,
) -> Result<PathBuf, String> {
    let whole = dir.join(format!("{}-{}", release.version, release.name));
    let part = dir.join(format!("{}-{}.part", release.version, release.name));
    std::fs::create_dir_all(dir).map_err(disk)?;
    drop_other_parts(dir, &part);

    if whole.exists() {
        if check(&whole, release).is_ok() {
            return Ok(whole);
        }
        std::fs::remove_file(&whole).map_err(disk)?;
    }

    let mut have = std::fs::metadata(&part).map_or(0, |m| m.len());
    if have > release.size {
        std::fs::remove_file(&part).map_err(disk)?;
        have = 0;
    }
    if have < release.size {
        download(url, release, &part, have, progress, go_on, quiet)?;
    }

    if let Err(error) = check(&part, release) {
        let _ = std::fs::remove_file(&part);
        return Err(error);
    }
    std::fs::rename(&part, &whole).map_err(disk)?;
    Ok(whole)
}

/// Fills `part`, which holds `have` bytes, up to the size of the release. What
/// cannot be the release is removed, what is only unfinished stays.
fn download(
    url: &str,
    release: &Release,
    part: &Path,
    mut have: u64,
    progress: &dyn Fn(u64),
    go_on: &dyn Fn() -> bool,
    quiet: Duration,
) -> Result<(), String> {
    let wrong = |why: &str| {
        let _ = std::fs::remove_file(part);
        Err(why.to_string())
    };
    if !go_on() {
        return Err("stopped".into());
    }

    let mut response = get(url, have, quiet)?;
    // A server that cannot go on from there is asked once for the whole file.
    let unusable = match response.status().as_u16() {
        416 => true,
        206 => content_range(response.headers()).is_none_or(|(start, _)| start != have),
        _ => false,
    };
    if have > 0 && unusable {
        std::fs::remove_file(part).map_err(disk)?;
        have = 0;
        response = get(url, have, quiet)?;
    }

    let total = match response.status().as_u16() {
        // The whole file, whether or not only the rest was asked for.
        200 => {
            have = 0;
            header_text(response.headers(), header::CONTENT_LENGTH).and_then(|length| length.parse().ok())
        }
        206 => match content_range(response.headers()) {
            Some((start, total)) if start == have => total,
            _ => return Err("the server sent another part of the file".into()),
        },
        _ => return Err(format!("the server answered {}", response.status())),
    };
    // A network's sign-in page answers 200 as if it were the file.
    if header_text(response.headers(), header::CONTENT_TYPE).is_some_and(|kind| kind.starts_with("text/html")) {
        return wrong("got a web page instead of the file");
    }
    if total.is_some_and(|total: u64| total != release.size) {
        return wrong("the server has a file of another size");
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
    let mut told: Option<Instant> = None;
    loop {
        if !go_on() {
            return Err("stopped".into());
        }
        let n = body.read(&mut buffer).map_err(|e| format!("cut off: {e}"))?;
        if n == 0 {
            break;
        }
        if have + n as u64 > release.size {
            return wrong("the server sent more than the file");
        }
        file.write_all(&buffer[..n]).map_err(disk)?;
        have += n as u64;
        if have == release.size || told.is_none_or(|at| at.elapsed() >= TELL_EVERY) {
            progress(have);
            told = Some(Instant::now());
        }
    }
    if have < release.size {
        return Err("cut off before the end".into());
    }
    Ok(())
}

/// Asks for `url` from byte `from` on, following redirects. Every status comes
/// back as a response, for the caller to judge. Nothing is sent that says who
/// is asking or which version they have.
fn get(url: &str, from: u64, quiet: Duration) -> Result<Response<ureq::Body>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .user_agent("Tangle")
        .http_status_as_error(false)
        .timeout_connect(Some(CONNECT))
        // Each read on its own. `timeout_recv_body` would limit the whole body.
        .timeout_per_read(Some(quiet))
        .build()
        .into();
    let mut request = agent.get(url);
    if from > 0 {
        request = request.header(header::RANGE, format!("bytes={from}-"));
    }
    request.call().map_err(|e| e.to_string())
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

/// Read back from disk, so a file that took several goes is checked as a whole.
fn check(path: &Path, release: &Release) -> Result<(), String> {
    let mut file = File::open(path).map_err(disk)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    let mut size = 0;
    loop {
        let n = file.read(&mut buffer).map_err(disk)?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
        size += n as u64;
    }
    if size != release.size || hex(&hasher.finalize()) != release.sha256 {
        return Err("the file is not the one that was signed".into());
    }
    Ok(())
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

    fn fetch_from(server: &Server, folder: &Folder) -> Result<PathBuf, String> {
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

        assert_eq!(file(&url, &release(), &folder.0, &|_| {}, &|| true), Ok(folder.whole()));
        assert_eq!(std::fs::read(folder.whole()).unwrap(), body());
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
            ("page-of-unknown-length", "Content-Type: text/html; charset=utf-8\r\n".into(), PAGE.to_vec()),
            ("another-size", format!("Content-Length: {}\r\n", PAGE.len()), PAGE.to_vec()),
        ];
        for (name, headers, bytes) in answers {
            let server = serve(move |_, stream| send(stream, "200 OK", &headers, &bytes));
            let folder = Folder::new(name);

            assert!(fetch_from(&server, &folder).is_err(), "{name}");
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
            assert_eq!(fetch_from(&server, &folder), Ok(folder.whole()));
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
        let got = fetch(&slow.url, &release(), &folder.0, &|_| {}, &|| true, quiet);
        assert_eq!(got, Ok(folder.whole()));

        let silent = serve(|_, stream| {
            send(stream, "200 OK", &format!("Content-Length: {SIZE}\r\n"), &body()[..1000]);
            sleep(Duration::from_millis(1000));
        });
        let folder = Folder::new("silent");
        let began = Instant::now();
        assert!(fetch(&silent.url, &release(), &folder.0, &|_| {}, &|| true, quiet).is_err());
        assert!(began.elapsed() < Duration::from_millis(900));
        assert_eq!(std::fs::read(folder.part()).unwrap(), body()[..1000]);
    }

    #[test]
    fn a_small_text_file_has_a_limit() {
        let server = serve(|head, stream| {
            let length = if head.starts_with("get /big ") { TEXT_LIMIT as usize + 1 } else { TEXT_LIMIT as usize };
            let status = if head.starts_with("get /gone ") { "404 Not Found" } else { "200 OK" };
            send(stream, status, &format!("Content-Length: {length}\r\n"), &vec![b'a'; length]);
        });
        assert_eq!(text(&server.url).map(|t| t.len() as u64), Ok(TEXT_LIMIT));
        assert!(text(&format!("{}/big", server.url)).is_err());
        assert!(text(&format!("{}/gone", server.url)).is_err());
    }
}
