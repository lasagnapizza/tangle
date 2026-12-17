//! Live pages: pulling frames and requests out of CEF, and which pages stay awake.

use super::*;
use super::graph::ellipsize;
use crate::browser::{self, PageRequest};
use egui::TextureOptions;

impl Tangle {
    /// Pulls titles, frames and requests out of the live pages.
    pub(super) fn sync_pages(&mut self, ctx: &egui::Context, now: f64) {
        let mut requests = Vec::new();
        let mut closed = Vec::new();
        let mut favicons = Vec::new();
        let mut fetch = Vec::new();
        let mut escapes = Vec::new();
        for node in &mut self.nodes {
            let Some(page) = node.page.clone() else { continue };
            let Ok(mut s) = page.try_borrow_mut() else { continue };
            if !s.title.is_empty() && s.title != node.title {
                node.title = s.title.clone();
                self.dirty = true;
            }
            if !s.url.is_empty() && s.url != node.url && !node.waking {
                node.url = s.url.clone();
                self.dirty = true;
            }
            if let Some(url) = s.favicon_url.clone()
                && node.favicon_url.as_ref() != Some(&url)
            {
                node.favicon_url = Some(url.clone());
                fetch.push((node.site(), page.clone(), url));
            }
            if let Some(img) = s.favicon_image.take() {
                favicons.push((node.site(), img));
            }
            node.find = s.find;
            if std::mem::take(&mut s.escape) {
                escapes.push(node.id);
            }
            if s.status != node.status {
                node.status = s.status.clone();
            }
            if let Some(scroll) = s.scroll
                && scroll != node.scroll
            {
                node.scroll = scroll;
                self.dirty = true;
            }
            node.loading = s.loading;
            node.can_back = s.can_back;
            node.can_forward = s.can_forward;
            node.cursor = s.cursor;
            if node.waking && !s.loading && s.frame.is_some() {
                node.waking = false;
                // Loaded again to be frozen: let it scroll back into place first.
                if let Some(f) = &mut node.freezing {
                    f.settle = now + super::freeze::SETTLE;
                    f.give_up = f.give_up.max(f.settle + 1.0);
                }
            }
            if s.frame_dirty && !node.waking {
                s.frame_dirty = false;
                if let Some(img) = s.frame.clone() {
                    match &mut node.texture {
                        Some(t) => t.set(egui::ImageData::Color(img.clone()), TextureOptions::LINEAR),
                        None => {
                            node.texture = Some(ctx.load_texture(
                                format!("page-{}", node.id),
                                egui::ImageData::Color(img.clone()),
                                TextureOptions::LINEAR,
                            ))
                        }
                    }
                    node.last_image = Some(img);
                    node.thumb_dirty = true;
                }
            }
            match (s.popup_rect, s.popup_frame.clone()) {
                (Some(rect), Some(img)) => {
                    if s.popup_dirty || node.popup.is_none() {
                        s.popup_dirty = false;
                        match &mut node.popup {
                            Some((r, t)) => {
                                *r = rect;
                                t.set(egui::ImageData::Color(img), TextureOptions::LINEAR);
                            }
                            None => {
                                let t = ctx.load_texture(
                                    format!("popup-{}", node.id),
                                    egui::ImageData::Color(img),
                                    TextureOptions::LINEAR,
                                );
                                node.popup = Some((rect, t));
                            }
                        }
                    }
                }
                _ => node.popup = None,
            }
            for r in s.requests.drain(..) {
                requests.push((node.id, r));
            }
            if s.closed {
                closed.push(node.id);
            }
        }
        for (site, img) in favicons {
            store::save_favicon(&site, &img);
            let tex = ctx.load_texture(format!("favicon-{site}"), egui::ImageData::Color(Arc::new(img)), TextureOptions::LINEAR);
            self.favicons.insert(site, Some(tex));
        }
        for (site, page, url) in fetch {
            // Known sites keep the icon they have; new ones get theirs fetched.
            self.ensure_favicon(&site);
            if !matches!(self.favicons.get(&site), Some(Some(_))) {
                browser::fetch_favicon(&page, &url);
            }
        }
        for id in closed {
            if let Some(n) = self.node_mut(id) {
                n.page = None;
                n.hidden = false;
            }
        }
        // Esc the page did not use steps out one level: reading mode, then the page.
        for id in escapes {
            if self.expanded == Some(id) {
                self.collapse();
            } else if self.focused == Some(id) {
                self.focus(None);
                self.select_only(id);
            }
        }
        for (id, r) in requests {
            if debug() {
                let what = match &r {
                    PageRequest::Branch(u) => format!("branch {u}"),
                    PageRequest::Adopt(_) => "adopt popup".to_string(),
                    PageRequest::ContextMenu { link } => format!("menu link={link}"),
                    PageRequest::Download { path, done } => format!("download {} done={done}", path.display()),
                    PageRequest::NowAFile => "now a file".to_string(),
                };
                eprintln!("tangle: request from {id}: {what}");
            }
            match r {
                PageRequest::Branch(url) => {
                    let child = self.branch(id, &url, None);
                    self.after_branch(id, child);
                }
                PageRequest::Adopt(state) => {
                    let url = state.borrow().url.clone();
                    let child = self.branch(id, &url, Some(state));
                    self.after_branch(id, child);
                }
                PageRequest::ContextMenu { link } => {
                    self.menu = Some(Menu { kind: MenuKind::Page { node: id, link }, pos: self.pointer });
                }
                PageRequest::NowAFile => self.now_a_file(id),
                PageRequest::Download { path, done } => {
                    if !done && self.never_shown(id) {
                        self.leave_for_download(id);
                    }
                    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    if done {
                        self.toast(format!("Downloaded {name}"), Some(("Show", Action::ShowFile(path))));
                    } else {
                        self.toast(format!("Downloading {name}\u{2026}"), None);
                    }
                }
            }
        }
        self.sync_downloading();
        self.check_freezing(now);
    }

    /// Whether a page has yet to show anything: its link went straight to a file.
    fn never_shown(&self, id: u64) -> bool {
        self.node(id)
            .and_then(|n| n.page.as_ref())
            .is_some_and(|p| p.try_borrow().is_ok_and(|s| !s.committed))
    }

    /// A card whose link turned out to be a file leaves the board, as such a
    /// tab closes in Chrome. Its browser stays open until the download ends.
    fn leave_for_download(&mut self, id: u64) {
        self.remove_and_return(id, |t| {
            if let Some(page) = t.node_mut(id).and_then(|n| n.page.take()) {
                t.downloading.push(page);
            }
            t.remove_node(id);
            // Undo must not bring it back: it would download the file again.
            t.forget(id);
            t.dirty = true;
        });
    }

    /// A card woke up at an address that now leads to a file. Nothing was
    /// downloaded, as nobody asked for it: the card stays as its picture.
    fn now_a_file(&mut self, id: u64) {
        let Some(n) = self.node(id) else { return };
        let label = ellipsize(&n.label(), 42);
        if n.last_image.is_some() {
            self.finish_freeze(id);
            self.toast(format!("\u{201c}{label}\u{201d} leads to a file now, so its card stays frozen"), None);
        } else {
            self.toast(format!("\u{201c}{label}\u{201d} leads to a file now"), None);
        }
    }

    /// Passes on news from pages that left the board for a download, and
    /// closes each once its downloads have ended.
    fn sync_downloading(&mut self) {
        let mut finished = Vec::new();
        self.downloading.retain(|page| {
            let Ok(mut s) = page.try_borrow_mut() else { return true };
            for r in s.requests.drain(..) {
                if let PageRequest::Download { path, done: true } = r {
                    finished.push(path);
                }
            }
            if s.downloads_running > 0 {
                return true;
            }
            if let Some(host) = s.browser.as_ref().and_then(|b| b.host()) {
                host.close_browser(1);
            }
            if crate::app::debug() {
                eprintln!("tangle: closed a page whose downloads ended");
            }
            false
        });
        for path in finished {
            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            self.toast(format!("Downloaded {name}"), Some(("Show", Action::ShowFile(path))));
        }
    }

    /// Decides which pages stay live, which sleep, and at what resolution they render.
    pub(super) fn manage_pages(&mut self, now: f64) {
        let settled = now - self.last_zoom_change > 0.25 && self.fly.is_none();
        let dsf = self.target_dsf();
        let view = self.canvas.expand(120.0);
        let mut waiting = Vec::new();
        // Chromium zoom levels are powers of 1.2: 100% is 0.
        let levels: Vec<f64> = self
            .nodes
            .iter()
            .map(|n| (self.text_size(&n.site()) as f64 / 100.0).ln() / 1.2f64.ln())
            .collect();
        for i in 0..self.nodes.len() {
            let screen = self.rect_w2s(self.nodes[i].full());
            let visible = screen.intersects(view);
            let node = &mut self.nodes[i];
            if visible {
                node.last_visible = now;
            }
            if let Some(host) = node.host() {
                if (host.zoom_level() - levels[i]).abs() > 0.001 {
                    host.set_zoom_level(levels[i]);
                }
                // A page being frozen keeps drawing, even off screen.
                let drawn = visible || node.freezing.is_some();
                if drawn && node.hidden {
                    host.was_hidden(0);
                    node.hidden = false;
                } else if !drawn && !node.hidden {
                    host.was_hidden(1);
                    node.hidden = true;
                }
                // The page is as big as its card is shown: this follows reading mode growing and shrinking.
                let want = node.content().size();
                let want = (want.x.round().max(1.0) as i32, want.y.round().max(1.0) as i32);
                let resized = node
                    .page
                    .as_ref()
                    .and_then(|p| p.try_borrow_mut().ok())
                    .map(|mut s| std::mem::replace(&mut s.size, want) != want)
                    .unwrap_or(false);
                if resized {
                    host.was_resized();
                }
                // A page being frozen is drawn at its own scale until it is done.
                if visible && settled && node.freezing.is_none() && (node.dsf - dsf).abs() > 0.01 {
                    node.dsf = dsf;
                    if let Some(page) = &node.page
                        && let Ok(mut s) = page.try_borrow_mut()
                    {
                        s.dsf = dsf;
                    }
                    host.notify_screen_info_changed();
                    host.was_resized();
                }
            } else if node.is_page() && node.page.is_none() && !node.frozen && visible && screen.width() >= MIN_LIVE_WIDTH {
                // Biggest on screen first.
                waiting.push((screen.area(), node.id));
            }
        }
        if !settled {
            return;
        }
        waiting.sort_by(|a, b| b.0.total_cmp(&a.0));
        // Wake at most two per frame; make room by sleeping pages nobody can see.
        for (_, id) in waiting.into_iter().take(2) {
            if self.live_count() >= max_live() && !self.sleep_oldest_hidden(view) {
                break;
            }
            self.wake(id, dsf);
        }
        while self.live_count() > max_live() {
            if !self.sleep_oldest_hidden(view) {
                break;
            }
        }
    }

    /// Opens a sleeping page again at its address and scroll. It shows its
    /// picture until the page has loaded.
    pub(super) fn wake(&mut self, id: u64, dsf: f32) {
        let branch_all = self.branch_all;
        let Some(node) = self.node_mut(id) else { return };
        node.dsf = dsf;
        let size = node.content().size();
        node.page = Some(browser::open(
            &node.url,
            (size.x.round() as i32, size.y.round() as i32),
            dsf,
            branch_all,
            Some(node.scroll),
        ));
        node.waking = node.texture.is_some();
        node.hidden = false;
        node.loading = true;
    }

    /// Closes the live page seen longest ago that is off screen. Its last frame stays.
    pub(super) fn sleep_oldest_hidden(&mut self, view: Rect) -> bool {
        let victim = self
            .nodes
            .iter()
            .filter(|n| n.page.is_some() && Some(n.id) != self.focused && n.freezing.is_none())
            .filter(|n| !self.rect_w2s(n.full()).intersects(view))
            .min_by(|a, b| a.last_visible.total_cmp(&b.last_visible))
            .map(|n| n.id);
        let Some(id) = victim else { return false };
        if let Some(n) = self.node_mut(id) {
            if let Some(host) = n.host() {
                host.close_browser(1);
            }
            n.page = None;
            n.popup = None;
            n.loading = false;
            if crate::app::debug() {
                eprintln!("tangle: sleep page {id}");
            }
        }
        true
    }

    /// Loads a site's saved favicon, once.
    pub(super) fn ensure_favicon(&mut self, site: &str) {
        if site.is_empty() || self.favicons.contains_key(site) {
            return;
        }
        let tex = store::load_favicon(site).map(|img| {
            self.ctx.load_texture(format!("favicon-{site}"), egui::ImageData::Color(Arc::new(img)), TextureOptions::LINEAR)
        });
        self.favicons.insert(site.to_string(), tex);
    }
}
