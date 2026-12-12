//! Camera: world and screen coordinates, zoom, flying to places.

use super::*;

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
        let world = self.s2w(screen);
        self.zoom = (self.zoom * factor).clamp(0.1, 2.5);
        self.pan = screen - self.canvas.min - world.to_vec2() * self.zoom;
        self.fly = None;
        self.last_zoom_change = now;
        self.dirty = true;
    }

    pub(super) fn fly_to_rect(&mut self, world: Rect, max_zoom: f32) {
        if !world.is_positive() || !self.canvas.is_positive() {
            return;
        }
        let margin = 48.0;
        let zx = (self.canvas.width() - margin * 2.0) / world.width();
        let zy = (self.canvas.height() - margin * 2.0) / world.height();
        let zoom = zx.min(zy).clamp(0.1, max_zoom);
        let pan = self.canvas.size() / 2.0 - world.center().to_vec2() * zoom;
        self.fly = Some((pan, zoom));
    }

    pub(super) fn fit_all(&mut self) {
        let mut bounds = Rect::NOTHING;
        for n in &self.nodes {
            bounds = bounds.union(n.full());
        }
        self.fly_to_rect(bounds, 1.0);
    }

    pub(super) fn target_dsf(&self) -> f32 {
        ((self.zoom * self.ppp * 4.0).round() / 4.0).clamp(0.5, 3.0)
    }
}
