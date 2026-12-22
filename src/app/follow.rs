//! The camera goes where you go: reading mode, following links to new cards,
//! going back across cards, and keeping cards opened in the background in view.

use super::*;
use super::graph::ellipsize;

/// Room left around a page in reading mode, in points: none, it is the whole window.
const READING_MARGIN: f32 = 0.0;
/// Below this zoom a page is too small to read: going into it brings the camera closer.
const READABLE: f32 = 0.4;

/// The cards on the way back from a card to where its thread started: the
/// first page first, the card itself last.
pub(super) fn way_back(edges: &[(u64, u64)], id: u64) -> Vec<u64> {
    let mut path = vec![id];
    let mut at = id;
    while let Some(&(parent, _)) = edges.iter().find(|(_, b)| *b == at) {
        // Links tied in a loop: stop where the loop closes.
        if path.contains(&parent) {
            break;
        }
        path.push(parent);
        at = parent;
    }
    path.reverse();
    path
}

/// A card's size in reading mode, given the room in the window: all of it, or
/// for a frozen page, as much as its picture fills without stretching.
fn reading_size(n: &Node, room: Vec2) -> Vec2 {
    if !n.frozen {
        return room;
    }
    let s = (room.x / n.size.x).min((room.y - READING_HEADER) / n.size.y).max(0.1);
    vec2(n.size.x * s, n.size.y * s + READING_HEADER)
}

impl Tangle {
    // ---- reading mode ---------------------------------------------------

    /// Whether a page fills the window, or is on its way to.
    pub(super) fn reads(&self, id: u64) -> bool {
        self.expanded == Some(id)
    }

    /// A card's rect in reading mode: the window's size at 100%, centered where the card sits.
    fn big_rect(&self, n: &Node) -> Rect {
        let room = (self.canvas.size() - Vec2::splat(READING_MARGIN * 2.0)).max(vec2(320.0, 240.0));
        Rect::from_center_size(n.rest().center(), reading_size(n, room))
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
        self.hint_since = self.now;
        let (pan, zoom) = self.reading_camera(big);
        self.fly_to(pan, zoom);
    }

    /// Leaves reading mode: the card shrinks back and the camera returns to
    /// where it was, or steps back to show the card among its neighbors.
    pub(super) fn collapse(&mut self) {
        let Some(id) = self.expanded.take() else { return };
        let before = self.before_expand.take();
        self.hint_since = self.now;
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
        (self.middle() - rest.center().to_vec2() * zoom, zoom)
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
                n.big = Rect::from_center_size(n.rest().center(), reading_size(n, size));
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

    // ---- following ------------------------------------------------------

    /// Goes to a card the way a link does: the camera follows, the page takes
    /// the keyboard, and reading mode carries over to it.
    pub(super) fn follow(&mut self, id: u64) {
        let Some(is_page) = self.node(id).map(|n| n.is_page()) else { return };
        if self.expanded.is_some() && is_page {
            self.expand(id);
            return;
        }
        self.drop_expanded();
        self.end_editing();
        self.select_only(id);
        self.focus(if is_page { Some(id) } else { None });
        self.frame(id);
    }

    /// Centers a card at the zoom you were at, or closer when that is too far out to read.
    pub(super) fn frame(&mut self, id: u64) {
        let Some(rest) = self.node(id).map(|n| n.rest()) else { return };
        let (_, zoom) = self.camera_target();
        let fit = self.fit_zoom(rest, 48.0);
        let mut z = zoom.min(fit);
        if z < READABLE {
            z = fit.min(1.0);
        }
        self.fly_to(self.middle() - rest.center().to_vec2() * z, z);
    }

    /// A link was opened from `parent`. Middle-click opens it in the
    /// background; anything else goes there.
    pub(super) fn after_branch(&mut self, parent: u64, child: u64) {
        let (t, _, button, _) = self.last_press;
        if button == 1 && self.now - t < 3.0 {
            self.nudge(parent, child);
        } else {
            self.follow(child);
        }
    }

    /// A card opened in the background: stay put, but make sure it can be seen.
    pub(super) fn nudge(&mut self, parent: u64, child: u64) {
        let Some(p) = self.node(parent).map(|n| n.rest()) else { return };
        let Some((c, url)) = self.node(child).map(|n| (n.rest(), n.url.clone())) else { return };
        if self.expanded.is_none() {
            let (pan, zoom) = self.camera_target();
            if self.view_of(pan, zoom).contains_rect(c) {
                return;
            }
            let both = p.union(c);
            if self.fit_zoom(both, 24.0) >= zoom * 0.6 {
                self.bring_into_view(both);
                return;
            }
        }
        // Too far to show without losing your place: say where it went instead.
        let label = url.split("://").nth(1).unwrap_or(&url).to_string();
        self.toasts.retain(|t| !t.text.starts_with("Opened "));
        self.toast(format!("Opened {} beside this page", ellipsize(&label, 44)), Some(("Go", Action::Follow(child))));
    }

    /// A page the pointer just went into: bring all of it on screen, closer if
    /// it is too small to read.
    pub(super) fn reveal(&mut self, id: u64) {
        if self.expanded == Some(id) {
            return;
        }
        let Some(rest) = self.node(id).map(|n| n.rest()) else { return };
        if self.camera_target().1 < READABLE {
            self.frame(id);
        } else {
            self.bring_into_view(rest);
        }
    }

    /// Too small to read: the click that goes into the page brings the camera
    /// closer instead of landing on whatever is under it.
    pub(super) fn too_small_to_use(&self, id: u64) -> bool {
        self.expanded != Some(id) && self.focused != Some(id) && self.zoom < READABLE
    }

    // ---- across cards ---------------------------------------------------

    /// The way back from the card in use: every card from the first page to it.
    pub(super) fn way(&self) -> Vec<u64> {
        self.active().map(|id| way_back(&self.edges, id)).unwrap_or_default()
    }

    /// The card a card was opened from.
    pub(super) fn parent_of(&self, id: u64) -> Option<u64> {
        self.edges.iter().find(|(_, b)| *b == id).map(|(a, _)| *a).filter(|a| self.node(*a).is_some())
    }

    /// The card most recently opened from a card.
    pub(super) fn newest_child(&self, id: u64) -> Option<u64> {
        self.edges.iter().filter(|(a, _)| *a == id).map(|(_, b)| *b).filter(|b| self.node(*b).is_some()).max()
    }

    /// Back: through the page's own history, then to the card it came from.
    pub(super) fn go_back(&mut self, id: u64) {
        let Some(n) = self.node(id) else { return };
        if n.can_back {
            if let Some(b) = n.browser() {
                b.go_back();
            }
        } else if let Some(parent) = self.parent_of(id) {
            self.follow(parent);
        }
    }

    /// Forward: through the page's own history, then to the card opened from it last.
    pub(super) fn go_forward(&mut self, id: u64) {
        let Some(n) = self.node(id) else { return };
        if n.can_forward {
            if let Some(b) = n.browser() {
                b.go_forward();
            }
        } else if let Some(child) = self.newest_child(id) {
            self.follow(child);
        }
    }

    /// Closes a card. If you were in it, you land on the card it came from.
    pub(super) fn close_and_return(&mut self, id: u64) {
        self.remove_and_return(id, |t| t.close_nodes(&[id]));
    }

    /// Takes a card off the board with `remove`. If you were in it, you land
    /// on the card it came from.
    pub(super) fn remove_and_return(&mut self, id: u64, remove: impl FnOnce(&mut Self)) {
        let inside = self.focused == Some(id) || self.expanded == Some(id);
        let was_expanded = self.expanded == Some(id);
        let parent = self.parent_of(id);
        let before = self.before_expand;
        remove(self);
        if !inside {
            return;
        }
        match parent {
            Some(p) => self.follow(p),
            None if was_expanded => {
                self.drop_expanded();
                if let Some((pan, zoom)) = before {
                    self.fly_to(pan, zoom);
                }
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_opened_from_nothing_is_its_own_way_back() {
        assert_eq!(way_back(&[], 5), vec![5]);
        assert_eq!(way_back(&[(1, 2)], 1), vec![1]);
    }

    #[test]
    fn the_way_back_runs_from_the_first_page_to_this_one() {
        // 1 led to 2, and 2 to both 3 and 4.
        let edges = [(1, 2), (2, 3), (2, 4)];
        assert_eq!(way_back(&edges, 3), vec![1, 2, 3]);
        assert_eq!(way_back(&edges, 4), vec![1, 2, 4]);
        assert_eq!(way_back(&edges, 2), vec![1, 2]);
    }

    #[test]
    fn links_tied_in_a_loop_do_not_go_round_for_ever() {
        let edges = [(1, 2), (2, 3), (3, 1)];
        assert_eq!(way_back(&edges, 3), vec![1, 2, 3]);
    }

    #[test]
    fn a_live_page_fills_the_room() {
        let n = Node::new(1, Kind::Page, Pos2::ZERO, vec2(1024.0, 720.0));
        assert_eq!(reading_size(&n, vec2(1600.0, 900.0)), vec2(1600.0, 900.0));
    }

    #[test]
    fn a_frozen_page_grows_without_stretching() {
        let mut n = Node::new(1, Kind::Page, Pos2::ZERO, vec2(1000.0, 500.0));
        n.frozen = true;
        // Wide room: the height decides.
        let big = reading_size(&n, vec2(3000.0, 1000.0 + READING_HEADER));
        assert_eq!(big, vec2(2000.0, 1000.0 + READING_HEADER));
        // Tall room: the width decides.
        let big = reading_size(&n, vec2(1500.0, 3000.0));
        assert_eq!(big, vec2(1500.0, 750.0 + READING_HEADER));
    }
}
