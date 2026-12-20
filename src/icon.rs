//! The app icon, drawn in code: Bobbin on a Thread card.

use crate::mark::{ICON, to_segment};

const THREAD: [f32; 3] = [255.0, 90.0, 74.0];
const CHALK: [f32; 3] = [246.0, 241.0, 231.0];
const NIGHT: [f32; 3] = [21.0, 23.0, 43.0];

/// How much of the card's width the mark takes.
const MARK: f32 = 0.8;

/// RGBA pixels of a `size` x `size` icon. The line gets thicker as the icon
/// shrinks, and under 20 pixels the pupils go: the loops do the looking.
pub fn rgba(size: u32) -> Vec<u8> {
    let s = size as f32;
    let mark = ICON.mark(64);
    // The mark sits in the middle of the card.
    let top = (1.0 - mark.height * MARK) / 2.0;
    let place = |p: [f32; 2]| [(1.0 - MARK) / 2.0 + p[0] * MARK, top + p[1] * MARK];
    let line: Vec<[f32; 2]> = mark.line.iter().map(|p| place(*p)).collect();
    // Widths as in the brand files, where the mark is 160 across.
    let stroke = match size {
        48.. => 13.0,
        24..=47 => 16.0,
        _ => 19.0,
    } / 160.0
        * MARK;
    let pupils = if size >= 20 { mark.pupils([0.18, 0.0]).to_vec() } else { Vec::new() };

    let mut out = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let p = [(x as f32 + 0.5) / s, (y as f32 + 0.5) / s];
            let mut c = [0.0f32; 4];
            over(&mut c, THREAD, cover(round_rect(p, [0.5, 0.5], [0.5, 0.5], 0.24), s));
            let d = line.windows(2).map(|w| to_segment(p, w[0], w[1])).fold(f32::MAX, f32::min);
            over(&mut c, CHALK, cover(d - stroke / 2.0, s));
            for (centre, r) in &pupils {
                let centre = place(*centre);
                let d = ((p[0] - centre[0]).powi(2) + (p[1] - centre[1]).powi(2)).sqrt();
                over(&mut c, NIGHT, cover(d - r * MARK, s));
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

/// How much of a pixel a shape covers, from its signed distance `d` to the pixel's middle.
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

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(buf: &[u8], size: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * size + x) * 4) as usize;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    }

    fn count(buf: &[u8], color: [u8; 3]) -> usize {
        buf.chunks(4).filter(|p| p[3] == 255 && p[..3] == color).count()
    }

    #[test]
    fn the_icon_is_a_thread_card_with_round_corners() {
        let icon = rgba(64);
        assert_eq!(pixel(&icon, 64, 0, 0)[3], 0);
        assert_eq!(pixel(&icon, 64, 63, 63)[3], 0);
        assert_eq!(pixel(&icon, 64, 32, 3), [255, 90, 74, 255]);
        assert_eq!(pixel(&icon, 64, 3, 32), [255, 90, 74, 255]);
    }

    #[test]
    fn bobbin_is_a_chalk_line_with_night_pupils() {
        let icon = rgba(128);
        assert!(count(&icon, [246, 241, 231]) > 400, "chalk: {}", count(&icon, [246, 241, 231]));
        assert!(count(&icon, [21, 23, 43]) > 60, "night: {}", count(&icon, [21, 23, 43]));
        // Two loops: each half of the card holds half of the line. Not exactly,
        // because both pupils look the same way and hide a little of it.
        let half = |from: u32| (0..128u32).flat_map(|y| (from..from + 64).map(move |x| (x, y))).filter(|&(x, y)| pixel(&icon, 128, x, y) == [246, 241, 231, 255]).count();
        assert!(half(0).abs_diff(half(64)) * 50 < half(0), "{} and {}", half(0), half(64));
    }

    #[test]
    fn a_small_icon_keeps_the_loops_and_drops_the_pupils() {
        let icon = rgba(16);
        assert_eq!(count(&icon, [21, 23, 43]), 0);
        assert!(count(&icon, [246, 241, 231]) > 0);
    }
}
