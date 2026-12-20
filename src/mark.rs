//! The mark: a thread that loops twice on its way somewhere else. Each loop is
//! an eye and the dip between them is a smile. It is the logo, the app icon and
//! Bobbin, the mascot.
//!
//! ```text
//! x(t) = a*t - bx*sin(t)      y(t) = -by*cos(t)      t from -ext*pi to (2 + ext)*pi
//! ```
//!
//! `brand/make.py` draws the same curve for the SVG files.

use std::f32::consts::{PI, TAU};

/// One way of cutting the curve.
pub struct Cut {
    a: f32,
    bx: f32,
    by: f32,
    ext: f32,
}

/// The mark and the lockups.
pub const WIDE: Cut = Cut { a: 0.92, bx: 2.35, by: 2.1, ext: 0.8 };
/// A squarer cut for the app icon.
pub const ICON: Cut = Cut { a: 0.78, bx: 2.2, by: 2.15, ext: 0.82 };

/// Room left on each side of the thread, as a part of the width, so a stroke fits.
const PAD: f32 = 10.0 / 160.0;
/// A pupil's radius, in loop units.
const PUPIL: f32 = 0.27;

/// The mark laid out in a box one unit wide and `height` tall, `y` pointing down.
pub struct Mark {
    pub height: f32,
    /// The thread, as points to join.
    pub line: Vec<[f32; 2]>,
    /// The middle of each loop, where a pupil rests.
    pub eyes: [[f32; 2]; 2],
    /// Half the height of a loop. Pupils are sized and moved in these units.
    pub unit: f32,
}

impl Cut {
    /// The mark, with the thread as `steps` straight pieces.
    pub fn mark(&self, steps: usize) -> Mark {
        let (t0, t1) = (-PI * self.ext, (2.0 + self.ext) * PI);
        let at = |t: f32| [self.a * t - self.bx * t.sin(), -self.by * t.cos()];
        let raw: Vec<[f32; 2]> = (0..=steps).map(|i| at(t0 + (t1 - t0) * i as f32 / steps as f32)).collect();
        let (min_x, max_x) = raw.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p[0]), hi.max(p[0])));
        let (min_y, max_y) = raw.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p[1]), hi.max(p[1])));
        let scale = (1.0 - 2.0 * PAD) / (max_x - min_x);
        let place = |p: [f32; 2]| [(p[0] - min_x) * scale + PAD, (p[1] - min_y) * scale + PAD];

        // Where the thread crosses itself under a loop: a*u = bx*sin(u).
        let mut u = 2.0f32;
        for _ in 0..60 {
            u -= (self.a * u - self.bx * u.sin()) / (self.a - self.bx * u.cos());
        }
        let crossing = -self.by * u.cos();
        let eye_y = -self.by * 0.56 + crossing * 0.44;
        Mark {
            height: (max_y - min_y) * scale + 2.0 * PAD,
            line: raw.into_iter().map(place).collect(),
            eyes: [place([0.0, eye_y]), place([self.a * TAU, eye_y])],
            unit: scale * self.by,
        }
    }
}

impl Mark {
    /// The pupils as (centre, radius), looking `look` loop units away from the middle of each eye.
    pub fn pupils(&self, look: [f32; 2]) -> [([f32; 2], f32); 2] {
        self.eyes.map(|e| ([e[0] + self.unit * look[0], e[1] + self.unit * look[1]], self.unit * PUPIL))
    }
}

/// The distance from `p` to the piece of line from `a` to `b`.
pub fn to_segment(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (abx, aby) = (b[0] - a[0], b[1] - a[1]);
    let (apx, apy) = (p[0] - a[0], p[1] - a[1]);
    let t = ((apx * abx + apy * aby) / (abx * abx + aby * aby).max(1e-9)).clamp(0.0, 1.0);
    ((apx - abx * t).powi(2) + (apy - aby * t).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How far `p` is from the thread's centre line.
    fn distance(m: &Mark, p: [f32; 2]) -> f32 {
        m.line.windows(2).map(|w| to_segment(p, w[0], w[1])).fold(f32::MAX, f32::min)
    }

    /// How many times the pieces of the thread cross one another.
    fn crossings(line: &[[f32; 2]]) -> usize {
        let side = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        let mut n = 0;
        for i in 0..line.len() - 1 {
            for j in i + 2..line.len() - 1 {
                let (a, b, c, d) = (line[i], line[i + 1], line[j], line[j + 1]);
                if side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0 {
                    n += 1;
                }
            }
        }
        n
    }

    #[test]
    fn the_thread_loops_twice() {
        for cut in [&WIDE, &ICON] {
            assert_eq!(crossings(&cut.mark(64).line), 2);
        }
    }

    #[test]
    fn the_mark_fits_its_box_with_room_for_the_stroke() {
        for cut in [&WIDE, &ICON] {
            let m = cut.mark(64);
            for p in &m.line {
                assert!(p[0] >= PAD - 1e-4 && p[0] <= 1.0 - PAD + 1e-4, "x {}", p[0]);
                assert!(p[1] >= PAD - 1e-4 && p[1] <= m.height - PAD + 1e-4, "y {}", p[1]);
            }
        }
    }

    #[test]
    fn the_two_eyes_mirror_each_other() {
        let m = WIDE.mark(64);
        assert!((m.eyes[0][0] + m.eyes[1][0] - 1.0).abs() < 1e-4);
        assert!((m.eyes[0][1] - m.eyes[1][1]).abs() < 1e-6);
        let last = m.line.len() - 1;
        for (i, p) in m.line.iter().enumerate() {
            let q = m.line[last - i];
            assert!((p[0] + q[0] - 1.0).abs() < 1e-4 && (p[1] - q[1]).abs() < 1e-4);
        }
    }

    /// The icon is squarer than the mark, and both match the SVG files (160 by 94 and 160 by 105).
    #[test]
    fn the_cuts_keep_the_shape_of_the_brand_files() {
        assert!((WIDE.mark(64).height * 160.0 - 94.0).abs() < 0.6);
        assert!((ICON.mark(64).height * 160.0 - 104.7).abs() < 0.6);
    }

    /// At rest a pupil floats free in its loop. When Bobbin looks to a side it may
    /// lean on the thread, but its middle stays in the hole.
    #[test]
    fn a_pupil_stays_inside_its_loop() {
        let stroke = 9.0 / 160.0;
        for cut in [&WIDE, &ICON] {
            let m = cut.mark(64);
            for (c, r) in m.pupils([0.0, 0.0]) {
                assert!(distance(&m, c) > r + stroke / 2.0, "at rest: {} from the thread", distance(&m, c));
            }
            for look in [[0.18, 0.0], [-0.18, 0.0], [0.2, -0.1]] {
                for (c, _) in m.pupils(look) {
                    assert!(distance(&m, c) > stroke, "look {look:?}: {} from the thread", distance(&m, c));
                }
            }
        }
    }
}
