# tangle

A browser where websites are nodes on a zoomable canvas. Ctrl-click a link and
the page opens as a new node, connected to the one it came from, so a browsing
session turns into a graph you can pan around, rearrange and come back to.

Rust, with no Electron and no JavaScript shell: egui draws the canvas and
Chromium (CEF, through the [`cef`](https://github.com/tauri-apps/cef-rs) crate)
renders each page off screen into a texture.

## Run

CEF's prebuilt binaries are needed once (about 1.6 GB unpacked):

```sh
cargo install export-cef-dir
export-cef-dir --force ~/.local/share/cef
```

Then:

```sh
./run.sh            # debug build
./run.sh --release  # optimized build
```

`run.sh` builds, links the CEF runtime files next to the binary and starts it.
Data lives in `~/.local/share/tangle` (`TANGLE_HOME` overrides): the graph in
`canvas.json`, a PNG per page in `thumbs/`, and the browser profile (cookies,
logins) in `profile/`.

## Use

| Do | How |
| --- | --- |
| Use a page | Click it. Clicking empty canvas leaves it. |
| Branch a link into a new page | Ctrl-click or middle-click it, or right-click it and pick "Open link as a branch" |
| Branch every link | Toolbar toggle "Branch every link" |
| Open a page | Ctrl+T (or "+ New page"), type an address or a search, Enter |
| Navigate the focused page | Ctrl+L, type, Enter |
| Pan | Drag empty canvas, middle-drag, or scroll anywhere but the focused page |
| Zoom | Ctrl+scroll or pinch |
| Fit everything | Ctrl+0 or "Fit" |
| Fly to a page | Double-click its header |
| Move a page | Drag its header |
| Resize a page | Drag the grip at its bottom-right corner |
| Link two pages by hand | Drag from the dot on a page's right edge onto another page |
| Close a page | × in its header, Ctrl+W, or the right-click menu |
| Quit | Ctrl+Q |

## How it works

- Every page is its own CEF browser with off-screen rendering. Chromium paints
  into a buffer; tangle uploads it as an egui texture and draws it at the
  page's place on the canvas, so zoom and pan only scale a texture.
- Pages render at a resolution that follows the zoom (the device scale
  factor is updated once zooming settles), so text stays sharp up close and
  zoomed-out pages cost less.
- At most 6 pages stay live (`TANGLE_MAX_LIVE` overrides). An off-screen page
  stops painting; when a visible page needs a slot, the page seen longest ago
  is closed and keeps its last frame. It reloads when it comes back.
- Branches come from Chromium's own callbacks: `on_open_urlfrom_tab` for
  Ctrl/middle clicks, `on_before_popup` for `target=_blank` and
  `window.open` (the popup stays a real popup, so sign-in flows that talk to
  their opener still work), and `on_before_browse` when "Branch every link"
  is on.
- Mouse and keyboard are routed by hand: one hit test decides whether the
  pointer is on a page, a header, the resize grip, the link port or empty
  canvas, and only page input goes to Chromium.

Code: `src/browser.rs` (CEF handlers and page state), `src/app.rs` (canvas,
input, page budget, drawing), `src/store.rs` (saving), `src/keys.rs` (key
codes).

## Status

The current build was checked on Linux (Arch) on an Xvfb virtual screen with
scripted mouse and keyboard input: pages load and render, clicking, typing and
Enter, scrolling, Ctrl-click and right-click branching, "Branch every link",
zoom with resolution switching, sleeping and waking pages, moving, resizing,
linking, closing, quitting, and restoring the canvas with its snapshots. An
earlier build also ran on a Wayland desktop with Vulkan.

Not done or not checked:

- macOS and Windows: the code is cross-platform but has not been built there.
  macOS also needs an app bundle with CEF's helper apps (cef-rs ships a
  `bundle-cef-app` tool for that).
- Text input methods (IME, dead keys) are not wired up; plain typing is.
- `<select>` dropdowns are drawn from Chromium's popup layer, but have not been tested.
- DOM `event.code` is empty because no native key codes are sent; `key` and
  `keyCode` are set.
- Stock CEF has no Widevine, so DRM video (Netflix, Spotify) will not play.
- Sleeping pages reload from their URL and lose scroll position and form state.

`TANGLE_DEBUG=1` logs input, page requests and console messages to stderr.
