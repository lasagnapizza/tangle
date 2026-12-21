//! The app icon, drawn in code: Bobbin on a Thread card.

use crate::mark::{ICON, to_segment};

const THREAD: [f32; 3] = [255.0, 90.0, 74.0];
const CHALK: [f32; 3] = [246.0, 241.0, 231.0];
const NIGHT: [f32; 3] = [21.0, 23.0, 43.0];

/// How much of the card's width the mark takes.
const MARK: f32 = 0.8;

/// How much of the picture the card takes on macOS, where an icon leaves
/// room around itself: 824 of 1024 points, as in Apple's template.
const MAC_CARD: f32 = 824.0 / 1024.0;

/// RGBA pixels of a `size` x `size` icon. The line gets thicker as the icon
/// shrinks, and under 20 pixels the pupils go: the loops do the looking.
pub fn rgba(size: u32) -> Vec<u8> {
    draw(size, 1.0)
}

/// The icon with the card taking `card` of the picture's width, in its middle.
fn draw(size: u32, card: f32) -> Vec<u8> {
    // Everything below is measured on the card, which is `shown` pixels wide.
    let s = size as f32;
    let shown = s * card;
    let mark = ICON.mark(64);
    // The mark sits in the middle of the card.
    let top = (1.0 - mark.height * MARK) / 2.0;
    let place = |p: [f32; 2]| [(1.0 - MARK) / 2.0 + p[0] * MARK, top + p[1] * MARK];
    let line: Vec<[f32; 2]> = mark.line.iter().map(|p| place(*p)).collect();
    // Widths as in the brand files, where the mark is 160 across.
    let stroke = match shown.round() as u32 {
        48.. => 13.0,
        24..=47 => 16.0,
        _ => 19.0,
    } / 160.0
        * MARK;
    let pupils = if shown >= 20.0 { mark.pupils([0.18, 0.0]).to_vec() } else { Vec::new() };

    let mut out = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let on_card = |v: u32| ((v as f32 + 0.5) / s - 0.5) / card + 0.5;
            let p = [on_card(x), on_card(y)];
            let mut c = [0.0f32; 4];
            over(&mut c, THREAD, cover(round_rect(p, [0.5, 0.5], [0.5, 0.5], 0.24), shown));
            let d = line.windows(2).map(|w| to_segment(p, w[0], w[1])).fold(f32::MAX, f32::min);
            over(&mut c, CHALK, cover(d - stroke / 2.0, shown));
            for (centre, r) in &pupils {
                let centre = place(*centre);
                let d = ((p[0] - centre[0]).powi(2) + (p[1] - centre[1]).powi(2)).sqrt();
                over(&mut c, NIGHT, cover(d - r * MARK, shown));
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

/// Writes the icon for an installer, as a PNG `size` pixels wide. `padded`
/// leaves the room around the card that a macOS icon has.
pub fn write(path: &std::path::Path, size: u32, padded: bool) -> std::io::Result<()> {
    std::fs::write(path, png(size, &draw(size, if padded { MAC_CARD } else { 1.0 })))
}

fn png(size: u32, rgba: &[u8]) -> Vec<u8> {
    use image::ImageEncoder;
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(rgba, size, size, image::ExtendedColorType::Rgba8)
        .expect("a PNG written to memory");
    out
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

    #[test]
    fn a_padded_icon_leaves_room_around_the_card() {
        let icon = draw(1024, MAC_CARD);
        // The card is 824 wide, so it starts 100 pixels in.
        assert_eq!(pixel(&icon, 1024, 512, 90)[3], 0);
        assert_eq!(pixel(&icon, 1024, 512, 110), [255, 90, 74, 255]);
        assert_eq!(pixel(&icon, 1024, 90, 512)[3], 0);
        assert_eq!(pixel(&icon, 1024, 110, 512), [255, 90, 74, 255]);
        // Its corner is still round.
        assert_eq!(pixel(&icon, 1024, 110, 110)[3], 0);
        // Bobbin is as large on the card as on the plain icon.
        let plain = rgba(824);
        let (padded, plain) = (count(&icon, [246, 241, 231]), count(&plain, [246, 241, 231]));
        assert!(padded.abs_diff(plain) * 100 < plain, "{padded} and {plain}");
    }
}
