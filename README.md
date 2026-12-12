# tangle

A browser where websites are cards on a zoomable canvas. Ctrl-click a link and
the page opens as a new card, linked to the one it came from, so a browsing
session turns into a map you can pan around, rearrange, write notes on and come
back to.

Rust, with no Electron and no JavaScript shell: egui draws the canvas and
Chromium (CEF, through the [`cef`](https://github.com/tauri-apps/cef-rs) crate)
renders each page off screen into a texture.

## Install

CEF's prebuilt binaries are needed once (about 1.6 GB unpacked):

```sh
cargo install export-cef-dir
export-cef-dir --force ~/.local/share/cef
```

Then, on Linux:

```sh
./install.sh              # build and install for your user
./install.sh --uninstall  # remove it (your boards stay)
```

`install.sh` builds a release binary and copies it, with the CEF runtime, into
`~/.local/lib/tangle`. It links `~/.local/bin/tangle` and adds an app-menu
entry and an icon. CEF's library ships with debug info. The installer strips
it, so the install is about 400 MB instead of 1.6 GB. Run it again to update.
`PREFIX=/somewhere ./install.sh` installs under another prefix.

To run from the source tree instead:

```sh
./run.sh            # debug build
./run.sh --release  # optimized build
```

## Use

Boards are separate canvases, listed in the sidebar with an outline of the
current board's cards. Cards are either pages or notes. Ctrl+K finds any card,
board or command.

| Do | How |
| --- | --- |
| Open a page | Ctrl+T or "+ Page", type an address or a search, Enter. Right-click empty canvas for "New page here". |
| Use a page | Click it. Click empty canvas to leave it. |
| Branch a link into a new card | Ctrl-click or middle-click it, or right-click it and pick "Open link as a branch" |
| Branch every link | Toolbar toggle "Branch every link" |
| Navigate the active page | Ctrl+L, type, Enter. Back and forward: Alt+Left/Right, mouse back/forward buttons, or the arrows in its header. |
| Find in the page | Ctrl+F. Enter and Shift+Enter step through matches. |
| Write a note | Double-click empty canvas, press N, or "+ Note". `# ` makes a heading and `- ` a bullet. Click outside to finish. Right-click a note to recolor it. |
| Edit a note | Double-click it, or select it and press Enter |
| Select | Click a card. Shift-click adds to the selection. Shift-drag on empty canvas draws a box. Ctrl+A selects all. |
| Move | Drag a card's header (a note can be dragged anywhere). The whole selection moves together. |
| Resize | Drag the grip at a card's bottom-right corner |
| Link two cards by hand | Drag from the dot on a card's right edge onto another card |
| Delete | Delete or Backspace removes the selected cards or link. Pages also close with the × in their header or Ctrl+W. |
| Undo, redo | Ctrl+Z, Ctrl+Shift+Z or Ctrl+Y. Closed pages come back with their last frame. |
| Tidy up | Right-click empty canvas, "Arrange as tree" |
| Pan | Drag empty canvas, middle-drag, or scroll anywhere but the active page |
| Zoom | Ctrl+scroll or pinch, Ctrl+= and Ctrl+-, Ctrl+1 for 100% |
| See the whole board | Ctrl+0, or click the zoom level in the toolbar |
| Jump around | Click or drag in the minimap (bottom right), or click a card in the sidebar |
| Boards | "+" next to BOARDS creates one. Double-click a board to rename it. Right-click for Rename and Delete. |
| Sidebar | Ctrl+B (Ctrl+Shift+B while a page has the keyboard) |
| Copy the board as Markdown | Ctrl+K, "Copy board as Markdown": an outline of pages as links, with the notes |
| Downloads | Saved to your Downloads folder, with a toast to show the file |
| Quit | Ctrl+Q |

## Data

Everything lives in `~/.local/share/tangle` (`TANGLE_HOME` overrides):

- `boards/<id>.json`: one file per board (cards, links, view)
- `state.json`: the open board, sidebar and minimap
- `thumbs/<board>/<card>.png`: each page's last frame, shown while it sleeps
- `favicons/`: site icons
- `profile/`: the browser profile (cookies, logins)

A `canvas.json` from the first version becomes the board "My first board" on
first start, and is kept as `canvas.json.migrated`.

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
  pointer is on a page, a header, the resize grip, the link port, a link or
  empty canvas, and only page input goes to Chromium.
- Undo keeps snapshots of the board (up to 200), taken before each change.

Code:

- `src/browser.rs`: CEF handlers and page state
- `src/store.rs`: saving
- `src/keys.rs`: key codes
- `src/icon.rs`: the app icon, drawn in code
- `src/app/`: the app
  - `mod.rs`: state and the frame loop
  - `graph.rs`: cards, links, undo, boards, actions
  - `input.rs`: pointer and keys
  - `draw.rs`: the canvas
  - `chrome.rs`: toolbar, sidebar, menus, palette, find bar, toasts
  - `layout.rs`: outline, tree layout, minimap
  - `pages.rs`: syncing with CEF and the live-page budget
  - `camera.rs`: pan, zoom and flying

## Status

Checked on Linux (Arch) on an Xvfb virtual screen, with scripted mouse and
keyboard input:

- the welcome board, boards (create, rename, switch, delete), the sidebar
  outline, favicons
- notes (create, type, headings and bullets, recolor), box select, moving
  several cards, deleting cards and links, undo from the toast and Ctrl+Z
- the Ctrl+K palette, Arrange as tree, the minimap
- branching, find in page, back and forward, downloads, copy and paste
- migrating an old `canvas.json`
- `install.sh` into a scratch prefix, the installed release binary, and quitting
  it with Ctrl+Q

An earlier build also ran on a Wayland desktop with Vulkan.

Not done or not checked:

- macOS and Windows: the code is cross-platform but has not been built there.
  macOS also needs an app bundle with CEF's helper apps (cef-rs ships a
  `bundle-cef-app` tool for that). `install.sh` is Linux only.
- Text input methods (IME, dead keys) are not wired up; plain typing is.
- `<select>` dropdowns are drawn from Chromium's popup layer, but have not been tested.
- DOM `event.code` is empty because no native key codes are sent; `key` and
  `keyCode` are set.
- Stock CEF has no Widevine, so DRM video (Netflix, Spotify) will not play.
- Sleeping pages reload from their URL and lose scroll position and form state.

`TANGLE_DEBUG=1` logs input, actions, page requests and console messages to stderr.
