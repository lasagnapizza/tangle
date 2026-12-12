//! The app icon, drawn in code: three cards joined by links, like a board.

const BG: [f32; 3] = [22.0, 26.0, 34.0];
const LINK: [f32; 3] = [128.0, 140.0, 165.0];
const CARDS: [([f32; 2], [f32; 2], [f32; 3]); 3] = [
    ([0.27, 0.50], [0.115, 0.095], [122.0, 162.0, 247.0]),
    ([0.74, 0.29], [0.10, 0.08], [232.0, 197.0, 92.0]),
    ([0.74, 0.71], [0.10, 0.08], [120.0, 200.0, 140.0]),
];

/// RGBA pixels of a `size` x `size` icon.
pub fn rgba(size: u32) -> Vec<u8> {
    let s = size as f32;
    // The links: cubic curves from the first card's right edge to the others' left edges.
    let mut links = Vec::new();
    for &(c, h, _) in &CARDS[1..] {
        let from = [CARDS[0].0[0] + CARDS[0].1[0], CARDS[0].0[1]];
        let to = [c[0] - h[0], c[1]];
        let dx = (to[0] - from[0]) * 0.5;
        let pts: Vec<[f32; 2]> = (0..=32)
            .map(|i| {
                let t = i as f32 / 32.0;
                let u = 1.0 - t;
                let b = |a: f32, b: f32, c: f32, d: f32| u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d;
                [b(from[0], from[0] + dx, to[0] - dx, to[0]), b(from[1], from[1], to[1], to[1])]
            })
            .collect();
        links.push(pts);
    }
    let mut out = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let p = [(x as f32 + 0.5) / s, (y as f32 + 0.5) / s];
            let mut c = [0.0f32; 4];
            over(&mut c, BG, cover(round_rect(p, [0.5, 0.5], [0.46, 0.46], 0.21), s));
            for pts in &links {
                let d = pts.windows(2).map(|w| segment(p, w[0], w[1])).fold(f32::MAX, f32::min);
                over(&mut c, LINK, cover(d - 0.018, s));
            }
            for &(center, half, color) in &CARDS {
                over(&mut c, BG, cover(round_rect(p, center, [half[0] + 0.025, half[1] + 0.025], 0.05), s));
                over(&mut c, color, cover(round_rect(p, center, half, 0.032), s));
            }
            let i = ((y * size + x) * 4) as usize;
            let a = c[3].max(1e-6);
            for k in 0..3 {
                out[i + k] = (c[k] / a).round().clamp(0.0, 255.0) as u8;
            }
            out[i + 3] = (c[3] * 255.0).round() as u8;
        }
    }
    out
}

/// Writes the icon as a PNG.
pub fn write_png(path: &std::path::Path, size: u32) -> image::ImageResult<()> {
    let buf = image::RgbaImage::from_raw(size, size, rgba(size)).expect("icon buffer");
    buf.save(path)
}

fn cover(d: f32, s: f32) -> f32 {
    (0.5 - d * s).clamp(0.0, 1.0)
}

/// Paints `color` with coverage `a` over premultiplied `c`.
fn over(c: &mut [f32; 4], color: [f32; 3], a: f32) {
    for k in 0..3 {
        c[k] = color[k] * a + c[k] * (1.0 - a);
    }
    c[3] = a + c[3] * (1.0 - a);
}

fn round_rect(p: [f32; 2], c: [f32; 2], half: [f32; 2], r: f32) -> f32 {
    let qx = (p[0] - c[0]).abs() - half[0] + r;
    let qy = (p[1] - c[1]).abs() - half[1] + r;
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - r
}

fn segment(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (abx, aby) = (b[0] - a[0], b[1] - a[1]);
    let (apx, apy) = (p[0] - a[0], p[1] - a[1]);
    let t = ((apx * abx + apy * aby) / (abx * abx + aby * aby).max(1e-9)).clamp(0.0, 1.0);
    ((apx - abx * t).powi(2) + (apy - aby * t).powi(2)).sqrt()
}
