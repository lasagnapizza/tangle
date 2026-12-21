//! Camera: world and screen coordinates, zoom, and flights from one view to another.

use super::*;

const RHO: f64 = std::f64::consts::SQRT_2;

/// A camera move. Long trips pull back in the middle so you can see where you
/// are going, then settle in (the path from van Wijk and Nuij, "Smooth and
/// efficient zooming and panning", as d3 uses it).
#[derive(Clone, Copy, Debug)]
pub(super) struct Flight {
    start: f64,
    duration: f64,
    /// World point in the middle of the view, and how wide the view is in world units.
    c0: Pos2,
    w0: f64,
    c1: Pos2,
    w1: f64,
    /// Length of the path, its starting parameter, and the distance covered.
    s: f64,
    r0: f64,
    d: f64,
}

impl Flight {
    fn new(c0: Pos2, w0: f64, c1: Pos2, w1: f64, now: f64) -> Self {
        let d = (c1 - c0).length() as f64;
        let (s, r0) = if d < 1e-3 {
            ((w1 / w0).ln() / RHO, 0.0)
        } else {
            let b = |w: f64, sign: f64| (w1 * w1 - w0 * w0 + sign * RHO.powi(4) * d * d) / (2.0 * w * RHO * RHO * d);
            let (b0, b1) = (b(w0, 1.0), b(w1, -1.0));
            let r0 = ((b0 * b0 + 1.0).sqrt() - b0).ln();
            let r1 = ((b1 * b1 + 1.0).sqrt() - b1).ln();
            ((r1 - r0) / RHO, r0)
        };
        let duration = (0.18 + s.abs() * 0.22).clamp(0.25, 0.85);
        Self { start: now, duration, c0, w0, c1, w1, s, r0, d }
    }

    /// The view at `now`: (middle, width), and whether the flight is over.
    fn at(&self, now: f64) -> (Pos2, f64, bool) {
        let t = ((now - self.start) / self.duration).clamp(0.0, 1.0);
        let e = if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 };
        if t >= 1.0 {
            return (self.c1, self.w1, true);
        }
        if self.d < 1e-3 {
            let c = self.c0.lerp(self.c1, e as f32);
            return (c, self.w0 * (RHO * e * self.s).exp(), false);
        }
        let s = e * self.s;
        let u = self.w0 / (RHO * RHO * self.d) * (self.r0.cosh() * (RHO * s + self.r0).tanh() - self.r0.sinh());
        let c = self.c0 + (self.c1 - self.c0) * u as f32;
        (c, self.w0 * self.r0.cosh() / (RHO * s + self.r0).cosh(), false)
    }
}

/// The part of the window where a card can land in full view: clear of what
/// floats over the top and the bottom of the board. A page that fills the
/// window (`reading`) has all of it.
pub(super) fn stage_of(canvas: Rect, reading: bool) -> Rect {
    /// What the floating pieces take, at the top and at the bottom.
    const ROOM: f32 = 64.0;
    if reading || canvas.height() < ROOM * 4.0 {
        return canvas;
    }
    Rect::from_min_max(canvas.min + vec2(0.0, ROOM), canvas.max - vec2(0.0, ROOM))
}

impl Tangle {
    // ---- camera ---------------------------------------------------------

    pub(super) fn w2s(&self, p: Pos2) -> Pos2 {
        self.canvas.min + self.pan + p.to_vec2() * self.zoom
    }

    pub(super) fn s2w(&self, p: Pos2) -> Pos2 {
        ((p - self.canvas.min - self.pan) / self.zoom).to_pos2()
    }

    pub(super) fn rect_w2s(&self, r: Rect) -> Rect {
        Rect::from_min_max(self.w2s(r.min), self.w2s(r.max))
    }

    pub(super) fn zoom_at(&mut self, screen: Pos2, factor: f32, now: f64) {
        // Zooming the board means looking at the board: reading mode ends.
        self.drop_expanded();
        let world = self.s2w(screen);
        self.zoom = (self.zoom * factor).clamp(0.1, 2.5);
        self.pan = screen - self.canvas.min - world.to_vec2() * self.zoom;
        self.fly = None;
        self.last_zoom_change = now;
        self.dirty = true;
    }

    /// Flies to a camera (pan, zoom) from wherever the camera is now.
    pub(super) fn fly_to(&mut self, pan: Vec2, zoom: f32) {
        if !self.canvas.is_positive() {
            self.pan = pan;
            self.zoom = zoom;
            return;
        }
        let zoom = zoom.clamp(0.1, 2.5);
        if (pan - self.pan).length() < 0.5 && (zoom - self.zoom).abs() < 0.001 {
            self.fly = None;
            return;
        }
        let width = self.canvas.width() as f64;
        let middle = |pan: Vec2, zoom: f32| ((self.canvas.size() / 2.0 - pan) / zoom).to_pos2();
        let flight = Flight::new(
            middle(self.pan, self.zoom),
            width / self.zoom as f64,
            middle(pan, zoom),
            width / zoom as f64,
            self.now,
        );
        self.fly = Some(flight);
        self.dirty = true;
    }

    /// Moves a flight along. Called every frame from `animate`.
    pub(super) fn step_flight(&mut self, now: f64) {
        let Some(f) = self.fly else { return };
        let (c, w, done) = f.at(now);
        self.zoom = (self.canvas.width() as f64 / w.max(1.0)) as f32;
        self.pan = self.canvas.size() / 2.0 - c.to_vec2() * self.zoom;
        self.last_zoom_change = now;
        self.dirty = true;
        if done {
            self.fly = None;
        }
    }

    /// Where the camera is headed: the end of the flight, or where it is.
    pub(super) fn camera_target(&self) -> (Vec2, f32) {
        match self.fly {
            Some(f) => self.flight_end(&f),
            None => (self.pan, self.zoom),
        }
    }

    pub(super) fn flight_end(&self, f: &Flight) -> (Vec2, f32) {
        let zoom = (self.canvas.width() as f64 / f.w1.max(1.0)) as f32;
        (self.canvas.size() / 2.0 - f.c1.to_vec2() * zoom, zoom)
    }

    /// The world area a camera shows.
    pub(super) fn view_of(&self, pan: Vec2, zoom: f32) -> Rect {
        Rect::from_min_size((-pan / zoom).to_pos2(), self.canvas.size() / zoom)
    }

    /// Where cards land: the window, clear of what floats over the board.
    pub(super) fn stage(&self) -> Rect {
        stage_of(self.canvas, self.expanded.is_some())
    }

    /// The middle of the stage, from the canvas's corner: where a camera puts what it centres.
    pub(super) fn middle(&self) -> Vec2 {
        self.stage().center() - self.canvas.min
    }

    /// The zoom at which a world rect fits the stage with room around it.
    pub(super) fn fit_zoom(&self, world: Rect, margin: f32) -> f32 {
        let stage = self.stage();
        // The stage already keeps clear above and below: less room is needed there,
        // but enough for the name a small card carries above it.
        let above = if stage.height() < self.canvas.height() { (margin - 20.0).max(12.0) } else { margin };
        let zx = (stage.width() - margin * 2.0) / world.width().max(1.0);
        let zy = (stage.height() - above * 2.0) / world.height().max(1.0);
        zx.min(zy).clamp(0.1, 2.5)
    }

    pub(super) fn fly_to_rect(&mut self, world: Rect, max_zoom: f32) {
        if !world.is_positive() || !self.canvas.is_positive() {
            return;
        }
        let zoom = self.fit_zoom(world, 48.0).min(max_zoom);
        let pan = self.middle() - world.center().to_vec2() * zoom;
        self.fly_to(pan, zoom);
    }

    /// Slides the camera just far enough that `world` is on screen, without
    /// zooming in. If it does not fit, the camera steps back until it does.
    pub(super) fn bring_into_view(&mut self, world: Rect) {
        let (pan, zoom) = self.camera_target();
        if self.fit_zoom(world, 24.0) < zoom {
            self.fly_to_rect(world, zoom);
            return;
        }
        // What the stage shows of the world, with a little room inside it.
        let stage = self.stage().translate(-self.canvas.min.to_vec2());
        let view = Rect::from_min_max(((stage.min.to_vec2() - pan) / zoom).to_pos2(), ((stage.max.to_vec2() - pan) / zoom).to_pos2());
        let view = view.shrink2(vec2(24.0, if stage.height() < self.canvas.height() { 8.0 } else { 24.0 }) / zoom);
        let shift = |lo: f32, hi: f32, vlo: f32, vhi: f32| {
            if lo < vlo {
                lo - vlo
            } else if hi > vhi {
                hi - vhi
            } else {
                0.0
            }
        };
        let d = vec2(shift(world.min.x, world.max.x, view.min.x, view.max.x), shift(world.min.y, world.max.y, view.min.y, view.max.y));
        if d.length() > 0.5 / zoom {
            self.fly_to(pan - d * zoom, zoom);
        }
    }

    pub(super) fn fit_all(&mut self) {
        self.drop_expanded();
        let mut bounds = Rect::NOTHING;
        for n in &self.nodes {
            bounds = bounds.union(n.rest());
        }
        self.fly_to_rect(bounds, 1.0);
    }

    pub(super) fn target_dsf(&self) -> f32 {
        ((self.zoom * self.ppp * 4.0).round() / 4.0).clamp(0.5, 3.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(height: f32) -> Rect {
        Rect::from_min_size(Pos2::ZERO, vec2(1280.0, height))
    }

    #[test]
    fn the_stage_keeps_clear_of_what_floats_above_and_below() {
        let stage = stage_of(window(900.0), false);
        // The board's name, the field and zoom end at 58. The dock starts 62 from the bottom.
        assert!(stage.min.y >= 58.0 && stage.max.y <= 900.0 - 62.0, "{stage:?}");
        assert_eq!((stage.min.x, stage.max.x), (0.0, 1280.0));
    }

    #[test]
    fn a_page_that_fills_the_window_has_all_of_it() {
        assert_eq!(stage_of(window(900.0), true), window(900.0));
    }

    #[test]
    fn a_window_too_short_for_both_is_all_stage() {
        assert_eq!(stage_of(window(200.0), false), window(200.0));
    }
}
