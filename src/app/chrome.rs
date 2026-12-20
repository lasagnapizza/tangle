//! The UI around the canvas: toolbar, sidebar, menus, find bar, toasts,
//! the command palette and the delete-board dialog.

use super::*;
use super::graph::ellipsize;
use egui::{Align, Align2, FontId, Layout, RichText, Stroke, StrokeKind};

impl Tangle {
    // ---- toolbar --------------------------------------------------------

    pub(super) fn toolbar(&mut self, ui: &mut egui::Ui) {
        let frame = egui::Frame::new()
            .fill(PANEL)
            .inner_margin(egui::Margin::symmetric(10, 7))
            .stroke(Stroke::new(1.0, EDGE));
        let resp = egui::Panel::top("toolbar").frame(frame).show(ui, |ui| {
            ui.horizontal(|ui| {
                let r = icon_button(ui, self.show_sidebar, |p, r, c| {
                    let r = r.shrink2(vec2(r.width() * 0.22, r.height() * 0.27));
                    p.rect_stroke(r, 2.5, Stroke::new(1.4, c), StrokeKind::Inside);
                    p.line_segment([pos2(r.min.x + r.width() * 0.36, r.min.y), pos2(r.min.x + r.width() * 0.36, r.max.y)], Stroke::new(1.4, c));
                });
                if r.on_hover_text("Sidebar  (Ctrl+B)").clicked() {
                    self.actions.push(Action::ToggleSidebar);
                }
                if !self.show_sidebar {
                    brand(ui, 16.0);
                }
                ui.add_space(4.0);

                let active = self.active_page();
                if !ui.ctx().memory(|m| m.has_focus(self.url_bar)) {
                    self.url_text = if self.url_new_page {
                        String::new()
                    } else {
                        active.and_then(|id| self.node(id)).map(|n| n.url.clone()).unwrap_or_default()
                    };
                }
                if let Some(f) = active
                    .and_then(|id| self.node(id))
                    .and_then(|n| self.favicons.get(&n.site()))
                    .and_then(|t| t.as_ref())
                    .filter(|_| !self.url_new_page)
                {
                    ui.add(egui::Image::new((f.id(), vec2(16.0, 16.0))));
                }
                let hint = if self.url_new_page || active.is_none() {
                    "Open a new page: search or type an address"
                } else {
                    "Search or type an address"
                };
                let width = (ui.available_width() - 640.0).clamp(220.0, 640.0);
                let edit = egui::TextEdit::singleline(&mut self.url_text)
                    .id(self.url_bar)
                    .hint_text(hint)
                    .desired_width(width)
                    .margin(egui::Margin::symmetric(10, 6));
                let resp = ui.add(edit);
                // An input is found by its outline: Loose at rest, Thread while you type in it.
                let outline = if resp.has_focus() { Stroke::new(1.5, THREAD) } else { Stroke::new(1.0, LOOSE) };
                ui.painter().rect_stroke(resp.rect, 10.0, outline, StrokeKind::Inside);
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
                        let target = if self.url_new_page { None } else { active };
                        match target.and_then(|id| self.node(id)).and_then(|n| n.browser()) {
                            Some(b) => {
                                if let Some(f) = b.main_frame() {
                                    f.load_url(Some(&CefString::from(url.as_str())));
                                }
                            }
                            None => self.open_root(&url),
                        }
                    } else {
                        self.new_page_at = None;
                    }
                    self.url_new_page = false;
                }
                if ui.button("+ Page").on_hover_text("Open a new page  (Ctrl+T)").clicked() {
                    self.actions.push(Action::NewPage);
                }
                if ui.button("+ Note").on_hover_text("Add a note  (N, or double-click the canvas)").clicked() {
                    self.actions.push(Action::NewNote(None));
                }
                // On, it is the one Thread button in the toolbar.
                let (ink, fill) = if self.branch_all { (NIGHT, THREAD) } else { (SOFT, Color32::TRANSPARENT) };
                if ui
                    .add(egui::Button::new(RichText::new("Branch every link").color(ink)).fill(fill))
                    .on_hover_text("Every link you click opens as a new linked card.\nOff: only Ctrl-click, middle-click or the menu branch.")
                    .clicked()
                {
                    self.actions.push(Action::ToggleBranchAll);
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let gear = icon_button(ui, self.settings_open, |p, r, c| {
                        let center = r.center();
                        for k in 0..8 {
                            let a = k as f32 * std::f32::consts::TAU / 8.0;
                            let d = vec2(a.cos(), a.sin());
                            p.line_segment([center + d * 5.0, center + d * 7.5], Stroke::new(2.2, c));
                        }
                        p.circle_stroke(center, 5.0, Stroke::new(1.6, c));
                        p.circle_filled(center, 1.6, c);
                    });
                    if gear.on_hover_text("Settings  (Ctrl+,)").clicked() {
                        self.actions.push(Action::Settings);
                    }
                    let zoom = ui
                        .add(egui::Button::new(RichText::new(format!("{:.0}%", self.zoom * 100.0)).color(DIM)).frame(false))
                        .on_hover_text("Click: fit the board (Ctrl+0)\nRight-click: 100% (Ctrl+1)");
                    if zoom.clicked() {
                        self.actions.push(Action::Fit);
                    }
                    if zoom.secondary_clicked() {
                        self.actions.push(Action::ZoomActual);
                    }
                    let search = ui.add(
                        egui::Button::new(RichText::new("Search or run a command").color(DIM))
                            .shortcut_text("Ctrl+K")
                            .min_size(vec2(230.0, 0.0)),
                    );
                    if search.clicked() {
                        self.actions.push(Action::Palette);
                    }
                });
            });
        });
        self.toolbar = resp.response.rect;
    }

    // ---- sidebar --------------------------------------------------------

    pub(super) fn sidebar_panel(&mut self, ui: &mut egui::Ui) {
        let frame = egui::Frame::new()
            .fill(PANEL)
            .inner_margin(egui::Margin { left: 10, right: 10, top: 12, bottom: 10 })
            .stroke(Stroke::new(1.0, EDGE));
        self.outline_hover = None;
        let resp = egui::Panel::left("sidebar").exact_size(250.0).resizable(false).frame(frame).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(4.0);
                brand(ui, 21.0);
            });
            ui.add_space(10.0);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                self.board_list(ui);
                ui.add_space(14.0);
                self.card_list(ui);
            });
        });
        self.sidebar = resp.response.rect;
    }

    fn section(&mut self, ui: &mut egui::Ui, title: &str, add: Option<(&str, Action)>) {
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            ui.label(RichText::new(title).size(11.0).color(DIM).strong());
            if let Some((tip, action)) = add {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let r = icon_button(ui, false, |p, r, c| {
                        let r = r.shrink(r.height() * 0.3);
                        p.line_segment([r.center_top(), r.center_bottom()], Stroke::new(1.5, c));
                        p.line_segment([r.left_center(), r.right_center()], Stroke::new(1.5, c));
                    });
                    if r.on_hover_text(tip).clicked() {
                        self.actions.push(action);
                    }
                });
            }
        });
    }

    fn board_list(&mut self, ui: &mut egui::Ui) {
        self.section(ui, "BOARDS", Some(("New board", Action::NewBoard)));
        let mut boards = self.boards.clone();
        boards.sort_by_key(|b| b.id);
        for b in boards {
            if let Some((id, name, focus)) = &mut self.renaming
                && *id == b.id
            {
                let resp = ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(8, 5)));
                if *focus {
                    *focus = false;
                    resp.request_focus();
                    let mut state = egui::TextEdit::load_state(ui.ctx(), resp.id).unwrap_or_default();
                    let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(name.chars().count()));
                    state.cursor.set_char_range(Some(all));
                    state.store(ui.ctx(), resp.id);
                }
                if resp.lost_focus() {
                    let (id, name) = (*id, name.clone());
                    self.renaming = None;
                    if !ui.input(|i| i.key_pressed(Key::Escape)) {
                        self.rename_board(id, &name);
                    }
                }
                continue;
            }
            let current = b.id == self.board;
            let cards = if current { self.nodes.len() } else { b.cards };
            let name = if current { self.board_name.clone() } else { b.name.clone() };
            let resp = list_row(ui, current, 0.0, |p, r, _| {
                let c = if current { THREAD } else { DIM };
                let r = Rect::from_center_size(pos2(r.min.x + 9.0, r.center().y), vec2(11.0, 11.0));
                p.rect_stroke(r, 2.5, Stroke::new(1.4, c), StrokeKind::Inside);
                p.line_segment([pos2(r.min.x, r.center().y), pos2(r.max.x, r.center().y)], Stroke::new(1.0, c));
            }, &name, &cards.to_string());
            if resp.clicked() {
                self.actions.push(Action::SwitchBoard(b.id));
            }
            if resp.double_clicked() {
                self.actions.push(Action::RenameBoard(b.id));
            }
            resp.context_menu(|ui| {
                ui.set_min_width(160.0);
                if ui.button("Rename").clicked() {
                    self.actions.push(Action::RenameBoard(b.id));
                    ui.close();
                }
                if ui.button("Delete\u{2026}").clicked() {
                    self.actions.push(Action::DeleteBoard(b.id));
                    ui.close();
                }
            });
        }
    }

    fn card_list(&mut self, ui: &mut egui::Ui) {
        self.section(ui, "ON THIS BOARD", Some(("New note  (N)", Action::NewNote(None))));
        if self.nodes.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                ui.label(RichText::new("Nothing here yet").color(DIM).italics());
            });
            return;
        }
        for (depth, id) in self.outline() {
            let Some(n) = self.node(id) else { continue };
            let (label, is_page, color, site, frozen) = (n.label(), n.is_page(), n.note_color(), n.site(), n.frozen);
            let favicon = self.favicons.get(&site).and_then(|t| t.as_ref()).map(|t| t.id());
            let lit = self.is_selected(id) || self.focused == Some(id);
            let resp = list_row(ui, lit, depth as f32 * 14.0, |p, r, _| {
                let icon = Rect::from_center_size(pos2(r.min.x + 9.0, r.center().y), vec2(14.0, 14.0));
                if is_page {
                    match favicon {
                        Some(t) => {
                            p.image(t, icon, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                        }
                        None => {
                            p.circle_stroke(icon.center(), 6.0, Stroke::new(1.3, DIM));
                            p.line_segment([icon.left_center() + vec2(1.0, 0.0), icon.right_center() - vec2(1.0, 0.0)], Stroke::new(1.0, DIM));
                        }
                    }
                } else {
                    p.rect_filled(icon.shrink(2.0), 2.5, color);
                }
            }, &label, if frozen { "frozen" } else { "" });
            if resp.hovered() {
                self.outline_hover = Some(id);
            }
            if resp.clicked() {
                self.actions.push(Action::FlyTo(id));
            }
            resp.context_menu(|ui| {
                ui.set_min_width(160.0);
                if is_page {
                    if ui.button("Copy address").clicked() {
                        self.actions.push(Action::CopyUrl(id));
                        ui.close();
                    }
                    if ui.button("Open in default browser").clicked() {
                        self.actions.push(Action::OpenExternal(id));
                        ui.close();
                    }
                }
                if ui.button(if is_page { "Close page" } else { "Delete note" }).clicked() {
                    self.actions.push(Action::CloseNode(id));
                    ui.close();
                }
            });
        }
    }

    // ---- menus ----------------------------------------------------------

    pub(super) fn draw_menu(&mut self, ctx: &egui::Context) {
        let Some(menu) = &self.menu else { return };
        let pos = menu.pos;
        let mut out: Vec<Action> = Vec::new();
        let mut close = false;
        let mut here: Option<(u64, String)> = None;
        let mut pick: Option<(u64, u8)> = None;
        let mut sized: Vec<Action> = Vec::new();
        let kind = match &menu.kind {
            MenuKind::Page { node, link } => MenuKind::Page { node: *node, link: link.clone() },
            MenuKind::Node(id) => MenuKind::Node(*id),
            MenuKind::Edge(a, b) => MenuKind::Edge(*a, *b),
            MenuKind::Canvas(p) => MenuKind::Canvas(*p),
        };
        let area = egui::Area::new(Id::unique("canvas-menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .constrain(true)
            .show(ctx, |ui| {
                egui::Frame::menu(ui.style()).show(ui, |ui| {
                    ui.set_min_width(210.0);
                    ui.with_layout(Layout::top_down_justified(Align::LEFT), |ui| {
                        let mut item = |ui: &mut egui::Ui, label: &str, shortcut: &str, action: Option<Action>| -> bool {
                            let clicked = ui.add(egui::Button::new(label).shortcut_text(shortcut).frame(false)).clicked();
                            if clicked {
                                if let Some(a) = action {
                                    out.push(a);
                                }
                                close = true;
                            }
                            clicked
                        };
                        match &kind {
                            MenuKind::Page { node, link } => {
                                let (node, link) = (*node, link.clone());
                                if !link.is_empty() {
                                    item(ui, "Open link as a new card", "Ctrl-click", Some(Action::Branch(node, link.clone())));
                                    if item(ui, "Open link here", "", None) {
                                        here = Some((node, link.clone()));
                                    }
                                    if item(ui, "Copy link", "", None) {
                                        ui.ctx().copy_text(link.clone());
                                    }
                                    ui.separator();
                                }
                                let (back, fwd) = self.node(node).map(|n| (n.can_back, n.can_forward)).unwrap_or_default();
                                let (back, fwd) = (back || self.parent_of(node).is_some(), fwd || self.newest_child(node).is_some());
                                ui.add_enabled_ui(back, |ui| item(ui, "Back", "Alt+Left", Some(Action::Back(node))));
                                ui.add_enabled_ui(fwd, |ui| item(ui, "Forward", "Alt+Right", Some(Action::Forward(node))));
                                item(ui, "Reload", "", Some(Action::Reload(node)));
                                let fill = if self.expanded == Some(node) { "Back to the board" } else { "Fill the window" };
                                item(ui, fill, "Ctrl+E", Some(Action::Expand(Some(node))));
                                item(ui, "Freeze page", "", Some(Action::Freeze(node, true)));
                                ui.separator();
                                item(ui, "Find in page", "Ctrl+F", Some(Action::Find));
                                text_size_row(ui, node, self.node(node).map(|n| self.text_size(&n.site())).unwrap_or(100), &mut sized);
                                item(ui, "Copy page address", "", Some(Action::CopyUrl(node)));
                                item(ui, "Open in default browser", "", Some(Action::OpenExternal(node)));
                                ui.separator();
                                item(ui, "Close page", "Ctrl+W", Some(Action::CloseNode(node)));
                            }
                            MenuKind::Node(id) => {
                                let id = *id;
                                let many = self.selected.len() > 1 && self.is_selected(id);
                                let node = self.node(id);
                                let is_page = node.is_some_and(|n| n.is_page());
                                if many {
                                    item(ui, "Arrange as tree", "", Some(Action::Tidy));
                                    item(ui, &format!("Close {} cards", self.selected.len()), "Delete", Some(Action::DeleteSelection));
                                } else if node.is_some_and(|n| n.frozen) {
                                    item(ui, "Unfreeze page", "", Some(Action::Freeze(id, false)));
                                    item(ui, "Copy page address", "", Some(Action::CopyUrl(id)));
                                    item(ui, "Open in default browser", "", Some(Action::OpenExternal(id)));
                                    ui.separator();
                                    item(ui, "Close page", "Delete", Some(Action::CloseNode(id)));
                                } else if is_page {
                                    item(ui, "Reload", "", Some(Action::Reload(id)));
                                    item(ui, "Freeze page", "", Some(Action::Freeze(id, true)));
                                    text_size_row(ui, id, node.map(|n| self.text_size(&n.site())).unwrap_or(100), &mut sized);
                                    item(ui, "Copy page address", "", Some(Action::CopyUrl(id)));
                                    item(ui, "Open in default browser", "", Some(Action::OpenExternal(id)));
                                    ui.separator();
                                    item(ui, "Close page", "Delete", Some(Action::CloseNode(id)));
                                } else if let Some(n) = node {
                                    let current = n.color;
                                    item(ui, "Edit", "Enter", Some(Action::EditNote(id)));
                                    ui.add_space(2.0);
                                    ui.horizontal(|ui| {
                                        ui.add_space(6.0);
                                        for (i, (name, c)) in NOTE_COLORS.iter().enumerate() {
                                            let (r, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                                            let resp = resp.on_hover_text(*name);
                                            ui.painter().circle_filled(r.center(), 8.0, *c);
                                            if i as u8 == current || resp.hovered() {
                                                ui.painter().circle_stroke(r.center(), 10.5, Stroke::new(1.5, CHALK));
                                            }
                                            if resp.clicked() {
                                                pick = Some((id, i as u8));
                                            }
                                        }
                                    });
                                    ui.add_space(2.0);
                                    ui.separator();
                                    item(ui, "Delete note", "Delete", Some(Action::CloseNode(id)));
                                }
                            }
                            MenuKind::Edge(a, b) => {
                                item(ui, "Remove link", "Delete", Some(Action::RemoveEdge(*a, *b)));
                            }
                            MenuKind::Canvas(p) => {
                                item(ui, "New page here", "", Some(Action::NewPageAt(*p)));
                                item(ui, "New note here", "N", Some(Action::NewNote(Some(*p))));
                                ui.separator();
                                item(ui, "Arrange as tree", "", Some(Action::Tidy));
                                item(ui, "Fit the board", "Ctrl+0", Some(Action::Fit));
                                item(ui, "Select all", "Ctrl+A", Some(Action::SelectAll));
                            }
                        }
                    });
                });
            });
        self.overlays.push(area.response.rect);
        if let Some((id, c)) = pick {
            out.push(Action::SetColor(id, c));
            close = true;
        }
        out.extend(sized);
        self.actions.extend(out);
        if let Some((node, url)) = here
            && let Some(f) = self.node(node).and_then(|n| n.browser()).and_then(|b| b.main_frame())
        {
            f.load_url(Some(&CefString::from(url.as_str())));
        }
        if close || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.menu = None;
        }
    }

    // ---- find in page ---------------------------------------------------

    pub(super) fn draw_find(&mut self, ctx: &egui::Context) {
        let Some(find) = &mut self.find else { return };
        let id = find.node;
        let Some(node) = self.nodes.iter().find(|n| n.id == id) else {
            self.find = None;
            return;
        };
        let host = node.host();
        let result = node.find;
        let content = Rect::from_min_size(
            self.canvas.min + self.pan + (node.content().min.to_vec2()) * self.zoom,
            node.size * self.zoom,
        );
        let anchor = pos2(content.max.x.min(self.canvas.max.x) - 12.0, content.min.y.max(self.canvas.min.y) + 12.0);
        let mut close = false;
        let mut step: Option<bool> = None;
        let area = egui::Area::new(Id::unique("find-bar"))
            .order(egui::Order::Foreground)
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(anchor)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).inner_margin(egui::Margin::symmetric(8, 6)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut find.text)
                                .hint_text("Find in page")
                                .desired_width(190.0)
                                .margin(egui::Margin::symmetric(8, 4)),
                        );
                        if find.focus {
                            find.focus = false;
                            resp.request_focus();
                        }
                        let status = match result {
                            _ if find.text.is_empty() => String::new(),
                            Some((_, 0)) => "No matches".into(),
                            Some((a, n)) => format!("{a} of {n}"),
                            None => String::new(),
                        };
                        ui.label(RichText::new(status).color(DIM).size(12.0));
                        if resp.lost_focus() {
                            if ui.input(|i| i.key_pressed(Key::Enter)) {
                                step = Some(!ui.input(|i| i.modifiers.shift));
                                find.focus = true;
                            } else if ui.input(|i| i.key_pressed(Key::Escape)) {
                                close = true;
                            }
                        }
                        if ui.small_button("\u{2191}").on_hover_text("Previous  (Shift+Enter)").clicked() {
                            step = Some(false);
                        }
                        if ui.small_button("\u{2193}").on_hover_text("Next  (Enter)").clicked() {
                            step = Some(true);
                        }
                        if ui.small_button("\u{00d7}").on_hover_text("Close  (Esc)").clicked() {
                            close = true;
                        }
                    });
                });
            });
        self.overlays.push(area.response.rect);
        let Some(host) = host else { return };
        if close {
            host.stop_finding(1);
            self.find = None;
            return;
        }
        if find.text != find.sent {
            find.sent = find.text.clone();
            if find.text.is_empty() {
                host.stop_finding(1);
            } else {
                host.find(Some(&CefString::from(find.text.as_str())), 1, 0, 0);
            }
        } else if let Some(forward) = step
            && !find.text.is_empty()
        {
            host.find(Some(&CefString::from(find.text.as_str())), forward as i32, 0, 1);
        }
    }

    // ---- toasts ---------------------------------------------------------

    pub(super) fn draw_toasts(&mut self, ctx: &egui::Context, now: f64) {
        // Toasts that offer something (Undo, Show) stay longer.
        let life = |t: &Toast| if t.action.is_some() { 8.0 } else { 4.0 };
        self.toasts.retain(|t| now - t.born < life(t));
        if self.toasts.is_empty() {
            return;
        }
        let bottom = pos2(self.canvas.center().x, self.canvas.max.y - 18.0);
        let mut run = None;
        let mut keep_alive = false;
        let area = egui::Area::new(Id::unique("toasts"))
            .order(egui::Order::Foreground)
            .pivot(Align2::CENTER_BOTTOM)
            .fixed_pos(bottom)
            .show(ctx, |ui| {
                ui.with_layout(Layout::top_down(Align::Center), |ui| {
                    for (i, t) in self.toasts.iter().enumerate() {
                        let age = now - t.born;
                        let fade = ((life(t) - age) / 0.4).clamp(0.0, 1.0) as f32;
                        ui.set_opacity(fade);
                        let resp = egui::Frame::new()
                            .fill(PANEL)
                            .stroke(Stroke::new(1.5, EDGE))
                            .corner_radius(20.0)
                            .shadow(egui::epaint::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(90) })
                            .inner_margin(egui::Margin { left: 18, right: 8, top: 6, bottom: 6 })
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(&t.text).color(CHALK));
                                    if t.action.is_none() {
                                        ui.add_space(4.0);
                                    }
                                    if let Some((label, action)) = &t.action {
                                        ui.add_space(6.0);
                                        let offer = egui::Button::new(RichText::new(label).color(NIGHT).font(FontId::new(13.5, display())))
                                            .fill(THREAD)
                                            .corner_radius(99.0);
                                        if ui.add(offer).clicked() {
                                            run = Some((i, action.clone()));
                                        }
                                    }
                                });
                            })
                            .response;
                        keep_alive |= resp.hovered();
                        ui.add_space(6.0);
                    }
                });
            });
        self.overlays.push(area.response.rect);
        if keep_alive {
            for t in &mut self.toasts {
                t.born = t.born.max(now - 1.0);
            }
        }
        if let Some((i, action)) = run {
            self.toasts.remove(i);
            self.actions.push(action);
        }
    }

    // ---- palette --------------------------------------------------------

    fn palette_entries(&self, query: &str) -> Vec<Entry> {
        let q = query.trim();
        let mut out: Vec<Entry> = Vec::new();
        let active_page = self.active_page();
        for n in &self.nodes {
            let (detail, icon) = if n.is_page() {
                (n.site(), EntryIcon::Page(self.favicons.get(&n.site()).and_then(|t| t.as_ref()).map(|t| t.id())))
            } else {
                ("Note".to_string(), EntryIcon::Note(n.note_color()))
            };
            out.push(Entry { icon, label: n.label(), detail, action: Action::FlyTo(n.id), score: 0, group: 0 });
        }
        // Cards elsewhere only come up in a search; listing them all would bury the rest.
        if !q.is_empty()
            && let Some(p) = &self.palette
        {
            for (board, board_name, n) in &p.others {
                let (label, icon) = match n.kind {
                    Kind::Page => {
                        let site = site_of(&n.url);
                        let label = if n.title.is_empty() { n.url.clone() } else { n.title.clone() };
                        (label, EntryIcon::Page(self.favicons.get(&site).and_then(|t| t.as_ref()).map(|t| t.id())))
                    }
                    Kind::Note => {
                        let label = n
                            .text
                            .lines()
                            .map(str::trim)
                            .find(|l| !l.is_empty())
                            .map(|l| l.trim_start_matches('#').trim().to_string())
                            .unwrap_or_else(|| "Empty note".into());
                        (label, EntryIcon::Note(NOTE_COLORS[n.color as usize % NOTE_COLORS.len()].1))
                    }
                };
                out.push(Entry {
                    icon,
                    label,
                    detail: format!("on {}", ellipsize(board_name, 24)),
                    action: Action::OpenCard(*board, n.id),
                    score: 0,
                    group: 1,
                });
            }
        }
        for b in self.boards.iter().filter(|b| b.id != self.board) {
            out.push(Entry {
                icon: EntryIcon::Board,
                label: b.name.clone(),
                detail: format!("Board, {} cards", b.cards),
                action: Action::SwitchBoard(b.id),
                score: 0,
                group: 1,
            });
        }
        let mut cmd = |label: &str, shortcut: &str, action: Action| {
            out.push(Entry { icon: EntryIcon::Command, label: label.into(), detail: shortcut.into(), action, score: 0, group: 2 });
        };
        cmd("New page", "Ctrl+T", Action::NewPage);
        cmd("New note", "N", Action::NewNote(None));
        cmd("New board", "", Action::NewBoard);
        cmd("Arrange as tree", "", Action::Tidy);
        cmd("Fit the board", "Ctrl+0", Action::Fit);
        cmd("Zoom to 100%", "Ctrl+1", Action::ZoomActual);
        if let Some(id) = active_page {
            let frozen = self.node(id).is_some_and(|n| n.frozen);
            if self.expanded == Some(id) {
                cmd("Back to the board", "Ctrl+E", Action::Expand(Some(id)));
            } else {
                cmd("Fill the window with this page", "Ctrl+E", Action::Expand(Some(id)));
            }
            if let Some(parent) = self.parent_of(id) {
                cmd("Back to the card this page came from", "Alt+Left", Action::Follow(parent));
            }
            cmd("Copy page address", "", Action::CopyUrl(id));
            cmd("Open page in default browser", "", Action::OpenExternal(id));
            if frozen {
                cmd("Unfreeze page", "", Action::Freeze(id, false));
            } else {
                cmd("Freeze page", "", Action::Freeze(id, true));
                cmd("Find in page", "Ctrl+F", Action::Find);
                cmd("Reload page", "", Action::Reload(id));
                cmd("Larger text", "", Action::TextSize(id, 1));
                cmd("Smaller text", "", Action::TextSize(id, -1));
                cmd("Reset text size", "", Action::TextSize(id, 0));
            }
        }
        cmd(
            if self.branch_all { "Turn off: Branch every link" } else { "Turn on: Branch every link" },
            "",
            Action::ToggleBranchAll,
        );
        cmd(if self.show_sidebar { "Hide sidebar" } else { "Show sidebar" }, "Ctrl+B", Action::ToggleSidebar);
        cmd(if self.show_minimap { "Hide minimap" } else { "Show minimap" }, "", Action::ToggleMinimap);
        cmd("Copy board as Markdown", "", Action::CopyMarkdown);
        cmd("Rename board", "", Action::RenameBoard(self.board));
        cmd("Delete board\u{2026}", "", Action::DeleteBoard(self.board));
        cmd("Settings\u{2026}", "Ctrl+,", Action::Settings);
        cmd("Show the welcome board", "", Action::WelcomeBoard);
        cmd("Next card", "Tab", Action::Step(true));
        cmd("Previous card", "Shift+Tab", Action::Step(false));
        cmd("Undo", "Ctrl+Z", Action::Undo);
        cmd("Redo", "Ctrl+Shift+Z", Action::Redo);
        cmd("Select all cards", "Ctrl+A", Action::SelectAll);
        cmd("Quit", "Ctrl+Q", Action::Quit);

        if q.is_empty() {
            return out;
        }
        let mut scored: Vec<Entry> = out
            .into_iter()
            .filter_map(|mut e| {
                let s = fuzzy(q, &e.label).map(|s| s + 20).max(fuzzy(q, &format!("{} {}", e.label, e.detail)))?;
                e.score = s - e.group * 5;
                Some(e)
            })
            .collect();
        scored.sort_by(|a, b| b.score.cmp(&a.score));
        let looks_like_address = address(q).is_some();
        let engine = ENGINES.iter().find(|e| e.0 == self.search).unwrap_or(&ENGINES[0]).1;
        let web = Entry {
            icon: EntryIcon::Web,
            label: if looks_like_address { format!("Open {q}") } else { format!("Search {engine} for \u{201c}{q}\u{201d}") },
            detail: "New page".into(),
            action: Action::OpenUrl(q.to_string()),
            score: 0,
            group: 3,
        };
        // Letters-in-order matches are weak: below a real word match, the web comes first.
        if looks_like_address || scored.first().is_none_or(|e| e.score < 100) {
            scored.insert(0, web);
        } else {
            scored.push(web);
        }
        scored
    }

    pub(super) fn draw_palette(&mut self, ctx: &egui::Context) {
        let Some(palette) = &self.palette else { return };
        let entries = self.palette_entries(&palette.query);
        let mut index = palette.index.min(entries.len().saturating_sub(1));
        let mut query = palette.query.clone();
        let mut focus = palette.focus;
        let mut run: Option<Action> = None;
        let mut close = false;

        let (up, down, enter) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, Key::ArrowUp),
                i.consume_key(egui::Modifiers::NONE, Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, Key::Enter),
            )
        });
        if up {
            index = index.saturating_sub(1);
        }
        if down && index + 1 < entries.len() {
            index += 1;
        }
        if enter && let Some(e) = entries.get(index) {
            run = Some(e.action.clone());
        }

        let area = egui::Modal::default_area(Id::unique("palette")).anchor(Align2::CENTER_TOP, vec2(0.0, 90.0));
        let modal = egui::Modal::new(Id::unique("palette"))
            .area(area)
            .backdrop_color(Color32::from_black_alpha(110))
            .frame(
                egui::Frame::popup(&ctx.global_style())
                    .inner_margin(egui::Margin::same(8))
                    .corner_radius(16.0)
                    .fill(PANEL),
            )
            .show(ctx, |ui| {
                ui.set_width(600.0);
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut query)
                        .hint_text("Search cards, boards and commands, or type an address")
                        .font(FontId::proportional(16.0))
                        .frame(egui::Frame::NONE)
                        .desired_width(f32::INFINITY)
                        .margin(egui::Margin::symmetric(10, 8)),
                );
                if focus {
                    focus = false;
                    resp.request_focus();
                }
                if resp.changed() {
                    index = 0;
                }
                ui.add(egui::Separator::default().spacing(6.0));
                egui::ScrollArea::vertical().max_height(400.0).auto_shrink([false, true]).show(ui, |ui| {
                    if entries.is_empty() {
                        ui.label(RichText::new("Nothing matches").color(DIM));
                    }
                    let mut last_group = None;
                    for (i, e) in entries.iter().enumerate() {
                        if query.trim().is_empty() && last_group != Some(e.group) {
                            let title = ["ON THIS BOARD", "BOARDS", "COMMANDS", ""][e.group.min(3) as usize];
                            ui.add_space(if last_group.is_some() { 6.0 } else { 0.0 });
                            ui.label(RichText::new(title).size(10.5).color(DIM).strong());
                            last_group = Some(e.group);
                        }
                        let selected = i == index;
                        let resp = palette_row(ui, e, selected);
                        if selected && (up || down) {
                            resp.scroll_to_me(None);
                        }
                        if resp.hovered() && ui.input(|i| i.pointer.delta().length() > 0.0) {
                            index = i;
                        }
                        if resp.clicked() {
                            run = Some(e.action.clone());
                        }
                    }
                });
            });
        self.overlays.push(modal.response.rect);
        if modal.should_close() {
            close = true;
        }
        if let Some(p) = &mut self.palette {
            p.query = query;
            p.index = index;
            p.focus = focus;
        }
        if let Some(a) = run {
            self.palette = None;
            self.actions.push(a);
        } else if close {
            self.palette = None;
        }
    }

    // ---- dialogs --------------------------------------------------------

    pub(super) fn draw_settings(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let mut search = self.search.clone();
        let mut live = self.live_pages;
        let mut minimap = self.show_minimap;
        let mut done = false;
        let mut reset_sizes = false;
        let modal = egui::Modal::new(Id::unique("settings")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(RichText::new("Settings").font(FontId::new(20.0, display())).color(CHALK));
            ui.add_space(10.0);
            egui::Grid::new("settings-grid").num_columns(2).spacing(vec2(16.0, 12.0)).show(ui, |ui| {
                ui.label("Search with");
                let name = ENGINES.iter().find(|e| e.0 == search).unwrap_or(&ENGINES[0]).1;
                egui::ComboBox::from_id_salt("search-engine").selected_text(name).width(200.0).show_ui(ui, |ui| {
                    for (key, name, _) in ENGINES {
                        ui.selectable_value(&mut search, key.to_string(), name);
                    }
                });
                ui.end_row();

                ui.label("Pages kept awake");
                ui.vertical(|ui| {
                    ui.set_max_width(250.0);
                    ui.add(egui::Slider::new(&mut live, 2..=16));
                    ui.add(
                        egui::Label::new(
                            RichText::new("More stay ready to use, fewer use less memory. The rest show their last picture until you come back.")
                                .size(12.0)
                                .color(DIM),
                        )
                        .wrap(),
                    );
                });
                ui.end_row();

                ui.label("Minimap");
                ui.checkbox(&mut minimap, "Show it in the corner");
                ui.end_row();

                ui.label("Text sizes");
                if self.text_sizes.is_empty() {
                    ui.label(RichText::new("Every site at 100%").color(DIM));
                } else {
                    ui.horizontal(|ui| {
                        let n = self.text_sizes.len();
                        ui.label(RichText::new(if n == 1 { "1 site changed".to_string() } else { format!("{n} sites changed") }).color(DIM));
                        if ui.small_button("Reset all").clicked() {
                            reset_sizes = true;
                        }
                    });
                }
                ui.end_row();

                ui.label("Your data");
                ui.scope(|ui| {
                    ui.set_max_width(250.0);
                    ui.add(egui::Label::new(RichText::new(store::data_dir().display().to_string()).color(DIM).size(12.5)).selectable(true).wrap());
                });
                ui.end_row();
            });
            ui.add_space(14.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Done").clicked() {
                    done = true;
                }
            });
        });
        if modal.should_close() {
            done = true;
        }
        let mut changed = false;
        if search != self.search {
            set_search_engine(&search);
            self.search = search;
            changed = true;
        }
        if live != self.live_pages {
            self.live_pages = live;
            if std::env::var_os("TANGLE_MAX_LIVE").is_none() {
                LIVE.store(live, std::sync::atomic::Ordering::Relaxed);
            }
            changed = true;
        }
        if minimap != self.show_minimap {
            self.show_minimap = minimap;
            changed = true;
        }
        if reset_sizes {
            self.text_sizes.clear();
            changed = true;
        }
        if changed {
            self.save_state();
        }
        if done {
            self.settings_open = false;
        }
    }

    /// While files are dragged over the window: say what dropping them does.
    pub(super) fn draw_drop_hint(&self, ctx: &egui::Context) {
        if !self.files_hovering {
            return;
        }
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::unique("drop-hint")));
        painter.rect_filled(self.canvas, 0.0, Color32::from_black_alpha(120));
        painter.rect_stroke(self.canvas.shrink(10.0), 12.0, Stroke::new(2.0, THREAD), StrokeKind::Inside);
        painter.text(
            self.canvas.center(),
            Align2::CENTER_CENTER,
            "Drop to open as cards",
            FontId::new(24.0, display()),
            CHALK,
        );
    }

    pub(super) fn draw_confirm(&mut self, ctx: &egui::Context) {
        let Some(id) = self.confirm_delete else { return };
        let Some(info) = self.boards.iter().find(|b| b.id == id).cloned() else {
            self.confirm_delete = None;
            return;
        };
        let cards = if id == self.board { self.nodes.len() } else { info.cards };
        let mut answer = None;
        let modal = egui::Modal::new(Id::unique("confirm-delete")).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.label(RichText::new(format!("Delete \u{201c}{}\u{201d}?", info.name)).font(FontId::new(19.0, display())).color(CHALK));
            ui.add_space(6.0);
            let what = match cards {
                0 => "The board is empty.".to_string(),
                1 => "Its one card goes with it. This can't be undone.".to_string(),
                n => format!("Its {n} cards go with it. This can't be undone."),
            };
            ui.label(RichText::new(what).color(DIM));
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let delete = egui::Button::new(RichText::new("Delete board").color(CHALK)).fill(EMBER);
                if ui.add(delete).clicked() {
                    answer = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(false);
                }
            });
        });
        if modal.should_close() {
            answer = Some(false);
        }
        match answer {
            Some(true) => {
                self.confirm_delete = None;
                self.delete_board(id);
            }
            Some(false) => self.confirm_delete = None,
            None => {}
        }
    }
}

enum EntryIcon {
    Page(Option<egui::TextureId>),
    Note(Color32),
    Board,
    Command,
    Web,
}

struct Entry {
    icon: EntryIcon,
    label: String,
    detail: String,
    action: Action,
    score: i32,
    /// 0 cards, 1 boards, 2 commands, 3 the web.
    group: i32,
}

fn palette_row(ui: &mut egui::Ui, e: &Entry, selected: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, 9.0, ROW);
    } else if resp.hovered() {
        p.rect_filled(rect, 9.0, HOVER);
    }
    let icon = Rect::from_center_size(pos2(rect.min.x + 20.0, rect.center().y), vec2(16.0, 16.0));
    let c = if selected { CHALK } else { DIM };
    match &e.icon {
        EntryIcon::Page(Some(t)) => {
            p.image(*t, icon, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        EntryIcon::Page(None) | EntryIcon::Web => {
            p.circle_stroke(icon.center(), 7.0, Stroke::new(1.3, c));
            p.line_segment([icon.left_center(), icon.right_center()], Stroke::new(1.0, c));
            p.line_segment([icon.center_top(), icon.center_bottom()], Stroke::new(1.0, c));
        }
        EntryIcon::Note(color) => {
            p.rect_filled(icon.shrink(2.0), 3.0, *color);
        }
        EntryIcon::Board => {
            p.rect_stroke(icon.shrink(1.5), 3.0, Stroke::new(1.3, c), StrokeKind::Inside);
            p.line_segment([pos2(icon.min.x + 2.0, icon.center().y), pos2(icon.max.x - 2.0, icon.center().y)], Stroke::new(1.0, c));
        }
        EntryIcon::Command => {
            let r = icon.shrink(3.0);
            p.line_segment([r.left_top(), pos2(r.center().x, r.center().y)], Stroke::new(1.5, c));
            p.line_segment([pos2(r.center().x, r.center().y), r.left_bottom()], Stroke::new(1.5, c));
            p.line_segment([pos2(r.center().x + 1.0, r.max.y), r.right_bottom()], Stroke::new(1.5, c));
        }
    }
    let detail = p.layout_no_wrap(e.detail.clone(), FontId::proportional(12.5), DIM);
    let label_w = rect.width() - 52.0 - detail.size().x - 20.0;
    let mut job = egui::text::LayoutJob::simple_singleline(e.label.clone(), FontId::proportional(14.5), if selected { CHALK } else { SOFT });
    job.wrap = egui::text::TextWrapping::truncate_at_width(label_w.max(40.0));
    let label = p.layout_job(job);
    p.galley(pos2(rect.min.x + 40.0, rect.center().y - label.size().y / 2.0), label, CHALK);
    p.galley(pos2(rect.max.x - 12.0 - detail.size().x, rect.center().y - detail.size().y / 2.0), detail, DIM);
    resp
}

/// A sidebar row: an icon, a label, and dim text on the right.
fn list_row(
    ui: &mut egui::Ui,
    lit: bool,
    indent: f32,
    icon: impl FnOnce(&egui::Painter, Rect, Color32),
    label: &str,
    right: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    let p = ui.painter();
    if lit {
        p.rect_filled(rect, 9.0, ROW);
    } else if resp.hovered() {
        p.rect_filled(rect, 9.0, HOVER);
    }
    let inner = Rect::from_min_max(pos2(rect.min.x + 4.0 + indent, rect.min.y), rect.max);
    icon(p, inner, DIM);
    let right_g = p.layout_no_wrap(right.to_string(), FontId::proportional(12.0), DIM);
    let avail = inner.width() - 26.0 - right_g.size().x - 10.0;
    let mut job = egui::text::LayoutJob::simple_singleline(
        label.to_string(),
        FontId::proportional(13.5),
        if lit { CHALK } else { SOFT },
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(avail.max(20.0));
    let g = p.layout_job(job);
    p.galley(pos2(inner.min.x + 24.0, rect.center().y - g.size().y / 2.0), g, CHALK);
    p.galley(pos2(rect.max.x - 8.0 - right_g.size().x, rect.center().y - right_g.size().y / 2.0), right_g, DIM);
    resp
}

/// "Text size  -  100%  +" in a page's menu. Clicking keeps the menu open.
fn text_size_row(ui: &mut egui::Ui, id: u64, pct: u16, out: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        ui.add_space(4.0);
        ui.label(RichText::new("Text size").color(ui.visuals().widgets.inactive.fg_stroke.color));
        ui.add_space(18.0);
        if ui.small_button("\u{2212}").on_hover_text("Smaller text for this site").clicked() {
            out.push(Action::TextSize(id, -1));
        }
        let label = ui.add(egui::Button::new(RichText::new(format!("{pct}%")).color(DIM)).frame(false).min_size(vec2(44.0, 0.0)));
        if label.on_hover_text("Back to 100%").clicked() {
            out.push(Action::TextSize(id, 0));
        }
        if ui.small_button("+").on_hover_text("Larger text for this site").clicked() {
            out.push(Action::TextSize(id, 1));
        }
    });
}

/// The mark and the name, as in the logo. `size` is the size of the letters.
fn brand(ui: &mut egui::Ui, size: f32) {
    let width = size * 2.1;
    let (rect, _) = ui.allocate_exact_size(vec2(width, width * 0.6), Sense::hover());
    super::draw::bobbin(ui.painter(), rect.center(), width, [0.18, 0.0]);
    ui.label(RichText::new("tangle").font(FontId::new(size, wordmark())).color(CHALK));
}

/// A small square button with a painted icon.
fn icon_button(ui: &mut egui::Ui, on: bool, paint: impl FnOnce(&egui::Painter, Rect, Color32)) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 26.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() || on {
        p.rect_filled(rect, 9.0, if resp.hovered() { EDGE } else { ROW });
    }
    paint(p, rect, if resp.hovered() || on { CHALK } else { DIM });
    resp
}

/// Fuzzy match: every query word must appear in order (letters may skip).
/// Higher is better; whole-word and prefix hits score most.
fn fuzzy(query: &str, text: &str) -> Option<i32> {
    let t = text.to_lowercase();
    let mut total = 0;
    for word in query.to_lowercase().split_whitespace() {
        if let Some(i) = t.find(word) {
            let boundary = i == 0 || !t[..i].chars().last().is_some_and(|c| c.is_alphanumeric());
            total += 100 + if boundary { 60 } else { 0 } - (i as i32).min(40);
            continue;
        }
        // Letters in order, with gaps.
        let mut score = 40;
        let mut chars = t.chars().enumerate();
        let mut last = None;
        for qc in word.chars() {
            let (i, _) = chars.find(|(_, c)| *c == qc)?;
            if let Some(l) = last {
                score -= ((i - l - 1) as i32).min(6);
            }
            last = Some(i);
        }
        total += score.max(1);
    }
    Some(total)
}
