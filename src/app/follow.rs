//! Reading mode: a page fills the window, like a maximized tab.

use super::*;

/// Room left around a page in reading mode, in points.
const READING_MARGIN: f32 = 14.0;

impl Tangle {
    // ---- reading mode ---------------------------------------------------

    /// A card's rect in reading mode: the window's size at 100%, centered where the card sits.
    fn big_rect(&self, n: &Node) -> Rect {
        let size = (self.canvas.size() - Vec2::splat(READING_MARGIN * 2.0)).max(vec2(320.0, 240.0));
        Rect::from_center_size(n.rest().center(), size)
    }

    /// The camera that shows a reading-mode rect filling the window.
    fn reading_camera(&self, big: Rect) -> (Vec2, f32) {
        (self.canvas.size() / 2.0 - big.center().to_vec2(), 1.0)
    }

    /// Grows a page to fill the window, like a maximized tab. The page lays
    /// itself out again at that size; the rest of the board waits behind it.
    pub(super) fn expand(&mut self, id: u64) {
        let Some((big, rest)) = self.node(id).filter(|n| n.is_page()).map(|n| (self.big_rect(n), n.rest())) else { return };
        match self.before_expand {
            _ if self.expanded.is_none() => self.before_expand = Some(self.camera_target()),
            // Reading moved to a page outside the view it started from: coming back lands on this one.
            Some((pan, zoom)) if !self.view_of(pan, zoom).contains(rest.center()) => self.before_expand = Some(self.around(rest)),
            _ => {}
        }
        self.expanded = Some(id);
        if let Some(n) = self.node_mut(id) {
            n.big = big;
        }
        self.end_editing();
        self.select_only(id);
        self.focus(Some(id));
        let (pan, zoom) = self.reading_camera(big);
        self.fly_to(pan, zoom);
    }

    /// Leaves reading mode: the card shrinks back and the camera returns to
    /// where it was, or steps back to show the card among its neighbors.
    pub(super) fn collapse(&mut self) {
        let Some(id) = self.expanded.take() else { return };
        let before = self.before_expand.take();
        let Some(rest) = self.node(id).map(|n| n.rest()) else { return };
        let (pan, zoom) = match before {
            Some((pan, zoom)) if self.view_of(pan, zoom).contains(rest.center()) => (pan, zoom),
            _ => self.around(rest),
        };
        self.fly_to(pan, zoom);
    }

    /// A camera on a card with some of the board around it.
    fn around(&self, rest: Rect) -> (Vec2, f32) {
        let zoom = self.fit_zoom(rest.expand2(rest.size() * 0.3), 48.0).min(1.0);
        (self.canvas.size() / 2.0 - rest.center().to_vec2() * zoom, zoom)
    }

    /// Ends reading mode without moving the camera: something else is about to move it.
    pub(super) fn drop_expanded(&mut self) {
        self.expanded = None;
        self.before_expand = None;
    }

    /// Reading mode on or off for a page, or (None) for the one in use.
    pub(super) fn toggle_expand(&mut self, id: Option<u64>) {
        match id.or(self.expanded).or_else(|| self.active_page()) {
            Some(id) if self.expanded == Some(id) => self.collapse(),
            Some(id) => self.expand(id),
            None => {}
        }
    }

    /// Cards grow and shrink, and the camera stays on the page in reading mode
    /// when the window changes size. Called every frame.
    pub(super) fn update_expand(&mut self, dt: f32) {
        if self.expanded.is_some_and(|id| self.node(id).is_none()) {
            self.drop_expanded();
        }
        let size = (self.canvas.size() - Vec2::splat(READING_MARGIN * 2.0)).max(vec2(320.0, 240.0));
        let expanded = self.expanded;
        let step = dt / 0.3;
        for n in &mut self.nodes {
            let target = if Some(n.id) == expanded { 1.0 } else { 0.0 };
            if n.grow > 0.0 || target > 0.0 {
                n.big = Rect::from_center_size(n.rest().center(), size);
            }
            if n.grow < target {
                n.grow = (n.grow + step).min(1.0);
            } else if n.grow > target {
                n.grow = (n.grow - step).max(0.0);
            }
        }
        if self.fly.is_none()
            && let Some(big) = expanded.and_then(|id| self.node(id)).map(|n| n.big)
        {
            let (pan, zoom) = self.reading_camera(big);
            if (pan - self.pan).length() > 0.5 || (zoom - self.zoom).abs() > 0.001 {
                self.pan = pan;
                self.zoom = zoom;
            }
        }
    }
}
