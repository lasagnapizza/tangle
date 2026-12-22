//! Painting the canvas: grid, links, cards, the note editor, the minimap.

use super::*;
use egui::text::{LayoutJob, TextFormat};
use egui::{CornerRadius, FontId, Stroke, StrokeKind};

impl Tangle {
    /// Paints everything on the canvas and runs the note editor.
    pub(super) fn paint(&mut self, ui: &mut egui::Ui, now: f64) {
        let painter = ui.painter_at(self.canvas);
        self.draw_grid(&painter);

        let hover = if self.over_ui(self.pointer) || self.drag != Drag::None { None } else { self.hit(self.pointer) };
        let hover_edge = if hover.is_none() && self.drag == Drag::None && !self.over_ui(self.pointer) {
            self.hit_edge(self.pointer)
        } else {
            None
        };
        // The way back from the card in use is drawn last, over the threads you are not on.
        let way = self.way();
        let on_way = |a: u64, b: u64| way.windows(2).any(|w| w[0] == a && w[1] == b);
        for pass in [false, true] {
            for &(a, b) in self.edges.iter().filter(|(a, b)| on_way(*a, *b) == pass) {
                if let (Some(na), Some(nb)) = (self.node(a), self.node(b)) {
                    let state = if self.selected_edge == Some((a, b)) {
                        2
                    } else if hover_edge == Some((a, b)) {
                        1
                    } else {
                        0
                    };
                    self.draw_edge(&painter, na, nb, state, pass);
                }
            }
        }
        // Reading mode dims the board behind the page that is growing to fill the window,
        // and behind both pages while the camera goes from one to another.
        let veil = self.nodes.iter().map(|n| n.grow).fold(0.0, f32::max);
        let veiled = self
            .nodes
            .iter()
            .find(|n| n.grow > 0.0 && (self.reads(n.id) || (self.expanded.is_none() && n.grow == veil)))
            .map(|n| n.id);
        for node in &self.nodes {
            if veiled == Some(node.id) {
                let t = veil * veil * (3.0 - 2.0 * veil);
                painter.rect_filled(self.canvas, 0.0, Color32::from_black_alpha((170.0 * t) as u8));
            }
            self.draw_node(&painter, node, hover, now);
        }
        self.note_editor(ui);

        if let Drag::Link(from) = self.drag
            && let Some(from) = self.node(from)
        {
            let c = from.content();
            let start = self.w2s(pos2(c.max.x, c.center().y));
            painter.line_segment([start, self.pointer], Stroke::new(2.0, THREAD));
            painter.circle_filled(self.pointer, 4.0, THREAD);
        }
        if let Drag::Marquee(start) = self.drag {
            let r = Rect::from_two_pos(start, self.pointer);
            painter.rect_filled(r, 2.0, THREAD.gamma_multiply(0.09));
            painter.rect_stroke(r, 2.0, Stroke::new(1.0, THREAD), StrokeKind::Inside);
        }
        if self.nodes.is_empty() {
            self.empty_state(&painter);
        }
        self.draw_minimap(&painter);
        if self.toasts.is_empty() {
            self.hint(&painter);
        }

        let cursor = match self.drag {
            Drag::Pan { moved: true } | Drag::Move { moved: true, .. } | Drag::Minimap => Some(CursorIcon::Grabbing),
            Drag::Resize { .. } => Some(CursorIcon::ResizeNwSe),
            Drag::Link(_) => Some(CursorIcon::Crosshair),
            Drag::Button(..) => Some(CursorIcon::PointingHand),
            Drag::Marquee(_) => Some(CursorIcon::Crosshair),
            _ => match hover {
                Some((_, Part::Header)) => Some(CursorIcon::Grab),
                Some((_, Part::Grip)) => Some(CursorIcon::ResizeNwSe),
                Some((_, Part::Port)) => Some(CursorIcon::Crosshair),
                Some((_, Part::Button(_))) => Some(CursorIcon::PointingHand),
                Some((_, Part::Address)) => Some(CursorIcon::Text),
                Some((id, Part::Content)) if Some(id) == self.focused => {
                    self.node(id).filter(|n| n.is_page()).map(|n| n.cursor)
                }
                Some((_, Part::Content)) => None,
                None if hover_edge.is_some() => Some(CursorIcon::PointingHand),
                None if self.minimap_rect().is_some_and(|r| r.contains(self.pointer)) => Some(CursorIcon::PointingHand),
                None => None,
            },
        };
        // At the edge of a window with no frame, the pointer says which way it resizes.
        let edge = if self.drag == Drag::None { self.edge_at(self.pointer) } else { None };
        // The handle shows itself when the pointer comes to it: a tray under the
        // floating pieces. At rest there is only the board.
        let on_handle = edge.is_none()
            && self.drag == Drag::None
            && hover.is_none()
            && hover_edge.is_none()
            && self.on_handle(self.pointer)
            && !self.over_ui(self.pointer);
        if on_handle {
            let tray = Rect::from_min_max(self.canvas.min + vec2(8.0, 7.0), pos2(self.canvas.max.x - 8.0, self.canvas.min.y + 65.0));
            painter.rect_filled(tray, 28.0, CHALK.gamma_multiply(0.05));
            painter.rect_stroke(tray, 28.0, Stroke::new(1.0, LOOSE.gamma_multiply(0.55)), StrokeKind::Inside);
        }
        let cursor = if on_handle { Some(CursorIcon::Grab) } else { cursor };
        let cursor = match edge {
            Some(egui::ResizeDirection::North | egui::ResizeDirection::South) => Some(CursorIcon::ResizeVertical),
            Some(egui::ResizeDirection::East | egui::ResizeDirection::West) => Some(CursorIcon::ResizeHorizontal),
            Some(egui::ResizeDirection::NorthWest | egui::ResizeDirection::SouthEast) => Some(CursorIcon::ResizeNwSe),
            Some(egui::ResizeDirection::NorthEast | egui::ResizeDirection::SouthWest) => Some(CursorIcon::ResizeNeSw),
            None => cursor,
        };
        if let Some(c) = cursor {
            ui.ctx().set_cursor_icon(c);
        }
    }

    fn draw_grid(&self, painter: &egui::Painter) {
        painter.rect_filled(self.canvas, 0.0, NIGHT);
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

    /// `state`: 0 plain, 1 hovered, 2 selected. `way_back`: on the way from the
    /// first page to the card in use.
    fn draw_edge(&self, painter: &egui::Painter, a: &Node, b: &Node, state: u8, way_back: bool) {
        let (pts, dir) = self.edge_curve(a, b);
        let color = thread_colour(state, way_back, (!a.is_page()).then(|| a.note_color()));
        let width = (2.2 * self.zoom).clamp(1.6, 3.0) + if state > 0 { 1.2 } else { 0.0 };
        if state == 2 {
            painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                pts,
                false,
                Color32::TRANSPARENT,
                Stroke::new(width + 6.0, THREAD.gamma_multiply(0.16)),
            ));
        }
        painter.add(egui::epaint::CubicBezierShape::from_points_stroke(pts, false, Color32::TRANSPARENT, Stroke::new(width, color)));
        let to = pts[3];
        let s = (9.0 * self.zoom).clamp(5.0, 12.0);
        painter.add(egui::Shape::convex_polygon(
            vec![to, to - vec2(s * dir, s * 0.55), to - vec2(s * dir, -s * 0.55)],
            color,
            Stroke::NONE,
        ));
        painter.circle_filled(pts[0], (3.5 * self.zoom).clamp(2.0, 4.0), color);
    }

    /// `on` marks a button whose state is on: the snowflake of a frozen page.
    fn draw_button(&self, painter: &egui::Painter, b: Btn, rect: Rect, enabled: bool, hovered: bool, on: bool) {
        let c = if on {
            ICE
        } else if !enabled {
            FAINT
        } else if hovered {
            CHALK
        } else {
            DIM
        };
        if on {
            painter.rect_filled(rect.shrink(2.0), 5.0, ICE.gamma_multiply(if hovered { 0.3 } else { 0.18 }));
        } else if hovered && enabled {
            painter.rect_filled(rect.shrink(2.0), 6.0, ROW);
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
            Btn::Freeze => snowflake(painter, r.center(), r.width() * 0.62, Stroke::new(1.4, c)),
            Btn::Board => bobbin(painter, rect.center(), rect.height() * 0.95, [0.18, 0.0]),
            // Four corners pointing out (fill the window) or in (back to the board).
            Btn::Expand | Btn::Shrink => {
                let k = r.width() * 0.36;
                let out = b == Btn::Expand;
                for (corner, sx, sy) in [(r.left_top(), 1.0, 1.0), (r.right_top(), -1.0, 1.0), (r.left_bottom(), 1.0, -1.0), (r.right_bottom(), -1.0, -1.0)] {
                    let (p, d) = if out { (corner, 1.0) } else { (corner + vec2(sx * k, sy * k), -1.0) };
                    painter.line_segment([p, p + vec2(sx * k * d, 0.0)], s);
                    painter.line_segment([p, p + vec2(0.0, sy * k * d)], s);
                }
            }
        }
    }

    /// Paints one card. Input is handled in `input.rs`; hover comes from `hit`.
    fn draw_node(&self, painter: &egui::Painter, node: &Node, hover: Option<(u64, Part)>, now: f64) {
        let id = node.id;
        let full = self.rect_w2s(node.full());
        if !full.intersects(self.canvas.expand(40.0)) {
            return;
        }
        let content = self.rect_w2s(node.content());
        // A page that fills the window has the window's corners. A frozen one keeps
        // its own: its picture does not fill the window.
        let grown = if node.frozen { 0.0 } else { node.grow * node.grow * (3.0 - 2.0 * node.grow) };
        let radius = (CARD_RADIUS * self.zoom).clamp(2.0, CARD_RADIUS) * (1.0 - grown);
        let selected = self.is_selected(id);
        let focused = self.focused == Some(id);
        let pointed = self.outline_hover == Some(id);
        let hover_part = hover.filter(|(h, _)| *h == id).map(|(_, p)| p);

        let shadow = egui::epaint::Shadow {
            offset: [0, (6.0 * self.zoom) as i8],
            blur: (28.0 * self.zoom).clamp(4.0, 28.0) as u8,
            spread: 0,
            color: Color32::from_black_alpha(if selected { 150 } else { 110 }),
        };
        painter.add(shadow.as_shape(full, radius));

        if node.is_page() {
            self.draw_page(painter, node, full, content, radius, focused || selected, hover_part, now);
        } else {
            self.draw_note(painter, node, full, radius);
        }

        let border = if focused || selected {
            Stroke::new(2.0, THREAD)
        } else if pointed {
            Stroke::new(2.0, THREAD_LIT)
        } else if node.frozen {
            Stroke::new(1.5, ICE.gamma_multiply(0.75))
        } else if node.is_page() {
            Stroke::new(1.0, EDGE)
        } else {
            Stroke::new(1.0, mix(node.note_color(), NIGHT, 0.3))
        };
        painter.rect_stroke(full, radius, border, StrokeKind::Outside);
        if pointed {
            painter.rect_stroke(full.expand(5.0), radius + 5.0, Stroke::new(3.0, THREAD.gamma_multiply(0.35)), StrokeKind::Outside);
        }

        // Resize grip and link port, shown when they can be used.
        let resizing = matches!(self.drag, Drag::Resize { id: r, .. } if r == id);
        if node.grow > 0.0 {
            return;
        }
        if !node.frozen && ((selected && self.selected.len() == 1) || hover_part == Some(Part::Grip) || resizing) {
            let c = content.max - vec2(3.0, 3.0);
            let color = if hover_part == Some(Part::Grip) || resizing { THREAD } else { DIM };
            for k in [6.0, 11.0] {
                painter.line_segment([c - vec2(k, 0.0), c - vec2(0.0, k)], Stroke::new(1.5, color));
            }
        }
        let linking = matches!(self.drag, Drag::Link(_));
        if selected || focused || hover_part.is_some() || linking {
            let port_c = pos2(content.max.x, content.center().y);
            let port_r = (6.0 * self.zoom).clamp(4.0, 7.0);
            let fill = if hover_part == Some(Part::Port) { THREAD } else { CARD };
            painter.circle(port_c, port_r, fill, Stroke::new(1.5, THREAD));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_page(&self, painter: &egui::Painter, node: &Node, full: Rect, content: Rect, radius: f32, lit: bool, hover_part: Option<Part>, now: f64) {
        let header = Rect::from_min_max(full.min, pos2(full.max.x, content.min.y));
        painter.rect_filled(full, radius, CARD);

        // Page content: live frame, or the last one we saw.
        let content_radius = CornerRadius { nw: 0, ne: 0, sw: radius as u8, se: radius as u8 };
        if let Some(tex) = &node.texture {
            let uv = cover(tex.resolution_vec2(), content.size());
            painter.add(egui::epaint::RectShape::filled(content, content_radius, Color32::WHITE).with_texture(tex.id(), uv));
            // A sleeping page shows its last frame dimmed; a frozen one is meant to look that way.
            if (node.page.is_none() || node.waking) && !node.frozen {
                painter.rect_filled(content, content_radius, Color32::from_black_alpha(26));
            }
        } else {
            painter.rect_filled(content, content_radius, PAPER);
            let size = 15.0 * self.zoom;
            if size > 4.0 {
                painter.text(
                    content.center(),
                    egui::Align2::CENTER_CENTER,
                    if node.page.is_some() { "Loading\u{2026}" } else { "Asleep" },
                    FontId::proportional(size),
                    PAPER_INK,
                );
            }
        }
        if let Some((r, tex)) = &node.popup {
            let min = self.w2s(node.content().min + r.min.to_vec2());
            let rect = Rect::from_min_size(min, r.size() * self.zoom);
            painter.image(tex.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }

        // Header: favicon, then the title and site, or the address of a page in
        // use. Buttons when the card is picked, in use or pointed at. Loading bar.
        let font = 13.0 * self.zoom;
        let pad = 12.0 * self.zoom;
        let parts = self.header_parts(node, hover_part.is_some());
        let reading = self.reads(node.id);
        let favicon = self.favicons.get(&node.site()).and_then(|t| t.as_ref());
        if font < 9.0 && !reading {
            // Too small to read in the header: label the card from above instead.
            let x0 = full.min.x + 2.0;
            let mut x = x0;
            if node.frozen {
                snowflake(painter, pos2(x + 7.0, full.min.y - 12.0), 6.5, Stroke::new(1.4, ICE));
                x += 19.0;
            }
            if let Some(f) = favicon {
                let r = Rect::from_min_size(pos2(x, full.min.y - 19.0), vec2(14.0, 14.0));
                painter.image(f.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                x += 19.0;
            }
            if self.focused == Some(node.id) && !node.frozen {
                // The page in use shows its address here too, at a size that reads.
                let mut job = LayoutJob::simple_singleline(shown_address(&node.url), FontId::proportional(11.5), CHALK);
                job.wrap = egui::text::TextWrapping::truncate_at_width((full.width() - (x - x0) - 22.0).max(100.0));
                let address = painter.layout_job(job);
                let well = Rect::from_min_size(pos2(x, full.min.y - 27.0), vec2(address.size().x + 20.0, 21.0));
                let editing = self.palette.as_ref().is_some_and(|p| p.field == Field::Address(node.id));
                let outline = if editing {
                    THREAD
                } else if hover_part == Some(Part::Address) {
                    CHALK
                } else {
                    LOOSE
                };
                painter.rect_filled(well, 10.5, DEEP);
                painter.rect_stroke(well, 10.5, Stroke::new(1.2, outline), StrokeKind::Inside);
                painter.galley(pos2(well.min.x + 10.0, well.center().y - address.size().y / 2.0), address, CHALK);
            } else {
                let mut job = LayoutJob::simple_singleline(
                    node.label(),
                    FontId::new(11.5, strong()),
                    if lit { CHALK } else { DIM },
                );
                job.wrap = egui::text::TextWrapping::truncate_at_width((full.width() - (x - x0)).max(120.0));
                let galley = painter.layout_job(job);
                painter.galley(pos2(x, full.min.y - galley.size().y - 5.0), galley, CHALK);
            }
        } else if let Some(parts) = &parts {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            let icon = font * 1.15;
            let (mut x, mut right) = parts.room;
            // On the board the favicon leads the header. In the only bar of a page that
            // fills the window, the mark leads, and the favicon goes with the address.
            if let Some(f) = favicon.filter(|_| !reading) {
                let r = Rect::from_center_size(pos2(header.min.x + pad + icon / 2.0, header.center().y), vec2(icon, icon));
                painter.image(f.id(), r, uv, Color32::WHITE);
            } else if !reading {
                x = header.min.x + pad;
            }
            if let Some(well) = parts.address {
                let editing = self.palette.as_ref().is_some_and(|p| p.field == Field::Address(node.id));
                let radius = if reading { well.height() / 2.0 } else { (9.0 * self.zoom).min(well.height() / 2.0) };
                painter.rect_filled(well, radius, DEEP);
                // An input is found by its outline: Loose at rest, Thread while you type in it.
                let outline = if editing {
                    THREAD
                } else if hover_part == Some(Part::Address) {
                    CHALK
                } else {
                    LOOSE
                };
                painter.rect_stroke(well, radius, Stroke::new(1.5, outline), StrokeKind::Inside);
                let mut tx = well.min.x + well.height() * 0.42;
                let mut tr = well.max.x - well.height() * 0.42;
                if reading {
                    if let Some(f) = favicon {
                        let r = Rect::from_center_size(pos2(tx + icon / 2.0, well.center().y), vec2(icon, icon));
                        painter.image(f.id(), r, uv, Color32::WHITE);
                        tx += icon + pad * 0.6;
                    }
                    // This is the field: say how to reach it from the keyboard.
                    if well.width() > 420.0 {
                        let key = painter.layout_no_wrap("Ctrl+K".to_string(), FontId::new(11.5, strong()), DIM);
                        let chip = Rect::from_min_size(pos2(tr - key.size().x - 14.0, well.center().y - 11.0), vec2(key.size().x + 14.0, 22.0));
                        painter.rect_stroke(chip, 7.0, Stroke::new(1.5, EDGE), StrokeKind::Inside);
                        painter.galley(pos2(chip.min.x + 7.0, chip.center().y - key.size().y / 2.0), key, DIM);
                        tr = chip.min.x - pad * 0.5;
                    }
                }
                let mut job = LayoutJob::simple_singleline(shown_address(&node.url), FontId::proportional(font * 0.98), CHALK);
                job.wrap = egui::text::TextWrapping::truncate_at_width((tr - tx).max(10.0));
                let address = painter.layout_job(job);
                painter.galley(pos2(tx, well.center().y - address.size().y / 2.0), address, CHALK);
            } else {
                // No buttons showing: say what state the page is in where they would be.
                if parts.buttons.is_empty() {
                    let s = header.height();
                    if node.frozen {
                        let r = Rect::from_center_size(pos2(right - s * 0.36, header.center().y), Vec2::splat(s * 0.7));
                        painter.rect_filled(r, 7.0 * self.zoom, ICE.gamma_multiply(0.18));
                        snowflake(painter, r.center(), r.width() * 0.3, Stroke::new(1.4, ICE));
                        right = r.min.x - pad * 0.5;
                    } else if node.page.is_none() {
                        let word = painter.layout_no_wrap("asleep".to_string(), FontId::new(font * 0.88, strong()), DIM);
                        let wx = right - word.size().x;
                        painter.galley(pos2(wx, header.center().y - word.size().y / 2.0), word, DIM);
                        moon(painter, pos2(wx - font * 0.75, header.center().y), font * 0.42, DIM, CARD);
                        right = wx - font * 1.5 - pad * 0.3;
                    }
                }
                let host_galley = painter.layout_no_wrap(node.site(), FontId::proportional(font * 0.92), DIM);
                let avail = right - x - host_galley.size().x - pad;
                let mut job = LayoutJob::simple_singleline(
                    node.label(),
                    FontId::new(font, strong()),
                    if lit { CHALK } else { SOFT },
                );
                job.wrap = egui::text::TextWrapping::truncate_at_width(avail.max(10.0));
                let title = painter.layout_job(job);
                let ty = header.center().y - title.size().y / 2.0;
                let title_w = title.size().x;
                painter.galley(pos2(x, ty), title, CHALK);
                if avail > 40.0 {
                    painter.galley(pos2(x + title_w + pad * 0.8, header.center().y - host_galley.size().y / 2.0), host_galley, DIM);
                }
            }
        }
        if let Some(parts) = &parts {
            for &(b, r) in &parts.buttons {
                let enabled = match b {
                    Btn::Back => node.can_back || self.parent_of(node.id).is_some(),
                    Btn::Forward => node.can_forward || self.newest_child(node.id).is_some(),
                    Btn::Reload => node.page.is_some(),
                    Btn::Freeze => node.frozen || node.texture.is_some(),
                    Btn::Expand | Btn::Shrink | Btn::Close | Btn::Board => true,
                };
                let on = b == Btn::Freeze && (node.frozen || node.freezing.is_some());
                self.draw_button(painter, b, r, enabled, hover_part == Some(Part::Button(b)), on);
            }
        }
        if node.loading && node.page.is_some() {
            let t = (now * 0.9).fract() as f32;
            let w = header.width() * 0.25;
            let x0 = header.min.x + (header.width() + w) * t - w;
            let bar = Rect::from_min_max(pos2(x0.max(header.min.x), content.min.y - 2.0), pos2((x0 + w).min(header.max.x), content.min.y));
            painter.rect_filled(bar, 0.0, THREAD);
        }
        // The address of the link under the pointer, like a browser's status bar.
        if !node.status.is_empty() && self.hover_page == Some(node.id) && content.width() > 160.0 {
            let mut job = LayoutJob::simple_singleline(node.status.clone(), FontId::proportional(12.0), SOFT);
            job.wrap = egui::text::TextWrapping::truncate_at_width((content.width() * 0.7).max(80.0));
            let g = painter.layout_job(job);
            let r = Rect::from_min_size(pos2(content.min.x + 6.0, content.max.y - g.size().y - 14.0), g.size() + vec2(14.0, 8.0));
            painter.rect_filled(r, 8.0, PANEL.gamma_multiply(0.94));
            painter.rect_stroke(r, 8.0, Stroke::new(1.0, EDGE), StrokeKind::Inside);
            painter.galley(r.min + vec2(7.0, 4.0), g, CHALK);
        }
    }

    fn draw_note(&self, painter: &egui::Painter, node: &Node, full: Rect, radius: f32) {
        // A note is one yarn colour, solid, with dark ink on it.
        painter.rect_filled(full, radius, node.note_color());
        if self.editing == Some(node.id) {
            return;
        }
        let size = NOTE_FONT * self.zoom;
        let pad = 18.0 * self.zoom;
        let inner = full.shrink(pad);
        if size < 3.5 {
            // Too small for text: suggest its lines instead.
            let lines = node.text.lines().filter(|l| !l.trim().is_empty()).count().min(6);
            for i in 0..lines {
                let y = inner.min.y + i as f32 * 26.0 * self.zoom + 4.0 * self.zoom;
                let w = inner.width() * if i == 0 { 0.6 } else { 0.9 };
                painter.line_segment([pos2(inner.min.x, y), pos2(inner.min.x + w, y)], Stroke::new((4.0 * self.zoom).max(1.0), NOTE_INK.gamma_multiply(0.35)));
            }
            return;
        }
        let text = if node.text.trim().is_empty() { "Empty note" } else { node.text.as_str() };
        let job = note_job(text, size, inner.width(), false);
        let galley = painter.layout_job(job);
        painter.with_clip_rect(inner.expand(2.0).intersect(self.canvas)).galley(inner.min, galley, NOTE_INK);
    }

    /// The text field over the note being edited. It covers the whole note, so a
    /// click anywhere on the note stays in it. The note grows to fit its text.
    fn note_editor(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.editing else { return };
        let Some(node) = self.node(id) else { return };
        let size = NOTE_FONT * self.zoom;
        let pad = 18.0 * self.zoom;
        let rect = self.rect_w2s(node.full());
        let mut text = node.text.clone();
        let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
            ui.painter().layout_job(note_job(buf.as_str(), size, wrap, true))
        };
        let margin = pad.round().clamp(0.0, 120.0) as i8;
        let output = ui
            .scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                // Ink on yarn: the caret and the selection are dark here.
                let v = ui.visuals_mut();
                v.text_cursor.stroke.color = NOTE_INK;
                v.selection.bg_fill = NOTE_INK.gamma_multiply(0.22);
                egui::TextEdit::multiline(&mut text)
                    .id(Id::unique(("note-edit", id)))
                    .frame(egui::Frame::NONE.inner_margin(egui::Margin::same(margin)))
                    .desired_width(rect.width())
                    .min_size(rect.size())
                    .hint_text(egui::RichText::new("Write something\u{2026}").size(size).color(NOTE_INK.gamma_multiply(0.5)))
                    .layouter(&mut layouter)
                    .show(ui)
            })
            .inner;
        if self.edit_focus > 0 {
            self.edit_focus -= 1;
            output.response.request_focus();
        }
        let needed = (output.galley.size().y + pad * 2.0) / self.zoom + 6.0;
        let mut changed = false;
        if let Some(n) = self.node_mut(id) {
            if n.text != text {
                n.text = text;
                changed = true;
            }
            if needed > n.size.y {
                n.size.y = needed;
            }
        }
        self.dirty |= changed;
        if self.edit_focus == 0 && !output.response.has_focus() && !ui.ctx().memory(|m| m.has_focus(output.response.id)) {
            self.end_editing();
        }
    }

    fn draw_minimap(&self, painter: &egui::Painter) {
        let (Some(rect), Some((wc, mc, scale))) = (self.minimap_rect(), self.minimap_map()) else { return };
        // Solid, like the other pieces that float: a page under it does not show through.
        painter.add(egui::epaint::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(100) }.as_shape(rect, PANEL_RADIUS));
        painter.rect_filled(rect, PANEL_RADIUS, PANEL);
        painter.rect_stroke(rect, PANEL_RADIUS, Stroke::new(1.5, EDGE), StrokeKind::Inside);
        let map = |p: Pos2| mc + (p - wc) * scale;
        let clip = painter.with_clip_rect(rect.shrink(2.0));
        // The threads, with the way back in Thread, as on the board.
        let way = self.way();
        for &(a, b) in &self.edges {
            if let (Some(na), Some(nb)) = (self.node(a), self.node(b)) {
                let on_way = way.windows(2).any(|w| w[0] == a && w[1] == b);
                let color = thread_colour(0, on_way, (!na.is_page()).then(|| na.note_color()));
                let stroke = if on_way { Stroke::new(1.8, color) } else { Stroke::new(1.2, color.gamma_multiply(0.8)) };
                clip.line_segment([map(na.rest().center()), map(nb.rest().center())], stroke);
            }
        }
        for n in &self.nodes {
            let r = Rect::from_min_max(map(n.full().min), map(n.full().max));
            let r = if r.width() < 2.0 || r.height() < 2.0 { r.expand(1.0) } else { r };
            let fill = if self.is_selected(n.id) || self.focused == Some(n.id) {
                THREAD
            } else if n.frozen {
                ICE.gamma_multiply(0.85)
            } else if n.is_page() {
                mix(EDGE, LOOSE, 0.5)
            } else {
                n.note_color().gamma_multiply(0.75)
            };
            clip.rect_filled(r, 1.5, fill);
        }
        let view = Rect::from_min_max(map(self.s2w(self.canvas.min)), map(self.s2w(self.canvas.max)));
        clip.rect_filled(view, 2.0, CHALK.gamma_multiply(0.04));
        clip.rect_stroke(view, 2.0, Stroke::new(1.2, CHALK.gamma_multiply(0.7)), StrokeKind::Inside);
    }

    /// An empty board: Bobbin, looking up at the field, where a page starts.
    fn empty_state(&self, painter: &egui::Painter) {
        let c = self.canvas.center();
        bobbin(painter, c - vec2(0.0, 74.0), 170.0, [0.0, -0.22]);
        for (line, y) in [("Nothing here yet.", 12.0), ("Pull a thread.", 44.0)] {
            painter.text(c + vec2(0.0, y), egui::Align2::CENTER_CENTER, line, FontId::new(26.0, display()), CHALK);
        }
        painter.text(
            c + vec2(0.0, 88.0),
            egui::Align2::CENTER_CENTER,
            "Ctrl+T opens a page. Double-click anywhere for a note.",
            FontId::proportional(14.0),
            DIM,
        );
    }

    fn hint(&self, painter: &egui::Painter) {
        let page_focused = self.focused.and_then(|id| self.node(id)).is_some_and(|n| n.is_page());
        // Page hints show for a few seconds after you go in, then get out of the way of the page.
        let age = self.now - self.hint_since;
        let fade = if page_focused { (1.0 - ((age - 5.0) / 0.6)).clamp(0.0, 1.0) as f32 } else { 1.0 };
        if fade <= 0.0 {
            return;
        }
        // A page that fills the window has the window: nothing is laid over it.
        if self.expanded.is_some() {
            return;
        }
        let text = if self.editing.is_some() {
            "Esc or click outside the note to finish.   # starts a heading, - a list."
        } else if page_focused && self.branch_all {
            "A link opens as a new card, middle-click opens it beside.   Ctrl+E fills the window.   Esc leaves the page."
        } else if page_focused {
            "Ctrl-click a link to open it as a new card, middle-click to open it beside.   Ctrl+E fills the window.   Esc leaves the page."
        } else if self.selected.len() > 1 {
            "Drag a header to move them together.   Delete removes them."
        } else {
            return;
        };
        let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(12.5), DIM.gamma_multiply(fade));
        let size = galley.size() + vec2(28.0, 14.0);
        let rect = Rect::from_center_size(pos2(self.canvas.center().x, self.canvas.max.y - 26.0), size);
        painter.rect_filled(rect, 999.0, PANEL.gamma_multiply(0.92 * fade));
        painter.rect_stroke(rect, 999.0, Stroke::new(1.0, EDGE.gamma_multiply(fade)), StrokeKind::Inside);
        painter.galley(rect.min + vec2(14.0, 7.0), galley, DIM.gamma_multiply(fade));
    }
}

/// A page's address as its card shows it: without the "https://" every
/// address has, and without the lone slash after a site's name.
pub(super) fn shown_address(url: &str) -> String {
    let rest = url.strip_prefix("https://").unwrap_or(url);
    // "example.com/" is the site itself. "/tmp/" in a file's address is a folder.
    let site_alone = |r: &&str| !r.strip_prefix("http://").unwrap_or(r).contains('/');
    rest.strip_suffix('/').filter(site_alone).unwrap_or(rest).to_string()
}

/// The colour of a link. `state`: 0 plain, 1 under the pointer, 2 picked.
/// `way_back`: it is on the way from the first page to the card in use.
/// `yarn`: it starts at a note, and this is the note's colour.
pub(super) fn thread_colour(state: u8, way_back: bool, yarn: Option<Color32>) -> Color32 {
    match state {
        2 => THREAD_LIT,
        1 => THREAD,
        _ if way_back => THREAD,
        _ => yarn.unwrap_or(LOOSE),
    }
}

/// Lays out a note: "# " lines as headings, "- " lines as bullets. With `raw`
/// every character stays (for the editor); otherwise markers become bullets.
pub(super) fn note_job(text: &str, size: f32, wrap: f32, raw: bool) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap;
    let body = TextFormat {
        font_id: FontId::proportional(size),
        color: NOTE_INK,
        line_height: Some(size * 1.42),
        ..Default::default()
    };
    let heading = TextFormat {
        font_id: FontId::new(size * 1.3, display()),
        color: NOTE_INK,
        line_height: Some(size * 1.75),
        ..Default::default()
    };
    let marker = |f: &TextFormat| TextFormat { color: NOTE_INK.gamma_multiply(0.45), ..f.clone() };
    let lines: Vec<&str> = text.split('\n').collect();
    for (i, line) in lines.iter().enumerate() {
        if let Some(rest) = line.strip_prefix("# ") {
            if raw {
                job.append("# ", 0.0, marker(&heading));
            }
            job.append(rest, 0.0, heading.clone());
        } else if let Some(rest) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            if raw {
                job.append(&line[..2], 0.0, marker(&body));
            } else {
                job.append("\u{2022}  ", 0.0, marker(&body));
            }
            job.append(rest, 0.0, body.clone());
        } else {
            job.append(line, 0.0, body.clone());
        }
        if i + 1 < lines.len() {
            job.append("\n", 0.0, body.clone());
        }
    }
    job
}

/// A crescent: the mark of a page that is asleep. `ground` is what it sits on.
pub(super) fn moon(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32, ground: Color32) {
    painter.circle_filled(center, radius, color);
    painter.circle_filled(center + vec2(radius * 0.45, -radius * 0.35), radius * 0.82, ground);
}

/// Six arms, each with a small V near its tip: the mark of a frozen page.
pub(super) fn snowflake(painter: &egui::Painter, center: Pos2, radius: f32, stroke: Stroke) {
    for k in 0..6 {
        let a = std::f32::consts::FRAC_PI_3 * k as f32 - std::f32::consts::FRAC_PI_2;
        let dir = |a: f32| vec2(a.cos(), a.sin());
        painter.line_segment([center, center + dir(a) * radius], stroke);
        let fork = center + dir(a) * radius * 0.55;
        for side in [-0.8f32, 0.8] {
            painter.line_segment([fork, fork + dir(a + side) * radius * 0.35], stroke);
        }
    }
}

/// Bobbin: the mark with its two pupils, `width` wide and centred on `center`.
/// `look` moves the pupils, in loop units: [0.18, 0.0] looks to the right.
pub(super) fn bobbin(painter: &egui::Painter, center: Pos2, width: f32, look: [f32; 2]) {
    let mark = crate::mark::WIDE.mark(64);
    let origin = center - vec2(width, width * mark.height) / 2.0;
    let at = |p: [f32; 2]| origin + vec2(p[0], p[1]) * width;
    let stroke = Stroke::new(width * 9.0 / 160.0, THREAD);
    let line: Vec<Pos2> = mark.line.iter().map(|p| at(*p)).collect();
    // The line's own ends are cut square. A thread's are round.
    for end in [line[0], line[line.len() - 1]] {
        painter.circle_filled(end, stroke.width / 2.0, THREAD);
    }
    painter.add(egui::Shape::line(line, stroke));
    for (c, r) in mark.pupils(look) {
        painter.circle_filled(at(c), r * width, CHALK);
    }
}

/// The part of a picture that covers `area` without stretching: all of its
/// width or height, from the top and centered. A page's last frame is the wrong
/// shape for a moment after its card changes size.
fn cover(picture: Vec2, area: Vec2) -> Rect {
    let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    if picture.min_elem() <= 0.0 || area.min_elem() <= 0.0 {
        return all;
    }
    let k = (area.x / picture.x).max(area.y / picture.y);
    let part = area / (picture * k);
    // Off by a rounded pixel: show it whole, pixel for pixel.
    if part.min_elem() > 0.995 {
        return all;
    }
    Rect::from_min_size(pos2((1.0 - part.x) / 2.0, 0.0), part)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_shows_its_address_without_what_every_address_has() {
        assert_eq!(shown_address("https://en.wikipedia.org/wiki/Leonhard_Euler"), "en.wikipedia.org/wiki/Leonhard_Euler");
        assert_eq!(shown_address("https://example.com/"), "example.com");
        assert_eq!(shown_address("https://example.com/?q=1"), "example.com/?q=1");
    }

    #[test]
    fn an_address_that_is_not_https_says_so() {
        assert_eq!(shown_address("http://localhost:3000/"), "http://localhost:3000");
        assert_eq!(shown_address("file:///tmp/a.html"), "file:///tmp/a.html");
        assert_eq!(shown_address(""), "");
    }

    #[test]
    fn a_thread_you_are_not_on_is_loose() {
        assert_eq!(thread_colour(0, false, None), LOOSE);
    }

    #[test]
    fn the_way_back_is_thread() {
        assert_eq!(thread_colour(0, true, None), THREAD);
    }

    #[test]
    fn a_note_ties_on_with_its_own_yarn() {
        let sun = NOTE_COLORS[0].1;
        assert_eq!(thread_colour(0, false, Some(sun)), sun);
        // Unless it is on the way back: Thread is the thread you are on.
        assert_eq!(thread_colour(0, true, Some(sun)), THREAD);
    }

    #[test]
    fn a_link_pointed_at_or_picked_says_so_whatever_it_is() {
        let sun = NOTE_COLORS[0].1;
        for (way_back, yarn) in [(false, None), (true, None), (false, Some(sun))] {
            assert_eq!(thread_colour(1, way_back, yarn), THREAD);
            assert_eq!(thread_colour(2, way_back, yarn), THREAD_LIT);
        }
    }

    #[test]
    fn a_picture_covers_a_card_of_another_shape_without_stretching() {
        // The same shape, at any scale: all of it.
        let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        assert_eq!(cover(vec2(1024.0, 720.0), vec2(1024.0, 720.0)), all);
        assert_eq!(cover(vec2(2048.0, 1440.0), vec2(1024.0, 720.0)), all);
        assert_eq!(cover(vec2(1280.0, 900.0), vec2(1024.0, 720.4)), all);
        // A wider card shows the top of the page.
        assert_eq!(cover(vec2(1000.0, 1000.0), vec2(1000.0, 500.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 0.5)));
        // A taller one shows its middle.
        assert_eq!(cover(vec2(1000.0, 500.0), vec2(500.0, 500.0)), Rect::from_min_max(pos2(0.25, 0.0), pos2(0.75, 1.0)));
    }
}
