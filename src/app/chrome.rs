//! What floats over the board: its name with the list of boards and cards
//! under it, the one field (at rest, and open as the palette), zoom, the dock,
//! menus, the find bar, toasts and the dialogs.

use super::*;
use super::graph::ellipsize;
use crate::update::install::Stuck;
use crate::update::{Note, Status};
use egui::{Align, Align2, FontId, Layout, RichText, Stroke, StrokeKind};

impl Tangle {
    // ---- what floats over the board ------------------------------------

    /// The board is the whole window, and these float over it: its name (boards
    /// and the outline open from it), the one field, zoom and settings, and the
    /// dock. A page that fills the window has its own header for a bar, so
    /// they step aside for it.
    pub(super) fn floating(&mut self, ctx: &egui::Context) {
        self.outline_hover = None;
        if self.expanded.is_some() {
            // Ctrl+B still brings the list, under the page's bar.
            if self.spool_open {
                self.draw_boards(ctx, self.canvas.min + vec2(16.0, READING_HEADER + 10.0));
            }
            return;
        }
        let spool = self.draw_spool(ctx);
        let zoom = self.draw_zoom(ctx);
        if let Some(rect) = field_rect(self.canvas, spool.max.x + 12.0, zoom.min.x - 12.0) {
            self.draw_field(ctx, rect);
        }
        self.draw_dock(ctx);
        if self.spool_open {
            self.draw_boards(ctx, spool.left_bottom() + vec2(0.0, 8.0));
        }
    }

    /// The mark and the board's name, top left: where the sidebar went.
    fn draw_spool(&mut self, ctx: &egui::Context) -> Rect {
        let name = if self.board_name.trim().is_empty() { "Untitled board".to_string() } else { self.board_name.clone() };
        let count = self.nodes.len().to_string();
        let open = self.spool_open;
        let mut clicked = false;
        let mut moved = false;
        let area = egui::Area::new(Id::unique("spool"))
            .order(egui::Order::Foreground)
            .fixed_pos(self.canvas.min + vec2(16.0, 14.0))
            .show(ctx, |ui| {
                pill().show(ui, |ui| {
                    let mut job = egui::text::LayoutJob::simple_singleline(name, FontId::new(15.5, display()), CHALK);
                    job.wrap = egui::text::TextWrapping::truncate_at_width(240.0);
                    let title = ui.painter().layout_job(job);
                    let cards = ui.painter().layout_no_wrap(count, FontId::new(12.0, strong()), DIM);
                    let width = 12.0 + 40.0 + 10.0 + title.size().x + 8.0 + cards.size().x + 8.0 + 12.0 + 14.0;
                    // A click opens the list. A drag moves a window that has no frame.
                    let (rect, resp) = ui.allocate_exact_size(vec2(width, 41.0), Sense::click_and_drag());
                    moved = resp.drag_started();
                    let p = ui.painter();
                    if open || resp.hovered() {
                        p.rect_filled(rect.shrink(3.0), 18.0, if resp.hovered() { EDGE } else { ROW });
                    }
                    super::draw::bobbin(p, pos2(rect.min.x + 32.0, rect.center().y), 40.0, [0.18, 0.0]);
                    let mut x = rect.min.x + 62.0;
                    let (tw, cw) = (title.size().x, cards.size().x);
                    p.galley(pos2(x, rect.center().y - title.size().y / 2.0), title, CHALK);
                    x += tw + 8.0;
                    p.galley(pos2(x, rect.center().y - cards.size().y / 2.0 + 1.0), cards, DIM);
                    x += cw + 8.0 + 6.0;
                    // A chevron: down when shut, up when open.
                    let (c, d) = (pos2(x, rect.center().y), if open { -1.0 } else { 1.0 });
                    let s = Stroke::new(1.6, DIM);
                    p.line_segment([c + vec2(-4.0, -2.0 * d), c + vec2(0.0, 2.0 * d)], s);
                    p.line_segment([c + vec2(0.0, 2.0 * d), c + vec2(4.0, -2.0 * d)], s);
                    clicked = resp.on_hover_text("Your boards, and what is on this one  (Ctrl+B)").clicked();
                });
            });
        if clicked {
            self.actions.push(Action::ToggleSpool);
        }
        if moved && self.frameless {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        self.overlays.push(area.response.rect);
        area.response.rect
    }

    /// The one field at rest, top middle. Open, it is the palette: `draw_palette`.
    fn draw_field(&mut self, ctx: &egui::Context, rect: Rect) {
        let mut clicked = false;
        let mut moved = false;
        let area = egui::Area::new(Id::unique("field")).order(egui::Order::Foreground).fixed_pos(rect.min).show(ctx, |ui| {
            // A click opens it. A drag moves a window that has no frame.
            let (r, resp) = ui.allocate_exact_size(rect.size(), Sense::click_and_drag());
            moved = resp.drag_started();
            let p = ui.painter();
            p.add(float_shadow().as_shape(r, 22.0));
            p.rect_filled(r, 22.0, DEEP);
            // An input is found by its outline.
            p.rect_stroke(r, 22.0, Stroke::new(1.5, if resp.hovered() { CHALK } else { LOOSE }), StrokeKind::Inside);
            let glass = pos2(r.min.x + 23.0, r.center().y - 1.0);
            p.circle_stroke(glass, 5.2, Stroke::new(1.6, DIM));
            p.line_segment([glass + vec2(3.9, 3.9), glass + vec2(7.4, 7.4)], Stroke::new(1.6, DIM));
            let key = p.layout_no_wrap("Ctrl+K".to_string(), FontId::new(11.5, strong()), DIM);
            let chip = Rect::from_min_size(pos2(r.max.x - 12.0 - key.size().x - 14.0, r.center().y - 11.0), vec2(key.size().x + 14.0, 22.0));
            let mut right = r.max.x - 16.0;
            if r.width() >= 300.0 {
                p.rect_stroke(chip, 7.0, Stroke::new(1.5, EDGE), StrokeKind::Inside);
                p.galley(pos2(chip.min.x + 7.0, chip.center().y - key.size().y / 2.0), key, DIM);
                right = chip.min.x - 10.0;
            }
            let words = if r.width() >= 440.0 { "Search, type an address, or run a command" } else { "Search or type an address" };
            let mut job = egui::text::LayoutJob::simple_singleline(words.to_string(), FontId::proportional(14.5), DIM);
            job.wrap = egui::text::TextWrapping::truncate_at_width((right - r.min.x - 42.0).max(10.0));
            let hint = p.layout_job(job);
            p.galley(pos2(r.min.x + 42.0, r.center().y - hint.size().y / 2.0), hint, DIM);
            clicked = resp.on_hover_text("Find a card, a board or a command, or open a page").clicked();
        });
        if clicked {
            self.actions.push(Action::Palette);
        }
        if moved && self.frameless {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        self.overlays.push(area.response.rect);
    }

    /// Zoom and settings, top right.
    fn draw_zoom(&mut self, ctx: &egui::Context) -> Rect {
        let mut out = Vec::new();
        let area = egui::Area::new(Id::unique("zoom"))
            .order(egui::Order::Foreground)
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(pos2(self.canvas.max.x - 16.0, self.canvas.min.y + 14.0))
            .show(ctx, |ui| {
                pill().inner_margin(egui::Margin { left: 8, right: 7, top: 7, bottom: 7 }).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        let zoom = ui
                            .add(egui::Button::new(RichText::new(format!("{:.0}%", self.zoom * 100.0)).color(DIM)).frame(false).min_size(vec2(46.0, 27.0)))
                            .on_hover_text("Click: fit the board (Ctrl+0)\nRight-click: 100% (Ctrl+1)");
                        if zoom.clicked() {
                            out.push(Action::Fit);
                        }
                        if zoom.secondary_clicked() {
                            out.push(Action::ZoomActual);
                        }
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
                            out.push(Action::Settings);
                        }
                        // A window with no frame carries its own buttons.
                        if self.frameless {
                            let (line, _) = ui.allocate_exact_size(vec2(9.0, 26.0), Sense::hover());
                            ui.painter().line_segment([line.center_top() + vec2(0.0, 4.0), line.center_bottom() - vec2(0.0, 4.0)], Stroke::new(1.5, EDGE));
                            let minimize = icon_button(ui, false, |p, r, c| {
                                let y = r.center().y + 4.5;
                                p.line_segment([pos2(r.center().x - 5.0, y), pos2(r.center().x + 5.0, y)], Stroke::new(1.6, c));
                            });
                            if minimize.on_hover_text("Minimize").clicked() {
                                out.push(Action::Minimize);
                            }
                            let maximized = self.maximized;
                            let maximize = icon_button(ui, false, |p, r, c| {
                                let square = Rect::from_center_size(r.center(), vec2(11.0, 11.0));
                                if maximized {
                                    // Two windows, one behind the other: back to the size it had.
                                    p.rect_stroke(square.translate(vec2(2.0, -2.0)).shrink(1.0), 2.0, Stroke::new(1.4, c), StrokeKind::Inside);
                                    p.rect_filled(square.translate(vec2(-1.0, 1.0)).shrink(1.0), 2.0, PANEL);
                                    p.rect_stroke(square.translate(vec2(-1.0, 1.0)).shrink(1.0), 2.0, Stroke::new(1.4, c), StrokeKind::Inside);
                                } else {
                                    p.rect_stroke(square, 1.5, Stroke::new(1.5, c), StrokeKind::Inside);
                                }
                            });
                            if maximize.on_hover_text(if maximized { "Back to its size" } else { "Fill the screen" }).clicked() {
                                out.push(Action::ToggleMaximize);
                            }
                            let close = icon_button(ui, false, |p, r, c| {
                                let (m, d) = (r.center(), 4.6);
                                p.line_segment([m + vec2(-d, -d), m + vec2(d, d)], Stroke::new(1.6, c));
                                p.line_segment([m + vec2(d, -d), m + vec2(-d, d)], Stroke::new(1.6, c));
                            });
                            if close.on_hover_text("Close Tangle  (Ctrl+Q)").clicked() {
                                out.push(Action::Quit);
                            }
                        }
                    });
                });
            });
        self.actions.extend(out);
        self.overlays.push(area.response.rect);
        area.response.rect
    }

    /// New page, new note and Arrange, bottom left.
    fn draw_dock(&mut self, ctx: &egui::Context) {
        let mut out = None;
        let area = egui::Area::new(Id::unique("dock"))
            .order(egui::Order::Foreground)
            .pivot(Align2::LEFT_BOTTOM)
            .fixed_pos(pos2(self.canvas.min.x + 16.0, self.canvas.max.y - 16.0))
            .show(ctx, |ui| {
                pill().inner_margin(egui::Margin::same(6)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if dock_button(ui, "Page", DockIcon::Plus, true).on_hover_text("Open a new page  (Ctrl+T)").clicked() {
                            out = Some(Action::NewPage);
                        }
                        if dock_button(ui, "Note", DockIcon::Plus, true).on_hover_text("Add a note  (N, or double-click the board)").clicked() {
                            out = Some(Action::NewNote(None));
                        }
                        if dock_button(ui, "Arrange", DockIcon::Tree, false).on_hover_text("Arrange the cards as a tree").clicked() {
                            out = Some(Action::Tidy);
                        }
                    });
                });
            });
        self.actions.extend(out);
        self.overlays.push(area.response.rect);
    }

    /// The list under the board's name: your boards, the cards on this one, and
    /// the board's own setting.
    fn draw_boards(&mut self, ctx: &egui::Context, at: Pos2) {
        let room = (self.canvas.max.y - at.y - 150.0).max(180.0);
        let mut branch_all = self.branch_all;
        let area = egui::Area::new(Id::unique("boards")).order(egui::Order::Foreground).fixed_pos(at).show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .inner_margin(egui::Margin { left: 10, right: 10, top: 12, bottom: 10 })
                .corner_radius(18.0)
                .show(ui, |ui| {
                    ui.set_width(272.0);
                    egui::ScrollArea::vertical().max_height(room).auto_shrink([false, true]).show(ui, |ui| {
                        self.board_list(ui);
                        ui.add_space(12.0);
                        self.card_list(ui);
                    });
                    ui.add_space(4.0);
                    ui.separator();
                    if switch_row(ui, "Links open as new cards", branch_all)
                        .on_hover_text("On this board, every link you click opens as a new card, tied to the page it was on.\nOff: a click follows the link in the same card, and Ctrl-click, middle-click or the menu open a new one.")
                        .clicked()
                    {
                        branch_all = !branch_all;
                    }
                });
        });
        if branch_all != self.branch_all {
            self.actions.push(Action::ToggleBranchAll);
        }
        self.overlays.push(area.response.rect);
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

    /// What there is to say about updates becomes a toast, and before that, once,
    /// that pages have no sandbox. Asked once a second,
    /// and first a second after a frame was drawn: opening a board can take up
    /// the frames after it, and a toast would run out its time unseen.
    pub(super) fn follow_updates(&mut self, ctx: &egui::Context, now: f64) {
        if self.restart_when_ready && matches!(update::status(), Status::Ready(_)) {
            self.restart_when_ready = false;
            self.actions.push(Action::RestartToUpdate);
        }

        let scene = Scene {
            focused: ctx.input(|i| i.focused),
            minimized: ctx.input(|i| i.viewport().minimized.unwrap_or(false)),
            dialog: self.modal_open(),
            reading: self.expanded.is_some(),
            flying: self.fly.is_some(),
        };
        if !scene.takes_a_note(self.note_asked, now) {
            return;
        }
        self.note_asked = Some(now);
        if !self.sandbox_told {
            self.sandbox_told = true;
            let help = Action::OpenUrl(sandbox::HELP.into());
            self.toast("This system keeps Tangle from sandboxing pages", Some(("What to do", help)));
            return;
        }
        if let Some(note) = update::note(store::now_secs()) {
            let (text, button) = update_toast(&note);
            self.toast(text, Some(button));
        }
    }

    pub(super) fn draw_toasts(&mut self, ctx: &egui::Context, now: f64) {
        /// How tall the button in a toast is.
        const OFFER: f32 = 26.0;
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
                                    if t.action.is_some() {
                                        // Or the words are centred on a row that has yet to grow, and sit too high.
                                        ui.set_min_height(OFFER);
                                    }
                                    ui.label(RichText::new(&t.text).color(CHALK));
                                    if t.action.is_none() {
                                        ui.add_space(4.0);
                                    }
                                    if let Some((label, action)) = &t.action {
                                        ui.add_space(6.0);
                                        let offer = egui::Button::new(RichText::new(label).color(NIGHT).font(FontId::new(13.5, display())))
                                            .fill(THREAD)
                                            .min_size(vec2(0.0, OFFER))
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

    fn palette_entries(&self, field: Field, query: &str) -> Vec<Entry> {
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
            if !frozen {
                cmd("Go to an address", "Ctrl+L", Action::Address(Some(id)));
            }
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
            if self.branch_all { "Open links in the same card" } else { "Open links as new cards" },
            "",
            Action::ToggleBranchAll,
        );
        cmd(if self.spool_open { "Hide boards and cards" } else { "Show boards and cards" }, "Ctrl+B", Action::ToggleSpool);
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
        if matches!(update::status(), Status::Ready(_)) {
            cmd("Restart to update", "", Action::RestartToUpdate);
        }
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
        // What to do with the words themselves: open them, search for them, or send this page there.
        let engine = ENGINES.iter().find(|e| e.0 == self.search).unwrap_or(&ENGINES[0]).1;
        let (label, detail, action) = typed_entry(field, q, engine);
        let typed = Entry { icon: EntryIcon::Web, label, detail, action, score: 0, group: 3 };
        if typed_first(field, address(q).is_some(), scored.first().map(|e| e.score)) {
            scored.insert(0, typed);
        } else {
            scored.push(typed);
        }
        scored
    }

    pub(super) fn draw_palette(&mut self, ctx: &egui::Context) {
        let Some(palette) = &self.palette else { return };
        let field = palette.field;
        let entries = self.palette_entries(field, &palette.query);
        let mut index = palette.index.min(entries.len().saturating_sub(1));
        let mut query = palette.query.clone();
        let mut focus = palette.focus;
        let mut select_all = palette.select_all;
        let hint = match field {
            Field::Anything => "Search cards, boards and commands, or type an address",
            Field::NewPage => "Open a new page: search or type an address",
            Field::Address(_) => "Search or type an address for this page",
        };
        // It opens where the field rests, as wide as the window lets it.
        let width = (self.canvas.width() - 32.0).clamp(240.0, 600.0);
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

        let area = egui::Modal::default_area(Id::unique("palette")).anchor(Align2::CENTER_TOP, vec2(0.0, 8.0));
        let modal = egui::Modal::new(Id::unique("palette"))
            .area(area)
            .backdrop_color(Color32::from_black_alpha(110))
            .frame(
                egui::Frame::popup(&ctx.global_style())
                    .inner_margin(egui::Margin::same(12))
                    .corner_radius(24.0)
                    .stroke(Stroke::new(1.5, THREAD))
                    .fill(PANEL),
            )
            .show(ctx, |ui| {
                ui.set_width(width);
                // The same line as the field at rest: the glass, then the words,
                // which start where the names in the rows below start.
                let resp = ui
                    .horizontal(|ui| {
                        ui.add_space(8.0);
                        let (glass, _) = ui.allocate_exact_size(vec2(20.0, 40.0), Sense::hover());
                        let c = glass.center() - vec2(1.0, 1.0);
                        ui.painter().circle_stroke(c, 5.2, Stroke::new(1.6, DIM));
                        ui.painter().line_segment([c + vec2(3.9, 3.9), c + vec2(7.4, 7.4)], Stroke::new(1.6, DIM));
                        ui.add(
                            egui::TextEdit::singleline(&mut query)
                                .hint_text(hint)
                                .font(FontId::proportional(16.0))
                                .frame(egui::Frame::NONE)
                                .desired_width(f32::INFINITY)
                                .margin(egui::Margin::symmetric(4, 10)),
                        )
                    })
                    .inner;
                if focus {
                    focus = false;
                    resp.request_focus();
                    // Opened on an address: all of it is selected, so typing replaces it.
                    if std::mem::take(&mut select_all) {
                        let mut state = egui::TextEdit::load_state(ui.ctx(), resp.id).unwrap_or_default();
                        let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(query.chars().count()));
                        state.cursor.set_char_range(Some(all));
                        state.store(ui.ctx(), resp.id);
                    }
                }
                if resp.changed() {
                    index = 0;
                }
                ui.add_space(4.0);
                ui.add(egui::Separator::default().spacing(8.0));
                ui.add_space(4.0);
                egui::ScrollArea::vertical().max_height(420.0).auto_shrink([false, true]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    if entries.is_empty() {
                        ui.horizontal(|ui| {
                            ui.add_space(10.0);
                            ui.label(RichText::new("Nothing matches").color(DIM));
                        });
                    }
                    let mut last_group = None;
                    for (i, e) in entries.iter().enumerate() {
                        if query.trim().is_empty() && last_group != Some(e.group) {
                            let title = ["ON THIS BOARD", "BOARDS", "COMMANDS", ""][e.group.min(3) as usize];
                            ui.add_space(if last_group.is_some() { 12.0 } else { 4.0 });
                            ui.horizontal(|ui| {
                                ui.add_space(10.0);
                                ui.label(RichText::new(title).size(11.0).color(DIM).strong());
                            });
                            ui.add_space(2.0);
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
            p.select_all = select_all;
        }
        if let Some(a) = run {
            self.palette = None;
            // "New page here" names a place for the page that opens next, and for nothing else.
            if !matches!(a, Action::OpenUrl(_)) {
                self.new_page_at = None;
            }
            self.actions.push(a);
        } else if close {
            self.palette = None;
            self.new_page_at = None;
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
        let mut updates = self.updates;
        let status = update::status();
        let mut run = None;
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

                ui.label("Updates");
                ui.vertical(|ui| {
                    ui.set_max_width(250.0);
                    if status != Status::ByHand {
                        ui.checkbox(&mut updates, "Keep Tangle up to date");
                    }
                    let (line, button) = update_line(&status, store::now_secs());
                    if !line.is_empty() {
                        ui.add(egui::Label::new(RichText::new(line).size(12.0).color(DIM)).wrap());
                    }
                    if let Some((label, action)) = button
                        && ui.button(label).clicked()
                    {
                        run = Some(action);
                    }
                });
                ui.end_row();

                if !sandbox::on() {
                    ui.label("Sandbox");
                    ui.vertical(|ui| {
                        ui.set_max_width(250.0);
                        let line = "Off, because this system does not allow it. A harmful page could do more damage.";
                        ui.add(egui::Label::new(RichText::new(line).size(12.0).color(DIM)).wrap());
                        if ui.button("What to do").clicked() {
                            run = Some(Action::OpenUrl(sandbox::HELP.into()));
                        }
                    });
                    ui.end_row();
                }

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
            ui.horizontal(|ui| {
                // The name, as in the logo, and which version this is.
                brand(ui, 16.0);
                ui.label(RichText::new(env!("CARGO_PKG_VERSION")).color(DIM).size(12.5));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Done").clicked() {
                        done = true;
                    }
                });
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
        if updates != self.updates {
            self.updates = updates;
            update::set_enabled(updates);
            changed = true;
        }
        if reset_sizes {
            self.text_sizes.clear();
            changed = true;
        }
        if changed {
            self.save_state();
        }
        if let Some(action) = run {
            self.actions.push(action);
            done = true;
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

/// What decides whether a note about updates would be seen, and be welcome, if
/// it showed now. A note counts as told once it has been asked for.
#[derive(Clone, Copy)]
struct Scene {
    focused: bool,
    minimized: bool,
    dialog: bool,
    /// A page fills the window.
    reading: bool,
    /// The camera is on its way somewhere, and so are the eyes.
    flying: bool,
}

impl Scene {
    /// `asked` is when a note was last asked for, None before a frame was drawn.
    fn takes_a_note(self, asked: Option<f64>, now: f64) -> bool {
        asked.is_some_and(|asked| now - asked >= 1.0)
            && self.focused
            && !(self.minimized || self.dialog || self.reading || self.flying)
    }
}

/// Where a version that Tangle can't install by itself is found.
fn latest_release() -> Action {
    Action::OpenUrl(format!("{}/latest", update::RELEASES))
}

/// What Settings says about updates, and the button that goes with it.
fn update_line(status: &Status, now: u64) -> (String, Option<(&'static str, Action)>) {
    let get_it = Some(("Get it", latest_release()));
    match status {
        Status::NotYet => ("Not checked yet.".into(), None),
        Status::Newest => ("You have the newest version.".into(), None),
        Status::Getting(version, percent) => (format!("Getting {version}, {percent}%"), None),
        Status::Ready(version) => {
            (format!("{version} is ready for the next time you open Tangle."), Some(("Restart now", Action::RestartToUpdate)))
        }
        Status::Held(version) => {
            (format!("{version} is here, and waits for another copy of Tangle that is being updated."), None)
        }
        Status::Stuck(version, Stuck::ReadOnly) => (format!("{version} is out, and this copy can't update itself."), get_it),
        Status::Stuck(version, Stuck::NotInApplications) => {
            (format!("{version} is out. Move Tangle to Applications to get updates."), get_it)
        }
        Status::GaveUp(version) => (format!("{version} could not be installed."), get_it),
        Status::Failed { last_ok: 0 } => ("Couldn't check. It hasn't worked yet.".into(), None),
        Status::Failed { last_ok } => {
            // A time in the future is a clock that was moved.
            let when = match now.saturating_sub(*last_ok) / (24 * 60 * 60) {
                0 => "earlier today".into(),
                1 => "yesterday".into(),
                days => format!("{days} days ago"),
            };
            (format!("Couldn't check. Last time it worked: {when}."), None)
        }
        Status::Off => (String::new(), None),
        Status::ByHand => ("This copy is updated by hand.".into(), Some(("Releases", latest_release()))),
    }
}

/// A note about updates as a toast: its words and its button.
fn update_toast(note: &Note) -> (String, (&'static str, Action)) {
    match note {
        Note::Updated(version) => {
            let notes = Action::OpenUrl(format!("{}/tag/v{version}", update::RELEASES));
            (format!("Updated to {version}"), ("What's new", notes))
        }
        Note::Restart(version) => (format!("Tangle {version} is ready"), ("Restart now", Action::RestartToUpdate)),
        // As Settings says it.
        Note::Stuck(version, why) => (update_line(&Status::Stuck(*version, *why), 0).0, ("Get it", latest_release())),
        Note::GaveUp(version) => (format!("{version} could not be installed"), ("Get it", latest_release())),
        Note::Stale => ("Tangle hasn't been able to look for updates for a month".into(), ("Get it", latest_release())),
    }
}

/// What the one field was opened for. It finds the same things either way:
/// this decides what Enter does with the words themselves.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Field {
    /// Ctrl+K: find a card, a board or a command. An address or a search opens as a new page.
    Anything,
    /// Ctrl+T, "+ Page", "New page here": a new page.
    NewPage,
    /// Ctrl+L, or a click on a card's address: this page goes somewhere else.
    Address(u64),
}

/// What the field offers to do with the typed words themselves: (label, detail, action).
fn typed_entry(field: Field, q: &str, engine: &str) -> (String, String, Action) {
    let q = q.trim();
    let is_address = address(q).is_some();
    let search = format!("Search {engine} for \u{201c}{q}\u{201d}");
    match field {
        Field::Address(id) => {
            (if is_address { format!("Go to {q}") } else { search }, "This page".into(), Action::Navigate(id, q.to_string()))
        }
        Field::Anything | Field::NewPage => {
            (if is_address { format!("Open {q}") } else { search }, "New page".into(), Action::OpenUrl(q.to_string()))
        }
    }
}

/// Whether that offer comes before the cards, boards and commands that match.
/// `best` is the score of the best of those.
fn typed_first(field: Field, looks_like_address: bool, best: Option<i32>) -> bool {
    // Letters-in-order matches are weak: below a real word match, the web comes first.
    field != Field::Anything || looks_like_address || best.is_none_or(|score| score < 100)
}

/// The field at rest: in the middle of the window's top when there is room
/// between what sits at its sides (`left` and `right` are where the free room
/// starts and ends), squeezed between them when there is less, and gone when
/// there is next to none.
fn field_rect(canvas: Rect, left: f32, right: f32) -> Option<Rect> {
    const WIDTH: f32 = 520.0;
    const HEIGHT: f32 = 44.0;
    let top = canvas.min.y + 14.0;
    let middle = canvas.center().x;
    let (x0, x1) = if middle - WIDTH / 2.0 >= left && middle + WIDTH / 2.0 <= right {
        (middle - WIDTH / 2.0, middle + WIDTH / 2.0)
    } else {
        let room = right - left;
        if room < 200.0 {
            return None;
        }
        let half = room.min(WIDTH) / 2.0;
        ((left + right) / 2.0 - half, (left + right) / 2.0 + half)
    };
    Some(Rect::from_min_max(pos2(x0, top), pos2(x1, top + HEIGHT)))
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
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, 12.0, ROW);
    } else if resp.hovered() {
        p.rect_filled(rect, 12.0, HOVER);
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

/// A setting that is on or off: its name, and a switch at the right. On, the
/// switch is Thread.
fn switch_row(ui: &mut egui::Ui, label: &str, on: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, 9.0, HOVER);
    }
    let text = p.layout_no_wrap(label.to_string(), FontId::proportional(13.5), if on { CHALK } else { SOFT });
    p.galley(pos2(rect.min.x + 8.0, rect.center().y - text.size().y / 2.0), text, CHALK);
    let track = Rect::from_center_size(pos2(rect.max.x - 8.0 - 17.0, rect.center().y), vec2(34.0, 20.0));
    if on {
        p.rect_filled(track, 10.0, THREAD);
        p.circle_filled(pos2(track.max.x - 10.0, track.center().y), 6.5, NIGHT);
    } else {
        p.rect_filled(track, 10.0, DEEP);
        p.rect_stroke(track, 10.0, Stroke::new(1.5, LOOSE), StrokeKind::Inside);
        p.circle_filled(pos2(track.min.x + 10.0, track.center().y), 5.5, DIM);
    }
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

/// The frame of a piece that floats over the board.
fn pill() -> egui::Frame {
    egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.5, EDGE)).corner_radius(22.0).shadow(float_shadow())
}

fn float_shadow() -> egui::epaint::Shadow {
    egui::epaint::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(100) }
}

enum DockIcon {
    Plus,
    Tree,
}

/// A button in the dock: an icon and a word. `filled` ones are what the dock is for.
fn dock_button(ui: &mut egui::Ui, label: &str, icon: DockIcon, filled: bool) -> egui::Response {
    let font = FontId::proportional(13.5);
    let width = ui.painter().layout_no_wrap(label.to_string(), font.clone(), CHALK).size().x;
    let (rect, resp) = ui.allocate_exact_size(vec2(13.0 + 13.0 + 7.0 + width + 14.0, 32.0), Sense::click());
    let p = ui.painter();
    let ink = if filled || resp.hovered() { CHALK } else { DIM };
    if filled || resp.hovered() {
        p.rect_filled(rect, 16.0, if resp.hovered() { EDGE } else { ROW });
    }
    let c = pos2(rect.min.x + 13.0 + 6.5, rect.center().y);
    let s = Stroke::new(1.6, ink);
    match icon {
        DockIcon::Plus => {
            p.line_segment([c - vec2(4.5, 0.0), c + vec2(4.5, 0.0)], s);
            p.line_segment([c - vec2(0.0, 4.5), c + vec2(0.0, 4.5)], s);
        }
        // One card that leads to two.
        DockIcon::Tree => {
            let card = |at: Pos2| Rect::from_center_size(at, vec2(4.6, 4.6));
            let (from, up, down) = (c - vec2(4.6, 0.0), c + vec2(4.6, -4.2), c + vec2(4.6, 4.2));
            for at in [from, up, down] {
                p.rect_stroke(card(at), 1.2, Stroke::new(1.4, ink), StrokeKind::Middle);
            }
            p.line_segment([from + vec2(2.3, 0.0), c], Stroke::new(1.2, ink));
            p.line_segment([pos2(c.x, up.y), pos2(c.x, down.y)], Stroke::new(1.2, ink));
            p.line_segment([pos2(c.x, up.y), up - vec2(2.3, 0.0)], Stroke::new(1.2, ink));
            p.line_segment([pos2(c.x, down.y), down - vec2(2.3, 0.0)], Stroke::new(1.2, ink));
        }
    }
    let text = p.layout_no_wrap(label.to_string(), font, ink);
    p.galley(pos2(rect.min.x + 33.0, rect.center().y - text.size().y / 2.0), text, ink);
    resp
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::manifest::Version;

    #[test]
    fn ctrl_k_opens_an_address_as_a_new_page() {
        let (label, detail, action) = typed_entry(Field::Anything, "example.com", "DuckDuckGo");
        assert_eq!((label.as_str(), detail.as_str()), ("Open example.com", "New page"));
        assert_eq!(action, Action::OpenUrl("example.com".into()));
    }

    #[test]
    fn words_that_are_no_address_are_a_search() {
        let (label, detail, action) = typed_entry(Field::NewPage, "graph theory", "DuckDuckGo");
        assert_eq!(label, "Search DuckDuckGo for \u{201c}graph theory\u{201d}");
        assert_eq!(detail, "New page");
        assert_eq!(action, Action::OpenUrl("graph theory".into()));
    }

    #[test]
    fn from_a_card_address_the_words_send_that_page_somewhere() {
        let (label, detail, action) = typed_entry(Field::Address(7), "example.com", "DuckDuckGo");
        assert_eq!((label.as_str(), detail.as_str()), ("Go to example.com", "This page"));
        assert_eq!(action, Action::Navigate(7, "example.com".into()));
        let (label, _, action) = typed_entry(Field::Address(7), "seven bridges", "Kagi");
        assert_eq!(label, "Search Kagi for \u{201c}seven bridges\u{201d}");
        assert_eq!(action, Action::Navigate(7, "seven bridges".into()));
    }

    #[test]
    fn ctrl_k_puts_a_card_that_matches_well_before_the_web() {
        assert!(!typed_first(Field::Anything, false, Some(160)));
        // A weak match, or none, and the web comes first.
        assert!(typed_first(Field::Anything, false, Some(40)));
        assert!(typed_first(Field::Anything, false, None));
        // An address is an address, whatever else matches.
        assert!(typed_first(Field::Anything, true, Some(160)));
    }

    #[test]
    fn a_new_page_and_a_card_address_always_offer_the_words_first() {
        for field in [Field::NewPage, Field::Address(3)] {
            assert!(typed_first(field, false, Some(160)));
            assert!(typed_first(field, false, None));
        }
    }

    fn window(width: f32) -> Rect {
        Rect::from_min_size(Pos2::ZERO, vec2(width, 900.0))
    }

    #[test]
    fn the_field_rests_in_the_middle_of_a_wide_window() {
        let r = field_rect(window(1440.0), 300.0, 1320.0).expect("plenty of room");
        assert_eq!(r.width(), 520.0);
        assert_eq!(r.center().x, 720.0);
        assert_eq!(r.min.y, 14.0);
    }

    #[test]
    fn in_a_narrower_window_it_takes_the_room_between_its_neighbours() {
        let r = field_rect(window(900.0), 300.0, 780.0).expect("still room");
        assert!(r.min.x >= 300.0 && r.max.x <= 780.0, "{r:?}");
        assert!(r.width() >= 200.0 && r.width() <= 520.0);
    }

    #[test]
    fn with_next_to_no_room_it_steps_aside() {
        assert!(field_rect(window(520.0), 300.0, 400.0).is_none());
    }

    const DAY: u64 = 24 * 60 * 60;
    const NOW: u64 = 1_800_000_000;
    const NEWER: Version = Version(2, 2, 0);
    const CLEAR: Scene = Scene { focused: true, minimized: false, dialog: false, reading: false, flying: false };

    fn latest() -> Action {
        Action::OpenUrl("https://github.com/lasagnapizza/tangle/releases/latest".into())
    }

    #[test]
    fn what_settings_says_about_updates() {
        let failed = Status::Failed { last_ok: NOW - 3 * DAY };
        let get_it = Some(("Get it", latest()));
        let rows = [
            (Status::NotYet, "Not checked yet.", None),
            (Status::Newest, "You have the newest version.", None),
            (Status::Getting(NEWER, 40), "Getting 2.2.0, 40%", None),
            (Status::Ready(NEWER), "2.2.0 is ready for the next time you open Tangle.", Some(("Restart now", Action::RestartToUpdate))),
            (Status::Held(NEWER), "2.2.0 is here, and waits for another copy of Tangle that is being updated.", None),
            (Status::Stuck(NEWER, Stuck::ReadOnly), "2.2.0 is out, and this copy can't update itself.", get_it.clone()),
            (Status::Stuck(NEWER, Stuck::NotInApplications), "2.2.0 is out. Move Tangle to Applications to get updates.", get_it.clone()),
            (Status::GaveUp(NEWER), "2.2.0 could not be installed.", get_it),
            (failed, "Couldn't check. Last time it worked: 3 days ago.", None),
            (Status::Off, "", None),
            (Status::ByHand, "This copy is updated by hand.", Some(("Releases", latest()))),
        ];
        for (status, line, button) in rows {
            assert_eq!(update_line(&status, NOW), (line.to_string(), button), "{status:?}");
        }
    }

    #[test]
    fn when_a_check_last_worked() {
        let line = |last_ok| update_line(&Status::Failed { last_ok }, NOW).0;
        for (last_ok, when) in [
            (NOW, "earlier today"),
            (NOW - DAY + 1, "earlier today"),
            // The clock was moved.
            (NOW + 5 * DAY, "earlier today"),
            (NOW - DAY, "yesterday"),
            (NOW - 2 * DAY + 1, "yesterday"),
            (NOW - 2 * DAY, "2 days ago"),
            (NOW - 40 * DAY, "40 days ago"),
        ] {
            assert_eq!(line(last_ok), format!("Couldn't check. Last time it worked: {when}."));
        }
        assert_eq!(line(0), "Couldn't check. It hasn't worked yet.");
    }

    #[test]
    fn what_a_note_about_updates_says() {
        let notes = Action::OpenUrl("https://github.com/lasagnapizza/tangle/releases/tag/v2.2.0".into());
        let rows = [
            (Note::Updated(NEWER), "Updated to 2.2.0", ("What's new", notes)),
            (Note::Restart(NEWER), "Tangle 2.2.0 is ready", ("Restart now", Action::RestartToUpdate)),
            (Note::Stuck(NEWER, Stuck::ReadOnly), "2.2.0 is out, and this copy can't update itself.", ("Get it", latest())),
            (
                Note::Stuck(NEWER, Stuck::NotInApplications),
                "2.2.0 is out. Move Tangle to Applications to get updates.",
                ("Get it", latest()),
            ),
            (Note::GaveUp(NEWER), "2.2.0 could not be installed", ("Get it", latest())),
            (Note::Stale, "Tangle hasn't been able to look for updates for a month", ("Get it", latest())),
        ];
        for (note, text, button) in rows {
            assert_eq!(update_toast(&note), (text.to_string(), button), "{note:?}");
        }
    }

    #[test]
    fn a_note_is_asked_for_once_a_second() {
        // Not before a frame was drawn, which counts as having asked.
        assert!(!CLEAR.takes_a_note(None, 50.0));
        assert!(!CLEAR.takes_a_note(Some(50.0), 50.9));
        assert!(CLEAR.takes_a_note(Some(50.0), 51.0));
    }

    #[test]
    fn a_note_waits_until_it_would_be_seen() {
        assert!(CLEAR.takes_a_note(Some(0.0), 50.0));
        for hidden in [
            Scene { focused: false, ..CLEAR },
            Scene { minimized: true, ..CLEAR },
            Scene { dialog: true, ..CLEAR },
            Scene { reading: true, ..CLEAR },
            Scene { flying: true, ..CLEAR },
        ] {
            assert!(!hidden.takes_a_note(Some(0.0), 50.0));
        }
    }
}
