//! Cards and links: adding, branching, closing, selection, undo, note editing, boards.

use super::*;
use crate::browser;
use crate::store::SavedBoard;
use egui::TextureOptions;

impl Tangle {
    // ---- lookup ---------------------------------------------------------

    pub(super) fn index(&self, id: u64) -> Option<usize> {
        self.nodes.iter().position(|n| n.id == id)
    }

    pub(super) fn node(&self, id: u64) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub(super) fn node_mut(&mut self, id: u64) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }

    pub(super) fn live_count(&self) -> usize {
        self.nodes.iter().filter(|n| n.page.is_some()).count()
    }

    /// The card commands act on: the focused one, or the only selected one.
    pub(super) fn active(&self) -> Option<u64> {
        self.focused.or(if self.selected.len() == 1 { Some(self.selected[0]) } else { None })
    }

    pub(super) fn active_page(&self) -> Option<u64> {
        self.active().filter(|id| self.node(*id).is_some_and(|n| n.is_page()))
    }

    // ---- adding ---------------------------------------------------------

    pub(super) fn add_page(&mut self, pos: Pos2, size: Vec2, url: &str, page: Option<Shared>) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let mut node = Node::new(id, Kind::Page, pos, size);
        node.url = url.to_string();
        node.dsf = self.target_dsf();
        node.page = Some(page.unwrap_or_else(|| {
            browser::open(url, (size.x as i32, size.y as i32), node.dsf, self.branch_all, None)
        }));
        node.loading = true;
        self.nodes.push(node);
        self.ensure_favicon(&site_of(url));
        self.dirty = true;
        id
    }

    pub(super) fn add_note(&mut self, center: Pos2, text: &str, color: u8) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let mut node = Node::new(id, Kind::Note, center - NOTE_SIZE / 2.0, NOTE_SIZE);
        node.text = text.to_string();
        node.color = color;
        self.nodes.push(node);
        self.dirty = true;
        id
    }

    /// Where a new child of `parent` goes: to its right, stacked below older siblings.
    fn child_slot(&self, parent: u64, size: Vec2) -> Pos2 {
        let Some(p) = self.node(parent) else { return Pos2::ZERO };
        let x = p.pos.x + p.size.x + 160.0;
        let mut y = p.pos.y;
        loop {
            let candidate = Rect::from_min_size(pos2(x, y), size + vec2(0.0, HEADER));
            if !self.nodes.iter().any(|n| n.rest().expand(20.0).intersects(candidate)) {
                return pos2(x, y);
            }
            y += size.y + HEADER + 60.0;
        }
    }

    pub(super) fn branch(&mut self, parent: u64, url: &str, page: Option<Shared>) -> u64 {
        let size = self.node(parent).filter(|p| p.is_page()).map(|p| p.size).unwrap_or(DEFAULT_SIZE);
        let pos = self.child_slot(parent, size);
        if let Some(page) = &page
            && let Ok(mut s) = page.try_borrow_mut()
        {
            s.size = (size.x as i32, size.y as i32);
        }
        self.checkpoint();
        let id = self.add_page(pos, size, url, page);
        self.edges.push((parent, id));
        id
    }

    /// Opens a page on its own, where asked or in the middle of the view, and flies to it.
    pub(super) fn open_root(&mut self, url: &str) {
        self.checkpoint();
        let center = self.new_page_at.take().unwrap_or_else(|| self.s2w(self.stage().center()));
        let mut pos = center - (DEFAULT_SIZE + vec2(0.0, HEADER)) / 2.0;
        while self.nodes.iter().any(|n| n.rest().intersects(Rect::from_min_size(pos, DEFAULT_SIZE))) {
            pos += vec2(48.0, 48.0);
        }
        let id = self.add_page(pos, DEFAULT_SIZE, url, None);
        if self.expanded.is_some() {
            self.expand(id);
            return;
        }
        self.select_only(id);
        self.focus(Some(id));
        if let Some(r) = self.node(id).map(|n| n.full()) {
            self.fly_to_rect(r, 1.0);
        }
    }

    // ---- removing -------------------------------------------------------

    /// Takes a card off the board: closes its page and keeps its picture for undo.
    pub(super) fn remove_node(&mut self, id: u64) {
        if let Some(i) = self.index(id) {
            let node = self.nodes.remove(i);
            if let Some(host) = node.host() {
                host.close_browser(1);
            }
            if let Some(img) = node.last_image {
                self.graveyard.insert(id, img);
            }
            self.graveyard_scroll.insert(id, node.scroll);
        }
        self.edges.retain(|(a, b)| *a != id && *b != id);
        self.selected.retain(|s| *s != id);
        if self.selected_edge.is_some_and(|(a, b)| a == id || b == id) {
            self.selected_edge = None;
        }
        if self.focused == Some(id) {
            self.focused = None;
        }
        if self.editing == Some(id) {
            self.editing = None;
        }
        if self.capture == Some(id) {
            self.capture = None;
        }
        if self.hover_page == Some(id) {
            self.hover_page = None;
        }
        if self.find.as_ref().is_some_and(|f| f.node == id) {
            self.find = None;
        }
        self.dirty = true;
    }

    /// Closes cards, with an undo toast.
    pub(super) fn close_nodes(&mut self, ids: &[u64]) {
        let ids: Vec<u64> = ids.iter().copied().filter(|id| self.node(*id).is_some()).collect();
        if ids.is_empty() {
            return;
        }
        self.end_editing();
        self.checkpoint();
        let text = if ids.len() == 1 {
            let n = self.node(ids[0]).unwrap();
            let what = if n.is_page() { "Closed" } else { "Deleted" };
            format!("{what} \u{201c}{}\u{201d}", ellipsize(&n.label(), 42))
        } else {
            format!("Removed {} cards", ids.len())
        };
        for id in ids {
            self.remove_node(id);
        }
        self.toast(text, Some(("Undo", Action::Undo)));
    }

    // ---- focus and selection --------------------------------------------

    /// Moves a card to the top of the stack.
    pub(super) fn raise(&mut self, id: u64) {
        if let Some(i) = self.index(id)
            && i + 1 != self.nodes.len()
        {
            let node = self.nodes.remove(i);
            self.nodes.push(node);
        }
    }

    /// Gives a card the keyboard (a page), or takes it away from all (None).
    pub(super) fn focus(&mut self, id: Option<u64>) {
        // A frozen page is a picture: it never takes the keyboard.
        let id = id.filter(|id| !self.node(*id).is_some_and(|n| n.frozen));
        if self.editing.is_some() && self.editing != id {
            self.end_editing();
        }
        if self.focused == id {
            return;
        }
        if let Some(old) = self.focused.and_then(|o| self.node(o)).and_then(|n| n.host()) {
            old.set_focus(0);
        }
        self.focused = id;
        if let Some(id) = id {
            self.hint_since = self.now;
            self.raise(id);
            if let Some(host) = self.node(id).and_then(|n| n.host()) {
                host.set_focus(1);
            }
        }
    }

    pub(super) fn select_only(&mut self, id: u64) {
        self.selected = vec![id];
        self.selected_edge = None;
        self.raise(id);
    }

    pub(super) fn toggle_selected(&mut self, id: u64) {
        if let Some(i) = self.selected.iter().position(|s| *s == id) {
            self.selected.remove(i);
        } else {
            self.selected.push(id);
            self.raise(id);
        }
        self.selected_edge = None;
    }

    pub(super) fn is_selected(&self, id: u64) -> bool {
        self.selected.contains(&id)
    }

    // ---- hit testing ----------------------------------------------------

    /// Screen rects of a card's resize grip and link port.
    pub(super) fn handles(&self, n: &Node) -> (Rect, Rect) {
        let content = self.rect_w2s(n.content());
        let grip = Rect::from_center_size(content.max, vec2(20.0, 20.0));
        let port_r = (6.0 * self.zoom).clamp(4.0, 7.0);
        let port = Rect::from_center_size(pos2(content.max.x, content.center().y), Vec2::splat(port_r * 3.0));
        (grip, port)
    }

    /// A page's header on screen: from the card's top to where the page starts.
    pub(super) fn header_rect(&self, n: &Node) -> Rect {
        let full = self.rect_w2s(n.full());
        Rect::from_min_max(full.min, pos2(full.max.x, self.rect_w2s(n.content()).min.y))
    }

    /// What a page's header shows now, or None when it is too small for any of it.
    /// A card at rest shows its title alone: its buttons come when it is picked,
    /// in use, or under the pointer (`hovered`), and its address when it is in use.
    pub(super) fn header_parts(&self, n: &Node, hovered: bool) -> Option<HeaderParts> {
        if !n.is_page() {
            return None;
        }
        let reading = self.reads(n.id);
        let in_use = self.focused == Some(n.id);
        let buttons = reading || in_use || hovered || self.is_selected(n.id);
        lay_header(self.header_rect(n), reading, buttons, !n.frozen && (in_use || reading))
    }

    /// The card under a screen point, topmost first, and which part of it.
    pub(super) fn hit(&self, p: Pos2) -> Option<(u64, Part)> {
        for n in self.nodes.iter().rev() {
            // A card in reading mode is not resized or linked from.
            let (grip, port) = self.handles(n);
            // A frozen page keeps its size: its picture would stretch.
            if n.grow <= 0.0 && !n.frozen && grip.contains(p) {
                return Some((n.id, Part::Grip));
            }
            if n.grow <= 0.0 && port.contains(p) {
                return Some((n.id, Part::Port));
            }
            let full = self.rect_w2s(n.full());
            // Zoomed out, a page's title is drawn above it: that label is its header too.
            // For the page in use it is the address.
            let label = n.is_page()
                && !self.reads(n.id)
                && 13.0 * self.zoom < 9.0
                && Rect::from_min_max(full.min - vec2(0.0, 28.0), pos2(full.max.x, full.min.y)).contains(p);
            if label {
                let address = self.focused == Some(n.id) && !n.frozen;
                return Some((n.id, if address { Part::Address } else { Part::Header }));
            }
            if !full.contains(p) {
                continue;
            }
            if !n.is_page() {
                let editing = self.editing == Some(n.id);
                return Some((n.id, if editing { Part::Content } else { Part::Header }));
            }
            if self.rect_w2s(n.content()).contains(p) {
                // A frozen page is a picture: it handles like a note.
                return Some((n.id, if n.frozen { Part::Header } else { Part::Content }));
            }
            // The pointer is on this card, so its buttons show.
            if let Some(parts) = self.header_parts(n, true) {
                if let Some((b, _)) = parts.buttons.iter().find(|(_, r)| r.contains(p)) {
                    return Some((n.id, Part::Button(*b)));
                }
                if parts.address.is_some_and(|r| r.contains(p)) {
                    return Some((n.id, Part::Address));
                }
            }
            return Some((n.id, Part::Header));
        }
        None
    }

    /// The screen-space curve of a link: from the right edge of `a` to the left of `b`
    /// (or mirrored when `b` is to the left).
    pub(super) fn edge_curve(&self, a: &Node, b: &Node) -> ([Pos2; 4], f32) {
        let ac = a.content();
        let bc = b.content();
        let (from, to, dir) = if bc.center().x >= ac.center().x {
            (pos2(ac.max.x, ac.center().y), pos2(bc.min.x, bc.center().y), 1.0)
        } else {
            (pos2(ac.min.x, ac.center().y), pos2(bc.max.x, bc.center().y), -1.0)
        };
        let (from, to) = (self.w2s(from), self.w2s(to));
        let dx = ((to.x - from.x).abs() * 0.5).max(40.0) * dir;
        ([from, from + vec2(dx, 0.0), to - vec2(dx, 0.0), to], dir)
    }

    /// The link under a screen point, if any.
    pub(super) fn hit_edge(&self, p: Pos2) -> Option<(u64, u64)> {
        let mut best = None;
        let mut best_d = 7.0f32;
        for &(a, b) in &self.edges {
            let (Some(na), Some(nb)) = (self.node(a), self.node(b)) else { continue };
            let (pts, _) = self.edge_curve(na, nb);
            let bezier = egui::epaint::CubicBezierShape::from_points_stroke(pts, false, Color32::TRANSPARENT, egui::Stroke::NONE);
            if !bezier.logical_bounding_rect().expand(8.0).contains(p) {
                continue;
            }
            let samples: Vec<Pos2> = (0..=40).map(|i| bezier.sample(i as f32 / 40.0)).collect();
            for w in samples.windows(2) {
                let d = dist_to_segment(p, w[0], w[1]);
                if d < best_d {
                    best_d = d;
                    best = Some((a, b));
                }
            }
        }
        best
    }

    /// What floats over the board: its name, the field, the dock, menus, bars, toasts.
    pub(super) fn over_chrome(&self, p: Pos2) -> bool {
        self.overlays.iter().any(|r| r.contains(p))
    }

    /// Anything that is not canvas: chrome, the minimap, and the edges a
    /// window with no frame is resized by.
    pub(super) fn over_ui(&self, p: Pos2) -> bool {
        self.over_chrome(p)
            || (self.drag == Drag::None && self.minimap_rect().is_some_and(|r| r.contains(p)))
            || self.edge_at(p).is_some()
    }

    pub(super) fn page_point(&self, id: u64, screen: Pos2) -> MouseEvent {
        let content = self.node(id).map(|n| n.content()).unwrap_or(Rect::NOTHING);
        let w = self.s2w(screen) - content.min;
        MouseEvent {
            x: w.x.round() as i32,
            y: w.y.round() as i32,
            modifiers: self.buttons,
        }
    }

    // ---- undo -----------------------------------------------------------

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            // Scrolling a page is not an edit: leave it out, so it never makes an undo step.
            // A page on its way to freezing counts as frozen, so that undo takes the freeze back.
            nodes: self
                .nodes
                .iter()
                .map(|n| SavedNode { scroll: [0.0, 0.0], frozen: n.frozen || n.freezing.is_some(), ..n.saved() })
                .collect(),
            edges: self.edges.clone(),
            pictures: self
                .nodes
                .iter()
                .filter(|n| n.frozen)
                .filter_map(|n| Some(Picture { id: n.id, image: n.last_image.clone()?, scroll: n.scroll }))
                .collect(),
        }
    }

    /// Forgets a card in the undo history too, so that undo cannot bring it back.
    pub(super) fn forget(&mut self, id: u64) {
        forget_in(&mut self.undo, id);
        forget_in(&mut self.redo, id);
        self.graveyard.remove(&id);
        self.graveyard_scroll.remove(&id);
    }

    /// Remembers the board as it is, before a change.
    pub(super) fn checkpoint(&mut self) {
        let snap = self.snapshot();
        if self.undo.last() != Some(&snap) {
            self.undo.push(snap);
            if self.undo.len() > 200 {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
    }

    /// Drops checkpoints that turned out to change nothing.
    fn drop_empty_checkpoints(&mut self) {
        let now = self.snapshot();
        while self.undo.last() == Some(&now) {
            self.undo.pop();
        }
    }

    pub(super) fn undo(&mut self) {
        self.end_editing();
        self.drop_empty_checkpoints();
        let Some(snap) = self.undo.pop() else {
            self.toast("Nothing to undo", None);
            return;
        };
        let now = self.snapshot();
        self.redo.push(now);
        self.restore(snap);
    }

    pub(super) fn redo(&mut self) {
        self.end_editing();
        let Some(snap) = self.redo.pop() else {
            self.toast("Nothing to redo", None);
            return;
        };
        let now = self.snapshot();
        self.undo.push(now);
        self.restore(snap);
    }

    fn restore(&mut self, snap: Snapshot) {
        let picture = |id: u64| snap.pictures.iter().find(|p| p.id == id).cloned();
        let mut flips = Vec::new();
        let keep: Vec<u64> = snap.nodes.iter().map(|n| n.id).collect();
        let gone: Vec<u64> = self.nodes.iter().map(|n| n.id).filter(|id| !keep.contains(id)).collect();
        for id in gone {
            self.remove_node(id);
        }
        for s in &snap.nodes {
            match self.node_mut(s.id) {
                Some(n) => {
                    n.pos = pos2(s.pos[0], s.pos[1]);
                    n.text = s.text.clone();
                    n.color = s.color;
                    if (n.frozen || n.freezing.is_some()) != s.frozen {
                        flips.push((s.id, s.frozen));
                    }
                    let size = vec2(s.size[0], s.size[1]);
                    if n.size != size {
                        n.size = size;
                        if let Some(page) = &n.page
                            && let Ok(mut st) = page.try_borrow_mut()
                        {
                            st.size = (size.x as i32, size.y as i32);
                        }
                        if let Some(host) = n.host() {
                            host.was_resized();
                        }
                    }
                }
                None => {
                    // Back from the dead: asleep, showing its last picture.
                    let mut n = Node::from_saved(s);
                    if let Some(scroll) = self.graveyard_scroll.remove(&s.id) {
                        n.scroll = scroll;
                    }
                    let kept = self.graveyard.remove(&s.id);
                    let image = match picture(s.id) {
                        Some(p) => {
                            n.scroll = p.scroll;
                            Some(p.image)
                        }
                        None => kept.or_else(|| store::load_thumb(self.board, s.id).map(Arc::new)),
                    };
                    if let Some(img) = image {
                        n.texture = Some(self.ctx.load_texture(
                            format!("page-{}-{}", self.board, s.id),
                            egui::ImageData::Color(img.clone()),
                            TextureOptions::LINEAR,
                        ));
                        n.last_image = Some(img);
                    }
                    // Frozen without a picture there is nothing to show: let it load.
                    n.frozen &= n.texture.is_some();
                    self.next_id = self.next_id.max(s.id + 1);
                    self.nodes.push(n);
                }
            }
        }
        for (id, frozen) in flips {
            match (frozen, picture(id)) {
                // Frozen again as it was, not as the page shows now.
                (true, Some(p)) => {
                    if let Some(s) = snap.nodes.iter().find(|s| s.id == id) {
                        self.refreeze(id, p, &s.url, &s.title);
                    }
                }
                (true, None) => self.start_freeze(id),
                (false, _) => self.thaw(id),
            }
        }
        self.edges = snap.edges;
        self.selected.retain(|id| keep.contains(id));
        self.selected_edge = None;
        self.dirty = true;
    }

    // ---- notes ----------------------------------------------------------

    pub(super) fn start_editing(&mut self, id: u64) {
        if self.editing == Some(id) {
            return;
        }
        self.end_editing();
        if self.node(id).is_none_or(|n| n.is_page()) {
            return;
        }
        self.focus(None);
        self.checkpoint();
        self.edit_mark = self.undo.len();
        self.editing = Some(id);
        self.edit_focus = 4;
        self.focused = Some(id);
        self.select_only(id);
    }

    pub(super) fn end_editing(&mut self) {
        let Some(id) = self.editing.take() else { return };
        if self.focused == Some(id) {
            self.focused = None;
        }
        if self.node(id).is_some_and(|n| n.text.trim().is_empty()) {
            self.remove_node(id);
            self.graveyard.remove(&id);
        }
        self.drop_empty_checkpoints();
        self.dirty = true;
    }

    // ---- boards ---------------------------------------------------------

    fn board_data(&self) -> SavedBoard {
        // In reading mode, the board is saved as seen from before it.
        let (pan, zoom) = self.before_expand.unwrap_or((self.pan, self.zoom));
        SavedBoard {
            name: self.board_name.clone(),
            pan: [pan.x, pan.y],
            zoom,
            next_id: self.next_id,
            nodes: self.nodes.iter().map(|n| n.saved()).collect(),
            edges: self.edges.clone(),
            open_here: !self.branch_all,
            updated: store::now_secs(),
        }
    }

    pub(super) fn save(&mut self, thumbs: bool) {
        let data = self.board_data();
        store::save_board(self.board, &data);
        if let Some(b) = self.boards.iter_mut().find(|b| b.id == self.board) {
            b.name = data.name.clone();
            b.cards = data.nodes.len();
            b.updated = data.updated;
        }
        if thumbs {
            for n in &mut self.nodes {
                if n.thumb_dirty
                    && let Some(img) = &n.last_image
                {
                    store::save_thumb(self.board, n.id, img, n.frozen);
                    n.thumb_dirty = false;
                }
            }
        }
        self.dirty = false;
    }

    pub(super) fn load_board(&mut self, id: u64) {
        let data = store::load_board(id).unwrap_or_else(|| empty_board("Untitled board"));
        self.board = id;
        self.board_name = data.name.clone();
        self.pan = vec2(data.pan[0], data.pan[1]);
        self.fit_on_open = data.zoom <= 0.0;
        self.zoom = data.zoom.clamp(0.1, 2.5);
        self.next_id = data.next_id.max(1);
        self.edges = data.edges.clone();
        self.branch_all = !data.open_here;
        for s in &data.nodes {
            let mut node = Node::from_saved(s);
            if node.is_page()
                && let Some(img) = store::load_thumb(id, s.id)
            {
                let img = Arc::new(img);
                node.texture = Some(self.ctx.load_texture(
                    format!("page-{id}-{}", s.id),
                    egui::ImageData::Color(img.clone()),
                    TextureOptions::LINEAR,
                ));
                node.last_image = Some(img);
            }
            node.frozen &= node.texture.is_some();
            self.next_id = self.next_id.max(s.id + 1);
            let site = node.site();
            self.nodes.push(node);
            if !site.is_empty() {
                self.ensure_favicon(&site);
            }
        }
        let keep: Vec<u64> = self.nodes.iter().map(|n| n.id).collect();
        store::prune_thumbs(id, &keep);
        if self.nodes.is_empty() {
            self.pan = vec2(80.0, 60.0);
            self.zoom = 0.75;
        }
        self.first_frame = true;
        self.save_state();
    }

    /// Closes every page and forgets the board's cards (after saving them).
    fn unload_board(&mut self) {
        self.end_editing();
        for n in &mut self.nodes {
            n.thumb_dirty |= n.last_image.is_some() && !n.frozen;
        }
        self.save(true);
        for n in &self.nodes {
            if let Some(host) = n.host() {
                host.close_browser(1);
            }
        }
        self.nodes.clear();
        self.edges.clear();
        self.undo.clear();
        self.redo.clear();
        self.graveyard.clear();
        self.graveyard_scroll.clear();
        self.selected.clear();
        self.selected_edge = None;
        self.focused = None;
        self.capture = None;
        self.hover_page = None;
        self.find = None;
        self.menu = None;
        self.drag = Drag::None;
        self.layout_anim = None;
        self.fly = None;
        self.drop_expanded();
    }

    pub(super) fn switch_board(&mut self, id: u64) {
        if id == self.board {
            return;
        }
        self.unload_board();
        self.load_board(id);
    }

    pub(super) fn new_board(&mut self) {
        let id = store::new_board_id();
        let mut name = "Untitled board".to_string();
        let mut k = 2;
        while self.boards.iter().any(|b| b.name == name) {
            name = format!("Untitled board {k}");
            k += 1;
        }
        store::save_board(id, &empty_board(&name));
        self.unload_board();
        self.boards = store::list_boards();
        self.load_board(id);
        // Its name is ready to be typed over, in the list under the board's name.
        self.renaming = Some((id, name, true));
        self.spool_open = true;
        self.save_state();
    }

    pub(super) fn rename_board(&mut self, id: u64, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        if id == self.board {
            self.board_name = name.to_string();
            self.save(false);
        } else if let Some(mut b) = store::load_board(id) {
            b.name = name.to_string();
            store::save_board(id, &b);
        }
        self.boards = store::list_boards();
    }

    pub(super) fn delete_board(&mut self, id: u64) {
        let name = self.boards.iter().find(|b| b.id == id).map(|b| b.name.clone()).unwrap_or_default();
        if id == self.board {
            let other = self.boards.iter().map(|b| b.id).find(|b| *b != id);
            match other {
                Some(other) => self.switch_board(other),
                None => {
                    let fresh = store::new_board_id();
                    store::save_board(fresh, &empty_board("Untitled board"));
                    self.switch_board(fresh);
                }
            }
        }
        store::delete_board(id);
        self.boards = store::list_boards();
        self.toast(format!("Deleted board \u{201c}{}\u{201d}", ellipsize(&name, 40)), None);
    }

    // ---- stepping, text size, files --------------------------------------

    /// Selects the next or previous card in outline order and brings it into view.
    fn step(&mut self, forward: bool) {
        let order: Vec<u64> = self.outline().into_iter().map(|(_, id)| id).collect();
        if order.is_empty() {
            return;
        }
        let current = self.active().and_then(|id| order.iter().position(|o| *o == id));
        let next = match (current, forward) {
            (None, true) => 0,
            (None, false) => order.len() - 1,
            (Some(i), true) => (i + 1) % order.len(),
            (Some(i), false) => (i + order.len() - 1) % order.len(),
        };
        self.actions.push(Action::FlyTo(order[next]));
    }

    /// Makes the text of a page's site larger, smaller or normal again.
    fn change_text_size(&mut self, id: u64, delta: i8) {
        let Some(site) = self.node(id).filter(|n| n.is_page()).map(|n| n.site()) else { return };
        if site.is_empty() {
            return;
        }
        let now = self.text_size(&site);
        let i = TEXT_SIZES.iter().position(|s| *s >= now).unwrap_or(5);
        let pct = match delta {
            0 => 100,
            d if d > 0 => TEXT_SIZES[(i + 1).min(TEXT_SIZES.len() - 1)],
            _ => TEXT_SIZES[i.saturating_sub(1)],
        };
        if pct == 100 {
            self.text_sizes.remove(&site);
        } else {
            self.text_sizes.insert(site.clone(), pct);
        }
        self.save_state();
        self.toasts.retain(|t| !t.text.starts_with("Text size "));
        self.toast(format!("Text size {pct}% on {site}"), None);
    }

    /// Opens files as pages around a world point.
    fn open_files(&mut self, paths: &[PathBuf], at: Pos2) {
        if paths.is_empty() {
            return;
        }
        self.checkpoint();
        let mut ids = Vec::new();
        for (i, path) in paths.iter().enumerate() {
            let url = browser::file_url(path);
            let pos = at - (DEFAULT_SIZE + vec2(0.0, HEADER)) / 2.0 + vec2(48.0, 48.0) * i as f32;
            ids.push(self.add_page(pos, DEFAULT_SIZE, &url, None));
        }
        self.selected = ids.clone();
        if let Some(&last) = ids.last() {
            self.raise(last);
        }
        // One file is ready to read, like any new page; several are a selection.
        self.focus(if ids.len() == 1 { Some(ids[0]) } else { None });
        let bounds = ids.iter().filter_map(|id| self.node(*id)).map(|n| n.full()).reduce(|a, b| a.union(b));
        if let Some(r) = bounds {
            self.fly_to_rect(r, 1.0);
        }
        if ids.len() > 1 {
            self.toast(format!("Opened {} files", ids.len()), Some(("Undo", Action::Undo)));
        }
    }

    // ---- the field -------------------------------------------------------

    /// Opens the one field for `field`. Asked again for what it is already
    /// open for, it closes.
    pub(super) fn open_field(&mut self, field: Field) {
        self.new_page_at = None;
        let open = self.palette.take();
        if open.as_ref().is_some_and(|p| p.field == field) {
            return;
        }
        let others = match open {
            Some(p) => p.others,
            None => {
                // Cards on the other boards, so search reaches everything.
                let mut others = Vec::new();
                let (current, boards) = (self.board, self.boards.clone());
                for b in boards.iter().filter(|b| b.id != current) {
                    let Some(data) = store::load_board(b.id) else { continue };
                    for n in data.nodes {
                        if n.kind == Kind::Page {
                            self.ensure_favicon(&site_of(&n.url));
                        }
                        others.push((b.id, data.name.clone(), n));
                    }
                }
                others
            }
        };
        // On a page's address, the field starts with it, all selected.
        let query = match field {
            Field::Address(id) => self.node(id).map(|n| n.url.clone()).unwrap_or_default(),
            Field::Anything | Field::NewPage => String::new(),
        };
        let select_all = !query.is_empty();
        self.palette = Some(Palette { field, query, index: 0, focus: true, select_all, others });
    }

    // ---- actions --------------------------------------------------------

    pub(super) fn run_actions(&mut self, ctx: &egui::Context) {
        let actions = std::mem::take(&mut self.actions);
        for action in actions {
            if debug() {
                eprintln!("tangle: action {action:?}");
            }
            match action {
                Action::Quit => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                Action::RestartToUpdate => {
                    update::restart_after_quit();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                Action::Minimize => ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
                Action::ToggleMaximize => ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!self.maximized)),
                Action::Fit => self.fit_all(),
                // In reading mode the page is already at 100%: these change its text size, as in a browser.
                Action::ZoomIn | Action::ZoomOut | Action::ZoomActual if self.expanded.is_some() => {
                    let delta = match action {
                        Action::ZoomIn => 1,
                        Action::ZoomOut => -1,
                        _ => 0,
                    };
                    if let Some(id) = self.expanded {
                        self.change_text_size(id, delta);
                    }
                }
                Action::ZoomIn => self.zoom_at(self.canvas.center(), 1.25, self.now),
                Action::ZoomOut => self.zoom_at(self.canvas.center(), 0.8, self.now),
                Action::ZoomActual => {
                    let center = self.s2w(self.canvas.center());
                    let pan = self.canvas.size() / 2.0 - center.to_vec2();
                    self.fly_to(pan, 1.0);
                }
                Action::NewPage => self.open_field(Field::NewPage),
                Action::NewPageAt(p) => {
                    self.open_field(Field::NewPage);
                    self.new_page_at = Some(p);
                }
                Action::Address(id) => {
                    // A frozen page is a picture: there is nothing to send anywhere.
                    let page = id.or(self.active_page()).filter(|id| self.node(*id).is_some_and(|n| n.is_page() && !n.frozen));
                    self.open_field(page.map_or(Field::NewPage, Field::Address));
                }
                Action::NewNote(at) => {
                    self.end_editing();
                    self.checkpoint();
                    let at = at.unwrap_or_else(|| self.s2w(self.canvas.center()));
                    let color = self.nodes.iter().rev().find(|n| !n.is_page()).map(|n| n.color).unwrap_or(0);
                    let id = self.add_note(at, "", color);
                    self.start_editing(id);
                }
                Action::Palette => self.open_field(Field::Anything),
                Action::ToggleSpool => self.spool_open = !self.spool_open,
                Action::ToggleMinimap => {
                    self.show_minimap = !self.show_minimap;
                    self.save_state();
                }
                Action::ToggleBranchAll => {
                    self.branch_all = !self.branch_all;
                    self.dirty = true;
                    for n in &self.nodes {
                        if let Some(p) = &n.page
                            && let Ok(mut s) = p.try_borrow_mut()
                        {
                            s.branch_all = self.branch_all;
                        }
                    }
                    let what = if self.branch_all { "Links open as new cards on this board" } else { "Links open in the same card on this board" };
                    self.toast(what, None);
                }
                Action::Tidy => self.tidy(),
                Action::Undo => self.undo(),
                Action::Redo => self.redo(),
                Action::SelectAll => {
                    self.selected = self.nodes.iter().map(|n| n.id).collect();
                }
                Action::DeleteSelection => {
                    if let Some((a, b)) = self.selected_edge {
                        self.actions.push(Action::RemoveEdge(a, b));
                    } else {
                        let ids = self.selected.clone();
                        self.close_nodes(&ids);
                    }
                }
                Action::CloseActive => {
                    if let Some(id) = self.active() {
                        self.close_and_return(id);
                    } else if !self.selected.is_empty() {
                        let ids = self.selected.clone();
                        self.close_nodes(&ids);
                    }
                }
                Action::Find => {
                    if let Some(id) = self.active_page().filter(|id| self.node(*id).is_some_and(|n| !n.frozen)) {
                        let text = self.find.as_ref().map(|f| f.text.clone()).unwrap_or_default();
                        self.find = Some(FindBar { node: id, sent: String::new(), text, focus: true });
                    }
                }
                Action::CopyMarkdown => {
                    ctx.copy_text(self.markdown());
                    self.toast("Copied the board as Markdown", None);
                }
                Action::SwitchBoard(id) => self.switch_board(id),
                Action::NewBoard => self.new_board(),
                Action::RenameBoard(id) => {
                    let name = self.boards.iter().find(|b| b.id == id).map(|b| b.name.clone()).unwrap_or_default();
                    self.spool_open = true;
                    self.renaming = Some((id, name, true));
                }
                Action::DeleteBoard(id) => self.confirm_delete = Some(id),
                Action::FlyTo(id) => {
                    // In reading mode, going to another page keeps reading, like switching tabs.
                    if self.expanded.is_some() && self.node(id).is_some_and(|n| n.is_page()) {
                        self.expand(id);
                    } else if let Some(r) = self.node(id).map(|n| n.rest()) {
                        self.drop_expanded();
                        self.end_editing();
                        self.focus(None);
                        self.select_only(id);
                        self.fly_to_rect(r, 1.0);
                    }
                }
                Action::OpenExternal(id) => {
                    if let Some(url) = self.node(id).map(|n| n.url.clone()).filter(|u| !u.is_empty()) {
                        open_external(&url);
                    }
                }
                Action::CopyUrl(id) => {
                    if let Some(url) = self.node(id).map(|n| n.url.clone()) {
                        ctx.copy_text(url);
                        self.toast("Copied the address", None);
                    }
                }
                Action::Reload(id) => {
                    if let Some(b) = self.node(id).and_then(|n| n.browser()) {
                        b.reload();
                    }
                }
                Action::Back(id) => self.go_back(id),
                Action::Forward(id) => self.go_forward(id),
                Action::EditNote(id) => self.start_editing(id),
                Action::SetColor(id, c) => {
                    if self.node(id).is_some_and(|n| n.color != c) {
                        self.checkpoint();
                        if let Some(n) = self.node_mut(id) {
                            n.color = c;
                        }
                        self.dirty = true;
                    }
                }
                Action::CloseNode(id) => self.close_and_return(id),
                Action::RemoveEdge(a, b) => {
                    self.checkpoint();
                    self.edges.retain(|e| *e != (a, b));
                    self.selected_edge = None;
                    self.dirty = true;
                    self.toast("Removed the link", Some(("Undo", Action::Undo)));
                }
                Action::Branch(parent, url) => {
                    let id = self.branch(parent, &url, None);
                    self.follow(id);
                }
                Action::Expand(id) => self.toggle_expand(id),
                Action::Follow(id) => self.follow(id),
                Action::Reveal(id) => self.reveal(id),
                Action::OpenUrl(text) => self.open_root(&to_url(&text)),
                Action::Navigate(id, text) => {
                    let url = to_url(&text);
                    match self.node(id).and_then(|n| n.browser()).and_then(|b| b.main_frame()) {
                        Some(frame) => frame.load_url(Some(&CefString::from(url.as_str()))),
                        // Asleep or frozen: there is no page to send anywhere.
                        None => self.open_root(&url),
                    }
                }
                Action::ShowFile(path) => {
                    let dir = path.parent().map(|p| p.to_path_buf()).unwrap_or(path);
                    open_external(&dir.to_string_lossy());
                }
                Action::OpenCard(board, id) => {
                    self.switch_board(board);
                    // On a board that just opened, fly before the first frame: it snaps there.
                    self.fit_on_open = false;
                    self.actions.push(Action::FlyTo(id));
                }
                Action::Step(forward) => self.step(forward),
                Action::TextSize(id, delta) => self.change_text_size(id, delta),
                Action::Settings => self.settings_open = true,
                Action::WelcomeBoard => {
                    let id = store::new_board_id();
                    write_welcome_board(id);
                    self.unload_board();
                    self.boards = store::list_boards();
                    self.load_board(id);
                }
                Action::OpenFiles(paths, at) => self.open_files(&paths, at),
                Action::Freeze(id, on) => self.set_frozen(id, on),
            }
        }
    }
}

pub(super) fn empty_board(name: &str) -> SavedBoard {
    SavedBoard {
        name: name.to_string(),
        pan: [80.0, 60.0],
        zoom: 0.75,
        next_id: 1,
        nodes: Vec::new(),
        edges: Vec::new(),
        open_here: false,
        updated: store::now_secs(),
    }
}

/// The board new users start on: a page and a few notes on how things work.
pub(super) fn write_welcome_board(id: u64) {
    let note = |id: u64, pos: [f32; 2], h: f32, color: u8, text: &str| SavedNode {
        id,
        kind: Kind::Note,
        url: String::new(),
        title: String::new(),
        text: text.to_string(),
        color,
        pos,
        size: [400.0, h],
        scroll: [0.0, 0.0],
        frozen: false,
    };
    let board = SavedBoard {
        name: "Welcome".into(),
        pan: [0.0, 0.0],
        // Zero asks for the board to be fitted to the window when it opens.
        zoom: 0.0,
        next_id: 5,
        nodes: vec![
            note(
                1,
                [0.0, 0.0],
                330.0,
                0,
                "# Welcome to Tangle Browser\n\nEvery page is a card on this canvas. Click a link and it opens as a new card, tied to the page it came from, and the view follows you there. Middle-click opens it beside, for later.\n\nYour trail stays on the board, so you can pick up the thread later.",
            ),
            SavedNode {
                id: 2,
                kind: Kind::Page,
                url: START_URL.into(),
                title: "Graph theory - Wikipedia".into(),
                text: String::new(),
                color: 0,
                pos: [560.0, -40.0],
                size: [1024.0, 720.0],
                scroll: [0.0, 0.0],
                frozen: false,
            },
            note(
                3,
                [0.0, 390.0],
                320.0,
                2,
                "# Getting around\n\n- Drag empty space or scroll to pan\n- Ctrl+scroll or pinch to zoom\n- Double-click a page's title (or Ctrl+E) to fill the window with it\n- Esc steps back out, Alt+Left goes back to the card a page came from\n- Ctrl+0 shows the whole board\n- The board's name, top left, lists your boards and this board's cards",
            ),
            note(
                4,
                [0.0, 770.0],
                330.0,
                1,
                "# Make it yours\n\n- Double-click empty canvas for a note\n- Drag the dot on a card's right edge onto another card to link them\n- Shift-drag to select several cards\n- Ctrl+K finds any page, board or command",
            ),
        ],
        edges: vec![(1, 2)],
        open_here: false,
        updated: store::now_secs(),
    };
    store::save_board(id, &board);
}

/// Where the parts of a page's header sit, on screen.
pub(super) struct HeaderParts {
    /// The buttons that show, left to right.
    pub buttons: Vec<(Btn, Rect)>,
    /// From where to where the title or the address can go, between what sits at the sides.
    pub room: (f32, f32),
    /// The address of a page in use, when there is room for it.
    pub address: Option<Rect>,
}

/// Lays out a header. On the board the six buttons sit at the right, and the
/// address of a page in use takes the room before them. In reading mode the
/// header is the only bar: the mark and the ways around sit left of the
/// address, and what acts on the card sits right of it. None when the header
/// is too small for any of it.
pub(super) fn lay_header(header: Rect, reading: bool, buttons: bool, address: bool) -> Option<HeaderParts> {
    let s = header.height();
    if s < 16.0 {
        return None;
    }
    let pad = s * 12.0 / HEADER;
    let at = |x: f32| Rect::from_min_size(pos2(x, header.min.y), vec2(s, s));
    let mut out = Vec::new();
    let (mut left, mut right) = (header.min.x + pad, header.max.x - pad * 0.4);
    if reading {
        let mark = Rect::from_min_size(pos2(header.min.x + pad * 0.3, header.min.y), vec2(s * 1.5, s));
        out.push((Btn::Board, mark));
        let mut x = mark.max.x;
        for b in [Btn::Back, Btn::Forward, Btn::Reload] {
            out.push((b, at(x)));
            x += s;
        }
        left = x + pad * 0.4;
        let x0 = right - s * 3.0;
        for (k, b) in [Btn::Freeze, Btn::Shrink, Btn::Close].into_iter().enumerate() {
            out.push((b, at(x0 + s * k as f32)));
        }
        right = x0 - pad * 0.4;
    } else {
        // The favicon comes first.
        left += s * 0.46 + pad * 0.6;
        if buttons {
            let x0 = right - s * 6.0;
            for (k, b) in [Btn::Back, Btn::Forward, Btn::Reload, Btn::Freeze, Btn::Expand, Btn::Close].into_iter().enumerate() {
                out.push((b, at(x0 + s * k as f32)));
            }
            right = x0 - pad * 0.3;
        }
    }
    let address = (address && right - left >= s * 3.5).then(|| {
        let inset = (s * 0.15).round();
        Rect::from_min_max(pos2(left, header.min.y + inset), pos2(right, header.max.y - inset))
    });
    Some(HeaderParts { buttons: out, room: (left, right), address })
}

fn dist_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = if ab.length_sq() > 0.0 { ((p - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
    p.distance(a + ab * t)
}

pub(super) fn ellipsize(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('\u{2026}');
        out
    }
}

/// Takes a card out of every undo step. Steps that differed only by that card
/// now change nothing, so they go too.
fn forget_in(history: &mut Vec<Snapshot>, id: u64) {
    for snap in history.iter_mut() {
        snap.nodes.retain(|n| n.id != id);
        snap.edges.retain(|(a, b)| *a != id && *b != id);
        snap.pictures.retain(|p| p.id != id);
    }
    history.dedup();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(id: u64, x: f32) -> SavedNode {
        SavedNode {
            id,
            kind: Kind::Page,
            url: String::new(),
            title: String::new(),
            text: String::new(),
            color: 0,
            pos: [x, 0.0],
            size: [100.0, 100.0],
            scroll: [0.0, 0.0],
            frozen: false,
        }
    }

    fn step(nodes: Vec<SavedNode>, edges: Vec<(u64, u64)>, pictures: Vec<Picture>) -> Snapshot {
        Snapshot { nodes, edges, pictures }
    }

    fn header(width: f32, height: f32) -> Rect {
        Rect::from_min_size(pos2(100.0, 50.0), vec2(width, height))
    }

    fn order(parts: &HeaderParts) -> Vec<Btn> {
        parts.buttons.iter().map(|(b, _)| *b).collect()
    }

    #[test]
    fn on_the_board_the_six_buttons_sit_at_the_right_after_the_address() {
        let h = header(800.0, HEADER);
        let parts = lay_header(h, false, true, true).expect("a header this size has buttons");
        assert_eq!(order(&parts), [Btn::Back, Btn::Forward, Btn::Reload, Btn::Freeze, Btn::Expand, Btn::Close]);
        let address = parts.address.expect("a page in use shows its address");
        assert!(address.min.x > h.min.x + HEADER * 0.5, "room for the favicon: {address:?}");
        assert!(address.max.x <= parts.buttons[0].1.min.x);
        assert!(parts.buttons[5].1.max.x <= h.max.x);
        assert!(parts.buttons.iter().all(|(_, r)| h.contains_rect(*r)));
    }

    #[test]
    fn in_reading_mode_the_ways_around_sit_left_of_the_address() {
        let h = header(1440.0, READING_HEADER);
        let parts = lay_header(h, true, true, true).expect("the only bar there is");
        assert_eq!(order(&parts), [Btn::Board, Btn::Back, Btn::Forward, Btn::Reload, Btn::Freeze, Btn::Shrink, Btn::Close]);
        let address = parts.address.expect("the address is the middle of the bar");
        for (b, r) in &parts.buttons[..4] {
            assert!(r.max.x <= address.min.x, "{b:?} is left of the address");
        }
        for (b, r) in &parts.buttons[4..] {
            assert!(r.min.x >= address.max.x, "{b:?} is right of the address");
        }
        assert!(address.width() > 900.0, "the address takes the room that is left: {}", address.width());
    }

    #[test]
    fn nothing_in_a_header_sits_on_anything_else() {
        for (h, reading) in [(header(800.0, HEADER), false), (header(1440.0, READING_HEADER), true), (header(520.0, 20.0), false)] {
            let parts = lay_header(h, reading, true, true).unwrap();
            let mut all: Vec<Rect> = parts.buttons.iter().map(|(_, r)| *r).collect();
            all.extend(parts.address);
            for (i, a) in all.iter().enumerate() {
                for b in &all[i + 1..] {
                    assert!(!a.shrink(0.5).intersects(b.shrink(0.5)), "{a:?} and {b:?}");
                }
            }
        }
    }

    #[test]
    fn a_narrow_card_gives_up_its_address_before_its_buttons() {
        let parts = lay_header(header(280.0, HEADER), false, true, true).unwrap();
        assert_eq!(parts.buttons.len(), 6);
        assert!(parts.address.is_none());
    }

    #[test]
    fn a_card_at_rest_shows_no_buttons_and_no_address() {
        let parts = lay_header(header(800.0, HEADER), false, false, false).unwrap();
        assert!(parts.buttons.is_empty());
        assert!(parts.address.is_none());
    }

    #[test]
    fn a_header_too_small_to_hit_has_nothing_in_it() {
        assert!(lay_header(header(300.0, 12.0), false, true, true).is_none());
    }

    #[test]
    fn a_card_that_left_for_a_download_is_gone_from_undo() {
        // Card 2 was branched off card 1, which moved while 2 was loading.
        let mut history = vec![
            step(vec![card(1, 0.0)], vec![], vec![]),
            step(vec![card(1, 0.0), card(2, 50.0)], vec![(1, 2)], vec![]),
            step(vec![card(1, 10.0), card(2, 50.0)], vec![(1, 2)], vec![]),
        ];
        forget_in(&mut history, 2);
        assert_eq!(history.len(), 2);
        assert!(history.iter().all(|s| s.nodes.iter().all(|n| n.id == 1) && s.edges.is_empty()));
    }

    #[test]
    fn an_undo_step_tells_one_frozen_picture_from_another() {
        let picture = |image: &Arc<egui::ColorImage>| Picture { id: 1, image: image.clone(), scroll: (0.0, 0.0) };
        let first = Arc::new(egui::ColorImage::filled([2, 2], Color32::WHITE));
        let second = Arc::new(egui::ColorImage::filled([2, 2], Color32::WHITE));
        let a = step(vec![card(1, 0.0)], vec![], vec![picture(&first)]);
        assert!(a == step(vec![card(1, 0.0)], vec![], vec![picture(&first)]));
        assert!(a != step(vec![card(1, 0.0)], vec![], vec![picture(&second)]));
        assert!(a != step(vec![card(1, 0.0)], vec![], vec![]));
    }
}
