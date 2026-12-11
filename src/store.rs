//! Saving the canvas: a JSON file for the graph, a PNG per node for its last frame.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Default)]
pub struct SavedCanvas {
    pub pan: [f32; 2],
    pub zoom: f32,
    pub next_id: u64,
    pub nodes: Vec<SavedNode>,
    pub edges: Vec<(u64, u64)>,
    #[serde(default)]
    pub branch_all: bool,
}

#[derive(Serialize, Deserialize)]
pub struct SavedNode {
    pub id: u64,
    pub url: String,
    pub title: String,
    pub pos: [f32; 2],
    pub size: [f32; 2],
}

pub fn data_dir() -> PathBuf {
    let dir = std::env::var_os("TANGLE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| dirs::data_dir().unwrap_or_else(|| ".".into()).join("tangle"));
    let _ = std::fs::create_dir_all(dir.join("thumbs"));
    dir
}

fn canvas_path() -> PathBuf {
    data_dir().join("canvas.json")
}

fn thumb_path(id: u64) -> PathBuf {
    data_dir().join("thumbs").join(format!("{id}.png"))
}

pub fn load() -> Option<SavedCanvas> {
    let text = std::fs::read_to_string(canvas_path()).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn save(canvas: &SavedCanvas) {
    let path = canvas_path();
    let tmp = path.with_extension("json.tmp");
    if let Ok(text) = serde_json::to_string_pretty(canvas)
        && std::fs::write(&tmp, text).is_ok()
    {
        let _ = std::fs::rename(tmp, path);
    }
}

/// Writes a downscaled PNG of a node's last frame.
pub fn save_thumb(id: u64, image: &egui::ColorImage) {
    let [w, h] = image.resolution();
    let mut rgba = Vec::with_capacity(w * h * 4);
    for p in image.pixels() {
        rgba.extend_from_slice(&p.to_srgba_unmultiplied());
    }
    let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, rgba) else { return };
    let max_w = 960u32;
    let buf = if w as u32 > max_w {
        let nh = (h as f32 * max_w as f32 / w as f32).round().max(1.0) as u32;
        image::imageops::resize(&buf, max_w, nh, image::imageops::FilterType::Triangle)
    } else {
        buf
    };
    let _ = buf.save(thumb_path(id));
}

pub fn load_thumb(id: u64) -> Option<egui::ColorImage> {
    let img = image::open(thumb_path(id)).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()))
}

pub fn remove_thumb(id: u64) {
    let _ = std::fs::remove_file(thumb_path(id));
}
