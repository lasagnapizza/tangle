# Development

## Build

You need Rust 1.95 or newer and CEF's binaries, fetched once (about 1.6 GB):

```sh
cargo install export-cef-dir
export-cef-dir --force ~/.local/share/cef
```

Then, on Linux:

```sh
./run.sh                  # debug build, run from the source tree
./run.sh --release        # optimized build
./install.sh              # build and install for your user
./install.sh --uninstall  # remove it (your boards stay)
./update.sh               # move to the newest release and install it
```

`./update.sh` moves to the newest published release, which it asks GitHub for
with `curl`. It stops if anything in the tree was changed, runs `export-cef-dir`
when `CEF_PATH` holds another Chromium than the release needs, and passes its
arguments and `PREFIX` on to `./install.sh`. It never replaces a Chromium that
you built yourself. If it fails halfway, it prints the command to try again.

On Windows, a plain `cargo run` has no [sandbox](sandbox.md) for pages. The app
that `packaging/windows.sh` builds does.

On Windows and macOS, `packaging/windows.sh` (in Git Bash) and
`packaging/macos.sh` build the app into `dist/`. A Mac build without a Developer
ID is signed ad hoc, and after it updates itself macOS asks for the keychain
password. Signed releases don't.

## Test

```sh
export CEF_PATH=~/.local/share/cef
cargo test
cargo clippy --all-targets
```

CI runs both on every push to `master`. `TANGLE_DEBUG=1` logs input, actions
and page requests to stderr. `TANGLE_FRAME=1` puts the system's window frame
back.

`TANGLE_UPDATE_URL=http://127.0.0.1:8000` looks for updates there instead of on
GitHub, one second after launch and then every minute. It expects
`latest/download/update.json`, the same with `.minisig`, and
`download/v<version>/<file>`. The list must still be signed with a key the
build knows, and a copy that is updated by hand still doesn't look. With
`TANGLE_UPDATE_RESTART=1` as well, Tangle restarts by itself as soon as an
update is ready. On its own that one does nothing.

No copy looks for updates until `packaging/update-keys.txt` holds a key (see
[Releasing](releasing.md#updates)), or the build was given one in
`TANGLE_UPDATE_KEYS`.

`packaging/update-test.sh <old> <new>` lets one packaged build update itself to
another, on a screen of its own on Linux and on the one you use on a Mac or on
Windows. Its first lines say how to build the two.

The Mac and Windows code can be type-checked from Linux:

```sh
cargo clippy --all-targets --features cef/dox --target aarch64-apple-darwin
cargo clippy --workspace --all-targets --features cef/dox --target x86_64-pc-windows-msvc
```

## How it works

- Each page is its own off-screen Chromium (CEF) browser. Its frames become a
  texture that egui draws on the canvas, so zoom and pan only scale a picture.
- Pages render at the resolution the zoom needs, so text stays sharp up close.
- Six pages stay live at a time (Settings, or `TANGLE_MAX_LIVE`). The rest
  keep their last frame and reload when you come back.
- A click on a link, a middle-click and `target=_blank` reach the app through
  Chromium's own callbacks and become new cards.
- One hit test decides whether a click is for the canvas or for a page.

## Code

| Path | What it holds |
| --- | --- |
| `src/lib.rs` | Start-up |
| `src/main.rs` | The program that calls it. On Windows the download has `packaging/windows/dll` instead. |
| `src/sandbox.rs` | Whether pages can be in Chromium's [sandbox](sandbox.md) |
| `src/browser.rs` | CEF handlers and page state |
| `src/store.rs` | Saving |
| `src/update/` | Looking for a new version, getting it and switching to it |
| `src/app/` | The app. `graph.rs` has cards and links, `input.rs` pointer and keys, `draw.rs` the canvas, `chrome.rs` what floats over the board (the field, the dock, menus), `pages.rs` the live pages, `camera.rs` pan and zoom. |
| `packaging/` | The scripts that build the downloads |
| `brand/`, `BRAND.md` | The logo files and the brand guide |
| `site/` | The landing page |

## Landing page

`site/` is plain files with no build step. Render serves it at
<https://tangle.lasagna.pizza> and updates it when `site/` changes on
`master`. To see it locally:

```sh
python3 -m http.server -d site 8000
```
