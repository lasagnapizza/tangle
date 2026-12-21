//! Mouse and keyboard routing between the canvas and the pages.
//!
//! One hit test decides what the pointer is on. Only presses on a page's
//! content (or inside the note being edited) leave the canvas; everything
//! else (headers, addresses, grips, ports, links, empty space, the minimap)
//! is ours.

use super::*;
use crate::keys;
use egui::Modifiers;

/// The edge or corner of the window under `p`. A window with no frame is
/// resized by these: the frame is not there to do it.
pub(super) fn window_edge(window: Rect, p: Pos2) -> Option<egui::ResizeDirection> {
    use egui::ResizeDirection::*;
    /// How close to a side counts, and how far along it a corner reaches.
    const EDGE: f32 = 5.0;
    const CORNER: f32 = 16.0;
    if !window.contains(p) {
        return None;
    }
    let (left, right, top, bottom) = (p.x - window.min.x, window.max.x - p.x, p.y - window.min.y, window.max.y - p.y);
    if left.min(right).min(top).min(bottom) >= EDGE {
        return None;
    }
    Some(match (top < CORNER, bottom < CORNER, left < CORNER, right < CORNER) {
        (true, _, true, _) => NorthWest,
        (true, _, _, true) => NorthEast,
        (_, true, true, _) => SouthWest,
        (_, true, _, true) => SouthEast,
        _ if top < EDGE => North,
        _ if bottom < EDGE => South,
        _ if left < EDGE => West,
        _ => East,
    })
}

/// The handle of a window with no frame: the row its floating pieces sit in,
/// under the top edge. A drag there moves the window.
pub(super) fn handle_band(window: Rect) -> Rect {
    let below = super::camera::stage_of(window, false).min.y;
    Rect::from_min_max(window.min + vec2(5.0, 5.0), pos2(window.max.x - 5.0, below))
}

impl Tangle {
    /// The edge of the window under `p`, when the app resizes the window by its
    /// edges: it has no frame, and it does not fill the screen.
    pub(super) fn edge_at(&self, p: Pos2) -> Option<egui::ResizeDirection> {
        if self.frameless && resizes_itself() && !self.maximized { window_edge(self.canvas, p) } else { None }
    }

    /// Whether `p` is on the window's handle. A page that fills the window has
    /// its own bar for one.
    pub(super) fn on_handle(&self, p: Pos2) -> bool {
        self.frameless && self.expanded.is_none() && handle_band(self.canvas).contains(p)
    }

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
                // Enter produces no text event in egui, but pages expect a char.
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

    pub(super) fn resize_by(&mut self, id: u64, d: Vec2) {
        let host = {
            let Some(n) = self.node_mut(id) else { return };
            let min = if n.is_page() { MIN_SIZE } else { NOTE_MIN };
            n.size = (n.size + d).max(min);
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
                    self.checkpoint();
                    self.edges.push((from, to));
                    self.dirty = true;
                }
            }
            Drag::Button(id, b) => {
                // A click counts only if released on the same button.
                if self.hit(pos) == Some((id, Part::Button(b))) {
                    let frozen = self.node(id).is_some_and(|n| n.frozen || n.freezing.is_some());
                    self.actions.push(match b {
                        Btn::Close => Action::CloseNode(id),
                        Btn::Back => Action::Back(id),
                        Btn::Forward => Action::Forward(id),
                        Btn::Reload => Action::Reload(id),
                        Btn::Freeze => Action::Freeze(id, !frozen),
                        Btn::Expand | Btn::Shrink | Btn::Board => Action::Expand(Some(id)),
                    });
                }
            }
            // A click on a card's address, not a drag: the field opens on it.
            Drag::Address { id, .. } => self.actions.push(Action::Address(Some(id))),
            Drag::Move { id, moved: false } => {
                // A plain click on one of several selected cards selects just that one.
                if self.selected.len() > 1 && self.is_selected(id) {
                    self.select_only(id);
                }
            }
            Drag::Pan { moved: false } => {
                self.selected.clear();
            }
            _ => {}
        }
        self.minimap_bounds = None;
    }

    /// Selects every card the marquee from `start` to the pointer touches.
    fn marquee_select(&mut self, start: Pos2) {
        let r = Rect::from_two_pos(start, self.pointer);
        self.selected = self
            .nodes
            .iter()
            .filter(|n| self.rect_w2s(n.full()).intersects(r))
            .map(|n| n.id)
            .collect();
    }

    pub(super) fn handle_events(&mut self, ctx: &egui::Context, now: f64) {
        let events = ctx.input(|i| i.events.clone());
        if debug() {
            for ev in &events {
                if matches!(ev, Event::PointerButton { .. } | Event::MouseWheel { .. } | Event::Zoom(_)) {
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
                        Drag::Pan { .. } => {
                            self.pan += delta;
                            self.fly = None;
                            self.dirty = true;
                            self.drag = Drag::Pan { moved: true };
                        }
                        Drag::Marquee(start) => self.marquee_select(start),
                        Drag::Move { id, moved } => {
                            if !moved {
                                self.checkpoint();
                                self.drag = Drag::Move { id, moved: true };
                            }
                            let ids = if self.is_selected(id) { self.selected.clone() } else { vec![id] };
                            let d = delta / self.zoom;
                            for n in self.nodes.iter_mut().filter(|n| ids.contains(&n.id)) {
                                n.pos += d;
                            }
                            self.dirty = true;
                        }
                        Drag::Resize { id, moved } => {
                            if !moved {
                                self.checkpoint();
                                self.drag = Drag::Resize { id, moved: true };
                            }
                            self.resize_by(id, delta / self.zoom);
                        }
                        Drag::Minimap => self.minimap_jump(*p),
                        // Far enough to be a drag: the address is part of the header, and
                        // moves the card. A card filling the window stays put.
                        Drag::Address { id, from } if p.distance(from) > 4.0 && self.node(id).is_some_and(|n| n.grow <= 0.0) => {
                            self.drag = Drag::Move { id, moved: false };
                        }
                        // A page that fills a window with no frame: its bar is the window's handle.
                        Drag::Address { from, .. } if self.frameless && p.distance(from) > 4.0 => {
                            self.drag = Drag::None;
                            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                        }
                        _ => {}
                    }
                    if let Some(id) = self.capture {
                        if let Some(host) = self.node(id).and_then(|n| n.host()) {
                            host.send_mouse_move_event(Some(&self.page_point(id, *p)), 0);
                        }
                        continue;
                    }
                    let over = match self.hit(*p) {
                        Some((id, Part::Content))
                            if !self.over_ui(*p)
                                && self.drag == Drag::None
                                && self.node(id).is_some_and(|n| n.is_page()) =>
                        {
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
                    self.pointer_button(ctx, *pos, *button, *pressed, *modifiers, now);
                }
                Event::MouseWheel { unit, delta, modifiers, .. } => {
                    let (unit, delta) = (*unit, *delta);
                    let p = self.pointer;
                    if self.over_ui(p) {
                        continue;
                    }
                    let px = match unit {
                        egui::MouseWheelUnit::Point => delta,
                        egui::MouseWheelUnit::Line => delta * 48.0,
                        egui::MouseWheelUnit::Page => delta * self.canvas.height(),
                    };
                    if modifiers.ctrl || modifiers.mac_cmd {
                        self.zoom_at(p, (px.y * 0.002).exp(), now);
                        continue;
                    }
                    match self.hit(p) {
                        Some((id, Part::Content)) if Some(id) == self.focused && self.editing != Some(id) => {
                            self.send_wheel(id, p, unit, delta, *modifiers);
                        }
                        Some((id, Part::Content)) if self.editing == Some(id) => {}
                        // In reading mode the wheel scrolls the page, wherever the pointer is.
                        _ if self.expanded.is_some() => {
                            let Some(id) = self.expanded else { continue };
                            let content = self.node(id).map(|n| self.rect_w2s(n.content())).unwrap_or(Rect::NOTHING);
                            if content.is_positive() {
                                let inside = p.clamp(content.min + vec2(1.0, 1.0), content.max - vec2(1.0, 1.0));
                                self.send_wheel(id, inside, unit, delta, *modifiers);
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
                Event::Zoom(f)
                    if !self.over_ui(self.pointer) => {
                        self.zoom_at(self.pointer, *f, now);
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

    /// Scrolls page `id` as the OS asked, with the pointer at `screen`.
    fn send_wheel(&self, id: u64, screen: Pos2, unit: egui::MouseWheelUnit, delta: Vec2, modifiers: Modifiers) {
        let Some(n) = self.node(id) else { return };
        let Some(host) = n.host() else { return };
        let at = self.s2w(screen) - n.content().min;
        let mut e = crate::wheel::wheel_event(unit, delta, self.zoom);
        (e.x, e.y, e.screen_x, e.screen_y) = (at.x, at.y, at.x, at.y);
        e.modifiers = self.buttons | keys::flags(&modifiers);
        host.send_wheel_event(Some(&e));
    }

    fn pointer_button(
        &mut self,
        ctx: &egui::Context,
        pos: Pos2,
        button: egui::PointerButton,
        pressed: bool,
        modifiers: Modifiers,
        now: f64,
    ) {
        // Mouse back and forward buttons drive the page under the pointer.
        if matches!(button, egui::PointerButton::Extra1 | egui::PointerButton::Extra2) {
            if pressed
                && let Some((id, _)) = self.hit(pos).filter(|(id, _)| self.node(*id).is_some_and(|n| n.is_page()))
            {
                self.actions.push(if button == egui::PointerButton::Extra1 { Action::Back(id) } else { Action::Forward(id) });
            }
            return;
        }
        // A middle-click reaches pages as Ctrl-click (Cmd-click on macOS): on a link
        // it opens a card all the same, and it keeps clear of Chromium's own
        // middle button, whose selection paste on Linux can hang the page.
        // `code` still says middle, so the new card opens in the background.
        let open_mod = if cfg!(target_os = "macos") { keys::COMMAND } else { keys::CONTROL };
        let (cef_button, flag, code, extra) = match button {
            egui::PointerButton::Primary => (MouseButtonType::LEFT, keys::LEFT_BUTTON, 0u8, 0),
            egui::PointerButton::Middle => (MouseButtonType::LEFT, keys::LEFT_BUTTON, 1, open_mod),
            egui::PointerButton::Secondary => (MouseButtonType::RIGHT, keys::RIGHT_BUTTON, 2, 0),
            _ => return,
        };
        let mods = keys::flags(&modifiers) | extra;

        if !pressed {
            if let Some(a) = self.on_release.take() {
                self.actions.push(a);
            }
            if self.drag != Drag::None {
                self.finish_drag(pos);
            } else if let Some(id) = self.capture {
                self.buttons &= !flag;
                if let Some(host) = self.node(id).and_then(|n| n.host()) {
                    let mut e = self.page_point(id, pos);
                    e.modifiers |= mods;
                    host.send_mouse_click_event(Some(&e), cef_button, 1, self.last_press.3);
                }
                if self.buttons == 0 {
                    self.capture = None;
                }
            }
            return;
        }

        // A window with no frame is resized by its own edges.
        if button == egui::PointerButton::Primary
            && let Some(direction) = self.edge_at(pos)
        {
            if debug() {
                eprintln!("tangle: resize the window from {direction:?}");
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
            return;
        }

        // A press anywhere first closes an open menu.
        if self.menu.is_some() && !self.over_chrome(pos) {
            self.menu = None;
            return;
        }
        if self.over_chrome(pos) {
            return;
        }
        // A press anywhere else closes the list under the board's name, and still counts.
        self.spool_open = false;
        if self.show_minimap
            && button == egui::PointerButton::Primary
            && self.minimap_rect().is_some_and(|r| r.contains(pos))
        {
            self.minimap_bounds = Some(self.minimap_world());
            self.drag = Drag::Minimap;
            self.minimap_jump(pos);
            return;
        }
        if self.over_ui(pos) {
            return;
        }

        let hit = self.hit(pos);
        if let Some(editing) = self.editing
            && hit.map(|h| h.0) != Some(editing)
        {
            self.end_editing();
        }
        let is_page = |s: &Self, id: u64| s.node(id).is_some_and(|n| n.is_page());

        match hit {
            // Too small to read: going in brings the camera closer first.
            Some((id, Part::Content)) if is_page(self, id) && self.too_small_to_use(id) => {
                self.clear_egui_focus();
                self.select_only(id);
                self.focus(Some(id));
                self.frame(id);
            }
            Some((id, Part::Content)) if is_page(self, id) => {
                self.clear_egui_focus();
                // Going into a page half off screen brings it into view once the click is done.
                if self.focused != Some(id) {
                    self.on_release = Some(Action::Reveal(id));
                }
                self.focus(Some(id));
                if !self.is_selected(id) {
                    self.select_only(id);
                }
                let (t, p, b, c) = self.last_press;
                let count = if b == code && now - t < 0.45 && p.distance(pos) < 6.0 { (c % 3) + 1 } else { 1 };
                self.last_press = (now, pos, code, count);
                self.buttons |= flag;
                self.capture = Some(id);
                if let Some(host) = self.node(id).and_then(|n| n.host()) {
                    let mut e = self.page_point(id, pos);
                    e.modifiers |= mods;
                    if debug() {
                        eprintln!("tangle: click page {} at ({}, {}) mods {:#x} count {count}", id, e.x, e.y, e.modifiers);
                    }
                    host.send_mouse_click_event(Some(&e), cef_button, 0, count);
                }
            }
            // Inside the note being edited: the text field has it.
            Some((_, Part::Content)) => {}
            Some((id, _)) if button == egui::PointerButton::Secondary => {
                self.focus(None);
                if !self.is_selected(id) {
                    self.select_only(id);
                }
                self.menu = Some(Menu { kind: MenuKind::Node(id), pos });
            }
            Some((id, part)) if button == egui::PointerButton::Primary => {
                self.clear_egui_focus();
                self.drag = match part {
                    Part::Header => {
                        self.focus(None);
                        if modifiers.shift {
                            self.toggle_selected(id);
                            Drag::None
                        } else {
                            if self.is_selected(id) {
                                self.raise(id);
                                self.selected_edge = None;
                            } else {
                                self.select_only(id);
                            }
                            let (t, last) = self.last_header_press;
                            if last == id && now - t < 0.4 {
                                self.last_header_press = (0.0, 0);
                                if is_page(self, id) {
                                    // Like a window's title bar: double-click fills the window, and back.
                                    self.toggle_expand(Some(id));
                                    return;
                                } else {
                                    self.on_release = Some(Action::EditNote(id));
                                    return;
                                }
                            } else {
                                self.last_header_press = (now, id);
                            }
                            // A card filling the window stays put. With no frame
                            // around the window, its bar moves the window instead.
                            if self.node(id).is_some_and(|n| n.grow > 0.0) {
                                if self.frameless {
                                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                                }
                                return;
                            }
                            Drag::Move { id, moved: false }
                        }
                    }
                    Part::Grip => {
                        self.focus(None);
                        self.select_only(id);
                        Drag::Resize { id, moved: false }
                    }
                    Part::Port => Drag::Link(id),
                    Part::Button(b) => Drag::Button(id, b),
                    // The page keeps the keyboard: it is its address being looked at.
                    Part::Address => {
                        if !self.is_selected(id) {
                            self.select_only(id);
                        }
                        Drag::Address { id, from: pos }
                    }
                    Part::Content => Drag::None,
                };
            }
            Some(_) => {
                if button == egui::PointerButton::Middle {
                    self.drag = Drag::Pan { moved: false };
                }
            }
            None if self.expanded.is_some() => {
                // The margin around a page in reading mode: a click there goes back to the board.
                self.focus(None);
                self.clear_egui_focus();
                self.collapse();
            }
            None => {
                self.focus(None);
                self.clear_egui_focus();
                let edge = self.hit_edge(pos);
                match button {
                    egui::PointerButton::Secondary => {
                        self.menu = Some(Menu {
                            kind: match edge {
                                Some((a, b)) => {
                                    self.selected_edge = Some((a, b));
                                    MenuKind::Edge(a, b)
                                }
                                None => MenuKind::Canvas(self.s2w(pos)),
                            },
                            pos,
                        });
                    }
                    egui::PointerButton::Primary if modifiers.shift => {
                        self.selected_edge = None;
                        self.drag = Drag::Marquee(pos);
                    }
                    egui::PointerButton::Primary => {
                        if let Some(e) = edge {
                            self.selected.clear();
                            self.selected_edge = Some(e);
                            self.drag = Drag::Pan { moved: true };
                            return;
                        }
                        self.selected_edge = None;
                        let (t, p) = self.last_canvas_press;
                        // The top of a window with no frame is its handle: a drag there
                        // moves the window, and a double-click makes it fill the screen, or not.
                        if self.on_handle(pos) {
                            if now - t < 0.4 && p.distance(pos) < 8.0 {
                                self.last_canvas_press = (-1.0, Pos2::ZERO);
                                self.actions.push(Action::ToggleMaximize);
                            } else {
                                self.last_canvas_press = (now, pos);
                                if debug() {
                                    eprintln!("tangle: move the window");
                                }
                                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                            }
                            return;
                        }
                        if now - t < 0.4 && p.distance(pos) < 8.0 {
                            self.last_canvas_press = (-1.0, Pos2::ZERO);
                            self.on_release = Some(Action::NewNote(Some(self.s2w(pos))));
                            return;
                        }
                        self.last_canvas_press = (now, pos);
                        self.drag = Drag::Pan { moved: false };
                    }
                    _ => self.drag = Drag::Pan { moved: true },
                }
            }
        }
    }

    /// Keys for the canvas itself, when no page or text field has the keyboard.
    pub(super) fn canvas_keys(&mut self, ctx: &egui::Context) {
        let page_focused = self.focused.and_then(|id| self.node(id)).is_some_and(|n| n.is_page());
        if page_focused || self.editing.is_some() || ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        let mut out = Vec::new();
        ctx.input_mut(|i| {
            if i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || i.consume_key(Modifiers::COMMAND, Key::Y) {
                out.push(Action::Redo);
            }
            if i.consume_key(Modifiers::COMMAND, Key::Z) {
                out.push(Action::Undo);
            }
            if i.consume_key(Modifiers::COMMAND, Key::A) {
                out.push(Action::SelectAll);
            }
            if i.consume_key(Modifiers::NONE, Key::Delete) || i.consume_key(Modifiers::NONE, Key::Backspace) {
                out.push(Action::DeleteSelection);
            }
            if i.consume_key(Modifiers::NONE, Key::N) {
                out.push(Action::NewNote(None));
            }
            if i.consume_key(Modifiers::NONE, Key::Escape) {
                // Reading a frozen page, nothing has the keyboard: Esc closes a
                // menu, then goes back to the board.
                if self.expanded.is_some() {
                    if self.menu.take().is_none() {
                        out.push(Action::Expand(None));
                    }
                } else {
                    self.selected.clear();
                    self.selected_edge = None;
                    self.menu = None;
                }
            }
            if i.consume_key(Modifiers::NONE, Key::Enter)
                && let Some(id) = self.active()
            {
                match self.node(id).map(|n| n.kind) {
                    Some(Kind::Note) => out.push(Action::EditNote(id)),
                    Some(Kind::Page) => {
                        self.focus(Some(id));
                        self.reveal(id);
                    }
                    None => {}
                }
            }
        });
        // N drops the note where the pointer is, when it is over the canvas.
        for a in &mut out {
            if *a == Action::NewNote(None) && self.canvas.contains(self.pointer) && !self.over_ui(self.pointer) {
                *a = Action::NewNote(Some(self.s2w(self.pointer)));
            }
        }
        self.actions.extend(out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::ResizeDirection::*;

    fn window() -> Rect {
        Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 900.0))
    }

    #[test]
    fn the_board_itself_is_not_an_edge() {
        assert_eq!(window_edge(window(), pos2(640.0, 450.0)), None);
        // The floating pieces sit 14 pixels in: clear of the edge.
        assert_eq!(window_edge(window(), pos2(640.0, 14.0)), None);
        assert_eq!(window_edge(window(), pos2(-3.0, 450.0)), None);
    }

    #[test]
    fn the_handle_is_the_row_the_floating_pieces_sit_in() {
        let band = handle_band(window());
        // Between the pieces, which are 44 tall and 14 from the top.
        assert!(band.contains(pos2(330.0, 36.0)));
        assert!(band.contains(pos2(1000.0, 60.0)));
        // It starts where the top edge stops resizing, and cards land right below it.
        assert_eq!(window_edge(window(), band.min), None);
        assert_eq!(band.max.y, super::super::camera::stage_of(window(), false).min.y);
        assert!(!band.contains(pos2(640.0, 100.0)));
    }

    #[test]
    fn each_side_pulls_its_own_way() {
        assert_eq!(window_edge(window(), pos2(2.0, 450.0)), Some(West));
        assert_eq!(window_edge(window(), pos2(1278.0, 450.0)), Some(East));
        assert_eq!(window_edge(window(), pos2(640.0, 2.0)), Some(North));
        assert_eq!(window_edge(window(), pos2(640.0, 898.0)), Some(South));
    }

    #[test]
    fn a_corner_pulls_both_ways_and_is_easier_to_catch_than_a_side() {
        assert_eq!(window_edge(window(), pos2(2.0, 2.0)), Some(NorthWest));
        assert_eq!(window_edge(window(), pos2(1278.0, 2.0)), Some(NorthEast));
        assert_eq!(window_edge(window(), pos2(2.0, 898.0)), Some(SouthWest));
        assert_eq!(window_edge(window(), pos2(1278.0, 898.0)), Some(SouthEast));
        // Along the bottom edge, a little in from the corner, is still the corner.
        assert_eq!(window_edge(window(), pos2(1270.0, 898.0)), Some(SouthEast));
    }
}
