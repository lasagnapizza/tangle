//! The app: boards of pages and notes on a zoomable canvas.
//!
//! `mod.rs` holds the state and the frame loop. The rest is split by concern:
//! camera (coordinates), graph (cards, links, selection, history, boards),
//! pages (live browsers), input (mouse and keyboard routing), draw (the
//! canvas), chrome (what floats over the board: its name, the one field, the
//! dock, menus, toasts) and layout (outline and tidy).

mod camera;
mod chrome;
mod draw;
mod follow;
mod freeze;
mod graph;
mod input;
mod layout;
mod pages;
mod theme;

use crate::browser::Shared;
use crate::sandbox;
use chrome::Field;
use crate::store::{self, BoardInfo, Kind, SavedNode};
use crate::update;
use cef::*;
use egui::{Color32, CursorIcon, Event, Id, Key, Pos2, Rect, Sense, TextureHandle, Vec2, pos2, vec2};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use theme::*;

/// Page header height in world units (one world unit is one CSS pixel of a page).
const HEADER: f32 = 34.0;
/// The header of a page that fills the window: it is the only bar there is.
const READING_HEADER: f32 = 46.0;
const DEFAULT_SIZE: Vec2 = vec2(1024.0, 720.0);
const MIN_SIZE: Vec2 = vec2(360.0, 240.0);
const NOTE_SIZE: Vec2 = vec2(360.0, 230.0);
const NOTE_MIN: Vec2 = vec2(180.0, 90.0);
/// Note text size in world units.
const NOTE_FONT: f32 = 17.0;

/// Most browsers kept alive at once (Settings, or TANGLE_MAX_LIVE). The rest show their last frame.
static LIVE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(6);

fn max_live() -> usize {
    LIVE.load(std::sync::atomic::Ordering::Relaxed).max(1)
}

/// Search engines the field can use: (key, name, address before the query).
const ENGINES: [(&str, &str, &str); 6] = [
    ("duckduckgo", "DuckDuckGo", "https://duckduckgo.com/?q="),
    ("google", "Google", "https://www.google.com/search?q="),
    ("bing", "Bing", "https://www.bing.com/search?q="),
    ("brave", "Brave Search", "https://search.brave.com/search?q="),
    ("kagi", "Kagi", "https://kagi.com/search?q="),
    ("startpage", "Startpage", "https://www.startpage.com/do/search?q="),
];

static SEARCH: std::sync::RwLock<&'static str> = std::sync::RwLock::new("https://duckduckgo.com/?q=");

fn set_search_engine(key: &str) {
    let prefix = ENGINES.iter().find(|e| e.0 == key).unwrap_or(&ENGINES[0]).2;
    *SEARCH.write().unwrap_or_else(|e| e.into_inner()) = prefix;
}

/// Text sizes a page can have, in percent.
const TEXT_SIZES: [u16; 13] = [50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300];
/// A card narrower than this on screen does not need a live page.
const MIN_LIVE_WIDTH: f32 = 140.0;
const START_URL: &str = "https://en.wikipedia.org/wiki/Graph_theory";

struct Node {
    id: u64,
    kind: Kind,
    /// World position of the card's top-left corner.
    pos: Pos2,
    /// Page viewport in CSS pixels (its size in world units), or the note's size.
    size: Vec2,
    url: String,
    title: String,
    /// A note's text.
    text: String,
    /// A note's color, an index into NOTE_COLORS.
    color: u8,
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
    /// The favicon address last asked for, so it is fetched once.
    favicon_url: Option<String>,
    find: Option<(i32, i32)>,
    /// Where the page is scrolled to (CSS pixels), kept while it sleeps.
    scroll: (f32, f32),
    /// The address of the link under the pointer.
    status: String,
    /// How far the card has grown into reading mode: 0 on the board, 1 filling the window.
    grow: f32,
    /// The card's rect in reading mode (world), kept while it grows and shrinks.
    big: Rect,
    /// Kept as a picture: no browser, no input, never reloads.
    frozen: bool,
    /// Asked to freeze and waiting for a sharp frame.
    freezing: Option<Freezing>,
}

/// A page drawn again, or loaded again, before it freezes.
#[derive(Clone, Copy)]
struct Freezing {
    /// The scale it is drawn at.
    want: f32,
    /// Not before then: a page that has just loaded again is still scrolling back into place.
    settle: f64,
    /// By then it keeps whatever it shows.
    give_up: f64,
}

impl Node {
    fn new(id: u64, kind: Kind, pos: Pos2, size: Vec2) -> Self {
        Self {
            id,
            kind,
            pos,
            size,
            url: String::new(),
            title: String::new(),
            text: String::new(),
            color: 0,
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
            favicon_url: None,
            find: None,
            scroll: (0.0, 0.0),
            status: String::new(),
            grow: 0.0,
            big: Rect::NOTHING,
            frozen: false,
            freezing: None,
        }
    }

    fn from_saved(s: &SavedNode) -> Self {
        let mut n = Node::new(s.id, s.kind, pos2(s.pos[0], s.pos[1]), vec2(s.size[0], s.size[1]));
        n.url = s.url.clone();
        n.title = s.title.clone();
        n.text = s.text.clone();
        n.color = s.color;
        n.scroll = (s.scroll[0], s.scroll[1]);
        n.frozen = s.frozen && s.kind == Kind::Page;
        n
    }

    fn saved(&self) -> SavedNode {
        SavedNode {
            id: self.id,
            kind: self.kind,
            url: self.url.clone(),
            title: self.title.clone(),
            text: self.text.clone(),
            color: self.color,
            pos: [self.pos.x, self.pos.y],
            size: [self.size.x, self.size.y],
            scroll: [self.scroll.0, self.scroll.1],
            frozen: self.frozen,
        }
    }

    fn is_page(&self) -> bool {
        self.kind == Kind::Page
    }

    fn header(&self) -> f32 {
        if self.is_page() { HEADER } else { 0.0 }
    }

    /// The card where it sits on the board, header included.
    fn rest(&self) -> Rect {
        Rect::from_min_size(self.pos, self.size + vec2(0.0, self.header()))
    }

    /// The card as it is shown: its place on the board, or on its way to filling the window.
    fn full(&self) -> Rect {
        if self.grow <= 0.0 {
            return self.rest();
        }
        let t = self.grow * self.grow * (3.0 - 2.0 * self.grow);
        let (a, b) = (self.rest(), self.big);
        Rect::from_min_max(a.min.lerp(b.min, t), a.max.lerp(b.max, t))
    }

    /// The header as it is shown: taller as the page grows into reading mode.
    fn header_now(&self) -> f32 {
        if !self.is_page() {
            return 0.0;
        }
        let t = self.grow * self.grow * (3.0 - 2.0 * self.grow);
        HEADER + (READING_HEADER - HEADER) * t.clamp(0.0, 1.0)
    }

    fn content(&self) -> Rect {
        let f = self.full();
        Rect::from_min_max(f.min + vec2(0.0, self.header_now()), f.max)
    }

    /// The size the page is laid out at: the one its card is on its way to, so
    /// that growing and shrinking lay it out once and not at every step.
    fn page_size(&self, reading: bool) -> Vec2 {
        if reading { self.big.size() - vec2(0.0, READING_HEADER) } else { self.size }
    }

    fn browser(&self) -> Option<cef::Browser> {
        self.page.as_ref().and_then(|p| p.try_borrow().ok()?.browser.clone())
    }

    fn host(&self) -> Option<BrowserHost> {
        self.browser().and_then(|b| b.host())
    }

    fn label(&self) -> String {
        match self.kind {
            Kind::Page if !self.title.is_empty() => self.title.clone(),
            Kind::Page => self.url.clone(),
            Kind::Note => self
                .text
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .map(|l| l.trim_start_matches('#').trim().to_string())
                .unwrap_or_else(|| "Empty note".into()),
        }
    }

    fn site(&self) -> String {
        site_of(&self.url)
    }

    fn note_color(&self) -> Color32 {
        NOTE_COLORS[self.color as usize % NOTE_COLORS.len()].1
    }
}

/// The host of a URL without "www.", e.g. "en.wikipedia.org".
fn site_of(url: &str) -> String {
    url.split("://")
        .nth(1)
        .unwrap_or(url)
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .trim_start_matches("www.")
        .to_string()
}

enum MenuKind {
    /// Right-click inside a page; `link` is empty when not on a link.
    Page { node: u64, link: String },
    /// Right-click on a card's header or a note.
    Node(u64),
    Edge(u64, u64),
    /// Right-click on empty canvas, at this world position.
    Canvas(Pos2),
}

struct Menu {
    kind: MenuKind,
    pos: Pos2,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Btn {
    Back,
    Forward,
    Reload,
    Freeze,
    Expand,
    Shrink,
    Close,
    /// The mark in a reading-mode header: back to the board.
    Board,
}

/// What is under the pointer. Only `Content` of a page (or of the note being
/// edited) belongs to someone else.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    Header,
    Content,
    Grip,
    Port,
    Button(Btn),
    /// The address in the header of a page in use.
    Address,
}

/// What a held mouse button is doing on the canvas.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Drag {
    None,
    Pan { moved: bool },
    Marquee(Pos2),
    Move { id: u64, moved: bool },
    Resize { id: u64, moved: bool },
    Link(u64),
    Button(u64, Btn),
    Minimap,
    /// Pressed on a card's address: a click edits it, a drag moves the card.
    Address { id: u64, from: Pos2 },
}

/// Something the user asked for, from a shortcut, the palette, a menu or a toast.
#[derive(Clone, Debug, PartialEq)]
enum Action {
    Quit,
    /// Quit, switch to the version that is ready, and open again.
    RestartToUpdate,
    /// The window's own buttons, for a window with no frame to carry them.
    Minimize,
    ToggleMaximize,
    Fit,
    ZoomIn,
    ZoomOut,
    ZoomActual,
    NewPage,
    /// Open the field on a page's address: this page, or (None) the active one.
    Address(Option<u64>),
    NewNote(Option<Pos2>),
    NewPageAt(Pos2),
    Palette,
    /// Open or close the list of boards and cards under the board's name.
    ToggleSpool,
    ToggleMinimap,
    ToggleBranchAll,
    Tidy,
    Undo,
    Redo,
    SelectAll,
    DeleteSelection,
    CloseActive,
    Find,
    CopyMarkdown,
    SwitchBoard(u64),
    NewBoard,
    RenameBoard(u64),
    DeleteBoard(u64),
    FlyTo(u64),
    OpenExternal(u64),
    CopyUrl(u64),
    Reload(u64),
    Back(u64),
    Forward(u64),
    EditNote(u64),
    SetColor(u64, u8),
    CloseNode(u64),
    RemoveEdge(u64, u64),
    Branch(u64, String),
    OpenUrl(String),
    /// Send a page somewhere else: an address, or words to search for.
    Navigate(u64, String),
    ShowFile(PathBuf),
    /// A card on another board: switch there and fly to it.
    OpenCard(u64, u64),
    /// Tab and Shift+Tab: the next (true) or previous card in outline order.
    Step(bool),
    /// Text size for the page's site: -1 smaller, 1 larger, 0 back to 100%.
    TextSize(u64, i8),
    Settings,
    WelcomeBoard,
    /// Reading mode on or off: this page, or (None) the active one.
    Expand(Option<u64>),
    /// Go to a card the way a link goes: the camera follows and the page takes the keyboard.
    Follow(u64),
    /// Bring a card the pointer just clicked into full view.
    Reveal(u64),
    /// Files dropped on the canvas, at this world position.
    OpenFiles(Vec<PathBuf>, Pos2),
    /// Keep a page as a picture (true), or let it load again (false).
    Freeze(u64, bool),
}

/// The cards and links of a board, for undo.
#[derive(Clone)]
struct Snapshot {
    nodes: Vec<SavedNode>,
    edges: Vec<(u64, u64)>,
    /// The pictures of frozen pages, which nothing else keeps once they thaw.
    pictures: Vec<Picture>,
}

/// What a frozen page shows, and the scroll it loads again at.
#[derive(Clone)]
struct Picture {
    id: u64,
    image: Arc<egui::ColorImage>,
    scroll: (f32, f32),
}

impl PartialEq for Snapshot {
    fn eq(&self, other: &Self) -> bool {
        // A frozen page's picture never changes: the same picture is the same allocation.
        let same = |a: &Picture, b: &Picture| a.id == b.id && Arc::ptr_eq(&a.image, &b.image);
        self.nodes == other.nodes
            && self.edges == other.edges
            && self.pictures.len() == other.pictures.len()
            && self.pictures.iter().zip(&other.pictures).all(|(a, b)| same(a, b))
    }
}

struct Toast {
    text: String,
    action: Option<(String, Action)>,
    born: f64,
}

/// The one field, open: it finds cards, boards and commands, and takes addresses and searches.
struct Palette {
    /// What it was opened for, which decides what Enter does with the words themselves.
    field: Field,
    query: String,
    index: usize,
    focus: bool,
    /// Opened on an address: all of it starts selected, so typing replaces it.
    select_all: bool,
    /// Cards on the other boards: (board, board name, card).
    others: Vec<(u64, String, SavedNode)>,
}

struct FindBar {
    node: u64,
    text: String,
    sent: String,
    focus: bool,
}

/// Cards gliding to new places after "Arrange as tree".
struct LayoutAnim {
    start: f64,
    moves: Vec<(u64, Pos2, Pos2)>,
}

/// How far the first frame of this launch has come.
#[derive(Clone, Copy, PartialEq, Debug)]
enum FirstDraw {
    Waiting,
    /// This frame is being put together. It is drawn after `ui` returns, where a
    /// crash would still be one before the first frame.
    Drawing(u64),
    Over,
}

impl FirstDraw {
    /// Asked at the start of every `ui`, with the number of its frame, since egui
    /// can run `ui` twice before it draws. True once, when a later frame begins.
    fn just_drawn(&mut self, frame: u64) -> bool {
        match *self {
            FirstDraw::Waiting => *self = FirstDraw::Drawing(frame),
            FirstDraw::Drawing(first) if frame > first => {
                *self = FirstDraw::Over;
                return true;
            }
            _ => {}
        }
        false
    }
}

pub struct Tangle {
    board: u64,
    board_name: String,
    boards: Vec<BoardInfo>,
    nodes: Vec<Node>,
    edges: Vec<(u64, u64)>,
    next_id: u64,
    pan: Vec2,
    zoom: f32,
    fly: Option<camera::Flight>,
    last_zoom_change: f64,
    /// The card that has the keyboard: a page, or the note being edited.
    focused: Option<u64>,
    selected: Vec<u64>,
    selected_edge: Option<(u64, u64)>,
    editing: Option<u64>,
    edit_mark: usize,
    branch_all: bool,
    /// Where "New page here" puts the next page (world).
    new_page_at: Option<Pos2>,
    /// The board asked to be fitted to the window when it opens.
    fit_on_open: bool,
    /// Frames the note editor keeps asking for the keyboard: the click that
    /// opened it is still finishing, and egui would count it against the field.
    edit_focus: u8,
    /// Runs when the mouse button comes up: a double-click that opens the note
    /// editor must finish first, or egui hands the click to the canvas and the
    /// new text field loses the keyboard.
    on_release: Option<Action>,
    /// The minimap's world area, held still while it is dragged.
    minimap_bounds: Option<Rect>,
    actions: Vec<Action>,
    canvas: Rect,
    /// Floating UI drawn last frame (the board's name, the field, the dock,
    /// menus, toasts): the canvas ignores the pointer there.
    overlays: Vec<Rect>,
    menu: Option<Menu>,
    drag: Drag,
    /// Last press on a card's header or a note: (time, card), for double-click.
    last_header_press: (f64, u64),
    /// Last press on empty canvas: (time, position), for double-click.
    last_canvas_press: (f64, Pos2),
    /// Page that holds the mouse while a button is down over it.
    capture: Option<u64>,
    buttons: u32,
    hover_page: Option<u64>,
    /// Card the outline under the board's name is pointing at.
    outline_hover: Option<u64>,
    pointer: Pos2,
    last_press: (f64, Pos2, u8, i32),
    keys: Vec<Event>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// Last frames of cards that were closed, so undo brings their picture back.
    graveyard: HashMap<u64, Arc<egui::ColorImage>>,
    /// Scroll positions of closed pages, for the same reason.
    graveyard_scroll: HashMap<u64, (f32, f32)>,
    /// Search engine key, live page budget, whether to update and text sizes, as
    /// in state.json.
    search: String,
    live_pages: usize,
    updates: bool,
    text_sizes: std::collections::BTreeMap<String, u16>,
    settings_open: bool,
    /// Files are being dragged over the window.
    files_hovering: bool,
    /// Pages that left the board because their link was a file: they stay
    /// open until the download ends, since closing them would cancel it.
    downloading: Vec<Shared>,
    /// The page in reading mode, filling the window.
    expanded: Option<u64>,
    /// The page read before it, still filling the window while the camera goes to the next.
    leaving: Option<u64>,
    /// The camera from before reading mode, to go back to.
    before_expand: Option<(Vec2, f32)>,
    /// When a page last took the keyboard or changed mode, for the hint.
    hint_since: f64,
    favicons: HashMap<String, Option<TextureHandle>>,
    toasts: Vec<Toast>,
    /// Whether this launch has drawn a frame. Unlike `first_frame`, which is per board.
    first_draw: FirstDraw,
    /// When a note about updates was last asked for. None until a frame was drawn.
    note_asked: Option<f64>,
    /// Whether there is nothing (more) to say about the sandbox being off.
    sandbox_told: bool,
    /// For testing: restart as soon as an update is ready.
    restart_when_ready: bool,
    palette: Option<Palette>,
    find: Option<FindBar>,
    layout_anim: Option<LayoutAnim>,
    renaming: Option<(u64, String, bool)>,
    confirm_delete: Option<u64>,
    /// The list of boards and cards under the board's name is open.
    spool_open: bool,
    /// The window has no frame, so the app moves and resizes it.
    frameless: bool,
    /// The window fills the screen.
    maximized: bool,
    show_minimap: bool,
    title_sent: String,
    dirty: bool,
    last_save: f64,
    last_thumbs: f64,
    ppp: f32,
    first_frame: bool,
    now: f64,
    ctx: egui::Context,
}

impl Tangle {
    pub fn new(cc: &eframe::CreationContext) -> Self {
        let ctx = cc.egui_ctx.clone();
        setup_style(&ctx);
        let state = store::load_state();

        let mut app = Self {
            board: 0,
            board_name: String::new(),
            boards: Vec::new(),
            nodes: Vec::new(),
            edges: Vec::new(),
            next_id: 1,
            pan: vec2(80.0, 60.0),
            zoom: 0.75,
            fly: None,
            last_zoom_change: 0.0,
            focused: None,
            selected: Vec::new(),
            selected_edge: None,
            editing: None,
            edit_mark: 0,
            branch_all: false,
            new_page_at: None,
            fit_on_open: false,
            edit_focus: 0,
            on_release: None,
            minimap_bounds: None,
            actions: Vec::new(),
            canvas: Rect::NOTHING,
            overlays: Vec::new(),
            menu: None,
            drag: Drag::None,
            last_header_press: (0.0, 0),
            last_canvas_press: (-1.0, Pos2::ZERO),
            capture: None,
            buttons: 0,
            hover_page: None,
            outline_hover: None,
            pointer: Pos2::ZERO,
            last_press: (0.0, Pos2::ZERO, 0, 0),
            keys: Vec::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            graveyard: HashMap::new(),
            graveyard_scroll: HashMap::new(),
            search: state.search.clone(),
            live_pages: state.live_pages,
            updates: state.updates,
            text_sizes: state.text_sizes.clone(),
            settings_open: false,
            files_hovering: false,
            downloading: Vec::new(),
            expanded: None,
            leaving: None,
            before_expand: None,
            hint_since: 0.0,
            favicons: HashMap::new(),
            toasts: Vec::new(),
            first_draw: FirstDraw::Waiting,
            note_asked: None,
            sandbox_told: sandbox::on(),
            restart_when_ready: restarts_when_ready(
                std::env::var("TANGLE_UPDATE_URL").ok().as_deref(),
                std::env::var("TANGLE_UPDATE_RESTART").ok().as_deref(),
            ),
            palette: None,
            find: None,
            layout_anim: None,
            renaming: None,
            confirm_delete: None,
            spool_open: false,
            frameless: frameless(),
            maximized: false,
            show_minimap: state.minimap,
            title_sent: String::new(),
            dirty: false,
            last_save: 0.0,
            last_thumbs: 0.0,
            ppp: ctx.pixels_per_point(),
            first_frame: true,
            now: 0.0,
            ctx,
        };

        set_search_engine(&app.search);
        let env_live = std::env::var("TANGLE_MAX_LIVE").ok().and_then(|v| v.parse::<usize>().ok());
        LIVE.store(env_live.unwrap_or(app.live_pages).clamp(1, 32), std::sync::atomic::Ordering::Relaxed);

        app.boards = store::list_boards();
        if app.boards.is_empty() {
            // Not always the first: there can be boards that can't be read.
            graph::write_welcome_board(store::new_board_id());
            app.boards = store::list_boards();
        }
        let id = if app.boards.iter().any(|b| b.id == state.board) {
            state.board
        } else {
            app.boards.iter().map(|b| b.id).min().unwrap_or_else(store::new_board_id)
        };
        app.load_board(id);
        update::start(app.ctx.clone(), app.updates);
        app
    }

    fn save_state(&self) {
        store::save_state(&store::AppState {
            board: self.board,
            minimap: self.show_minimap,
            search: self.search.clone(),
            live_pages: self.live_pages,
            updates: self.updates,
            text_sizes: self.text_sizes.clone(),
        });
    }

    fn toast(&mut self, text: impl Into<String>, action: Option<(&str, Action)>) {
        let text = text.into();
        self.toasts.retain(|t| t.text != text);
        self.toasts.push(Toast {
            text,
            action: action.map(|(l, a)| (l.to_string(), a)),
            born: self.now,
        });
        if self.toasts.len() > 3 {
            self.toasts.remove(0);
        }
    }

    /// True while a dialog takes all input (palette, settings, delete confirmation).
    fn modal_open(&self) -> bool {
        self.palette.is_some() || self.confirm_delete.is_some() || self.settings_open
    }

    /// The text size set for a site, in percent.
    fn text_size(&self, site: &str) -> u16 {
        self.text_sizes.get(site).copied().unwrap_or(100)
    }

    fn clear_egui_focus(&self) {
        self.ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
    }
}

/// The window shows no frame: the board is all of it, and the app's own pieces
/// move it and carry its buttons. TANGLE_FRAME puts the system's frame back.
pub fn frameless() -> bool {
    std::env::var_os("TANGLE_FRAME").is_none()
}

/// TANGLE_UPDATE_RESTART=1 stands in for a click on "Restart now", for testing.
/// It needs a server of one's own, so that left set by accident it never closes
/// a Tangle in use.
/// `url` is TANGLE_UPDATE_URL and `restart` is TANGLE_UPDATE_RESTART.
fn restarts_when_ready(url: Option<&str>, restart: Option<&str>) -> bool {
    url.is_some_and(|url| !url.is_empty()) && restart == Some("1")
}

/// Whether the app resizes the window by its edges itself. The Mac keeps its
/// frame, unseen, so the window goes on resizing the way every Mac window
/// does, with its round corners and its shadow.
fn resizes_itself() -> bool {
    !cfg!(target_os = "macos")
}

pub fn debug() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("TANGLE_DEBUG").is_some())
}

/// Turns address-bar text into a URL: a search unless it looks like an address.
fn to_url(text: &str) -> String {
    address(text).unwrap_or_else(|| search_url(text))
}

/// The URL that text names, when it looks like an address or a file path.
fn address(text: &str) -> Option<String> {
    let t = text.trim();
    if t.contains("://") || t.starts_with("about:") || t.starts_with("data:") || t.starts_with("file:") {
        return Some(t.to_string());
    }
    if t.starts_with('/') || t.starts_with("~/") {
        let path = match t.strip_prefix("~/") {
            Some(rest) => dirs::home_dir().unwrap_or_default().join(rest),
            None => std::path::PathBuf::from(t),
        };
        return Some(crate::browser::file_url(&path));
    }
    if !t.contains(' ') && (t.contains('.') || t.contains(':') || t.starts_with("localhost")) {
        // Local and LAN servers rarely speak TLS.
        let host = t.split(['/', '?', '#']).next().unwrap_or(t);
        let name = host.rsplit_once(':').map_or(host, |(h, _)| h);
        let local = name == "localhost"
            || name.ends_with(".local")
            || name.ends_with(".localhost")
            || name.parse::<std::net::Ipv4Addr>().is_ok();
        return Some(format!("{}://{t}", if local { "http" } else { "https" }));
    }
    None
}

/// A web search for text, with the chosen search engine.
fn search_url(text: &str) -> String {
    let q: String = text
        .trim()
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            b' ' => "+".to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    let prefix = *SEARCH.read().unwrap_or_else(|e| e.into_inner());
    format!("{prefix}{q}")
}

/// Opens a URL or file with the system's default handler.
fn open_external(target: &str) {
    #[cfg(target_os = "linux")]
    let cmd = std::process::Command::new("xdg-open").arg(target).spawn();
    #[cfg(target_os = "macos")]
    let cmd = std::process::Command::new("open").arg(target).spawn();
    #[cfg(target_os = "windows")]
    let cmd = std::process::Command::new("cmd").args(["/C", "start", "", target]).spawn();
    if let Err(e) = cmd {
        eprintln!("tangle: could not open {target}: {e}");
    }
}

impl eframe::App for Tangle {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        // App shortcuts win over pages.
        let page_has_keys = self.focused.and_then(|id| self.node(id)).is_some_and(|n| n.is_page());
        // Tab steps through cards when nothing else wants it (egui would move
        // its own focus to a button instead).
        let canvas_has_keys = !page_has_keys && !self.modal_open() && ctx.memory(|m| m.focused().is_none());
        let mut actions = Vec::new();
        raw.events.retain(|e| {
            let Event::Key { key, pressed, modifiers, .. } = e else { return true };
            // Esc closes the list under the board's name, even while a page has the keyboard.
            let closes_spool = *key == Key::Escape && self.spool_open && self.renaming.is_none() && self.menu.is_none() && !self.modal_open();
            let action = if closes_spool {
                Some(Action::ToggleSpool)
            } else if modifiers.command {
                match key {
                    Key::L => Some(Action::Address(None)),
                    Key::T => Some(Action::NewPage),
                    Key::W => Some(Action::CloseActive),
                    Key::Q => Some(Action::Quit),
                    Key::K => Some(Action::Palette),
                    Key::B if !page_has_keys || modifiers.shift => Some(Action::ToggleSpool),
                    Key::F => Some(Action::Find),
                    Key::Num0 => Some(Action::Fit),
                    Key::Num1 => Some(Action::ZoomActual),
                    Key::Equals | Key::Plus => Some(Action::ZoomIn),
                    Key::Minus => Some(Action::ZoomOut),
                    Key::Comma => Some(Action::Settings),
                    Key::E => Some(Action::Expand(None)),
                    _ => None,
                }
            } else if *key == Key::Tab && canvas_has_keys && !modifiers.alt {
                Some(Action::Step(!modifiers.shift))
            } else if modifiers.alt && page_has_keys {
                match key {
                    Key::ArrowLeft => self.focused.map(Action::Back),
                    Key::ArrowRight => self.focused.map(Action::Forward),
                    _ => None,
                }
            } else {
                None
            };
            match action {
                Some(a) => {
                    if *pressed {
                        actions.push(a);
                    }
                    false
                }
                None => true,
            }
        });
        self.actions.extend(actions);

        // Everything else typed goes to the focused page, unless egui has a text field.
        let egui_typing = ctx.memory(|m| m.focused().is_some()) || self.modal_open();
        if page_has_keys && !egui_typing {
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
        let now = ctx.input(|i| i.time);
        self.now = now;
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        self.ppp = ctx.pixels_per_point();
        self.maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));

        // A version that can draw a frame works, and the way back to the one before it goes.
        if self.first_draw.just_drawn(ctx.cumulative_frame_nr()) {
            update::first_frame();
            self.note_asked = Some(now);
        } else if self.first_draw != FirstDraw::Over {
            // Only the next frame can tell that this one was drawn.
            ctx.request_repaint();
        }

        self.sync_pages(&ctx, now);

        // Another launch of tangle (or the command line) asked for these.
        for url in crate::browser::take_inbox() {
            if !url.is_empty() {
                self.actions.push(Action::OpenUrl(url));
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        // Files dropped on the window open as pages where they landed.
        let (hovering, dropped, drop_at) = ctx.input(|i| {
            let files: Vec<PathBuf> = i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect();
            (!i.raw.hovered_files.is_empty(), files, i.pointer.hover_pos())
        });
        self.files_hovering = hovering;
        if !dropped.is_empty() {
            let at = drop_at.filter(|p| self.canvas.contains(*p)).unwrap_or(self.canvas.center());
            self.actions.push(Action::OpenFiles(dropped, self.s2w(at)));
        }

        // The page in use shows its address where its title was, so the window carries the title.
        let page = self.focused.and_then(|id| self.node(id)).filter(|n| n.is_page() && !n.title.is_empty());
        let title = match page {
            Some(n) => format!("{} - {} - Tangle Browser", n.title, self.board_name),
            None => format!("{} - Tangle Browser", self.board_name),
        };
        if title != self.title_sent {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title_sent = title;
        }

        // The board is the whole window. Everything else floats over it.
        let overlays = std::mem::take(&mut self.overlays);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                self.canvas = ui.max_rect();
                self.overlays = overlays;

                if self.first_frame {
                    self.first_frame = false;
                    if debug() {
                        eprintln!("tangle: first frame, canvas {:?}, ppp {}", self.canvas, self.ppp);
                    }
                    if self.fit_on_open {
                        self.fit_on_open = false;
                        self.fit_all();
                    }
                    if let Some(f) = self.fly.take() {
                        (self.pan, self.zoom) = self.flight_end(&f);
                    }
                }

                // Keeps egui from treating canvas clicks as clicks on nothing.
                ui.interact(self.canvas, Id::unique("canvas-bg"), Sense::click());

                self.run_actions(&ctx);
                if !self.modal_open() {
                    self.handle_events(&ctx, now);
                    self.canvas_keys(&ctx);
                } else {
                    self.keys.clear();
                }
                self.animate(now, dt);
                self.manage_pages(now);
                self.paint(ui, now);
            });

        self.overlays.clear();
        self.floating(&ctx);
        self.draw_menu(&ctx);
        self.draw_find(&ctx);
        self.follow_updates(&ctx, now);
        self.draw_toasts(&ctx, now);
        self.draw_palette(&ctx);
        self.draw_settings(&ctx);
        self.draw_confirm(&ctx);
        self.draw_drop_hint(&ctx);
        self.run_actions(&ctx);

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
        self.end_editing();
        for n in &mut self.nodes {
            // A frozen page's picture was saved when it froze, and has not changed since.
            n.thumb_dirty |= n.last_image.is_some() && !n.frozen;
        }
        self.save(true);
        self.save_state();
        for n in &self.nodes {
            if let Some(host) = n.host() {
                host.close_browser(1);
            }
        }
        self.nodes.clear();
        // Last, because on a Mac Cmd+Q ends the program right after this. Every
        // other way to quit goes on in `main`, which does the same there.
        #[cfg(target_os = "macos")]
        if ready_windows_to_go() {
            update::stop();
            update::on_quit();
        }
    }
}

/// The last look at a new version before the switch takes a moment, and a window
/// that is still on the screen meanwhile looks stuck. So nothing may delay it.
///
/// True if no window is visible any more. After Cmd+Q winit has closed them, and the
/// program ends without going back to `main`.
#[cfg(target_os = "macos")]
fn ready_windows_to_go() -> bool {
    let Some(main_thread) = objc2::MainThreadMarker::new() else { return false };
    let windows = objc2_app_kit::NSApplication::sharedApplication(main_thread).windows();
    let closed = !windows.iter().any(|window| window.isVisible());
    if closed {
        // They leave the screen when macOS gets to it, which is now.
        objc2_quartz_core::CATransaction::flush();
    } else {
        // The one that is about to close would fade out first, and that stops
        // half way while nobody handles events.
        for window in windows {
            window.setAnimationBehavior(objc2_app_kit::NSWindowAnimationBehavior::None);
        }
    }
    closed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_frame_is_drawn_once_a_later_one_begins() {
        let mut first = FirstDraw::Waiting;
        assert!(!first.just_drawn(7));
        // egui ran the same frame again before drawing it.
        assert!(!first.just_drawn(7));
        assert!(first.just_drawn(8));
        for frame in [8, 9, 10, 500] {
            assert!(!first.just_drawn(frame), "again at {frame}");
        }
    }

    #[test]
    fn a_restart_by_itself_needs_a_server_of_ones_own() {
        let server = Some("http://127.0.0.1:8000");
        assert!(restarts_when_ready(server, Some("1")));
        for (url, restart) in [(None, Some("1")), (Some(""), Some("1")), (server, None), (server, Some("")), (server, Some("0")), (None, None)] {
            assert!(!restarts_when_ready(url, restart), "{url:?} {restart:?}");
        }
    }

    #[test]
    fn a_page_header_grows_with_it_into_reading_mode() {
        let mut n = Node::new(1, Kind::Page, pos2(100.0, 100.0), vec2(1024.0, 720.0));
        assert_eq!(n.content().min.y - n.full().min.y, HEADER);
        n.big = Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0));
        n.grow = 1.0;
        assert_eq!(n.content().min.y - n.full().min.y, READING_HEADER);
        // Where it rests on the board stays as it was.
        assert_eq!(n.rest().height(), 720.0 + HEADER);
    }

    #[test]
    fn a_page_is_laid_out_for_where_its_card_is_going() {
        let mut n = Node::new(1, Kind::Page, pos2(100.0, 100.0), vec2(1024.0, 720.0));
        n.big = Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0));
        for grow in [0.0, 0.3, 1.0] {
            n.grow = grow;
            assert_eq!(n.page_size(true), vec2(1600.0, 900.0 - READING_HEADER));
            assert_eq!(n.page_size(false), vec2(1024.0, 720.0));
        }
    }

    #[test]
    fn a_note_has_no_header_at_any_size() {
        let mut n = Node::new(1, Kind::Note, Pos2::ZERO, vec2(360.0, 230.0));
        n.big = Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0));
        n.grow = 1.0;
        assert_eq!(n.header_now(), 0.0);
    }

    #[test]
    fn addresses() {
        assert_eq!(to_url("example.com"), "https://example.com");
        assert_eq!(to_url("example.com/a?b=c"), "https://example.com/a?b=c");
        assert_eq!(to_url("localhost:3000"), "http://localhost:3000");
        assert_eq!(to_url("127.0.0.1:8765/index.html"), "http://127.0.0.1:8765/index.html");
        assert_eq!(to_url("192.168.1.20"), "http://192.168.1.20");
        assert_eq!(to_url("printer.local/status"), "http://printer.local/status");
        assert_eq!(to_url("https://x.org"), "https://x.org");
        assert_eq!(to_url("/tmp/a.html"), "file:///tmp/a.html");
        assert_eq!(to_url("/tmp/my notes#2.html"), "file:///tmp/my%20notes%232.html");
        assert_eq!(to_url("graph theory"), "https://duckduckgo.com/?q=graph+theory");
        assert_eq!(to_url("rust"), "https://duckduckgo.com/?q=rust");
    }
}
