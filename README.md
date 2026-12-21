<picture>
  <source media="(prefers-color-scheme: dark)" srcset="brand/lockup.svg">
  <img src="brand/lockup-light.svg" alt="Tangle Browser" width="420">
</picture>

# Tangle Browser

The browser that knows how you got here.

Every page is a card on a zoomable canvas. Ctrl-click a link and the page opens
as a new card, tied to the one it came from, and the view follows you there. A
browsing session turns into a map you can pan around, rearrange, write notes on
and come back to, and any page can fill the window when you want to read it
like in a normal browser.

The command, the data folder and the settings are all still called `tangle`.

Rust, with no Electron and no JavaScript shell: egui draws the canvas and
Chromium (CEF, through the [`cef`](https://github.com/tauri-apps/cef-rs) crate)
renders each page off screen into a texture.

## Install

Each release has a download for Linux, Windows and macOS (see
[Releases](#releases) for how they are made):

| System | Download | Then |
| --- | --- | --- |
| Linux, x86_64 | `tangle-browser-linux-x86_64.tar.xz` | Unpack it. `./tangle` runs it from there, and `./install.sh` adds it to the app menu. |
| Windows, x64 | `tangle-browser-windows-x64-setup.exe` | Run it. It installs for you alone and asks for no administrator rights. The `.zip` beside it is the same app in a folder, with no installer. |
| macOS 13 or newer, Apple Silicon | `tangle-browser-macos-arm64.dmg` | Open it and drag Tangle Browser to Applications. |

The Windows downloads are not signed, so Windows warns about an unknown
publisher the first time.

### From source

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
entry and an icon, both named Tangle Browser. CEF's library ships with debug info. The installer strips
it, so the install is about 400 MB instead of 1.6 GB. Run it again to update.
`PREFIX=/somewhere ./install.sh` installs under another prefix. The app-menu
entry also offers Tangle Browser under "Open with" for web pages and links.

To run from the source tree instead:

```sh
./run.sh            # debug build
./run.sh --release  # optimized build
```

On Windows and macOS, the packaging scripts build the app from source the
same way the releases do: `packaging/windows.sh` (in Git Bash) and
`packaging/macos.sh`. Both leave what they build in `dist/`.

## Use

Boards are separate canvases, listed in the sidebar with an outline of the
current board's cards. Cards are either pages or notes. Ctrl+K finds any card
on any board, any board, or a command.

Tangle runs once per profile. Starting it again (from the menu, or as
`tangle <address or file>`) brings the open window forward and opens what was
given there.

| Do | How |
| --- | --- |
| Open a page | Ctrl+T or "+ Page", type an address or a search, Enter. Right-click empty canvas for "New page here". |
| Use a page | Click it. Esc (when the page does not use Esc itself) or a click on empty canvas leaves it. A page too small to read comes closer on the first click instead. |
| Follow a link to a new card | Ctrl-click it, or right-click it and pick "Open link as a new card". The camera flies to the new card and it takes the keyboard. |
| Open a link beside, for later | Middle-click it. The camera moves only as far as needed to show the new card, or a toast offers to go there. |
| Read a page in the whole window | Double-click its title, press Ctrl+E, or use the corners button in its header. The page lays itself out at the window's size; links you follow stay in this mode, like switching tabs. Esc, Ctrl+E or a click on the margin goes back to the board. Ctrl+= and Ctrl+- change the text size there. |
| Branch every link | Toolbar toggle "Branch every link" |
| Freeze a page | The snowflake in its header, or right-click it, "Freeze page". It becomes a picture of what it shows: it never reloads, scrolls or follows a click, so a tree you built stays as it is, across restarts too. Drag it from anywhere to move it; double-click it to see it big. The snowflake again, or "Unfreeze page", loads it where it was. |
| Navigate the active page | Ctrl+L, type, Enter. Back and forward: Alt+Left/Right, mouse back/forward buttons, or the arrows in its header. At the start of a page's own history, Back goes to the card it came from; at the end, Forward goes to the card opened from it last. |
| Find in the page | Ctrl+F. Enter and Shift+Enter step through matches. |
| Change a site's text size | Right-click a page: "Text size", or Ctrl+K "Larger text" / "Smaller text" |
| See where a link goes | Point at it: its address shows at the bottom of the card |
| Open files | Drop them on the canvas, or pass them to `tangle` |
| Write a note | Double-click empty canvas, press N, or "+ Note". `# ` makes a heading and `- ` a bullet. Click outside to finish. Right-click a note for one of six colours. |
| Edit a note | Double-click it, or select it and press Enter |
| Select | Click a card. Shift-click adds to the selection. Shift-drag on empty canvas draws a box. Ctrl+A selects all. |
| Move | Drag a card's header (a note can be dragged anywhere). The whole selection moves together. |
| Resize | Drag the grip at a card's bottom-right corner (not on a frozen page) |
| Link two cards by hand | Drag from the dot on a card's right edge onto another card |
| Delete | Delete or Backspace removes the selected cards or link. Pages also close with the × in their header or Ctrl+W; closing the page you are in takes you to the card it came from. |
| Undo, redo | Ctrl+Z, Ctrl+Shift+Z or Ctrl+Y. Closed pages come back with their last frame. |
| Tidy up | Right-click empty canvas, "Arrange as tree" |
| Pan | Drag empty canvas, middle-drag, or scroll anywhere but the active page |
| Zoom | Ctrl+scroll or pinch, Ctrl+= and Ctrl+-, Ctrl+1 for 100% |
| See the whole board | Ctrl+0, or click the zoom level in the toolbar |
| Jump around | Click or drag in the minimap (bottom right), or click a card in the sidebar |
| Step through cards | Tab and Shift+Tab, in outline order |
| Boards | "+" next to BOARDS creates one. Double-click a board to rename it. Right-click for Rename and Delete. |
| Sidebar | Ctrl+B (Ctrl+Shift+B while a page has the keyboard) |
| Copy the board as Markdown | Ctrl+K, "Copy board as Markdown": an outline of pages as links, with the notes |
| Downloads | Saved to your Downloads folder, with a toast to show the file. A new card whose link turns out to be a file leaves the board, and the download carries on. A saved card whose address leads to a file now stays frozen as its picture, and nothing is downloaded. |
| Settings | Ctrl+, or the gear in the toolbar: search engine, pages kept awake, minimap, text sizes |
| See the welcome board again | Ctrl+K, "Show the welcome board" |
| Quit | Ctrl+Q |

## Data

Everything lives in `~/.local/share/tangle` (`TANGLE_HOME` overrides):

- `boards/<id>.json`: one file per board (cards, links, view)
- `state.json`: the open board, sidebar, minimap and settings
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

Code:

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
  - `camera.rs`: pan, zoom and flights (long trips pull back mid-way, after van Wijk and Nuij)
  - `follow.rs`: reading mode, following links, back across cards

## Brand

`BRAND.md` is the guide: the name, the mark, Bobbin the mascot, colours, type
and voice. `brand/` has the logo files and `brand/make.py` draws them again.
Fredoka and Nunito ship inside the app, from `assets/fonts`, each under the SIL
Open Font License beside it.

## Landing page

`site/` is the landing page: one static page with its own fonts, no build step
and nothing loaded from elsewhere. To look at it:

```sh
python3 -m http.server -d site 8000   # then open http://localhost:8000
```

It is live at <https://tangle-browser.onrender.com>. `render.yaml` hosts it
on [Render](https://render.com) as a static site: Render serves `site/` as it
is, with nothing to build, and puts out a new version when something under
`site/` changes on `master`. The page names that address in its own header,
for the picture a shared link shows, so a move to another address means
changing it there too.

## Releases

`.github/workflows/release.yml` builds the downloads on GitHub's machines,
one job per system. Each job runs the tests, runs that system's packaging
script, and starts the packaged app once to see it draw a frame and run a
page's script (`packaging/smoke.sh`).

| System | Script | What it makes |
| --- | --- | --- |
| Linux | `packaging/linux.sh` | A folder with the app, the CEF runtime and `install.sh`, as a `.tar.xz` |
| Windows | `packaging/windows.sh` | The same kind of folder as a `.zip`, and an installer made with Inno Setup |
| macOS | `packaging/macos.sh` | `Tangle Browser.app`, with Chromium's five helper apps inside, in a `.dmg` |

To release, set `version` in `Cargo.toml`, commit, and push a tag with the
same number:

```sh
git tag v0.1.0
git push origin v0.1.0
```

The workflow then opens a draft release with the downloads and a `SHA256SUMS`
file. Nothing is public until someone reads the draft and publishes it. To
build the downloads without releasing, run the workflow by hand (Actions,
Release, Run workflow): the files stay with that run for three days.

`.github/workflows/ci.yml` is separate and cheap: the tests and the linter on
Linux, on every push to `master` and on pull requests.

### Signing the Mac app

A Mac only opens a downloaded app without complaint if it is signed with a
Developer ID certificate and Apple has notarized it, which means Apple has
checked that build and issued a ticket for it. The workflow does both when
the repository has these secrets (Settings, Secrets and variables, Actions):

| Secret | What it is |
| --- | --- |
| `MACOS_CERTIFICATE_P12` | The "Developer ID Application" certificate with its private key, exported from Keychain Access as a `.p12` file, then base64-encoded |
| `MACOS_CERTIFICATE_PASSWORD` | The password chosen when exporting it |

and one way of signing in to Apple's notary service:

| Secret | What it is |
| --- | --- |
| `APPLE_API_KEY_P8` | An App Store Connect API key: the text of the `.p8` file |
| `APPLE_API_KEY_ID` | That key's ID |
| `APPLE_API_ISSUER_ID` | The issuer ID shown above the list of keys. Leave it out for an individual key. |

or

| Secret | What it is |
| --- | --- |
| `APPLE_ID` | The Apple ID's email address |
| `APPLE_APP_PASSWORD` | An app-specific password made for it at account.apple.com |
| `APPLE_TEAM_ID` | The ten-character team ID |

With the GitHub CLI:

```sh
base64 -i DeveloperID.p12 | gh secret set MACOS_CERTIFICATE_P12
gh secret set MACOS_CERTIFICATE_PASSWORD
gh secret set APPLE_API_KEY_P8 < AuthKey_XXXXXXXXXX.p8
gh secret set APPLE_API_KEY_ID
gh secret set APPLE_API_ISSUER_ID
```

With the certificate and no way to sign in to Apple, the workflow signs the
app and does not notarize it. That is enough to try it on a Mac you own: the
first time, macOS refuses to open it until you allow it under System Settings,
Privacy & Security, Open Anyway. It is not something to hand to other people.

Without the certificate the workflow still builds the Mac app and signs it ad
hoc, which is enough to test the build and nothing else: other Macs refuse
it. `packaging/macos.sh` reads the same settings from the environment
(`SIGN_IDENTITY`, `NOTARIZE=1` and the Apple ones), to sign on a Mac by hand.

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
- a second launch with an address, a relative file path or nothing; scroll
  kept across sleep, board switches and restarts; search across boards; the
  link address; text size; files dropped from another X11 app; Tab stepping;
  Settings and the search engine
- the camera following a Ctrl-click, middle-click opening beside (with the Go
  toast), Back and Forward across cards, reading mode from the title bar, the
  header button and Ctrl+E, the window area changing in reading mode, Esc
  leaving reading mode and the page (and staying with a page that uses Esc),
  closing the page you read, text size keys in reading mode, a first click on
  a page too small to read, and quitting in reading mode
- page scrolling against the system Chromium on the same screen: a wheel
  notch scrolls 120 px, eased by Chromium the same way
- the brand: the welcome board, the palette, Settings, an empty board, a note
  being written, a toast, the note and board menus, the delete dialog, a
  frozen page, and the icon from 256 down to 16 pixels

An earlier build also ran on a Wayland desktop with Vulkan.

Checked on GitHub's machines by the Release workflow, each time it runs:

- the tests, on Linux (Ubuntu 22.04), Windows (Server 2025) and macOS 15 on
  Apple Silicon
- each system's download gets built, and the packaged app starts, draws its
  first frame and runs the script of a local test page. A screenshot of that
  is kept with the run.
- the Linux binary asks for no newer glibc than 2.35

Not done or not checked:

- Windows: nobody has used the app there by hand. All that is known is what
  the workflow checks and what its screenshot shows: the window, the welcome
  board and a loaded page. A file path typed in the address bar is not
  recognised as a file.
- macOS: the build signed with a Developer ID has been opened and used once
  by hand, on an Apple Silicon Mac, and worked. There is no list of what was
  tried, so menus, shortcuts, typing, scrolling, file drops and downloads
  still count as untested. The shortcut hints still say Ctrl.
- Notarizing the Mac download has not succeeded yet: the workflow signs it,
  and Apple refused the sign-in that was set up. Until that works, a Mac
  refuses the download until its owner allows it.
- Intel Macs, Windows on ARM and Linux on ARM: no builds.
- The Windows downloads are not signed.
- On macOS, letters the bundled fonts lack (anything beyond Latin, in titles
  and notes) have no font to fall back on: the app looks for a system font on
  Linux and Windows only.
- Text input methods (IME, dead keys) are not wired up; plain typing is.
- `<select>` dropdowns are drawn from Chromium's popup layer, but have not been tested.
- DOM `event.code` is empty because no native key codes are sent; `key` and
  `keyCode` are set.
- Stock CEF has no Widevine, so DRM video (Netflix, Spotify) will not play.
- Sleeping pages reload from their URL and lose form state. Scroll position is
  kept for the page itself, not for scrolling boxes inside it. Unfreezing a
  page is the same: it loads again from its address.
- A frozen page is kept as one picture of its window, not the whole page. A
  page frozen while asleep keeps its picture if it is sharp; if not, the page
  loads again first, so the picture shows it as it is now.
- A second launch from a terminal prints some Chromium noise before it exits.
- Touchpad scrolling is passed on as exact pixels but was only checked with
  synthetic events, not a real touchpad. There is no glide after the fingers
  lift.
- Pages get a middle-click as a Ctrl-click, so a page's own middle-click
  handling (closing tabs in a web app, X11 selection paste) does not happen.

`TANGLE_DEBUG=1` logs input, actions, page requests and console messages to stderr.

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
