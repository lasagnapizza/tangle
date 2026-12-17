//! Freezing: a page kept as a picture. Its browser closes and its last frame
//! stays, saved at full size, so a tree of pages stays the way it was built:
//! nothing reloads, and a stray scroll or click cannot change it.

use super::*;
use egui::TextureOptions;

/// The longest a page drawn again waits for a sharp frame before it keeps what it has.
const SHARP_WAIT: f64 = 1.5;
/// The longest a sleeping page waits to load again before it keeps its old picture.
const WAKE_WAIT: f64 = 12.0;
/// How long a page that has just loaded again gets to scroll back into place.
/// It scrolls once more 700 ms after loading, for pages that grow.
pub(super) const SETTLE: f64 = 0.9;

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
        let (now, ppp) = (self.now, self.ppp);
        let Some(n) = self.node(id) else { return };
        let want = freeze_scale(n.dsf, ppp);
        let host = n.host();
        if host.is_none() || n.waking {
            // Asleep, it shows the picture it had. That will do if it is sharp;
            // if not, the page loads again first.
            let sharp = n.last_image.as_ref().is_some_and(|img| sharp_enough(img.resolution()[0], n.size.x, ppp));
            if sharp {
                self.finish_freeze(id);
                return;
            }
            match host {
                Some(host) => self.redraw_at(id, &host, want),
                None => self.wake(id, want),
            }
            if let Some(n) = self.node_mut(id) {
                n.freezing = Some(Freezing { want, settle: now, give_up: now + WAKE_WAIT });
            }
            if debug() {
                eprintln!("tangle: freeze {id}: loading again first");
            }
            return;
        }
        let Some(host) = host else { return };
        // Drawn small from far away, the frame would stay blurry: draw it again at full size first.
        if (n.dsf - want).abs() > 0.01 || n.grow > 0.0 {
            self.redraw_at(id, &host, want);
            if let Some(n) = self.node_mut(id) {
                n.freezing = Some(Freezing { want, settle: now, give_up: now + SHARP_WAIT });
            }
            if debug() {
                eprintln!("tangle: freeze {id}: drawing again first");
            }
        } else {
            self.finish_freeze(id);
        }
    }

    /// Has a live page drawn again at another scale.
    fn redraw_at(&mut self, id: u64, host: &BrowserHost, dsf: f32) {
        if let Some(n) = self.node_mut(id) {
            n.dsf = dsf;
            if let Some(page) = &n.page
                && let Ok(mut s) = page.try_borrow_mut()
            {
                s.dsf = dsf;
            }
        }
        host.notify_screen_info_changed();
        host.was_resized();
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
                let Some(f) = n.freezing else { return false };
                // Still shrinking back from reading mode: its frames are the wrong size.
                if n.grow > 0.0 {
                    return false;
                }
                if n.page.is_none() || now > f.give_up {
                    return true;
                }
                let width = n.size.x * f.want;
                let sharp = n.last_image.as_ref().is_some_and(|img| (img.resolution()[0] as f32 - width).abs() <= 2.0);
                sharp && !n.waking && now >= f.settle
            })
            .map(|n| n.id)
            .collect();
        for id in ready {
            self.finish_freeze(id);
        }
    }
}

/// Whether a picture `width` pixels wide is sharp on a card `card` points wide:
/// at least one image pixel per screen pixel at 100%.
fn sharp_enough(width: usize, card: f32, ppp: f32) -> bool {
    width as f32 >= card * ppp - 2.0
}

/// The scale a page is frozen at, from the one it is drawn at now: at least
/// one image pixel per screen pixel at 100%, and at most two.
fn freeze_scale(current: f32, ppp: f32) -> f32 {
    current.clamp(ppp, ppp * 2.0).clamp(0.5, 3.0)
}

#[cfg(test)]
mod tests {
    use super::{freeze_scale, sharp_enough};

    #[test]
    fn a_saved_thumbnail_is_not_sharp_enough_to_freeze() {
        // Thumbnails are saved at most 960 pixels wide.
        assert!(!sharp_enough(960, 1024.0, 1.0));
        assert!(!sharp_enough(1024, 1024.0, 2.0));
        assert!(sharp_enough(1024, 1024.0, 1.0));
        assert!(sharp_enough(2048, 1024.0, 2.0));
    }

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
