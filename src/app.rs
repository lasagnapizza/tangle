//! The canvas: camera, nodes, edges, input routing, and which pages stay live.

use crate::browser::{self, PageRequest, Shared};
use crate::keys;
use crate::store::{self, SavedCanvas, SavedNode};
use cef::*;
use egui::{
    Color32, CornerRadius, CursorIcon, Event, FontId, Id, Key, Pos2, Rect, Sense, Stroke,
    TextureHandle, TextureOptions, Vec2, pos2, vec2,
};
use std::sync::Arc;

/// Header height in world units (one world unit is one CSS pixel of a page).
const HEADER: f32 = 34.0;
const DEFAULT_SIZE: Vec2 = vec2(1024.0, 720.0);
const MIN_SIZE: Vec2 = vec2(360.0, 240.0);
/// Most browsers kept alive at once (TANGLE_MAX_LIVE overrides). The rest show their last frame.
fn max_live() -> usize {
    static N: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *N.get_or_init(|| {
        std::env::var("TANGLE_MAX_LIVE").ok().and_then(|v| v.parse().ok()).unwrap_or(6).max(1)
    })
}
/// A node narrower than this on screen does not need a live page.
const MIN_LIVE_WIDTH: f32 = 140.0;
const START_URL: &str = "https://en.wikipedia.org/wiki/Graph_theory";

const BG: Color32 = Color32::from_rgb(14, 16, 20);
const DOT: Color32 = Color32::from_rgb(38, 43, 53);
const CARD: Color32 = Color32::from_rgb(27, 30, 37);
const CARD_EDGE: Color32 = Color32::from_rgb(48, 53, 64);
const TEXT: Color32 = Color32::from_rgb(222, 226, 233);
const DIM: Color32 = Color32::from_rgb(128, 136, 150);
const ACCENT: Color32 = Color32::from_rgb(122, 162, 247);
const EDGE: Color32 = Color32::from_rgb(104, 114, 134);

struct Node {
    id: u64,
    /// World position of the header's top-left corner.
    pos: Pos2,
    /// Page viewport in CSS pixels, which is also its size in world units.
    size: Vec2,
    url: String,
    title: String,
    page: Option<Shared>,
    texture: Option<TextureHandle>,
    popup: Option<(Rect, TextureHandle)>,
    last_image: Option<Arc<egui::ColorImage>>,
    thumb_dirty: bool,
    hidden: bool,
    /// Woken from a snapshot and still loading: keep showing the snapshot.
    waking: bool,
    last_visible: f64,
    loading: bool,
    can_back: bool,
    can_forward: bool,
    cursor: CursorIcon,
    dsf: f32,
}

impl Node {
    fn new(id: u64, pos: Pos2, size: Vec2, url: &str) -> Self {
        Self {
            id,
            pos,
            size,
            url: url.to_string(),
            title: String::new(),
            page: None,
            texture: None,
            popup: None,
            last_image: None,
            thumb_dirty: false,
            hidden: false,
            waking: false,
            last_visible: 0.0,
            loading: false,
            can_back: false,
            can_forward: false,
            cursor: CursorIcon::Default,
            dsf: 1.0,
        }
    }

    fn full(&self) -> Rect {
        Rect::from_min_size(self.pos, self.size + vec2(0.0, HEADER))
    }

    fn content(&self) -> Rect {
        Rect::from_min_size(self.pos + vec2(0.0, HEADER), self.size)
    }

    fn browser(&self) -> Option<cef::Browser> {
        self.page.as_ref().and_then(|p| p.try_borrow().ok()?.browser.clone())
    }

    fn host(&self) -> Option<BrowserHost> {
        self.browser().and_then(|b| b.host())
    }

    fn label(&self) -> String {
        if !self.title.is_empty() {
            self.title.clone()
        } else {
            self.url.clone()
        }
    }
}

struct Menu {
    node: u64,
    link: String,
    pos: Pos2,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Btn {
    Back,
    Forward,
    Reload,
    Close,
}

/// What is under the pointer. Only `Content` belongs to the page.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    Header,
    Content,
    Grip,
    Port,
    Button(Btn),
}

/// What a held mouse button is doing on the canvas.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Drag {
    None,
    Pan,
    Move(u64),
    Resize(u64),
    Link(u64),
    Button(u64, Btn),
}

pub struct Tangle {
    nodes: Vec<Node>,
    edges: Vec<(u64, u64)>,
    next_id: u64,
    pan: Vec2,
    zoom: f32,
    fly: Option<(Vec2, f32)>,
    last_zoom_change: f64,
    focused: Option<u64>,
    branch_all: bool,
    url_text: String,
    url_bar: Id,
    want_url_focus: bool,
    /// Ctrl+T: Enter in the address bar opens a new page instead of navigating.
    url_new_page: bool,
    close_focused: bool,
    quit: bool,
    fit_requested: bool,
    canvas: Rect,
    toolbar: Rect,
    menu: Option<Menu>,
    menu_rect: Option<Rect>,
    drag: Drag,
    /// Last header press, for double-click: (time, node).
    last_header_press: (f64, u64),
    /// Page that holds the mouse while a button is down over it.
    capture: Option<u64>,
    buttons: u32,
    hover_page: Option<u64>,
    pointer: Pos2,
    last_press: (f64, Pos2, u8, i32),
    keys: Vec<Event>,
    dirty: bool,
    last_save: f64,
    last_thumbs: f64,
    ppp: f32,
    first_frame: bool,
}

impl Tangle {
    pub fn new(cc: &eframe::CreationContext) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::from_rgb(20, 22, 28);
        visuals.extreme_bg_color = Color32::from_rgb(12, 13, 17);
        cc.egui_ctx.set_visuals(visuals);

        let mut app = Self {
            nodes: Vec::new(),
            edges: Vec::new(),
            next_id: 1,
            pan: vec2(80.0, 60.0),
            zoom: 0.75,
            fly: None,
            last_zoom_change: 0.0,
            focused: None,
            branch_all: false,
            url_text: String::new(),
            url_bar: Id::unique("url-bar"),
            want_url_focus: false,
            url_new_page: false,
            close_focused: false,
            quit: false,
            fit_requested: false,
            canvas: Rect::NOTHING,
            toolbar: Rect::NOTHING,
            menu: None,
            menu_rect: None,
            drag: Drag::None,
            last_header_press: (0.0, 0),
            capture: None,
            buttons: 0,
            hover_page: None,
            pointer: Pos2::ZERO,
            last_press: (0.0, Pos2::ZERO, 0, 0),
            keys: Vec::new(),
            dirty: false,
            last_save: 0.0,
            last_thumbs: 0.0,
            ppp: cc.egui_ctx.pixels_per_point(),
            first_frame: true,
        };

        if let Some(saved) = store::load() {
            app.pan = vec2(saved.pan[0], saved.pan[1]);
            app.zoom = saved.zoom.clamp(0.1, 2.5);
            app.next_id = saved.next_id.max(1);
            app.edges = saved.edges;
            app.branch_all = saved.branch_all;
            for n in saved.nodes {
                let mut node = Node::new(n.id, pos2(n.pos[0], n.pos[1]), vec2(n.size[0], n.size[1]), &n.url);
                node.title = n.title;
                if let Some(img) = store::load_thumb(n.id) {
                    let img = Arc::new(img);
                    node.texture = Some(cc.egui_ctx.load_texture(
                        format!("page-{}", n.id),
                        egui::ImageData::Color(img.clone()),
                        TextureOptions::LINEAR,
                    ));
                    node.last_image = Some(img);
                }
                app.next_id = app.next_id.max(n.id + 1);
                app.nodes.push(node);
            }
        }
        app
    }

    // ---- camera ---------------------------------------------------------

    fn w2s(&self, p: Pos2) -> Pos2 {
        self.canvas.min + self.pan + p.to_vec2() * self.zoom
    }

    fn s2w(&self, p: Pos2) -> Pos2 {
        ((p - self.canvas.min - self.pan) / self.zoom).to_pos2()
    }

    fn rect_w2s(&self, r: Rect) -> Rect {
        Rect::from_min_max(self.w2s(r.min), self.w2s(r.max))
    }

    fn zoom_at(&mut self, screen: Pos2, factor: f32, now: f64) {
        let world = self.s2w(screen);
        self.zoom = (self.zoom * factor).clamp(0.1, 2.5);
        self.pan = screen - self.canvas.min - world.to_vec2() * self.zoom;
        self.fly = None;
        self.last_zoom_change = now;
        self.dirty = true;
    }

    fn fly_to_rect(&mut self, world: Rect, max_zoom: f32) {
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

    fn fit_all(&mut self) {
        let mut bounds = Rect::NOTHING;
        for n in &self.nodes {
            bounds = bounds.union(n.full());
        }
        self.fly_to_rect(bounds, 1.0);
    }

    fn target_dsf(&self) -> f32 {
        ((self.zoom * self.ppp * 4.0).round() / 4.0).clamp(0.5, 3.0)
    }

    // ---- nodes ----------------------------------------------------------

    fn index(&self, id: u64) -> Option<usize> {
        self.nodes.iter().position(|n| n.id == id)
    }

    fn node(&self, id: u64) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    fn node_mut(&mut self, id: u64) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }

    fn live_count(&self) -> usize {
        self.nodes.iter().filter(|n| n.page.is_some()).count()
    }

    fn add_node(&mut self, pos: Pos2, size: Vec2, url: &str, page: Option<Shared>) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let mut node = Node::new(id, pos, size, url);
        node.dsf = self.target_dsf();
        node.page = Some(page.unwrap_or_else(|| {
            browser::open(url, (size.x as i32, size.y as i32), node.dsf, self.branch_all)
        }));
        node.loading = true;
        self.nodes.push(node);
        self.dirty = true;
        id
    }

    /// Where a new child of `parent` goes: to its right, stacked below older siblings.
    fn child_slot(&self, parent: u64) -> Pos2 {
        let Some(p) = self.node(parent) else { return Pos2::ZERO };
        let x = p.pos.x + p.size.x + 160.0;
        let mut y = p.pos.y;
        loop {
            let candidate = Rect::from_min_size(pos2(x, y), p.size + vec2(0.0, HEADER));
            if !self.nodes.iter().any(|n| n.full().expand(20.0).intersects(candidate)) {
                return pos2(x, y);
            }
            y += p.size.y + HEADER + 60.0;
        }
    }

    fn branch(&mut self, parent: u64, url: &str, page: Option<Shared>) {
        let size = self.node(parent).map(|p| p.size).unwrap_or(DEFAULT_SIZE);
        let pos = self.child_slot(parent);
        if let Some(page) = &page {
            if let Ok(mut s) = page.try_borrow_mut() {
                s.size = (size.x as i32, size.y as i32);
            }
        }
        let id = self.add_node(pos, size, url, page);
        self.edges.push((parent, id));
    }

    fn open_root(&mut self, url: &str) {
        let center = self.s2w(self.canvas.center());
        let mut pos = center - (DEFAULT_SIZE + vec2(0.0, HEADER)) / 2.0;
        while self.nodes.iter().any(|n| n.full().intersects(Rect::from_min_size(pos, DEFAULT_SIZE))) {
            pos += vec2(48.0, 48.0);
        }
        let id = self.add_node(pos, DEFAULT_SIZE, url, None);
        self.focus(Some(id));
        if let Some(n) = self.node(id) {
            let r = n.full();
            self.fly_to_rect(r, 1.0);
        }
    }

    fn close_node(&mut self, id: u64) {
        if let Some(i) = self.index(id) {
            let node = self.nodes.remove(i);
            if let Some(host) = node.host() {
                host.close_browser(1);
            }
            store::remove_thumb(id);
        }
        self.edges.retain(|(a, b)| *a != id && *b != id);
        if self.focused == Some(id) {
            self.focused = None;
        }
        if self.capture == Some(id) {
            self.capture = None;
        }
        self.dirty = true;
    }

    fn focus(&mut self, id: Option<u64>) {
        if self.focused == id {
            return;
        }
        if let Some(old) = self.focused.and_then(|o| self.node(o)).and_then(|n| n.host()) {
            old.set_focus(0);
        }
        self.focused = id;
        if let Some(id) = id
            && let Some(i) = self.index(id)
        {
            let node = self.nodes.remove(i);
            self.nodes.push(node);
            if let Some(host) = self.nodes.last().and_then(|n| n.host()) {
                host.set_focus(1);
            }
        }
    }

    /// The node under a screen point, topmost first, and which part was hit.
    /// Screen rects of a node's resize grip and link port.
    fn handles(&self, n: &Node) -> (Rect, Rect) {
        let content = self.rect_w2s(n.content());
        let grip = Rect::from_center_size(content.max, vec2(20.0, 20.0));
        let port_r = (6.0 * self.zoom).clamp(4.0, 7.0);
        let port = Rect::from_center_size(pos2(content.max.x, content.center().y), Vec2::splat(port_r * 3.0));
        (grip, port)
    }

    /// Screen rects of the header buttons, or None when the header is too small for them.
    fn header_buttons(&self, n: &Node) -> Option<[(Btn, Rect); 4]> {
        let full = self.rect_w2s(n.full());
        let content = self.rect_w2s(n.content());
        let size = content.min.y - full.min.y;
        if size < 16.0 {
            return None;
        }
        let x0 = full.max.x - size * 4.0 - 12.0 * self.zoom * 0.4;
        let at = |k: f32| Rect::from_min_size(pos2(x0 + size * k, full.min.y), vec2(size, size));
        Some([
            (Btn::Back, at(0.0)),
            (Btn::Forward, at(1.0)),
            (Btn::Reload, at(2.0)),
            (Btn::Close, at(3.0)),
        ])
    }

    /// The node under a screen point, topmost first, and which part of it.
    fn hit(&self, p: Pos2) -> Option<(u64, Part)> {
        for n in self.nodes.iter().rev() {
            let (grip, port) = self.handles(n);
            if grip.contains(p) {
                return Some((n.id, Part::Grip));
            }
            if port.contains(p) {
                return Some((n.id, Part::Port));
            }
            if !self.rect_w2s(n.full()).contains(p) {
                continue;
            }
            if self.rect_w2s(n.content()).contains(p) {
                return Some((n.id, Part::Content));
            }
            if let Some(buttons) = self.header_buttons(n)
                && let Some((b, _)) = buttons.iter().find(|(_, r)| r.contains(p))
            {
                return Some((n.id, Part::Button(*b)));
            }
            return Some((n.id, Part::Header));
        }
        None
    }

    fn over_ui(&self, p: Pos2) -> bool {
        self.toolbar.contains(p) || self.menu_rect.is_some_and(|r| r.contains(p))
    }

    fn page_point(&self, id: u64, screen: Pos2) -> MouseEvent {
        let content = self.node(id).map(|n| n.content()).unwrap_or(Rect::NOTHING);
        let w = self.s2w(screen) - content.min;
        MouseEvent {
            x: w.x.round() as i32,
            y: w.y.round() as i32,
            modifiers: self.buttons,
        }
    }

    // ---- pages ----------------------------------------------------------

    /// Pulls titles, frames and requests out of the live pages.
    fn sync_pages(&mut self, ctx: &egui::Context, now: f64) {
        let mut requests = Vec::new();
        let mut closed = Vec::new();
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
            node.loading = s.loading;
            node.can_back = s.can_back;
            node.can_forward = s.can_forward;
            node.cursor = s.cursor;
            if node.waking && !s.loading && s.frame.is_some() {
                node.waking = false;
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
        for id in closed {
            if let Some(n) = self.node_mut(id) {
                n.page = None;
                n.hidden = false;
            }
        }
        for (id, r) in requests {
            if debug() {
                let what = match &r {
                    PageRequest::Branch(u) => format!("branch {u}"),
                    PageRequest::Adopt(_) => "adopt popup".to_string(),
                    PageRequest::ContextMenu { link } => format!("menu link={link}"),
                };
                eprintln!("tangle: request from {id}: {what}");
            }
            match r {
                PageRequest::Branch(url) => self.branch(id, &url, None),
                PageRequest::Adopt(state) => {
                    let url = state.borrow().url.clone();
                    self.branch(id, &url, Some(state));
                }
                PageRequest::ContextMenu { link } => {
                    self.menu = Some(Menu { node: id, link, pos: self.pointer });
                }
            }
        }
        let _ = now;
    }

    /// Decides which pages stay live, which sleep, and at what resolution they render.
    fn manage_pages(&mut self, now: f64) {
        let settled = now - self.last_zoom_change > 0.25 && self.fly.is_none();
        let dsf = self.target_dsf();
        let view = self.canvas.expand(120.0);
        let mut waiting = Vec::new();
        for i in 0..self.nodes.len() {
            let screen = self.rect_w2s(self.nodes[i].full());
            let visible = screen.intersects(view);
            let node = &mut self.nodes[i];
            if visible {
                node.last_visible = now;
            }
            if let Some(host) = node.host() {
                if visible && node.hidden {
                    host.was_hidden(0);
                    node.hidden = false;
                } else if !visible && !node.hidden {
                    host.was_hidden(1);
                    node.hidden = true;
                }
                if visible && settled && (node.dsf - dsf).abs() > 0.01 {
                    node.dsf = dsf;
                    if let Some(page) = &node.page
                        && let Ok(mut s) = page.try_borrow_mut()
                    {
                        s.dsf = dsf;
                    }
                    host.notify_screen_info_changed();
                    host.was_resized();
                }
            } else if node.page.is_none() && visible && screen.width() >= MIN_LIVE_WIDTH {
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
            let branch_all = self.branch_all;
            if let Some(node) = self.node_mut(id) {
                node.dsf = dsf;
                node.page = Some(browser::open(
                    &node.url,
                    (node.size.x as i32, node.size.y as i32),
                    dsf,
                    branch_all,
                ));
                node.waking = node.texture.is_some();
                node.hidden = false;
                node.loading = true;
            }
        }
        while self.live_count() > max_live() {
            if !self.sleep_oldest_hidden(view) {
                break;
            }
        }
    }

    /// Closes the live page seen longest ago that is off screen. Its last frame stays.
    fn sleep_oldest_hidden(&mut self, view: Rect) -> bool {
        let victim = self
            .nodes
            .iter()
            .filter(|n| n.page.is_some() && Some(n.id) != self.focused)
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

    // ---- input ----------------------------------------------------------

    fn send_key(&self, host: &BrowserHost, ev: &Event) {
        let key_event = |type_: KeyEventType, code: i32, ch: u16, mods: u32| KeyEvent {
            size: std::mem::size_of::<KeyEvent>(),
            type_,
            modifiers: mods,
            windows_key_code: code,
            native_key_code: 0,
            is_system_key: 0,
            character: ch,
            unmodified_character: ch,
            focus_on_editable_field: 0,
        };
        match ev {
            Event::Key { key, pressed, modifiers, .. } => {
                let Some(code) = keys::vk(*key) else { return };
                let mods = keys::flags(modifiers);
                let t = if *pressed { KeyEventType::RAWKEYDOWN } else { KeyEventType::KEYUP };
                host.send_key_event(Some(&key_event(t, code, 0, mods)));
                // Enter and Tab produce no text event in egui, but pages expect a char.
                if *pressed && matches!(key, Key::Enter) {
                    host.send_key_event(Some(&key_event(KeyEventType::CHAR, 0x0D, 0x0D, mods)));
                }
            }
            Event::Text(text) => {
                for ch in text.encode_utf16() {
                    host.send_key_event(Some(&key_event(KeyEventType::CHAR, ch as i32, ch, 0)));
                }
            }
            // egui turns these shortcuts into events of their own; replay them as keys
            // so Chromium runs its own clipboard commands.
            Event::Copy | Event::Cut | Event::Paste(_) => {
                let code = match ev {
                    Event::Copy => 0x43,
                    Event::Cut => 0x58,
                    _ => 0x56,
                };
                let mods = if cfg!(target_os = "macos") { keys::COMMAND } else { keys::CONTROL };
                host.send_key_event(Some(&key_event(KeyEventType::RAWKEYDOWN, code, 0, mods)));
                host.send_key_event(Some(&key_event(KeyEventType::KEYUP, code, 0, mods)));
            }
            _ => {}
        }
    }

    fn resize_by(&mut self, id: u64, d: Vec2) {
        let host = {
            let Some(n) = self.node_mut(id) else { return };
            n.size = (n.size + d).max(MIN_SIZE);
            if let Some(page) = &n.page
                && let Ok(mut s) = page.try_borrow_mut()
            {
                s.size = (n.size.x as i32, n.size.y as i32);
            }
            n.host()
        };
        if let Some(host) = host {
            host.was_resized();
        }
        self.dirty = true;
    }

    fn finish_drag(&mut self, pos: Pos2) {
        match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::Link(from) => {
                if let Some((to, _)) = self.hit(pos)
                    && to != from
                    && !self.edges.iter().any(|e| *e == (from, to) || *e == (to, from))
                {
                    self.edges.push((from, to));
                    self.dirty = true;
                }
            }
            Drag::Button(id, b) => {
                // A click counts only if released on the same button.
                if self.hit(pos) == Some((id, Part::Button(b))) {
                    let browser = self.node(id).and_then(|n| n.browser());
                    match (b, browser) {
                        (Btn::Close, _) => self.close_node(id),
                        (Btn::Back, Some(br)) => br.go_back(),
                        (Btn::Forward, Some(br)) => br.go_forward(),
                        (Btn::Reload, Some(br)) => br.reload(),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    fn handle_events(&mut self, ctx: &egui::Context, now: f64) {
        let events = ctx.input(|i| i.events.clone());
        if debug() {
            for ev in &events {
                if matches!(ev, Event::PointerButton { .. } | Event::MouseWheel { .. } | Event::Zoom(_) | Event::ModifiersChanged(_)) {
                    eprintln!("tangle: event {ev:?}");
                }
            }
            for ev in &self.keys {
                eprintln!("tangle: key to page {ev:?}");
            }
        }
        for ev in &events {
            match ev {
                Event::PointerMoved(p) => {
                    let delta = *p - self.pointer;
                    self.pointer = *p;
                    match self.drag {
                        Drag::Pan => {
                            self.pan += delta;
                            self.fly = None;
                            self.dirty = true;
                        }
                        Drag::Move(id) => {
                            let zoom = self.zoom;
                            if let Some(n) = self.node_mut(id) {
                                n.pos += delta / zoom;
                            }
                            self.dirty = true;
                        }
                        Drag::Resize(id) => self.resize_by(id, delta / self.zoom),
                        _ => {}
                    }
                    if let Some(id) = self.capture {
                        if let Some(host) = self.node(id).and_then(|n| n.host()) {
                            host.send_mouse_move_event(Some(&self.page_point(id, *p)), 0);
                        }
                        continue;
                    }
                    let over = match self.hit(*p) {
                        Some((id, Part::Content)) if !self.over_ui(*p) && self.drag == Drag::None => {
                            Some(id)
                        }
                        _ => None,
                    };
                    if over != self.hover_page
                        && let Some(old) = self.hover_page
                        && let Some(host) = self.node(old).and_then(|n| n.host())
                    {
                        host.send_mouse_move_event(Some(&self.page_point(old, *p)), 1);
                    }
                    self.hover_page = over;
                    if let Some(id) = over
                        && let Some(host) = self.node(id).and_then(|n| n.host())
                    {
                        host.send_mouse_move_event(Some(&self.page_point(id, *p)), 0);
                    }
                }
                Event::PointerGone => {
                    if let Some(old) = self.hover_page.take()
                        && let Some(host) = self.node(old).and_then(|n| n.host())
                    {
                        host.send_mouse_move_event(Some(&self.page_point(old, self.pointer)), 1);
                    }
                }
                Event::PointerButton { pos, button, pressed, modifiers } => {
                    self.pointer = *pos;
                    let (cef_button, flag, code) = match button {
                        egui::PointerButton::Primary => (MouseButtonType::LEFT, keys::LEFT_BUTTON, 0u8),
                        egui::PointerButton::Middle => (MouseButtonType::MIDDLE, keys::MIDDLE_BUTTON, 1),
                        egui::PointerButton::Secondary => (MouseButtonType::RIGHT, keys::RIGHT_BUTTON, 2),
                        _ => continue,
                    };
                    let mods = keys::flags(modifiers);
                    if *pressed {
                        if self.over_ui(*pos) {
                            continue;
                        }
                        if self.menu.is_some() {
                            self.menu = None;
                            continue;
                        }
                        match self.hit(*pos) {
                            Some((id, Part::Content)) => {
                                ctx.memory_mut(|m| m.surrender_focus(self.url_bar));
                                self.focus(Some(id));
                                let (t, p, b, c) = self.last_press;
                                let count = if b == code && now - t < 0.45 && p.distance(*pos) < 6.0 {
                                    (c % 3) + 1
                                } else {
                                    1
                                };
                                self.last_press = (now, *pos, code, count);
                                self.buttons |= flag;
                                self.capture = Some(id);
                                if let Some(host) = self.node(id).and_then(|n| n.host()) {
                                    let mut e = self.page_point(id, *pos);
                                    e.modifiers |= mods;
                                    if debug() {
                                        eprintln!("tangle: click page {} at ({}, {}) mods {:#x} count {count}", id, e.x, e.y, e.modifiers);
                                    }
                                    host.send_mouse_click_event(Some(&e), cef_button, 0, count);
                                }
                            }
                            Some((id, part)) if *button == egui::PointerButton::Primary => {
                                ctx.memory_mut(|m| m.surrender_focus(self.url_bar));
                                self.drag = match part {
                                    Part::Header => {
                                        self.focus(Some(id));
                                        let (t, last) = self.last_header_press;
                                        if last == id && now - t < 0.4 {
                                            if let Some(r) = self.node(id).map(|n| n.full()) {
                                                self.fly_to_rect(r, 1.0);
                                            }
                                        }
                                        self.last_header_press = (now, id);
                                        Drag::Move(id)
                                    }
                                    Part::Grip => {
                                        self.focus(Some(id));
                                        Drag::Resize(id)
                                    }
                                    Part::Port => Drag::Link(id),
                                    Part::Button(b) => Drag::Button(id, b),
                                    Part::Content => Drag::None,
                                };
                            }
                            Some(_) => {
                                if *button == egui::PointerButton::Middle {
                                    self.drag = Drag::Pan;
                                }
                            }
                            None => {
                                self.focus(None);
                                ctx.memory_mut(|m| m.surrender_focus(self.url_bar));
                                if matches!(button, egui::PointerButton::Primary | egui::PointerButton::Middle) {
                                    self.drag = Drag::Pan;
                                }
                            }
                        }
                    } else if self.drag != Drag::None {
                        self.finish_drag(*pos);
                    } else if let Some(id) = self.capture {
                        self.buttons &= !flag;
                        if let Some(host) = self.node(id).and_then(|n| n.host()) {
                            let mut e = self.page_point(id, *pos);
                            e.modifiers |= mods;
                            host.send_mouse_click_event(Some(&e), cef_button, 1, self.last_press.3);
                        }
                        if self.buttons == 0 {
                            self.capture = None;
                        }
                    }
                }
                Event::MouseWheel { unit, delta, modifiers, .. } => {
                    let p = self.pointer;
                    if self.over_ui(p) {
                        continue;
                    }
                    let px = match unit {
                        egui::MouseWheelUnit::Point => *delta,
                        egui::MouseWheelUnit::Line => *delta * 48.0,
                        egui::MouseWheelUnit::Page => *delta * self.canvas.height(),
                    };
                    if modifiers.ctrl || modifiers.mac_cmd {
                        self.zoom_at(p, (px.y * 0.002).exp(), now);
                        continue;
                    }
                    match self.hit(p) {
                        Some((id, Part::Content)) if Some(id) == self.focused => {
                            if let Some(host) = self.node(id).and_then(|n| n.host()) {
                                let e = self.page_point(id, p);
                                host.send_mouse_wheel_event(Some(&e), px.x as i32, px.y as i32);
                            }
                        }
                        _ => {
                            let px = if modifiers.shift && px.x == 0.0 { vec2(px.y, 0.0) } else { px };
                            self.pan += px;
                            self.fly = None;
                            self.dirty = true;
                        }
                    }
                }
                Event::Zoom(f) => {
                    if !self.over_ui(self.pointer) {
                        self.zoom_at(self.pointer, *f, now);
                    }
                }
                _ => {}
            }
        }

        let keys = std::mem::take(&mut self.keys);
        if let Some(host) = self.focused.and_then(|id| self.node(id)).and_then(|n| n.host()) {
            for ev in &keys {
                self.send_key(&host, ev);
            }
        }
    }

    // ---- drawing --------------------------------------------------------

    fn draw_grid(&self, painter: &egui::Painter) {
        painter.rect_filled(self.canvas, 0.0, BG);
        let mut step = 32.0;
        while step * self.zoom < 18.0 {
            step *= 2.0;
        }
        let min = self.s2w(self.canvas.min);
        let max = self.s2w(self.canvas.max);
        let r = (1.2 * self.zoom.sqrt()).clamp(0.8, 1.6);
        let mut x = (min.x / step).floor() * step;
        while x <= max.x {
            let mut y = (min.y / step).floor() * step;
            while y <= max.y {
                painter.circle_filled(self.w2s(pos2(x, y)), r, DOT);
                y += step;
            }
            x += step;
        }
    }

    fn draw_edge(&self, painter: &egui::Painter, a: &Node, b: &Node) {
        let ac = a.content();
        let bc = b.content();
        let (from, to, dir) = if bc.center().x >= ac.center().x {
            (pos2(ac.max.x, ac.center().y), pos2(bc.min.x, bc.center().y), 1.0)
        } else {
            (pos2(ac.min.x, ac.center().y), pos2(bc.max.x, bc.center().y), -1.0)
        };
        let (from, to) = (self.w2s(from), self.w2s(to));
        let dx = ((to.x - from.x).abs() * 0.5).max(40.0) * dir;
        let hot = self.focused == Some(a.id) || self.focused == Some(b.id);
        let color = if hot { ACCENT } else { EDGE };
        let width = (2.2 * self.zoom).clamp(1.6, 3.0);
        let curve = egui::epaint::CubicBezierShape::from_points_stroke(
            [from, from + vec2(dx, 0.0), to - vec2(dx, 0.0), to],
            false,
            Color32::TRANSPARENT,
            Stroke::new(width, color),
        );
        painter.add(curve);
        let s = (9.0 * self.zoom).clamp(5.0, 12.0);
        painter.add(egui::Shape::convex_polygon(
            vec![to, to - vec2(s * dir, s * 0.55), to - vec2(s * dir, -s * 0.55)],
            color,
            Stroke::NONE,
        ));
        painter.circle_filled(from, (3.5 * self.zoom).clamp(2.0, 4.0), color);
    }

    fn draw_button(&self, painter: &egui::Painter, b: Btn, rect: Rect, enabled: bool, hovered: bool) {
        let c = if !enabled {
            Color32::from_rgb(70, 76, 88)
        } else if hovered {
            TEXT
        } else {
            DIM
        };
        if hovered && enabled {
            painter.rect_filled(rect.shrink(2.0), 5.0, Color32::from_rgb(42, 46, 56));
        }
        let r = rect.shrink(rect.height() * 0.32);
        let s = Stroke::new(1.6, c);
        match b {
            Btn::Back => {
                painter.line_segment([pos2(r.center().x + r.width() * 0.15, r.min.y), pos2(r.center().x - r.width() * 0.2, r.center().y)], s);
                painter.line_segment([pos2(r.center().x - r.width() * 0.2, r.center().y), pos2(r.center().x + r.width() * 0.15, r.max.y)], s);
            }
            Btn::Forward => {
                painter.line_segment([pos2(r.center().x - r.width() * 0.15, r.min.y), pos2(r.center().x + r.width() * 0.2, r.center().y)], s);
                painter.line_segment([pos2(r.center().x + r.width() * 0.2, r.center().y), pos2(r.center().x - r.width() * 0.15, r.max.y)], s);
            }
            Btn::Reload => {
                let center = r.center();
                let rad = r.width() * 0.45;
                let pts: Vec<Pos2> = (0..=20)
                    .map(|k| {
                        let a = 0.5 + k as f32 / 20.0 * 4.9;
                        center + vec2(a.cos(), a.sin()) * rad
                    })
                    .collect();
                let tip = pts[20];
                painter.add(egui::Shape::line(pts, s));
                painter.add(egui::Shape::convex_polygon(
                    vec![tip + vec2(-rad * 0.45, -rad * 0.1), tip + vec2(rad * 0.35, -rad * 0.35), tip + vec2(rad * 0.1, rad * 0.45)],
                    c,
                    Stroke::NONE,
                ));
            }
            Btn::Close => {
                painter.line_segment([r.left_top(), r.right_bottom()], s);
                painter.line_segment([r.right_top(), r.left_bottom()], s);
            }
        }
    }

    /// Paints one node. Input is handled in `handle_events`; hover comes from `hit`.
    fn draw_node(&self, painter: &egui::Painter, node: &Node, hover: Option<(u64, Part)>, now: f64) {
        let id = node.id;
        let full = self.rect_w2s(node.full());
        if !full.intersects(self.canvas.expand(40.0)) {
            return;
        }
        let content = self.rect_w2s(node.content());
        let header = Rect::from_min_max(full.min, pos2(full.max.x, content.min.y));
        let radius = (10.0 * self.zoom).clamp(2.0, 10.0);
        let focused = self.focused == Some(id);
        let hover_part = hover.filter(|(h, _)| *h == id).map(|(_, p)| p);

        let shadow = egui::epaint::Shadow {
            offset: [0, (6.0 * self.zoom) as i8],
            blur: (28.0 * self.zoom).clamp(4.0, 28.0) as u8,
            spread: 0,
            color: Color32::from_black_alpha(if focused { 150 } else { 110 }),
        };
        painter.add(shadow.as_shape(full, radius));
        painter.rect_filled(full, radius, CARD);

        // Page content: live frame, or the last one we saw.
        let content_radius = CornerRadius {
            nw: 0,
            ne: 0,
            sw: radius as u8,
            se: radius as u8,
        };
        if let Some(tex) = &node.texture {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            painter.add(
                egui::epaint::RectShape::filled(content, content_radius, Color32::WHITE)
                    .with_texture(tex.id(), uv),
            );
            if node.page.is_none() || node.waking {
                painter.rect_filled(content, content_radius, Color32::from_black_alpha(26));
            }
        } else {
            painter.rect_filled(content, content_radius, Color32::from_rgb(245, 246, 248));
            let size = 15.0 * self.zoom;
            if size > 4.0 {
                painter.text(
                    content.center(),
                    egui::Align2::CENTER_CENTER,
                    if node.page.is_some() { "Loading…" } else { "Asleep" },
                    FontId::proportional(size),
                    Color32::from_rgb(140, 146, 158),
                );
            }
        }
        if let Some((r, tex)) = &node.popup {
            let min = self.w2s(node.content().min + r.min.to_vec2());
            let rect = Rect::from_min_size(min, r.size() * self.zoom);
            painter.image(tex.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }

        // Header: title, host, loading bar, buttons.
        let font = 13.0 * self.zoom;
        let pad = 12.0 * self.zoom;
        let buttons = self.header_buttons(node);
        let buttons_w = if buttons.is_some() { header.height() * 4.0 } else { 0.0 };
        if font < 9.0 {
            // Too small to read in the header: label the card from above instead.
            let mut job = egui::text::LayoutJob::simple_singleline(
                node.label(),
                FontId::proportional(11.5),
                if focused { TEXT } else { Color32::from_rgb(170, 176, 188) },
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(full.width().max(140.0));
            let galley = painter.layout_job(job);
            let at = pos2(full.min.x + 2.0, full.min.y - galley.size().y - 5.0);
            painter.galley(at, galley, TEXT);
        } else {
            let host = node
                .url
                .split("://")
                .nth(1)
                .unwrap_or(&node.url)
                .split('/')
                .next()
                .unwrap_or("")
                .trim_start_matches("www.")
                .to_string();
            let host_galley = painter.layout_no_wrap(host, FontId::proportional(font * 0.92), DIM);
            let avail = header.width() - pad * 2.0 - buttons_w - host_galley.size().x - pad;
            let mut job = egui::text::LayoutJob::simple_singleline(
                node.label(),
                FontId::proportional(font),
                if focused { TEXT } else { Color32::from_rgb(196, 201, 210) },
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(avail.max(10.0));
            let title = painter.layout_job(job);
            let ty = header.center().y - title.size().y / 2.0;
            let title_w = title.size().x;
            painter.galley(pos2(header.min.x + pad, ty), title, TEXT);
            if avail > 40.0 {
                painter.galley(
                    pos2(header.min.x + pad + title_w + pad * 0.8, header.center().y - host_galley.size().y / 2.0),
                    host_galley,
                    DIM,
                );
            }
        }
        if let Some(buttons) = buttons {
            for (b, r) in buttons {
                let enabled = match b {
                    Btn::Back => node.can_back,
                    Btn::Forward => node.can_forward,
                    Btn::Reload => node.page.is_some(),
                    Btn::Close => true,
                };
                self.draw_button(painter, b, r, enabled, hover_part == Some(Part::Button(b)));
            }
        }
        if node.loading && node.page.is_some() {
            let t = (now * 0.9).fract() as f32;
            let w = header.width() * 0.25;
            let x0 = header.min.x + (header.width() + w) * t - w;
            let bar = Rect::from_min_max(
                pos2(x0.max(header.min.x), content.min.y - 2.0),
                pos2((x0 + w).min(header.max.x), content.min.y),
            );
            painter.rect_filled(bar, 0.0, ACCENT);
        }
        let border = if focused { Stroke::new(2.0, ACCENT) } else { Stroke::new(1.0, CARD_EDGE) };
        painter.rect_stroke(full, radius, border, egui::StrokeKind::Outside);

        // Resize grip and link port, shown when they can be used.
        let resizing = self.drag == Drag::Resize(id);
        if focused || hover_part == Some(Part::Grip) || resizing {
            let c = content.max - vec2(3.0, 3.0);
            let color = if hover_part == Some(Part::Grip) || resizing { ACCENT } else { DIM };
            for k in [6.0, 11.0] {
                painter.line_segment([c - vec2(k, 0.0), c - vec2(0.0, k)], Stroke::new(1.5, color));
            }
        }
        let linking = matches!(self.drag, Drag::Link(_));
        if focused || hover_part.is_some() || linking {
            let port_c = pos2(content.max.x, content.center().y);
            let port_r = (6.0 * self.zoom).clamp(4.0, 7.0);
            let fill = if hover_part == Some(Part::Port) { ACCENT } else { CARD };
            painter.circle(port_c, port_r, fill, Stroke::new(1.5, ACCENT));
        }
    }

    fn draw_menu(&mut self, ctx: &egui::Context) {
        let Some(menu) = &self.menu else {
            self.menu_rect = None;
            return;
        };
        let (node, link, pos) = (menu.node, menu.link.clone(), menu.pos);
        let browser = self.node(node).and_then(|n| n.browser());
        let mut close = false;
        let mut branch = None;
        let mut here = None;
        let area = egui::Area::new(Id::unique("page-menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                egui::Frame::menu(ui.style()).show(ui, |ui| {
                    ui.set_min_width(190.0);
                    if !link.is_empty() {
                        if ui.button("Open link as a branch").clicked() {
                            branch = Some(link.clone());
                            close = true;
                        }
                        if ui.button("Open link here").clicked() {
                            here = Some(link.clone());
                            close = true;
                        }
                        if ui.button("Copy link").clicked() {
                            ui.ctx().copy_text(link.clone());
                            close = true;
                        }
                        ui.separator();
                    }
                    if let Some(b) = &browser {
                        if ui.add_enabled(b.can_go_back() == 1, egui::Button::new("Back")).clicked() {
                            b.go_back();
                            close = true;
                        }
                        if ui.add_enabled(b.can_go_forward() == 1, egui::Button::new("Forward")).clicked() {
                            b.go_forward();
                            close = true;
                        }
                        if ui.button("Reload").clicked() {
                            b.reload();
                            close = true;
                        }
                    }
                    if ui.button("Close page").clicked() {
                        close = true;
                        self.close_node(node);
                    }
                });
            });
        self.menu_rect = Some(area.response.rect);
        if let Some(url) = branch {
            self.branch(node, &url, None);
        }
        if let (Some(url), Some(b)) = (here, &browser)
            && let Some(f) = b.main_frame()
        {
            f.load_url(Some(&CefString::from(url.as_str())));
        }
        if close || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.menu = None;
            self.menu_rect = None;
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let frame = egui::Frame::new()
            .fill(Color32::from_rgb(20, 22, 28))
            .inner_margin(egui::Margin::symmetric(12, 8))
            .stroke(Stroke::new(1.0, Color32::from_rgb(34, 38, 46)));
        let resp = egui::Panel::top("toolbar").frame(frame).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("tangle").strong().color(TEXT).size(15.0));
                ui.add_space(10.0);
                if !ui.ctx().memory(|m| m.has_focus(self.url_bar)) {
                    self.url_text = if self.url_new_page {
                        String::new()
                    } else {
                        self.focused.and_then(|id| self.node(id)).map(|n| n.url.clone()).unwrap_or_default()
                    };
                }
                let hint = if self.url_new_page || self.focused.is_none() {
                    "Open a new page: search or type an address"
                } else {
                    "Search or type an address"
                };
                let edit = egui::TextEdit::singleline(&mut self.url_text)
                    .id(self.url_bar)
                    .hint_text(hint)
                    .desired_width(560.0)
                    .margin(egui::Margin::symmetric(10, 6));
                let resp = ui.add(edit);
                if self.want_url_focus {
                    self.want_url_focus = false;
                    resp.request_focus();
                    if self.url_new_page {
                        self.url_text.clear();
                    }
                }
                if resp.lost_focus() {
                    if ui.input(|i| i.key_pressed(Key::Enter)) && !self.url_text.trim().is_empty() {
                        let url = to_url(&self.url_text);
                        let target = if self.url_new_page { None } else { self.focused };
                        match target.and_then(|id| self.node(id)).and_then(|n| n.browser()) {
                            Some(b) => {
                                if let Some(f) = b.main_frame() {
                                    f.load_url(Some(&CefString::from(url.as_str())));
                                }
                            }
                            None => self.open_root(&url),
                        }
                    }
                    self.url_new_page = false;
                }
                if ui.button("+ New page").on_hover_text("Ctrl+T").clicked() {
                    self.url_new_page = true;
                    self.want_url_focus = true;
                }
                let before = self.branch_all;
                ui.toggle_value(&mut self.branch_all, "Branch every link")
                    .on_hover_text("Every link you click opens as a new connected page.\nOff: only Ctrl/middle-click branches.");
                if before != self.branch_all {
                    self.dirty = true;
                    for n in &self.nodes {
                        if let Some(p) = &n.page
                            && let Ok(mut s) = p.try_borrow_mut()
                        {
                            s.branch_all = self.branch_all;
                        }
                    }
                }
                if ui.button("Fit").on_hover_text("Ctrl+0").clicked() {
                    self.fit_all();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "{}%   {} pages, {} live",
                            (self.zoom * 100.0).round(),
                            self.nodes.len(),
                            self.live_count()
                        ))
                        .color(DIM),
                    );
                });
            });
        });
        self.toolbar = resp.response.rect;
    }

    fn hint(&self, painter: &egui::Painter) {
        let text = if self.nodes.is_empty() {
            "Ctrl+T or + New page to open a page"
        } else if self.focused.is_some() {
            "Ctrl/middle-click or right-click a link to branch.   Click empty space to leave the page."
        } else {
            "Click a page to use it.   Drag empty space or scroll to pan.   Ctrl+scroll or pinch to zoom."
        };
        let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(12.5), DIM);
        let size = galley.size() + vec2(28.0, 14.0);
        let rect = Rect::from_center_size(pos2(self.canvas.center().x, self.canvas.max.y - 26.0), size);
        painter.rect_filled(rect, 999.0, Color32::from_rgba_unmultiplied(22, 25, 31, 230));
        painter.rect_stroke(rect, 999.0, Stroke::new(1.0, CARD_EDGE), egui::StrokeKind::Inside);
        painter.galley(rect.min + vec2(14.0, 7.0), galley, DIM);
    }

    // ---- persistence ----------------------------------------------------

    fn save(&mut self, thumbs: bool) {
        let canvas = SavedCanvas {
            pan: [self.pan.x, self.pan.y],
            zoom: self.zoom,
            next_id: self.next_id,
            nodes: self
                .nodes
                .iter()
                .map(|n| SavedNode {
                    id: n.id,
                    url: n.url.clone(),
                    title: n.title.clone(),
                    pos: [n.pos.x, n.pos.y],
                    size: [n.size.x, n.size.y],
                })
                .collect(),
            edges: self.edges.clone(),
            branch_all: self.branch_all,
        };
        store::save(&canvas);
        if thumbs {
            for n in &mut self.nodes {
                if n.thumb_dirty
                    && let Some(img) = &n.last_image
                {
                    store::save_thumb(n.id, img);
                    n.thumb_dirty = false;
                }
            }
        }
        self.dirty = false;
    }
}

pub fn debug() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("TANGLE_DEBUG").is_some())
}

/// Turns address-bar text into a URL: a search unless it looks like an address.
fn to_url(text: &str) -> String {
    let t = text.trim();
    if t.contains("://") || t.starts_with("about:") || t.starts_with("data:") {
        return t.to_string();
    }
    if !t.contains(' ') && (t.contains('.') || t.starts_with("localhost")) {
        return format!("https://{t}");
    }
    let q: String = t
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            b' ' => "+".to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    format!("https://duckduckgo.com/?q={q}")
}

impl eframe::App for Tangle {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        // Canvas shortcuts win over the page.
        raw.events.retain(|e| match e {
            Event::Key { key, pressed, modifiers, .. } if modifiers.command => {
                let ours = matches!(key, Key::L | Key::T | Key::W | Key::Q | Key::Num0);
                if ours && *pressed {
                    match key {
                        Key::L => self.want_url_focus = true,
                        Key::T => {
                            self.want_url_focus = true;
                            self.url_new_page = true;
                        }
                        Key::W => self.close_focused = true,
                        Key::Q => self.quit = true,
                        Key::Num0 => self.fit_requested = true,
                        _ => {}
                    }
                }
                !ours
            }
            _ => true,
        });
        // Everything else typed goes to the focused page, unless egui has a text field focused.
        let egui_typing = ctx.memory(|m| m.focused().is_some()) || self.want_url_focus;
        if self.focused.is_some() && !egui_typing {
            let mut rest = Vec::with_capacity(raw.events.len());
            for e in raw.events.drain(..) {
                match e {
                    Event::Key { .. } | Event::Text(_) | Event::Copy | Event::Cut | Event::Paste(_) => {
                        self.keys.push(e)
                    }
                    other => rest.push(other),
                }
            }
            raw.events = rest;
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        do_message_loop_work();
        let ctx = ui.ctx().clone();
        if self.quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let now = ctx.input(|i| i.time);
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        self.ppp = ctx.pixels_per_point();

        self.sync_pages(&ctx, now);
        self.toolbar(ui);

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                self.canvas = ui.max_rect();

                if self.first_frame {
                    if std::env::var_os("TANGLE_DEBUG").is_some() {
                        eprintln!("tangle: first frame, canvas {:?}, ppp {}", self.canvas, self.ppp);
                    }
                    self.first_frame = false;
                    if self.nodes.is_empty() {
                        self.open_root(START_URL);
                        if let Some((pan, zoom)) = self.fly.take() {
                            self.pan = pan;
                            self.zoom = zoom;
                        }
                    }
                }
                if self.fit_requested {
                    self.fit_requested = false;
                    self.fit_all();
                }
                if self.close_focused {
                    self.close_focused = false;
                    if let Some(id) = self.focused {
                        self.close_node(id);
                    }
                }

                // Keeps egui from treating canvas clicks as clicks on nothing.
                ui.interact(self.canvas, Id::unique("canvas-bg"), Sense::click());

                self.handle_events(&ctx, now);

                if let Some((pan, zoom)) = self.fly {
                    let t = 1.0 - (-dt * 12.0).exp();
                    self.pan = self.pan + (pan - self.pan) * t;
                    self.zoom += (zoom - self.zoom) * t;
                    self.last_zoom_change = now;
                    if (pan - self.pan).length() < 0.5 && (zoom - self.zoom).abs() < 0.001 {
                        self.pan = pan;
                        self.zoom = zoom;
                        self.fly = None;
                    }
                    self.dirty = true;
                }

                self.manage_pages(now);

                let painter = ui.painter_at(self.canvas);
                self.draw_grid(&painter);
                for (a, b) in &self.edges {
                    if let (Some(a), Some(b)) = (self.node(*a), self.node(*b)) {
                        self.draw_edge(&painter, a, b);
                    }
                }
                let hover = if self.over_ui(self.pointer) { None } else { self.hit(self.pointer) };
                for node in &self.nodes {
                    self.draw_node(&painter, node, hover, now);
                }
                if let Drag::Link(from) = self.drag
                    && let Some(from) = self.node(from)
                {
                    let c = from.content();
                    let start = self.w2s(pos2(c.max.x, c.center().y));
                    painter.line_segment([start, self.pointer], Stroke::new(2.0, ACCENT));
                    painter.circle_filled(self.pointer, 4.0, ACCENT);
                }

                let cursor = match self.drag {
                    Drag::Pan | Drag::Move(_) => Some(CursorIcon::Grabbing),
                    Drag::Resize(_) => Some(CursorIcon::ResizeNwSe),
                    Drag::Link(_) => Some(CursorIcon::Crosshair),
                    Drag::Button(..) => Some(CursorIcon::PointingHand),
                    Drag::None => match hover {
                        Some((_, Part::Header)) => Some(CursorIcon::Grab),
                        Some((_, Part::Grip)) => Some(CursorIcon::ResizeNwSe),
                        Some((_, Part::Port)) => Some(CursorIcon::Crosshair),
                        Some((_, Part::Button(_))) => Some(CursorIcon::PointingHand),
                        Some((id, Part::Content)) if Some(id) == self.focused => {
                            self.node(id).map(|n| n.cursor)
                        }
                        _ => None,
                    },
                };
                if let Some(c) = cursor {
                    ctx.set_cursor_icon(c);
                }
                self.hint(&ui.painter_at(self.canvas));
            });

        self.draw_menu(&ctx);

        // The graph is saved within a few seconds of a change; page snapshots every 20 s.
        let thumbs_due = now - self.last_thumbs > 20.0 && self.nodes.iter().any(|n| n.thumb_dirty);
        if (self.dirty && now - self.last_save > 3.0) || thumbs_due {
            self.save(thumbs_due);
            self.last_save = now;
            if thumbs_due {
                self.last_thumbs = now;
            }
        }
        ctx.request_repaint();
    }

    fn on_exit(&mut self) {
        for n in &mut self.nodes {
            n.thumb_dirty |= n.last_image.is_some();
        }
        self.save(true);
        for n in &self.nodes {
            if let Some(host) = n.host() {
                host.close_browser(1);
            }
        }
        self.nodes.clear();
    }
}
