//! The Chromium side: one off-screen CEF browser per canvas node.
//!
//! CEF calls these handlers on the main thread, from inside
//! `cef::do_message_loop_work()` (and sometimes from inside a host call we
//! make). Every handler therefore uses `try_borrow_mut` on the shared page
//! state, and the app never holds a borrow while it calls into CEF.

use cef::*;
use std::{cell::RefCell, rc::Rc, sync::Arc};

/// Something a page asks the canvas to do.
pub enum PageRequest {
    /// Open `url` as a new node branching off this one.
    Branch(String),
    /// A popup (window.open or target=_blank) that CEF is creating for us.
    /// Its browser arrives later through `on_after_created`.
    Adopt(Shared),
    /// The user right-clicked; `link` is empty when it was not on a link.
    ContextMenu { link: String },
    /// A download started (`done` false) or finished (`done` true).
    Download { path: std::path::PathBuf, done: bool },
    /// The page was waking up, and its address leads to a file now. The file was not downloaded.
    NowAFile,
}

pub struct PageState {
    /// Viewport size in CSS pixels (DIPs).
    pub size: (i32, i32),
    /// Device scale factor: how many texels per DIP the page renders at.
    pub dsf: f32,
    pub frame: Option<Arc<egui::ColorImage>>,
    pub frame_dirty: bool,
    pub popup_rect: Option<egui::Rect>,
    pub popup_frame: Option<Arc<egui::ColorImage>>,
    pub popup_dirty: bool,
    pub title: String,
    pub url: String,
    pub loading: bool,
    pub can_back: bool,
    pub can_forward: bool,
    pub cursor: egui::CursorIcon,
    /// Mirror of the app's "branch every link" toggle, read in on_before_browse.
    pub branch_all: bool,
    pub requests: Vec<PageRequest>,
    pub browser: Option<cef::Browser>,
    pub closed: bool,
    /// The page's favicon address, once Chromium knows it.
    pub favicon_url: Option<String>,
    /// The downloaded favicon, waiting for the app to pick it up.
    pub favicon_image: Option<egui::ColorImage>,
    /// Find in page: (active match, match count).
    pub find: Option<(i32, i32)>,
    /// Chromium's status text: the address of the link under the pointer.
    pub status: String,
    /// The page let an Esc go by without using it.
    pub escape: bool,
    /// Where the page is scrolled to, as the page last reported it.
    pub scroll: Option<(f32, f32)>,
    /// Scroll to put the page back to once it has loaded (a page waking up).
    pub restore_scroll: Option<(f32, f32)>,
    /// A document has been shown. A page whose first navigation turns into a
    /// download never gets one.
    pub committed: bool,
    /// Downloads started here and not yet finished, failed or cancelled.
    pub downloads_running: u32,
    /// Opened to wake a card that showed this address before.
    pub woken: bool,
    downloads_done: std::collections::HashSet<u32>,
}

pub type Shared = Rc<RefCell<PageState>>;

impl PageState {
    pub fn new(url: &str, size: (i32, i32), dsf: f32) -> Self {
        Self {
            size,
            dsf,
            frame: None,
            frame_dirty: false,
            popup_rect: None,
            popup_frame: None,
            popup_dirty: false,
            title: String::new(),
            url: url.to_string(),
            loading: true,
            can_back: false,
            can_forward: false,
            cursor: egui::CursorIcon::Default,
            branch_all: false,
            requests: Vec::new(),
            browser: None,
            closed: false,
            favicon_url: None,
            favicon_image: None,
            find: None,
            status: String::new(),
            escape: false,
            scroll: None,
            restore_scroll: None,
            committed: false,
            downloads_running: 0,
            woken: false,
            downloads_done: Default::default(),
        }
    }
}

/// Creates a live browser for `url` and returns its shared state. `scroll`
/// wakes a card that showed this page before: the page goes back where it
/// was once it has loaded.
pub fn open(url: &str, size: (i32, i32), dsf: f32, branch_all: bool, scroll: Option<(f32, f32)>) -> Shared {
    let mut st = PageState::new(url, size, dsf);
    st.branch_all = branch_all;
    st.woken = scroll.is_some();
    st.restore_scroll = scroll.filter(|s| s.0 > 0.0 || s.1 > 0.0);
    let state = Rc::new(RefCell::new(st));
    let window_info = WindowInfo {
        windowless_rendering_enabled: 1,
        ..Default::default()
    };
    let settings = BrowserSettings {
        windowless_frame_rate: 60,
        background_color: 0xFFFF_FFFF,
        ..Default::default()
    };
    let mut client = make_client(state.clone());
    let browser = browser_host_create_browser_sync(
        Some(&window_info),
        Some(&mut client),
        Some(&CefString::from(url)),
        Some(&settings),
        None,
        None,
    );
    state.borrow_mut().browser = browser;
    state
}

fn make_client(state: Shared) -> Client {
    let h = PageHandler { state };
    PageClient::new(
        PageRender::new(h.clone()),
        PageDisplay::new(h.clone()),
        PageLife::new(h.clone()),
        PageLoad::new(h.clone()),
        PageRequestHandler::new(h.clone()),
        PageMenu::new(h.clone()),
        PageFind::new(h.clone()),
        PageDownload::new(h.clone()),
        PageKeys::new(h),
    )
}

/// Asks Chromium for a favicon; it lands in `favicon_image`.
pub fn fetch_favicon(page: &Shared, url: &str) {
    let host = page.try_borrow().ok().and_then(|s| s.browser.clone()).and_then(|b| b.host());
    if let Some(host) = host {
        let mut cb = FaviconDone::new(PageHandler { state: page.clone() });
        host.download_image(Some(&CefString::from(url)), 1, 32, 0, Some(&mut cb));
    }
}

#[derive(Clone)]
pub struct PageHandler {
    state: Shared,
}

impl PageHandler {
    fn with<R>(&self, f: impl FnOnce(&mut PageState) -> R) -> Option<R> {
        self.state.try_borrow_mut().ok().map(|mut s| f(&mut s))
    }
}

fn cef_str(s: Option<&CefString>) -> String {
    s.map(|s| s.to_string()).unwrap_or_default()
}

/// CEF hands us premultiplied BGRA; egui wants premultiplied RGBA.
fn bgra_to_image(buffer: *const u8, width: i32, height: i32) -> Option<egui::ColorImage> {
    if buffer.is_null() || width <= 0 || height <= 0 {
        return None;
    }
    let (w, h) = (width as usize, height as usize);
    let bytes = unsafe { std::slice::from_raw_parts(buffer, w * h * 4) };
    let pixels = bytes
        .as_chunks::<4>().0.iter()
        .map(|p| egui::Color32::from_rgba_premultiplied(p[2], p[1], p[0], p[3]))
        .collect();
    Some(egui::ColorImage::new([w, h], pixels))
}

wrap_client! {
    pub struct PageClient {
        render: RenderHandler,
        display: DisplayHandler,
        life: LifeSpanHandler,
        load: LoadHandler,
        request: RequestHandler,
        menu: ContextMenuHandler,
        find: FindHandler,
        download: DownloadHandler,
        keys: KeyboardHandler,
    }

    impl Client {
        fn render_handler(&self) -> Option<RenderHandler> {
            Some(self.render.clone())
        }
        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(self.display.clone())
        }
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(self.life.clone())
        }
        fn load_handler(&self) -> Option<LoadHandler> {
            Some(self.load.clone())
        }
        fn request_handler(&self) -> Option<RequestHandler> {
            Some(self.request.clone())
        }
        fn context_menu_handler(&self) -> Option<ContextMenuHandler> {
            Some(self.menu.clone())
        }
        fn find_handler(&self) -> Option<FindHandler> {
            Some(self.find.clone())
        }
        fn download_handler(&self) -> Option<DownloadHandler> {
            Some(self.download.clone())
        }
        fn keyboard_handler(&self) -> Option<KeyboardHandler> {
            Some(self.keys.clone())
        }
    }
}

// The native event behind a key differs per platform, and so does its type.
#[cfg(target_os = "linux")]
type OsKeyEvent<'a> = Option<&'a mut sys::XEvent>;
#[cfg(target_os = "windows")]
type OsKeyEvent<'a> = Option<&'a mut sys::MSG>;
#[cfg(target_os = "macos")]
type OsKeyEvent<'a> = *mut u8;

// So does the native cursor a page asks for. Only its kind is used here.
#[cfg(target_os = "linux")]
type OsCursor = ::std::os::raw::c_ulong;
#[cfg(target_os = "windows")]
type OsCursor = sys::HCURSOR;
#[cfg(target_os = "macos")]
type OsCursor = *mut u8;

wrap_keyboard_handler! {
    pub struct PageKeys {
        h: PageHandler,
    }

    impl KeyboardHandler {
        fn on_key_event(
            &self,
            _browser: Option<&mut Browser>,
            event: Option<&KeyEvent>,
            _os_event: OsKeyEvent<'_>,
        ) -> ::std::os::raw::c_int {
            // Chromium hands back the keys the page did not use. An Esc that
            // comes back here lets tangle step out of the page.
            if let Some(e) = event
                && e.type_ == KeyEventType::RAWKEYDOWN
                && e.windows_key_code == 0x1B
            {
                self.h.with(|s| s.escape = true);
            }
            0
        }
    }
}

wrap_render_handler! {
    pub struct PageRender {
        h: PageHandler,
    }

    impl RenderHandler {
        fn view_rect(&self, _browser: Option<&mut Browser>, rect: Option<&mut Rect>) {
            let size = self.h.with(|s| s.size).unwrap_or((1024, 720));
            if let Some(rect) = rect {
                rect.x = 0;
                rect.y = 0;
                rect.width = size.0.max(1);
                rect.height = size.1.max(1);
            }
        }

        fn screen_info(
            &self,
            _browser: Option<&mut Browser>,
            screen_info: Option<&mut ScreenInfo>,
        ) -> ::std::os::raw::c_int {
            let Some(info) = screen_info else { return 0 };
            let (dsf, size) = self.h.with(|s| (s.dsf, s.size)).unwrap_or((1.0, (1024, 720)));
            info.device_scale_factor = dsf;
            let r = Rect { x: 0, y: 0, width: size.0, height: size.1 };
            info.rect = r.clone();
            info.available_rect = r;
            1
        }

        fn on_popup_show(&self, _browser: Option<&mut Browser>, show: ::std::os::raw::c_int) {
            if show == 0 {
                self.h.with(|s| {
                    s.popup_rect = None;
                    s.popup_frame = None;
                });
            }
        }

        fn on_popup_size(&self, _browser: Option<&mut Browser>, rect: Option<&Rect>) {
            if let Some(r) = rect {
                let r = egui::Rect::from_min_size(
                    egui::pos2(r.x as f32, r.y as f32),
                    egui::vec2(r.width as f32, r.height as f32),
                );
                self.h.with(|s| s.popup_rect = Some(r));
            }
        }

        fn on_paint(
            &self,
            _browser: Option<&mut Browser>,
            type_: PaintElementType,
            _dirty_rects: Option<&[Rect]>,
            buffer: *const u8,
            width: ::std::os::raw::c_int,
            height: ::std::os::raw::c_int,
        ) {
            let Some(image) = bgra_to_image(buffer, width, height) else { return };
            self.h.with(|s| {
                if type_ == PaintElementType::POPUP {
                    s.popup_frame = Some(Arc::new(image));
                    s.popup_dirty = true;
                } else {
                    s.frame = Some(Arc::new(image));
                    s.frame_dirty = true;
                }
            });
        }
    }
}

wrap_display_handler! {
    pub struct PageDisplay {
        h: PageHandler,
    }

    impl DisplayHandler {
        fn on_address_change(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            url: Option<&CefString>,
        ) {
            let main = frame.map(|f| f.is_main() == 1).unwrap_or(true);
            if main {
                let url = cef_str(url);
                self.h.with(|s| s.url = url);
            }
        }

        fn on_title_change(&self, _browser: Option<&mut Browser>, title: Option<&CefString>) {
            let title = cef_str(title);
            self.h.with(|s| s.title = title);
        }

        fn on_favicon_urlchange(&self, _browser: Option<&mut Browser>, icon_urls: Option<&mut CefStringList>) {
            // Iterate the list itself: the crate's clone() of a string list loses its contents.
            let first = icon_urls.and_then(|l| std::mem::take(l).into_iter().next());
            if crate::app::debug() {
                eprintln!("tangle: favicon url {first:?}");
            }
            if let Some(url) = first {
                self.h.with(|s| s.favicon_url = Some(url));
            }
        }

        fn on_status_message(&self, _browser: Option<&mut Browser>, value: Option<&CefString>) {
            let text = cef_str(value);
            self.h.with(|s| s.status = text);
        }

        fn on_console_message(
            &self,
            _browser: Option<&mut Browser>,
            _level: LogSeverity,
            message: Option<&CefString>,
            _source: Option<&CefString>,
            _line: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            let message = cef_str(message);
            // The scroll reporter injected in on_load_end talks through the console.
            if let Some(rest) = message.strip_prefix(SCROLL_TAG) {
                let mut it = rest.split(' ').filter_map(|v| v.parse::<f32>().ok());
                if let (Some(x), Some(y)) = (it.next(), it.next()) {
                    self.h.with(|s| s.scroll = Some((x, y)));
                }
                return 1;
            }
            if crate::app::debug() {
                eprintln!("tangle: console {message}");
            }
            0
        }

        fn on_cursor_change(
            &self,
            _browser: Option<&mut Browser>,
            _cursor: OsCursor,
            type_: CursorType,
            _custom_cursor_info: Option<&CursorInfo>,
        ) -> ::std::os::raw::c_int {
            let icon = match type_ {
                CursorType::HAND => egui::CursorIcon::PointingHand,
                CursorType::IBEAM => egui::CursorIcon::Text,
                CursorType::CROSS => egui::CursorIcon::Crosshair,
                CursorType::WAIT => egui::CursorIcon::Wait,
                CursorType::HELP => egui::CursorIcon::Help,
                CursorType::EASTRESIZE | CursorType::WESTRESIZE | CursorType::EASTWESTRESIZE
                | CursorType::COLUMNRESIZE => egui::CursorIcon::ResizeHorizontal,
                CursorType::NORTHRESIZE | CursorType::SOUTHRESIZE
                | CursorType::NORTHSOUTHRESIZE | CursorType::ROWRESIZE => {
                    egui::CursorIcon::ResizeVertical
                }
                CursorType::MOVE => egui::CursorIcon::Move,
                CursorType::GRAB => egui::CursorIcon::Grab,
                CursorType::GRABBING => egui::CursorIcon::Grabbing,
                CursorType::NOTALLOWED => egui::CursorIcon::NotAllowed,
                CursorType::PROGRESS => egui::CursorIcon::Progress,
                _ => egui::CursorIcon::Default,
            };
            self.h.with(|s| s.cursor = icon);
            1
        }
    }
}

wrap_life_span_handler! {
    pub struct PageLife {
        h: PageHandler,
    }

    impl LifeSpanHandler {
        fn on_before_popup(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: ::std::os::raw::c_int,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            _target_disposition: WindowOpenDisposition,
            _user_gesture: ::std::os::raw::c_int,
            _popup_features: Option<&PopupFeatures>,
            window_info: Option<&mut WindowInfo>,
            client: Option<&mut Option<Client>>,
            settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            // Let CEF create the popup, but off-screen and owned by a new node,
            // so window.opener (OAuth sign-in popups) keeps working.
            let url = cef_str(target_url);
            if crate::app::debug() {
                eprintln!("tangle: before_popup {:?} {url}", _target_disposition);
            }
            let Some((size, dsf, branch_all)) = self.h.with(|s| (s.size, s.dsf, s.branch_all))
            else {
                return 1;
            };
            let mut st = PageState::new(&url, size, dsf);
            st.branch_all = branch_all;
            let child: Shared = Rc::new(RefCell::new(st));
            if let Some(wi) = window_info {
                wi.windowless_rendering_enabled = 1;
                wi.shared_texture_enabled = 0;
                wi.external_begin_frame_enabled = 0;
            }
            if let Some(c) = client {
                *c = Some(make_client(child.clone()));
            }
            if let Some(s) = settings {
                s.windowless_frame_rate = 60;
                s.background_color = 0xFFFF_FFFF;
            }
            self.h.with(|s| s.requests.push(PageRequest::Adopt(child)));
            0
        }

        fn on_after_created(&self, browser: Option<&mut Browser>) {
            if let Some(b) = browser {
                let b = b.clone();
                self.h.with(|s| s.browser = Some(b));
            }
        }

        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            self.h.with(|s| {
                s.browser = None;
                s.closed = true;
            });
        }
    }
}

wrap_load_handler! {
    pub struct PageLoad {
        h: PageHandler,
    }

    impl LoadHandler {
        fn on_load_start(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _transition_type: TransitionType,
        ) {
            // A new document starts at the top, unless we are about to put it back.
            if frame.is_some_and(|f| f.is_main() == 1) {
                self.h.with(|s| {
                    s.committed = true;
                    if s.restore_scroll.is_none() {
                        s.scroll = Some((0.0, 0.0));
                    }
                });
            }
        }

        fn on_load_end(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _http_status_code: ::std::os::raw::c_int,
        ) {
            let Some(f) = frame.filter(|f| f.is_main() == 1) else { return };
            // Report the scroll position when scrolling settles, so a page that
            // goes to sleep (or the app that quits) can come back to it.
            let mut js = format!(
                "(() => {{ if (window.__tangleScroll) return; window.__tangleScroll = 1; let t; \
                 addEventListener('scroll', () => {{ clearTimeout(t); t = setTimeout(() => \
                 console.log('{SCROLL_TAG}' + Math.round(scrollX) + ' ' + Math.round(scrollY)), 300); }}, {{ passive: true }}); }})();"
            );
            if let Some(Some((x, y))) = self.h.with(|s| s.restore_scroll.take()) {
                // Again a little later, for pages that grow after load, unless the
                // reader has scrolled in the meantime.
                js.push_str(&format!(
                    "scrollTo({x}, {y}); setTimeout(() => {{ if (scrollY < 2) scrollTo({x}, {y}); }}, 700);"
                ));
            }
            if crate::app::debug() {
                js.push_str("addEventListener('mousedown', e => console.log('mousedown', e.button, e.clientX, e.clientY, innerWidth, innerHeight, devicePixelRatio, (e.target.closest('a')||{}).href, scrollY), true);");
            }
            f.execute_java_script(Some(&CefString::from(js.as_str())), None, 0);
        }

        fn on_loading_state_change(
            &self,
            _browser: Option<&mut Browser>,
            is_loading: ::std::os::raw::c_int,
            can_go_back: ::std::os::raw::c_int,
            can_go_forward: ::std::os::raw::c_int,
        ) {
            self.h.with(|s| {
                s.loading = is_loading == 1;
                s.can_back = can_go_back == 1;
                s.can_forward = can_go_forward == 1;
            });
        }
    }
}

/// Whether "branch every link" turns a navigation into a new card instead of
/// loading it here: a link clicked in the main frame of a page that is showing
/// something. A page's first load is the page itself, such as a window a form
/// or a script opened, which is already a card of its own.
fn branches_away(branch_all: bool, shown: bool, gesture: bool, redirect: bool, main: bool, link: bool) -> bool {
    branch_all && shown && gesture && !redirect && main && link
}

#[cfg(test)]
mod tests {
    use super::{branches_away, windows_file_path};

    #[test]
    fn a_windows_path_reads_as_a_file_address() {
        assert_eq!(windows_file_path(r"C:\Users\me\a page.html"), "/C:/Users/me/a page.html");
        // A path Windows has resolved, as a file named on the command line is.
        assert_eq!(windows_file_path(r"\\?\C:\Users\me\a.html"), "/C:/Users/me/a.html");
        // A shared folder: its server is the address's host.
        assert_eq!(windows_file_path(r"\\server\share\a.html"), "server/share/a.html");
        assert_eq!(windows_file_path(r"\\?\UNC\server\share\a.html"), "server/share/a.html");
        assert_eq!(windows_file_path("/tmp/a.html"), "/tmp/a.html");
    }

    #[test]
    fn a_link_clicked_in_a_page_becomes_a_card() {
        assert!(branches_away(true, true, true, false, true, true));
        assert!(!branches_away(false, true, true, false, true, true));
    }

    #[test]
    fn a_new_window_loads_its_own_first_page() {
        // A window opened by a form or a script is already its own card.
        assert!(!branches_away(true, false, true, false, true, true));
    }
}

wrap_request_handler! {
    pub struct PageRequestHandler {
        h: PageHandler,
    }

    impl RequestHandler {
        fn on_before_browse(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            user_gesture: ::std::os::raw::c_int,
            is_redirect: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            let (branch_all, shown) = self.h.with(|s| (s.branch_all, s.committed)).unwrap_or((false, false));
            let main = frame.map(|f| f.is_main() == 1).unwrap_or(false);
            let Some(request) = request else { return 0 };
            // The low byte of the transition type is its source; 0 is a link click.
            let is_link = request.transition_type().get_raw() & 0xFF == 0;
            if !branches_away(branch_all, shown, user_gesture == 1, is_redirect == 1, main, is_link) {
                return 0;
            }
            let url = CefString::from(&request.url()).to_string();
            self.h.with(|s| s.requests.push(PageRequest::Branch(url)));
            1
        }

        fn on_open_urlfrom_tab(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            target_url: Option<&CefString>,
            target_disposition: WindowOpenDisposition,
            _user_gesture: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            // Ctrl/Cmd-click and middle-click land here: branch instead of a tab.
            if crate::app::debug() {
                eprintln!("tangle: open_urlfrom_tab {:?} {}", target_disposition, cef_str(target_url));
            }
            if target_disposition == WindowOpenDisposition::CURRENT_TAB {
                return 0;
            }
            let url = cef_str(target_url);
            self.h.with(|s| s.requests.push(PageRequest::Branch(url)));
            1
        }
    }
}

wrap_context_menu_handler! {
    pub struct PageMenu {
        h: PageHandler,
    }

    impl ContextMenuHandler {
        fn on_before_context_menu(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            params: Option<&mut ContextMenuParams>,
            model: Option<&mut MenuModel>,
        ) {
            // We draw our own menu in egui; suppress Chromium's.
            if let Some(model) = model {
                model.clear();
            }
            let link = params
                .map(|p| CefString::from(&p.link_url()).to_string())
                .unwrap_or_default();
            self.h.with(|s| s.requests.push(PageRequest::ContextMenu { link }));
        }
    }
}

wrap_find_handler! {
    pub struct PageFind {
        h: PageHandler,
    }

    impl FindHandler {
        fn on_find_result(
            &self,
            _browser: Option<&mut Browser>,
            _identifier: ::std::os::raw::c_int,
            count: ::std::os::raw::c_int,
            _selection_rect: Option<&Rect>,
            active_match_ordinal: ::std::os::raw::c_int,
            _final_update: ::std::os::raw::c_int,
        ) {
            self.h.with(|s| s.find = Some((active_match_ordinal, count)));
        }
    }
}

wrap_download_handler! {
    pub struct PageDownload {
        h: PageHandler,
    }

    impl DownloadHandler {
        fn can_download(
            &self,
            _browser: Option<&mut Browser>,
            _url: Option<&CefString>,
            _request_method: Option<&CefString>,
        ) -> ::std::os::raw::c_int {
            // A card waking up at an address that leads to a file now: nobody asked for the file.
            let refuse = self
                .h
                .with(|s| {
                    let refuse = s.woken && !s.committed;
                    if refuse {
                        s.requests.push(PageRequest::NowAFile);
                    }
                    refuse
                })
                .unwrap_or(false);
            if crate::app::debug() {
                eprintln!("tangle: can_download refuse={refuse}");
            }
            (!refuse) as ::std::os::raw::c_int
        }

        fn on_before_download(
            &self,
            _browser: Option<&mut Browser>,
            _download_item: Option<&mut DownloadItem>,
            suggested_name: Option<&CefString>,
            callback: Option<&mut BeforeDownloadCallback>,
        ) -> ::std::os::raw::c_int {
            // Straight to the Downloads folder, no dialog.
            let path = crate::store::download_path(&cef_str(suggested_name));
            if let Some(cb) = callback {
                cb.cont(Some(&CefString::from(path.to_string_lossy().as_ref())), 0);
            }
            self.h.with(|s| {
                s.downloads_running += 1;
                s.requests.push(PageRequest::Download { path, done: false });
            });
            1
        }

        fn on_download_updated(
            &self,
            _browser: Option<&mut Browser>,
            download_item: Option<&mut DownloadItem>,
            _callback: Option<&mut DownloadItemCallback>,
        ) {
            let Some(item) = download_item else { return };
            let complete = item.is_complete() == 1;
            if !complete && item.is_canceled() != 1 && item.is_interrupted() != 1 {
                return;
            }
            let id = item.id();
            let path = std::path::PathBuf::from(CefString::from(&item.full_path()).to_string());
            self.h.with(|s| {
                if s.downloads_done.insert(id) {
                    s.downloads_running = s.downloads_running.saturating_sub(1);
                    if complete {
                        s.requests.push(PageRequest::Download { path, done: true });
                    }
                }
            });
        }
    }
}

wrap_download_image_callback! {
    pub struct FaviconDone {
        h: PageHandler,
    }

    impl DownloadImageCallback {
        fn on_download_image_finished(
            &self,
            _image_url: Option<&CefString>,
            _http_status_code: ::std::os::raw::c_int,
            image: Option<&mut Image>,
        ) {
            if crate::app::debug() {
                eprintln!("tangle: favicon done {} status {_http_status_code} image {}", cef_str(_image_url), image.is_some());
            }
            let Some(image) = image else { return };
            let (mut w, mut h) = (0, 0);
            let Some(bin) = image.as_bitmap(1.0, ColorType::RGBA_8888, AlphaType::POSTMULTIPLIED, Some(&mut w), Some(&mut h))
            else {
                return;
            };
            let len = bin.size();
            let ptr = bin.raw_data() as *const u8;
            if ptr.is_null() || w <= 0 || h <= 0 || len < (w * h * 4) as usize {
                return;
            }
            let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
            let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &bytes[..(w * h * 4) as usize]);
            self.h.with(|s| s.favicon_image = Some(img));
        }
    }
}

wrap_app! {
    pub struct TangleApp {}

    impl App {
        fn on_before_command_line_processing(
            &self,
            _process_type: Option<&CefStringUtf16>,
            command_line: Option<&mut CommandLine>,
        ) {
            let Some(command_line) = command_line else { return };
            // Keep Chromium away from the desktop keyring (it would prompt).
            command_line.append_switch_with_value(
                Some(&"password-store".into()),
                Some(&"basic".into()),
            );
            // Off-screen pages have no surface of their own, which Wayland's
            // clipboard needs; X11 (or XWayland) works without one.
            #[cfg(target_os = "linux")]
            if std::env::var_os("DISPLAY").is_some() {
                command_line.append_switch_with_value(
                    Some(&"ozone-platform".into()),
                    Some(&"x11".into()),
                );
            }
            command_line.append_switch(Some(&"noerrdialogs".into()));
            command_line.append_switch(Some(&"hide-crash-restore-bubble".into()));
        }

        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(TangleProcess::new())
        }
    }
}

wrap_browser_process_handler! {
    pub struct TangleProcess {}

    impl BrowserProcessHandler {
        fn on_already_running_app_relaunch(
            &self,
            command_line: Option<&mut CommandLine>,
            current_directory: Option<&CefString>,
        ) -> ::std::os::raw::c_int {
            // tangle was started again while running: take its arguments here
            // instead of letting Chromium open a window of its own.
            let mut list = CefStringList::new();
            if let Some(cl) = command_line {
                cl.arguments(Some(&mut list));
            }
            let cwd = std::path::PathBuf::from(cef_str(current_directory));
            let args: Vec<String> = list.into_iter().collect();
            post_launch(&args, &cwd);
            // One that had to wait for a switch left its addresses in a file.
            for asked in crate::update::left_to_open() {
                post_launch(&asked.args, &asked.cwd);
            }
            1
        }
    }
}

pub fn build_app() -> cef::App {
    TangleApp::new()
}

/// Prefix of the console messages the scroll reporter sends.
const SCROLL_TAG: &str = "\u{1}tangle-scroll ";

/// A Windows path as the part of a file:// address after the two slashes:
/// `C:\a\b` is `/C:/a/b`, and a shared folder `\\server\share\a` is
/// `server/share/a`. Windows spells a path it has resolved with `\\?\` in
/// front, which is no part of the address.
fn windows_file_path(path: &str) -> String {
    let path = path.replace('\\', "/");
    if let Some(share) = path.strip_prefix("//?/UNC/") {
        share.to_string()
    } else if let Some(drive) = path.strip_prefix("//?/") {
        format!("/{drive}")
    } else if let Some(share) = path.strip_prefix("//") {
        share.to_string()
    } else if path.starts_with('/') {
        path
    } else {
        format!("/{path}")
    }
}

/// What other launches of tangle asked for: addresses to open. An empty
/// string means "just show the window".
static INBOX: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Queues a launch's arguments: files become file:// addresses, the rest is
/// left for the address bar's rules.
pub fn post_launch(args: &[String], cwd: &std::path::Path) {
    let mut inbox = INBOX.lock().unwrap_or_else(|e| e.into_inner());
    let mut any = false;
    for a in args.iter().filter(|a| !a.starts_with('-') && !a.trim().is_empty()) {
        inbox.push(launch_arg_to_url(a, cwd));
        any = true;
    }
    if !any {
        inbox.push(String::new());
    }
}

pub fn take_inbox() -> Vec<String> {
    std::mem::take(&mut *INBOX.lock().unwrap_or_else(|e| e.into_inner()))
}

fn launch_arg_to_url(arg: &str, cwd: &std::path::Path) -> String {
    if arg.contains("://") || arg.starts_with("about:") || arg.starts_with("data:") {
        return arg.to_string();
    }
    let path = cwd.join(arg);
    match path.canonicalize() {
        Ok(p) => file_url(&p),
        Err(_) => arg.to_string(),
    }
}

/// A file:// address for a path, with the characters URLs reserve escaped.
pub fn file_url(path: &std::path::Path) -> String {
    let path = path.to_string_lossy();
    let path = if cfg!(windows) { windows_file_path(&path) } else { path.into_owned() };
    let mut out = String::from("file://");
    for b in path.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' | b':' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}
