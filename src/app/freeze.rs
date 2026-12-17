//! Freezing: a page kept as a picture. Its browser closes and its last frame
//! stays, saved at full size, so a tree of pages stays the way it was built:
//! nothing reloads, and a stray scroll or click cannot change it.

use super::*;
use egui::TextureOptions;

/// The longest a freezing page waits for a sharp frame before it keeps what it has.
const SHARP_WAIT: f64 = 1.5;

impl Tangle {
    /// Freezes a page (`on`), or lets it load again.
    pub(super) fn set_frozen(&mut self, id: u64, on: bool) {
        let Some(n) = self.node(id).filter(|n| n.is_page()) else { return };
        let (frozen, busy, shown) = (n.frozen, n.freezing.is_some(), n.texture.is_some());
        if !on {
            if frozen || busy {
                self.checkpoint();
                self.thaw(id);
            }
            return;
        }
        if frozen || busy {
            return;
        }
        if !shown {
            self.toast("Nothing to freeze yet: the page has not shown anything", None);
            return;
        }
        self.checkpoint();
        self.start_freeze(id);
    }

    /// Freezes a page: at once, or once it has been drawn again sharp, at its size on the board.
    pub(super) fn start_freeze(&mut self, id: u64) {
        // Filling the window, the page is laid out at the window's size: the
        // picture is taken back on the board, at the card's size.
        if self.expanded == Some(id) {
            self.collapse();
        }
        let Some(n) = self.node(id) else { return };
        let (dsf, waking, host, grown) = (n.dsf, n.waking, n.host(), n.grow > 0.0);
        let want = freeze_scale(dsf, self.ppp);
        match host {
            // Drawn small from far away, the frame would stay blurry: draw it again at full size first.
            Some(host) if ((dsf - want).abs() > 0.01 || grown) && !waking => {
                let now = self.now;
                if let Some(n) = self.node_mut(id) {
                    n.dsf = want;
                    n.freezing = Some((now, want));
                    if let Some(page) = &n.page
                        && let Ok(mut s) = page.try_borrow_mut()
                    {
                        s.dsf = want;
                    }
                }
                host.notify_screen_info_changed();
                host.was_resized();
            }
            _ => self.finish_freeze(id),
        }
    }

    /// Freezes a page again with a picture it had before, the way undo puts it back.
    pub(super) fn refreeze(&mut self, id: u64, picture: Picture, url: &str, title: &str) {
        let ctx = self.ctx.clone();
        let board = self.board;
        let Some(n) = self.node_mut(id) else { return };
        n.url = url.to_string();
        n.title = title.to_string();
        n.scroll = picture.scroll;
        let image = egui::ImageData::Color(picture.image.clone());
        match &mut n.texture {
            Some(t) => t.set(image, TextureOptions::LINEAR),
            None => n.texture = Some(ctx.load_texture(format!("page-{board}-{id}"), image, TextureOptions::LINEAR)),
        }
        n.last_image = Some(picture.image);
        self.finish_freeze(id);
    }

    /// Keeps what the page shows now and closes its browser.
    pub(super) fn finish_freeze(&mut self, id: u64) {
        if self.focused == Some(id) {
            self.focus(None);
        }
        if self.capture == Some(id) {
            self.capture = None;
            self.buttons = 0;
        }
        if self.hover_page == Some(id) {
            self.hover_page = None;
        }
        if self.find.as_ref().is_some_and(|f| f.node == id) {
            self.find = None;
        }
        let Some(n) = self.node_mut(id) else { return };
        n.freezing = None;
        if n.last_image.is_none() {
            return;
        }
        if let Some(host) = n.host() {
            host.close_browser(1);
        }
        n.page = None;
        n.popup = None;
        n.loading = false;
        n.waking = false;
        n.hidden = false;
        n.can_back = false;
        n.can_forward = false;
        n.status.clear();
        n.find = None;
        n.cursor = CursorIcon::Default;
        n.frozen = true;
        n.thumb_dirty = true;
        if debug() {
            let [w, h] = n.last_image.as_ref().map_or([0, 0], |i| i.resolution());
            eprintln!("tangle: froze {id} at {w}x{h}");
        }
        // Save the picture now, not with the next round of snapshots.
        self.last_thumbs = f64::NEG_INFINITY;
        self.dirty = true;
    }

    /// Lets a frozen page load again. It wakes like a sleeping one: at its
    /// address and scroll, showing its picture until the page is ready.
    pub(super) fn thaw(&mut self, id: u64) {
        if debug() {
            eprintln!("tangle: thaw {id}");
        }
        if let Some(n) = self.node_mut(id) {
            n.frozen = false;
            n.freezing = None;
        }
        self.dirty = true;
    }

    /// Finishes freezing pages whose sharp frame has arrived, or that waited long enough.
    pub(super) fn check_freezing(&mut self, now: f64) {
        let ready: Vec<u64> = self
            .nodes
            .iter()
            .filter(|n| {
                let Some((since, want)) = n.freezing else { return false };
                let width = n.size.x * want;
                let sharp = n.last_image.as_ref().is_some_and(|img| (img.resolution()[0] as f32 - width).abs() <= 2.0);
                // Still shrinking back from reading mode: its frames are the wrong size.
                let home = n.grow <= 0.0;
                n.page.is_none() || (home && (sharp || now - since > SHARP_WAIT))
            })
            .map(|n| n.id)
            .collect();
        for id in ready {
            self.finish_freeze(id);
        }
    }
}

/// The scale a page is frozen at, from the one it is drawn at now: at least
/// one image pixel per screen pixel at 100%, and at most two.
fn freeze_scale(current: f32, ppp: f32) -> f32 {
    current.clamp(ppp, ppp * 2.0).clamp(0.5, 3.0)
}

#[cfg(test)]
mod tests {
    use super::freeze_scale;

    #[test]
    fn a_page_seen_from_far_away_freezes_sharp() {
        assert_eq!(freeze_scale(0.5, 1.0), 1.0);
        assert_eq!(freeze_scale(0.75, 2.0), 2.0);
    }

    #[test]
    fn a_page_seen_up_close_keeps_its_detail_up_to_twice() {
        assert_eq!(freeze_scale(1.5, 1.0), 1.5);
        assert_eq!(freeze_scale(3.0, 1.0), 2.0);
        assert_eq!(freeze_scale(3.0, 2.0), 3.0);
    }
}
