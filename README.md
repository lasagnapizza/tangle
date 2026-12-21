<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="brand/lockup.svg">
    <img src="brand/lockup-light.svg" alt="Tangle Browser" width="420">
  </picture>
</h1>

The browser that knows how you got here.

![A Tangle Browser window. Five Wikipedia pages sit on a dark canvas as cards, each joined by a thread to the page it was opened from. The selected card and its threads are red. There is a yellow note, an outline of the board in the sidebar and a minimap in the corner.](docs/screenshot.png)

Five pages into graph theory. The red threads belong to the selected card.

Every page is a card on a zoomable canvas. Ctrl-click a link and the page opens
as a new card, tied to the one it came from, and the view follows you there. A
browsing session turns into a map you can pan around, rearrange, write notes on
and come back to. Any page can fill the window when you want to read it like
in a normal browser.

Rust, with no Electron and no JavaScript shell: egui draws the canvas and
Chromium (CEF, through the [`cef`](https://github.com/tauri-apps/cef-rs) crate)
renders each page off screen into a texture.

Tangle is at version 0.1. It is written and checked on Linux. The Windows and
macOS builds have had much less use, and [Where it stands](#where-it-stands)
says how much. The [landing page](https://tangle.lasagna.pizza) tells the same
story as one night's rabbit hole.

## Install

| System | Download | Then |
| --- | --- | --- |
| Linux, x86_64 | [`tangle-browser-linux-x86_64.tar.xz`][linux] | Unpack it. `./tangle` runs it from there, and `./install.sh` adds it to the app menu. It needs glibc 2.35 or newer, which Ubuntu 22.04 and later have. |
| Windows 10 or 11, 64-bit | [`tangle-browser-windows-x64-setup.exe`][windows] | Run it. It installs for you alone and asks for no administrator rights. The [`.zip`][windows-zip] is the same app in a folder, with no installer. |
| macOS 13 or newer, Apple Silicon | [`tangle-browser-macos-arm64.dmg`][macos] | Open it and drag Tangle Browser to Applications. |

Checksums and older versions are on the [releases page][releases].

The Windows downloads are not signed, so Windows warns about an unknown
publisher the first time: choose More info, then Run anyway. The Mac app is
signed, but Apple has not notarized it yet, so macOS refuses to open it until
you allow it under System Settings, Privacy & Security, Open Anyway.

The command, the data folder and the environment variables are all called
`tangle` (or `TANGLE_*`).

[linux]: https://github.com/lasagnapizza/tangle/releases/latest/download/tangle-browser-linux-x86_64.tar.xz
[windows]: https://github.com/lasagnapizza/tangle/releases/latest/download/tangle-browser-windows-x64-setup.exe
[windows-zip]: https://github.com/lasagnapizza/tangle/releases/latest/download/tangle-browser-windows-x64.zip
[macos]: https://github.com/lasagnapizza/tangle/releases/latest/download/tangle-browser-macos-arm64.dmg
[releases]: https://github.com/lasagnapizza/tangle/releases

### Build it from source

You need Rust 1.95 or newer and CEF's prebuilt binaries, which are fetched
once (about 1.6 GB unpacked):

```sh
cargo install export-cef-dir
export-cef-dir --force ~/.local/share/cef
```

Then, on Linux:

```sh
git clone https://github.com/lasagnapizza/tangle
cd tangle
./run.sh                  # debug build, run from the source tree
./run.sh --release        # optimized build
./install.sh              # build and install for your user
./install.sh --uninstall  # remove it (your boards stay)
```

`install.sh` builds a release binary and copies it, with the CEF runtime, into
`~/.local/lib/tangle`. It links `~/.local/bin/tangle` and adds an app-menu
entry and an icon, both named Tangle Browser. The entry also offers Tangle
Browser under "Open with" for web pages and links. CEF's library ships with
debug info, which the build strips, so the install is about 400 MB instead of
1.6 GB. Run it again to update. `PREFIX=/somewhere ./install.sh` installs
under another prefix.

On Windows and macOS, the packaging scripts build the app from source the
same way the releases do: `packaging/windows.sh` (in Git Bash) and
`packaging/macos.sh`. Both leave what they build in `dist/`.

## Use

Boards are separate canvases, listed in the sidebar with an outline of the
current board's cards. Cards are either pages or notes. The first start opens
a welcome board with the basics on three notes.

Tangle runs once per profile. Starting it again (from the menu, or as
`tangle <address or file>`) brings the open window forward and opens what was
given there.

On macOS, Cmd takes the place of Ctrl. The hints inside the app still say
Ctrl.

### Pages

| Do | How |
| --- | --- |
| Open a page | Ctrl+T or "+ Page", type an address or a search, Enter. Right-click empty canvas for "New page here". |
| Use a page | Click it, or select its card and press Enter. Esc (when the page does not use Esc itself) or a click on empty canvas leaves it. A page too small to read comes closer on the first click instead. |
| Go to another address | Ctrl+L, type, Enter. |
| Go back and forward | Alt+Left and Alt+Right, the mouse's back and forward buttons, or the arrows in the card's header. At the start of a page's own history, Back goes to the card it came from; at the end, Forward goes to the card opened from it last. |
| Reload | The button in the card's header, or Ctrl+K, "Reload page". |
| Read a page in the whole window | Double-click its title, press Ctrl+E, or use the corners button in its header. The page lays itself out at the window's size; links you follow stay in this mode, like switching tabs. Esc, Ctrl+E or a click on the margin goes back to the board. Ctrl+= and Ctrl+- change the text size there. |
| Find in the page | Ctrl+F. Enter and Shift+Enter step through matches. |
| Change a site's text size | Right-click a page, "Text size", or Ctrl+K, "Larger text" and "Smaller text". |
| See where a link goes | Point at it. Its address shows at the bottom of the card. |
| Freeze a page | The snowflake in its header, or right-click it, "Freeze page". It becomes a picture of what it shows: it never reloads, scrolls or follows a click, so a tree you built stays as it is, across restarts too. Drag it from anywhere to move it; double-click it to see it big. The snowflake again, or "Unfreeze page", loads it where it was. |
| Take a page elsewhere | Right-click it, "Copy page address" or "Open in default browser". |
| Open files | Drop them on the canvas, or pass them to `tangle`. |
| Close a page | The × in its header, or Ctrl+W. Closing the page you are in takes you to the card it came from. |

### Links

| Do | How |
| --- | --- |
| Follow a link to a new card | Ctrl-click it, or right-click it and pick "Open link as a new card". The camera flies to the new card and it takes the keyboard. |
| Open a link beside, for later | Middle-click it. The camera moves only as far as needed to show the new card, or a toast offers to go there. |
| Branch every link | The "Branch every link" toggle in the toolbar. |
| Link two cards by hand | Drag from the dot on a card's right edge onto another card. |
| Remove a link | Click it and press Delete, or right-click it, "Remove link". |

### Notes

| Do | How |
| --- | --- |
| Write a note | Double-click empty canvas, press N, or "+ Note". `# ` makes a heading and `- ` a bullet. Click outside to finish. |
| Edit a note | Double-click it, or select it and press Enter. |
| Colour a note | Right-click it for one of six colours. |

### Arranging cards

| Do | How |
| --- | --- |
| Select | Click a card. Shift-click adds to the selection. Shift-drag on empty canvas draws a box. Ctrl+A selects all. |
| Move | Drag a card's header (a note can be dragged anywhere). The whole selection moves together. |
| Resize | Drag the grip at a card's bottom-right corner (not on a frozen page). |
| Delete | Delete or Backspace removes the selected cards or link. |
| Undo, redo | Ctrl+Z, Ctrl+Shift+Z or Ctrl+Y. Closed pages come back with their last frame. |
| Tidy up | Right-click empty canvas, "Arrange as tree". |

### Getting around

| Do | How |
| --- | --- |
| Pan | Drag empty canvas, middle-drag, or scroll anywhere but the active page. Shift+scroll goes sideways. |
| Zoom | Ctrl+scroll or pinch, Ctrl+= and Ctrl+-, Ctrl+1 for 100%. |
| See the whole board | Ctrl+0, or click the zoom level in the toolbar. |
| Jump around | Click or drag in the minimap (bottom right), or click a card in the sidebar. |
| Step through cards | Tab and Shift+Tab, in outline order. |
| Find anything | Ctrl+K finds any card on any board, any board, or a command. An address or a search typed there opens as a new page. |

### Boards and the rest

| Do | How |
| --- | --- |
| Boards | "+" next to BOARDS creates one. Double-click a board to rename it. Right-click for Rename and Delete. |
| Sidebar | Ctrl+B (Ctrl+Shift+B while a page has the keyboard). |
| Copy the board as Markdown | Ctrl+K, "Copy board as Markdown": an outline of pages as links, with the notes. |
| Downloads | Saved to your Downloads folder, with a toast to show the file. A new card whose link turns out to be a file leaves the board, and the download carries on. A saved card whose address leads to a file stays frozen as its picture, and nothing is downloaded. |
| Settings | Ctrl+, or the gear in the toolbar: search engine (DuckDuckGo to start with), pages kept awake, minimap, text sizes. |
| See the welcome board again | Ctrl+K, "Show the welcome board". |
| Quit | Ctrl+Q. |

## Your data

Everything lives in one folder, and Settings shows where it is:

| System | Folder |
| --- | --- |
| Linux | `~/.local/share/tangle` |
| macOS | `~/Library/Application Support/tangle` |
| Windows | `%APPDATA%\tangle` |

`TANGLE_HOME` overrides it. Inside:

- `boards/<id>.json`: one file per board (cards, links, view)
- `state.json`: the open board, sidebar, minimap and settings
- `thumbs/<board>/<card>.png`: each page's last frame, shown while it sleeps
- `favicons/`: site icons
- `profile/`: the browser profile (cookies, logins)

A `canvas.json` from the first version becomes the board "My first board" on
first start, and is kept as `canvas.json.migrated`.

## How it works

- Every page is its own CEF browser with off-screen rendering. Chromium paints
  into a buffer; Tangle uploads it as an egui texture and draws it at the
  page's place on the canvas, so zoom and pan only scale a texture.
- Pages render at a resolution that follows the zoom (the device scale
  factor is updated once zooming settles), so text stays sharp up close and
  zoomed-out pages cost less.
- At most 6 pages stay live (Settings, or `TANGLE_MAX_LIVE`). An off-screen
  page stops painting; when a visible page needs a slot, the page seen longest
  ago is closed and keeps its last frame. It reloads when it comes back and
  scrolls to where it was: a small script reports the scroll position through
  the console when scrolling stops, and it is saved with the card.
- A second launch is caught by Chromium's own process singleton, which hands
  its arguments to the running app (`on_already_running_app_relaunch`).
- Branches come from Chromium's own callbacks: `on_open_urlfrom_tab` for
  Ctrl/middle clicks, `on_before_popup` for `target=_blank` and
  `window.open` (the popup stays a real popup, so sign-in flows that talk to
  their opener still work), and `on_before_browse` when "Branch every link"
  is on.
- Mouse and keyboard are routed by hand: one hit test decides whether the
  pointer is on a page, a header, the resize grip, the link port, a link or
  empty canvas, and only page input goes to Chromium.
- Undo keeps snapshots of the board (up to 200), taken before each change.

## Where it stands

Tangle is written and checked on Linux (Arch), with scripted mouse and
keyboard input on a virtual screen. Each run of the release workflow also runs
the tests on Linux, Windows and macOS, then starts each packaged app to see it
draw a frame and run a page's script. [docs/status.md](docs/status.md) is the
full record of what was tried.

By system:

- Windows: nobody has used the app there by hand. A file path typed in the
  address bar is not recognised as a file. The downloads are not signed.
- macOS: the build signed with a Developer ID has been opened and used once
  by hand, on an Apple Silicon Mac, and worked. Menus, shortcuts, typing,
  scrolling, file drops and downloads still count as untested. Notarizing has
  not succeeded yet. Letters the bundled fonts lack (anything beyond Latin, in
  titles and notes) have no font to fall back on: the app looks for a system
  font on Linux and Windows only.
- Intel Macs, Windows on ARM and Linux on ARM: no builds.

Everywhere:

- Text input methods (IME, dead keys) are not wired up; plain typing is.
- Stock CEF has no Widevine, so DRM video (Netflix, Spotify) will not play.
- Sleeping pages reload from their URL and lose form state. Scroll position is
  kept for the page itself, not for scrolling boxes inside it. Unfreezing a
  page is the same: it loads again from its address.
- A frozen page is kept as one picture of its window, not the whole page.
- Pages get a middle-click as a Ctrl-click, so a page's own middle-click
  handling (closing tabs in a web app, X11 selection paste) does not happen.
- Touchpad scrolling has no glide after the fingers lift.

## Working on Tangle

```sh
export CEF_PATH=~/.local/share/cef   # where export-cef-dir put the runtime
cargo test
cargo clippy --all-targets
```

CI runs both on every push to `master` and on pull requests. The macOS and
Windows code can be type-checked from Linux, with no linking: the `cef`
crate's `dox` feature skips its build script, so nothing of Chromium is
downloaded or built for the other system.

```sh
rustup target add aarch64-apple-darwin x86_64-pc-windows-msvc
cargo clippy --all-targets --features cef/dox --target aarch64-apple-darwin
cargo clippy --all-targets --features cef/dox --target x86_64-pc-windows-msvc
```

`TANGLE_DEBUG=1` logs input, actions, page requests and console messages to
stderr. Loose ends are welcome in the
[issues](https://github.com/lasagnapizza/tangle/issues).

What is where:

| Path | What it holds |
| --- | --- |
| `src/` | The app (the list below) |
| `packaging/`, `.github/workflows/` | The scripts and workflows that build the downloads. [docs/releasing.md](docs/releasing.md) covers a release and signing the Mac app. |
| `brand/`, `BRAND.md` | The logo files and the guide: the name, the mark, Bobbin the mascot, colours, type and voice. `brand/make.py` draws the files again. |
| `assets/fonts` | Fredoka and Nunito, which ship inside the app, each under the SIL Open Font License beside it |
| `site/`, `render.yaml` | The landing page and its hosting |

The code:

- `src/main.rs`: start-up, and handing a second launch to the running app
- `src/browser.rs`: CEF handlers and page state
- `src/store.rs`: saving
- `src/keys.rs`: key codes
- `src/wheel.rs`: scroll events as the OS reports them, to Chromium
- `src/mark.rs`: the mark, a thread that loops twice, as a curve
- `src/icon.rs`: the app icon, the mark on a card, drawn in code, and the
  icon files installers need
- `src/bin/tangle-helper.rs`: the program Chromium's other processes run as
  on macOS
- `build.rs`: on Windows, puts the icon and the program's name into the `.exe`
- `src/app/`: the app
  - `theme.rs`: the brand's colours and fonts, and egui's style
  - `mod.rs`: state and the frame loop
  - `graph.rs`: cards, links, undo, boards, actions
  - `input.rs`: pointer and keys
  - `draw.rs`: the canvas
  - `chrome.rs`: toolbar, sidebar, menus, palette, find bar, toasts
  - `layout.rs`: outline, tree layout, minimap
  - `pages.rs`: syncing with CEF and the live-page budget
  - `freeze.rs`: frozen pages
  - `camera.rs`: pan, zoom and flights (long trips pull back mid-way, after van Wijk and Nuij)
  - `follow.rs`: reading mode, following links, back across cards

The landing page in `site/` is one static page with its own fonts, no build
step and nothing loaded from elsewhere. To look at it:

```sh
python3 -m http.server -d site 8000   # then open http://localhost:8000
```

It is live at <https://tangle.lasagna.pizza>. `render.yaml` hosts it on
[Render](https://render.com) as a static site: Render serves `site/` as it
is, with nothing to build, and puts out a new version when something under
`site/` changes on `master`. The page names that address in its own header,
for the picture a shared link shows, so a move to another address means
changing it there and in `render.yaml`.

## Licence

Tangle Browser is free software under the GNU General Public License, version
3 (`LICENSE`). You may use it, change it and share it. If you pass on a
version of it, changed or not, you pass on its source under the same terms.

Other people's work ships with it under its own terms: Chromium and CEF (each
download carries their credits), the Rust crates it is built from, and the
Fredoka and Nunito fonts (`assets/fonts`).

The name Tangle Browser, the mark and Bobbin are how people recognise this
project. If you distribute a changed version, please give it a name and a
face of its own.
