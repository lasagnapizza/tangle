//! Saving: one JSON file per board, a PNG per page for its last frame, a PNG
//! per site for its favicon, and a small state file for what was open.
//!
//! ```text
//! <data>/state.json            current board, minimap and settings
//! <data>/boards/<id>.json      a board: camera, cards, links
//! <data>/thumbs/<id>/<node>.png   (a frozen page's at full size)
//! <data>/favicons/<host>.png
//! <data>/profile/              Chromium's profile (cookies, logins)
//! <data>/updates/              a downloaded update, its record and its log
//! <data>/running.lock          held by the Tangle that is open
//! <data>/running.word          only on Windows: what that one is doing
//! ```

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Page,
    Note,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct SavedBoard {
    #[serde(default)]
    pub name: String,
    pub pan: [f32; 2],
    pub zoom: f32,
    pub next_id: u64,
    pub nodes: Vec<SavedNode>,
    pub edges: Vec<(u64, u64)>,
    /// A plain click on a link follows it in the same card. Without it, which is
    /// how a board starts, every link opens as a new card tied to its page.
    /// (Boards used to say `branch_all`, off unless asked for. That is no
    /// longer read: a board saved under the old default takes the new one.)
    #[serde(default)]
    pub open_here: bool,
    /// Seconds since the epoch, for ordering boards.
    #[serde(default)]
    pub updated: u64,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct SavedNode {
    pub id: u64,
    #[serde(default)]
    pub kind: Kind,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub color: u8,
    pub pos: [f32; 2],
    pub size: [f32; 2],
    /// Where a page was scrolled to, in CSS pixels.
    #[serde(default, skip_serializing_if = "is_origin")]
    pub scroll: [f32; 2],
    /// A page kept as a picture: it shows its saved frame and never loads.
    #[serde(default, skip_serializing_if = "is_false")]
    pub frozen: bool,
}

fn is_false(v: &bool) -> bool {
    !*v
}

fn is_zero(v: &u8) -> bool {
    *v == 0
}

fn is_origin(v: &[f32; 2]) -> bool {
    v[0] == 0.0 && v[1] == 0.0
}

#[derive(Serialize, Deserialize, Clone)]
pub struct AppState {
    pub board: u64,
    #[serde(default = "yes")]
    pub minimap: bool,
    /// Search engine key (see app::ENGINES).
    #[serde(default = "default_search")]
    pub search: String,
    /// Most pages kept live at once.
    #[serde(default = "default_live")]
    pub live_pages: usize,
    /// Whether newer versions are downloaded and installed.
    #[serde(default = "yes")]
    pub updates: bool,
    /// Text size per site, in percent, when it is not 100.
    #[serde(default)]
    pub text_sizes: std::collections::BTreeMap<String, u16>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            board: 0,
            minimap: true,
            search: default_search(),
            live_pages: default_live(),
            updates: true,
            text_sizes: Default::default(),
        }
    }
}

fn yes() -> bool {
    true
}

fn default_search() -> String {
    "duckduckgo".into()
}

fn default_live() -> usize {
    6
}

/// A board as the list under the board's name shows it.
#[derive(Clone)]
pub struct BoardInfo {
    pub id: u64,
    pub name: String,
    pub cards: usize,
    pub updated: u64,
}

pub fn data_dir() -> PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let dir = std::env::var_os("TANGLE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| dirs::data_dir().unwrap_or_else(|| ".".into()).join("tangle"));
        for sub in ["boards", "thumbs", "favicons"] {
            let _ = std::fs::create_dir_all(dir.join(sub));
        }
        migrate(&dir);
        dir
    })
    .clone()
}

/// The first version kept a single canvas in canvas.json: make it a board. That
/// is board 1, unless there is one already.
fn migrate(dir: &std::path::Path) {
    let old = dir.join("canvas.json");
    let Ok(text) = std::fs::read_to_string(&old) else { return };
    let Ok(mut board) = serde_json::from_str::<SavedBoard>(&text) else { return };
    if board.name.is_empty() {
        board.name = "My first board".into();
    }
    let Ok(text) = serde_json::to_string_pretty(&board) else { return };
    // The canvas's own pictures still lie in thumbs/ by number, and
    // new_board_id_in would take them for boards.
    let free = !dir.join("boards/1.json").exists() && !dir.join("thumbs/1").exists();
    let id = if free { 1 } else { new_board_id_in(dir) };
    let new = dir.join(format!("boards/{id}.json"));
    if write_atomic(&new, &text).is_err() {
        return;
    }
    // Left where it is, it would become one more board at every launch.
    if std::fs::rename(&old, dir.join("canvas.json.migrated")).is_err() {
        let _ = std::fs::remove_file(&new);
        return;
    }
    let thumbs = dir.join("thumbs").join(id.to_string());
    let _ = std::fs::create_dir_all(&thumbs);
    if let Ok(entries) = std::fs::read_dir(dir.join("thumbs")) {
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "png") {
                let _ = std::fs::rename(&p, thumbs.join(e.file_name()));
            }
        }
    }
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// A crash half way leaves the old file, not a cut one.
pub fn write_atomic(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, path)
}

/// The same, and also on the disk by the time this returns, so that not even a
/// power cut brings back the file from before. `sync` is `File::sync_all`, but
/// for a test that watches it.
pub fn write_synced(
    path: &std::path::Path,
    text: &str,
    sync: &dyn Fn(&std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = path.with_extension("tmp");
    let mut file = std::fs::File::create(&tmp)?;
    file.write_all(text.as_bytes())?;
    as_far_as_it_goes(|| sync(&file))?;
    drop(file);
    std::fs::rename(tmp, path)?;
    // The new name is in the folder, which Windows can't open as a file and
    // some network drives can't sync.
    if let Some(folder) = path.parent().filter(|_| cfg!(unix)) {
        let folder = std::fs::File::open(folder)?;
        return as_far_as_it_goes(|| sync(&folder));
    }
    Ok(())
}

/// Syncs, and starts over when a signal cuts in. Some network drives can't sync
/// at all, and that is no reason to fail.
pub fn as_far_as_it_goes(sync: impl Fn() -> std::io::Result<()>) -> std::io::Result<()> {
    use std::io::ErrorKind;
    loop {
        match sync() {
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) if matches!(e.kind(), ErrorKind::InvalidInput | ErrorKind::Unsupported) => return Ok(()),
            // A Mac has two numbers for this, and Rust only knows the other one.
            #[cfg(unix)]
            Err(e) if e.raw_os_error() == Some(libc::ENOTSUP) => return Ok(()),
            done => return done,
        }
    }
}

pub fn load_state() -> AppState {
    std::fs::read_to_string(data_dir().join("state.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save_state(state: &AppState) {
    if let Ok(text) = serde_json::to_string_pretty(state) {
        let _ = write_atomic(&data_dir().join("state.json"), &text);
    }
}

fn board_path(id: u64) -> PathBuf {
    data_dir().join("boards").join(format!("{id}.json"))
}

pub fn list_boards() -> Vec<BoardInfo> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(data_dir().join("boards")) else { return out };
    for e in entries.flatten() {
        let p = e.path();
        if p.extension().is_none_or(|x| x != "json") {
            continue;
        }
        let Some(id) = p.file_stem().and_then(|s| s.to_str()).and_then(|s| s.parse().ok()) else {
            continue;
        };
        if let Some(b) = load_board(id) {
            out.push(BoardInfo { id, name: b.name, cards: b.nodes.len(), updated: b.updated });
        }
    }
    out.sort_by(|a, b| b.updated.cmp(&a.updated).then(a.id.cmp(&b.id)));
    out
}

pub fn load_board(id: u64) -> Option<SavedBoard> {
    let text = std::fs::read_to_string(board_path(id)).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn save_board(id: u64, board: &SavedBoard) {
    if let Ok(text) = serde_json::to_string_pretty(board) {
        let _ = write_atomic(&board_path(id), &text);
    }
}

/// An id that no file here has. It goes by the names of the files, because a
/// board that can't be read, saved by a later version maybe, is still there.
pub fn new_board_id() -> u64 {
    new_board_id_in(&data_dir())
}

fn new_board_id_in(data: &std::path::Path) -> u64 {
    let names = ["boards", "thumbs"].into_iter().filter_map(|sub| std::fs::read_dir(data.join(sub)).ok());
    let ids = names.flatten().flatten().filter_map(|e| e.path().file_stem()?.to_str()?.parse::<u64>().ok());
    let ids: std::collections::HashSet<u64> = ids.collect();
    let next = ids.iter().max().map_or(Some(1), |last| last.checked_add(1));
    next.or_else(|| (1..).find(|id| !ids.contains(id))).expect("there are fewer files than numbers")
}

pub fn delete_board(id: u64) {
    let _ = std::fs::remove_file(board_path(id));
    let _ = std::fs::remove_dir_all(data_dir().join("thumbs").join(id.to_string()));
}

fn thumb_path(board: u64, id: u64) -> PathBuf {
    data_dir().join("thumbs").join(board.to_string()).join(format!("{id}.png"))
}

/// Writes a PNG of a page's last frame: downscaled, or (`full`) as it is, for a
/// frozen page whose picture is all there is of it.
pub fn save_thumb(board: u64, id: u64, image: &egui::ColorImage, full: bool) {
    let path = thumb_path(board, id);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let [w, h] = image.resolution();
    let mut rgba = Vec::with_capacity(w * h * 4);
    for p in image.pixels() {
        rgba.extend_from_slice(&p.to_srgba_unmultiplied());
    }
    let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, rgba) else { return };
    let max_w = 960u32;
    let buf = if w as u32 > max_w && !full {
        let nh = (h as f32 * max_w as f32 / w as f32).round().max(1.0) as u32;
        image::imageops::resize(&buf, max_w, nh, image::imageops::FilterType::Triangle)
    } else {
        buf
    };
    let _ = buf.save(path);
}

pub fn load_thumb(board: u64, id: u64) -> Option<egui::ColorImage> {
    load_png(&thumb_path(board, id))
}

/// Removes snapshots of pages that are no longer on the board.
pub fn prune_thumbs(board: u64, keep: &[u64]) {
    let Ok(entries) = std::fs::read_dir(data_dir().join("thumbs").join(board.to_string())) else { return };
    for e in entries.flatten() {
        let id = e.path().file_stem().and_then(|s| s.to_str()).and_then(|s| s.parse::<u64>().ok());
        if id.is_some_and(|id| !keep.contains(&id)) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

fn favicon_path(host: &str) -> PathBuf {
    let safe: String = host
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' })
        .collect();
    data_dir().join("favicons").join(format!("{safe}.png"))
}

pub fn save_favicon(host: &str, image: &egui::ColorImage) {
    let [w, h] = image.resolution();
    let mut rgba = Vec::with_capacity(w * h * 4);
    for p in image.pixels() {
        rgba.extend_from_slice(&p.to_srgba_unmultiplied());
    }
    if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, rgba) {
        let _ = buf.save(favicon_path(host));
    }
}

pub fn load_favicon(host: &str) -> Option<egui::ColorImage> {
    load_png(&favicon_path(host))
}

fn load_png(path: &std::path::Path) -> Option<egui::ColorImage> {
    let img = image::open(path).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()))
}

/// Where downloads go: the user's Downloads folder, with a free file name.
pub fn download_path(name: &str) -> PathBuf {
    let dir = dirs::download_dir().unwrap_or_else(|| dirs::home_dir().unwrap_or_else(|| ".".into()));
    let _ = std::fs::create_dir_all(&dir);
    let name = if name.trim().is_empty() { "download" } else { name };
    let mut path = dir.join(name);
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let mut n = 1;
    while path.exists() {
        path = dir.join(format!("{stem} ({n}){ext}"));
        n += 1;
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(frozen: bool) -> SavedNode {
        SavedNode {
            id: 7,
            kind: Kind::Page,
            url: "https://example.com".into(),
            title: String::new(),
            text: String::new(),
            color: 0,
            pos: [0.0, 0.0],
            size: [1024.0, 720.0],
            scroll: [0.0, 0.0],
            frozen,
        }
    }

    fn board(more: &str) -> SavedBoard {
        let text = format!(r#"{{"name":"B","pan":[0,0],"zoom":1,"next_id":1,"nodes":[],"edges":[]{more}}}"#);
        serde_json::from_str(&text).unwrap()
    }

    #[test]
    fn a_board_opens_links_as_new_cards_unless_told_otherwise() {
        assert!(!board("").open_here);
    }

    #[test]
    fn a_board_saved_under_the_old_default_takes_the_new_one() {
        // Every board said "branch_all": false until links opened as new cards by default.
        assert!(!board(r#","branch_all":false"#).open_here);
        assert!(!board(r#","branch_all":true"#).open_here);
    }

    #[test]
    fn a_board_told_to_follow_links_in_place_stays_that_way() {
        let mut b = board("");
        b.open_here = true;
        let text = serde_json::to_string(&b).unwrap();
        assert!(serde_json::from_str::<SavedBoard>(&text).unwrap().open_here);
    }

    #[test]
    fn the_first_versions_canvas_takes_nobody_elses_place() {
        let data = std::env::temp_dir().join(format!("tangle-migrate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        for sub in ["boards", "thumbs"] {
            std::fs::create_dir_all(data.join(sub)).unwrap();
        }
        let canvas = |name: &str| {
            let mut old = board("");
            old.name = name.into();
            std::fs::write(data.join("canvas.json"), serde_json::to_string(&old).unwrap()).unwrap();
            std::fs::write(data.join("thumbs/5.png"), name).unwrap();
        };
        let name = |id: u64| {
            let text = std::fs::read_to_string(data.join(format!("boards/{id}.json"))).unwrap();
            serde_json::from_str::<SavedBoard>(&text).unwrap().name
        };
        let picture = |id: u64| std::fs::read_to_string(data.join(format!("thumbs/{id}/5.png"))).unwrap();

        canvas("");
        migrate(&data);
        assert_eq!(name(1), "My first board");
        assert!(!data.join("canvas.json").exists());

        canvas("Another");
        migrate(&data);
        assert_eq!((name(1), picture(1)), ("My first board".into(), "".into()));
        // After the picture's own number, which could be a board's.
        assert_eq!((name(6), picture(6)), ("Another".into(), "Another".into()));

        // It can't be put aside, so it stays, and is not taken over at each launch.
        std::fs::remove_file(data.join("canvas.json.migrated")).unwrap();
        std::fs::create_dir_all(data.join("canvas.json.migrated/full")).unwrap();
        canvas("Stuck");
        migrate(&data);
        assert!(data.join("canvas.json").exists() && data.join("thumbs/5.png").exists());
        assert_eq!(std::fs::read_dir(data.join("boards")).unwrap().count(), 2);
        let _ = std::fs::remove_dir_all(data);
    }

    /// After going back to an older Tangle, a board of the newer one may be there
    /// and not be readable. Its file is all there is of it.
    #[test]
    fn a_new_board_takes_nobody_elses_place() {
        let data = std::env::temp_dir().join(format!("tangle-board-ids-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        assert_eq!(new_board_id_in(&data), 1);
        for sub in ["boards", "thumbs"] {
            std::fs::create_dir_all(data.join(sub)).unwrap();
        }
        assert_eq!(new_board_id_in(&data), 1);
        // The only board, so this is also where the welcome board would go.
        std::fs::write(data.join("boards/1.json"), r#"{"from":"a later version"}"#).unwrap();
        assert_eq!(new_board_id_in(&data), 2);
        std::fs::write(data.join("boards/2.json"), serde_json::to_string(&board("")).unwrap()).unwrap();
        std::fs::write(data.join("boards/7.json"), "").unwrap();
        std::fs::write(data.join("boards/notes.json"), "").unwrap();
        assert_eq!(new_board_id_in(&data), 8);
        // Pictures without a board are still somebody's.
        std::fs::create_dir(data.join("thumbs/9")).unwrap();
        assert_eq!(new_board_id_in(&data), 10);
        // Nothing comes after this one, so it takes the first place that is free.
        std::fs::write(data.join(format!("boards/{}.json", u64::MAX)), "").unwrap();
        assert_eq!(new_board_id_in(&data), 3);
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn a_frozen_page_stays_frozen_when_saved() {
        let text = serde_json::to_string(&page(true)).unwrap();
        assert!(text.contains("\"frozen\":true"));
        assert_eq!(serde_json::from_str::<SavedNode>(&text).unwrap(), page(true));
    }

    #[test]
    fn boards_saved_before_freezing_still_load() {
        let text = serde_json::to_string(&page(false)).unwrap();
        assert!(!text.contains("frozen"));
        let old = r#"{"id":7,"url":"https://example.com","title":"","pos":[0,0],"size":[1024,720]}"#;
        assert_eq!(serde_json::from_str::<SavedNode>(old).unwrap(), page(false));
    }
}
