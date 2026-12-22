# Self-update Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The AppImage, the Mac app and the Windows installer's copy of Tangle download new releases by themselves and switch to them on quitting.

**Architecture:** A new `src/update/` module. A background thread checks a signed `update.json` on GitHub, downloads the same file people download by hand, and leaves it ready in `updates/` in the data folder. `main.rs` switches before the window opens or after Tangle has quit, with one small piece of code per system. The app itself only shows a status and asks for a restart.

**Tech Stack:** Rust 2024, egui/eframe 0.38, CEF 158, `ureq` 3 (rustls), `minisign-verify`, `sha2`, Inno Setup 6, GitHub Actions, bash.

**Spec:** `docs/superpowers/specs/2026-12-21-self-update-design.md`

## Global Constraints

- **Commits:** only if Alejandro says yes to them when he picks how to run this plan. Then one per task, on a branch, with the title given in the task: no prefix, no body, no co-author or credit line, GPG-signed (probe the key first, wrap in `timeout 60`, never skip signing). Stage only this work's hunks: other sessions share this tree.
- **Pushing, publishing, repository secrets:** each needs his yes at that moment. Workflow trials go on a scratch branch, never `master`.
- Never use the middle dot as a separator, in code, copy or docs.
- `cargo test` passes and `cargo clippy --all-targets` gains no warnings after every task. Run both with `CEF_PATH=~/.local/share/cef`. Code for the other systems is checked with `cargo clippy --target` as in the memory note "Check Mac and Windows code locally".
- Tests never touch the real data folder: set `TANGLE_HOME`, and run the app only on a virtual screen.
- Requests send the User-Agent `Tangle` and nothing else about the person or the version.
- First check one minute after launch, then once a day. Ready for two days before "Restart now", at most once a day. Three tries per version. Two failed starts before the old copy comes back. 30 days without a check that worked before the one note.
- A copy updated by hand makes no requests. So does a build with no public keys.
- Any failure leaves the running copy as it was, and never shows an error box.

## Review Focus

1. **Tangle is started again while one is open and an update is waiting:** the address goes to the open one, and nothing switches. (Task 4, Task 8)
2. **The AppImage was moved, renamed or deleted while Tangle was open:** no file is created at the old path. (Task 8)
3. **A hotel or airport login page answers instead of GitHub, with status 200:** refused quietly and tried again. (Task 6)
4. **The disk fills up during the download or the copy:** the working copy is untouched, and no half file is left next to it. (Task 5, Task 8)
5. **The clock was wrong and the last check is in the future:** Tangle still checks. (Task 4)

## Files

| File | Holds |
| --- | --- |
| `src/update/mod.rs` | The public face: status, notes, the background thread |
| `src/update/manifest.rs` | Versions, and reading and refusing `update.json` |
| `src/update/install.rs` | Which kind of copy this is, and whether it can be replaced |
| `src/update/record.rs` | What is remembered between launches, and what a launch should do |
| `src/update/fetch.rs` | Requests, resuming, checking size and hash |
| `src/update/switch.rs` | Replacing the copy and opening it again, per system |
| `packaging/update-keys.txt` | The two public keys, one per line |
| `packaging/update-manifest.sh` | Makes and signs `update.json` |
| `packaging/update-test.sh` | Updates an old build to a new one, for real |
| `update.sh` | For source installs |

---

### Task 1: The Windows installer updates silently

First because it could change the plan. It needs no Tangle code.

**Files:** Modify `packaging/windows/installer.iss`

**Interfaces:**
- Produces: `tangle-browser-windows-x64-setup.exe /SILENT /SUPPRESSMSGBOXES /NORESTART /SP- /NOCLOSEAPPLICATIONS /update=1 [/relaunch=1]`. Exit code 0 means installed. Anything else means nothing was changed.

- [ ] **Step 1:** Set `MinVersion=10.0`, the oldest Windows this Chromium supports. Leave the `[Run]` entry as it is.
- [ ] **Step 2:** Add a `[Code]` section, active only when `{param:update|0}` is `1`:
  - `PrepareToInstall` waits up to 30 s, trying every 250 ms, until `{app}\tangle.exe` and `{app}\libcef.dll` can both be opened for writing with no sharing. If they can't, it returns `Tangle Browser is still running.`, which ends a silent install before any file changes. This covers Tangle still closing and a second Tangle from the same folder.
  - `DeinitializeSetup` starts `{app}\tangle.exe` when `{param:relaunch|0}` is `1`, whether the install worked or not.
- [ ] **Step 3:** With his yes to push a scratch branch, build two installers there, versions `2.0.1` and `2.0.2`, by running the Release workflow by hand.
- [ ] **Step 4:** Give Alejandro these steps for the Windows PC:
  1. Install 2.0.1 by hand, open it, open two pages, quit.
  2. In Command Prompt, fetch 2.0.2 with `curl.exe -L -o %TEMP%\t.exe <address>`. Like Tangle's own download, this leaves no "from the internet" mark.
  3. Run it with the switches above and `/relaunch=1`.
  4. Expected: a small progress window, no warning, no questions, then Tangle opens as 2.0.2 with both pages.
  5. Run it once more with Tangle open. Expected: after about 30 s it gives up, and Tangle still works.
- [ ] **Step 5:** If Windows blocks step 3, stop and tell him. The choice is his: sign the installer, or start Windows with only the note.
- [ ] **Step 6: Commit** `Let the Windows installer update a copy without asking`

### Task 2: Read a signed release, and refuse a bad one

**Files:** Create `src/update/mod.rs` (only `mod` lines for now), `src/update/manifest.rs`, `packaging/update-keys.txt` (empty). Modify `src/main.rs` (`mod update;`), `Cargo.toml`: `minisign-verify = "0.3"`, and `minisign` under `[dev-dependencies]` so tests can make keys and signatures.

**Interfaces:**
- Produces:

```rust
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Version(pub u32, pub u32, pub u32); // FromStr, Display, "2.2.0"
impl Version { pub fn running() -> Version }   // CARGO_PKG_VERSION
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Release { pub version: String, pub name: String, pub size: u64, pub sha256: String }
#[derive(PartialEq, Debug)]
pub enum Refusal { Signature, Unreadable, NotForThisSystem }
pub fn read(json: &[u8], signature: &str, keys: &[&str], system: &str) -> Result<Release, Refusal>
pub fn keys() -> Vec<&'static str>
pub fn system() -> &'static str // "linux-x86_64", "macos-arm64", "windows-x64", else ""
```

`update.json`:

```json
{"version": "2.2.0", "files": {
  "linux-x86_64": {"name": "tangle-browser-linux-x86_64.AppImage", "size": 159951352, "sha256": "<64 lowercase hex>"},
  "macos-arm64": {"name": "tangle-browser-macos-arm64.dmg", "size": 1, "sha256": "..."},
  "windows-x64": {"name": "tangle-browser-windows-x64-setup.exe", "size": 1, "sha256": "..."}}}
```

- [ ] **Step 1: Write the failing tests**
  - `a_signed_release_is_read`: signed by the first key, and again by the second, both give the `Release` above
  - `a_changed_file_is_refused`: one byte changed gives `Err(Refusal::Signature)`
  - `another_key_is_refused`: signed by a third key gives `Err(Refusal::Signature)`
  - `no_keys_refuse_everything`: `keys` empty gives `Err(Refusal::Signature)`
  - `a_name_with_a_path_is_refused`: `../x` and `a/b` and `a\\b` give `Err(Refusal::Unreadable)`
  - `a_system_left_out`: gives `Err(Refusal::NotForThisSystem)`
  - `versions_compare_as_numbers`: `"2.10.0" > "2.9.9"`; `"2.0"`, `"v2.0.0"` and `"2.0.0-rc1"` don't parse
- [ ] **Step 2:** `cargo test update::manifest`. Expected: does not compile, `read` missing.
- [ ] **Step 3:** Implement. The signature is checked before the JSON is parsed. `keys()` reads `option_env!("TANGLE_UPDATE_KEYS")` when set at build time, otherwise `include_str!` of `packaging/update-keys.txt`, one key per line, blank lines skipped.
- [ ] **Step 4:** `cargo test update::manifest`. Expected: 7 passed.
- [ ] **Step 5: Commit** `Read a signed list of what is in a release`

### Task 3: Know which copy is running

**Files:** Create `src/update/install.rs`

**Interfaces:**
- Produces:

```rust
#[derive(Clone, PartialEq, Debug)]
pub enum Install { AppImage(PathBuf), Mac(PathBuf), Windows(PathBuf), ByHand } // the file, the .app, the folder
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stuck { ReadOnly, NotInApplications }
pub struct Surroundings { pub exe: PathBuf, pub appimage: Option<PathBuf>, pub appdir: Option<PathBuf> }
impl Surroundings { pub fn now() -> Self }
pub fn which(s: &Surroundings) -> Install
pub fn stuck(install: &Install) -> Option<Stuck>
```

- [ ] **Step 1: Write the failing tests** (temporary folders; `which` tests the path shapes on every system)
  - `an_appimage_runs_from_inside_its_folder`: both variables set, exe under `appdir`, gives `AppImage`
  - `another_appimages_variables_do_not_count`: both set, exe elsewhere, gives `ByHand`
  - `a_mac_app`: `/Applications/Tangle Browser.app/Contents/MacOS/Tangle Browser` gives `Mac("/Applications/Tangle Browser.app")`
  - `a_windows_install_has_an_uninstaller`: `unins000.exe` beside the exe gives `Windows(folder)`, without it `ByHand`
  - `a_folder_that_cannot_be_written_is_stuck`: gives `Some(ReadOnly)`
  - `a_mac_app_run_from_the_disk_image_is_stuck`: `/Volumes/...` and a path holding `/AppTranslocation/` give `Some(NotInApplications)`
- [ ] **Step 2:** `cargo test update::install`. Expected: does not compile.
- [ ] **Step 3:** Implement. Test writing by creating and removing `.tangle-write-test` in the folder that holds the file, the bundle or the program. Permission bits don't tell the truth on every system.
- [ ] **Step 4:** Run again. Expected: 6 passed.
- [ ] **Step 5: Commit** `Tell an AppImage, a Mac app and a Windows install apart`

### Task 4: Remember, and decide what a launch does

**Files:** Create `src/update/record.rs`. Modify `src/store.rs`: `AppState` gets `#[serde(default = "yes")] pub updates: bool`; make `write_atomic` `pub`.

**Interfaces:**
- Consumes: `Release`, `Version`
- Produces:

```rust
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Waiting { pub release: Release, pub file: PathBuf, pub since: u64 } // file: AppImage, extracted .app, or setup.exe
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Attempt { pub version: String, pub old: Option<PathBuf>, pub starts: u8 }
#[derive(Default, Serialize, Deserialize)] #[serde(default)]
pub struct Record { pub last_try: u64, pub last_ok: u64, pub waiting: Option<Waiting>, pub attempt: Option<Attempt>,
    pub tries: BTreeMap<String, u8>, pub last_note: u64, pub stuck_noted: String, pub stale_noted: bool,
    pub partial: bool } // a download was started and has not finished
#[derive(PartialEq, Debug)]
pub enum Launch { Open, Switch(Waiting), PutBack(Attempt) }
impl Record {
    pub fn load(dir: &Path) -> Record           // record.json; anything unreadable is a fresh one
    pub fn save(&self, dir: &Path)
    pub fn due(&self, now: u64) -> bool          // a check
    pub fn given_up(&self, version: &str) -> bool // three tries
    pub fn launch(&mut self, running: Version, enabled: bool, alone: bool) -> Launch
    pub fn begin(&mut self) -> Option<Waiting>   // a switch starts: counts the try, sets `attempt` with no `old` yet
    pub fn opened(&mut self, running: Version) -> Option<Version> // first frame drawn: Some when it just updated
}
pub fn dir() -> PathBuf // data_dir()/updates, created
pub fn log(line: &str)  // dir()/log.txt with a time, cut to its last half past 64 KB
```

- [ ] **Step 1: Write the failing tests**
  - `checks_once_a_day`: due at 24 h, not at 23 h, due when `last_try` is in the future
  - `a_broken_download_goes_on_within_the_hour`: with `partial`, due at 1 h and not at 59 min
  - `an_update_left_waiting_switches_at_launch`: gives `Switch`, and `tries` for it goes from 0 to 1
  - `not_while_another_tangle_is_open`: `alone: false` gives `Open` and changes nothing
  - `not_when_turned_off`: `enabled: false` gives `Open`, and `waiting` is cleared
  - `three_tries_and_no_more`: the fourth launch gives `Open`, and `given_up` is true; another version starts at 0
  - `two_failed_starts_bring_the_old_one_back`: attempt for the running version with `old`: launches 1 and 2 give `Open`, 3 gives `PutBack`, and `given_up` is true for that version
  - `no_old_copy_no_way_back`: the same with `old: None` always gives `Open`
  - `a_drawn_frame_ends_the_attempt`: `opened` gives `Some(version)`, then `None`; `attempt`, `waiting` and that version's `tries` are gone
  - `a_waiting_version_that_is_not_newer_is_dropped`: gives `Open`, `waiting` is `None`
  - `an_older_state_file_still_loads`: `state.json` without `updates` loads with `true`
- [ ] **Step 2:** `cargo test update::record`. Expected: does not compile.
- [ ] **Step 3:** Implement as pure decisions. `launch` never touches files; Task 8 carries out what it returns. Order: `PutBack` first, then `Switch`, which goes through `begin` so that a switch on quitting counts the same way.
- [ ] **Step 4:** Run again. Expected: 11 passed.
- [ ] **Step 5: Commit** `Remember updates between launches`

### Task 5: Download, resume and check

**Files:** Create `src/update/fetch.rs`. Modify `Cargo.toml`: `ureq = { version = "3", default-features = false, features = ["rustls"] }`, `sha2`.

**Interfaces:**
- Consumes: `Release`
- Produces:

```rust
pub fn text(url: &str) -> Result<String, String> // at most 64 KB
/// Ends with `dir/<version>-<name>`, checked. Gives up when `go_on` says false; what arrived stays for next time.
pub fn file(url: &str, release: &Release, dir: &Path, progress: &dyn Fn(u64), go_on: &dyn Fn() -> bool) -> Result<PathBuf, String>
```

- [ ] **Step 1: Write the failing tests** against a small `TcpListener` server in the test module that can honour or ignore `Range`, and cut the connection after N bytes
  - `a_whole_file`: arrives with the right bytes, no `.part` left
  - `goes_on_where_it_stopped`: cut at half; the second call asks for `Range: bytes=<half>-` and ends with the right bytes
  - `starts_over_when_the_server_cannot_resume`: status 200 to a range request still ends right
  - `wrong_bytes_are_thrown_away`: `Err`, and neither the file nor the `.part` is left
  - `too_much_is_cut_off`: a body longer than `size` gives `Err`, and no more than `size` is written
  - `stops_when_told`: `go_on` false gives `Err`, and the `.part` stays
  - `a_file_already_there_is_checked_not_fetched`: no request is made
- [ ] **Step 2:** `cargo test update::fetch`. Expected: does not compile.
- [ ] **Step 3:** Implement. Connect timeout 20 s, 60 s without data ends the call, no limit on the whole. Stream to `.part`, then hash the finished file from disk. A write error, a full disk included, is an `Err` that leaves the `.part`.
- [ ] **Step 4:** Run again. Expected: 7 passed.
- [ ] **Step 5: Commit** `Download an update and pick up where it stopped`

### Task 6: The background thread

**Files:** Modify `src/update/mod.rs`

**Interfaces:**
- Consumes: everything above
- Produces, as functions on one process-wide updater:

```rust
#[derive(Clone, PartialEq, Debug)]
pub enum Status { ByHand, Off, NotYet, Newest, Getting(Version, u8), Ready(Version), Stuck(Version, install::Stuck), GaveUp(Version), Failed { last_ok: u64 } }
#[derive(Clone, PartialEq, Debug)]
pub enum Note { Updated(Version), Restart(Version), Stuck(Version, install::Stuck), Stale }
pub fn start(ctx: egui::Context, enabled: bool) // after Tangle::new
pub fn status() -> Status
pub fn set_enabled(on: bool)                    // off: stops a download, deletes what is waiting
pub fn note(now: u64) -> Option<Note>           // at most one, and remembers it was shown
pub fn first_frame()
```

and, for tests, one check with the outside passed in:

```rust
fn check(record: &mut Record, install: &Install, running: Version, now: u64, source: &dyn Source) -> Status
trait Source { fn latest(&self) -> Result<Release, String>; fn fetch(&self, r: &Release) -> Result<PathBuf, String>; }
```

- [ ] **Step 1: Write the failing tests**
  - `nothing_newer`: the same or an older version gives `Newest`, fetches nothing, sets `last_ok`
  - `a_newer_one_is_fetched_and_waits`: gives `Ready`, with `waiting.since == now`
  - `a_newer_one_replaces_the_one_waiting`, and the old file is deleted
  - `unpublished_means_dropped`: 2.3.0 waiting, latest says 2.2.0 while running 2.2.0: `waiting` is `None`, its file is gone, `Newest`
  - `a_login_page_is_not_an_update`: `latest` fails: `Failed`, `last_ok` unchanged, a version already waiting stays
  - `a_copy_that_cannot_be_replaced`: gives `Stuck` and fetches nothing
  - `given_up_is_not_fetched_again`: gives `GaveUp`
  - `notes`: `Restart` two days after `since`, not again for a day; `Stuck` once per version; `Stale` once after 30 days, and again only after a check has worked in between
- [ ] **Step 2:** `cargo test update::tests`. Expected: does not compile.
- [ ] **Step 3:** Implement. Addresses: `<base>/latest/download/update.json`, the same with `.minisig`, and `<base>/download/v<version>/<name>`, with base `https://github.com/lasagnapizza/tangle/releases`. The real `Source` also prepares the file: `chmod 755` for the AppImage, and on a Mac Task 9's `prepare`. The thread wakes every minute, calls `ctx.request_repaint()` when the status changes, and is not started at all for `ByHand` or with no keys. `last_try` is saved when a check ends, not when it starts, so a download cut short by quitting goes on at the next launch. A first launch sets `last_ok` to now, so `Stale` counts from there.
- [ ] **Step 4:** Add two variables for testing, both described in `docs/development.md`: `TANGLE_UPDATE_URL` replaces the base, checks after 1 s and ignores the daily limit; `TANGLE_UPDATE_RESTART=1` presses "Restart now" as soon as an update is ready. The signature is still needed with both.
- [ ] **Step 5:** `cargo test update`. Expected: all pass.
- [ ] **Step 6: Commit** `Look for a new version once a day`

### Task 7: What people see

**Files:** Modify `src/app/mod.rs` (`Tangle::new`, `save_state`, `update`, `Action`), `src/app/chrome.rs` (`draw_settings`, `palette_entries`), `src/app/graph.rs` (`run_actions`)

**Interfaces:**
- Consumes: `update::{start, status, set_enabled, note, first_frame}`
- Produces: `Action::RestartToUpdate`, which calls `update::restart_after_quit()` (added here, a flag that Task 8 reads) and then closes like `Action::Quit`

- [ ] **Step 1: Write the failing test** `what_settings_says_about_updates` for `fn update_line(s: &Status, now: u64) -> (String, Option<(&'static str, Action)>)`, with exactly:

| Status | Line | Button |
| --- | --- | --- |
| `NotYet` | Not checked yet. | |
| `Newest` | You have the newest version. | |
| `Getting(2.2.0, 40)` | Getting 2.2.0, 40% | |
| `Ready(2.2.0)` | 2.2.0 is ready for the next time you open Tangle. | Restart now |
| `Stuck(2.2.0, ReadOnly)` | 2.2.0 is out, and this copy can't update itself. | Get it |
| `Stuck(2.2.0, NotInApplications)` | 2.2.0 is out. Move Tangle to Applications to get updates. | Get it |
| `GaveUp(2.2.0)` | 2.2.0 could not be installed. | Get it |
| `Failed`, 3 days | Couldn't check. Last time it worked: 3 days ago. | |
| `Off` | (empty) | |
| `ByHand` | This copy is updated by hand. | Releases |

  "Get it" and "Releases" are `Action::OpenUrl("https://github.com/lasagnapizza/tangle/releases/latest")`. Under a day, `Failed` says "earlier today".
- [ ] **Step 2:** Run it. Expected: does not compile. Implement, run again, expect a pass.
- [ ] **Step 3:** Add the "Updates" row after "Minimap": the checkbox "Keep Tangle up to date" (not for `ByHand`), with the line under it in the size and colour "Pages kept awake" uses. A button closes Settings.
- [ ] **Step 4:** Turn notes into toasts, asked for once a second, never while a dialog is open or a page is in reading mode:

| Note | Text | Button |
| --- | --- | --- |
| `Updated(2.2.0)` | Updated to 2.2.0 | What's new: `OpenUrl(".../releases/tag/v2.2.0")` |
| `Restart(2.2.0)` | Tangle 2.2.0 is ready | Restart now |
| `Stuck(2.2.0, _)` | the Settings line | Get it |
| `Stale` | Tangle hasn't been able to look for updates for a month | Get it |

- [ ] **Step 5:** Add "Restart to update" to the Ctrl+K list while the status is `Ready`. Call `update::first_frame()` where `first_frame` is cleared, once per process and not once per board.
- [ ] **Step 6:** Run the app on a virtual screen with a local server. Take pictures of Settings with nothing newer, while downloading and when ready, and of the toast, and look at them.
- [ ] **Step 7: Commit** `Show updates in Settings`

### Task 8: Switch an AppImage

**Files:** Create `src/update/switch.rs`. Modify `src/main.rs`, `src/update/mod.rs`

**Interfaces:**
- Produces:

```rust
// switch.rs
pub fn replace(install: &Install, new: &Path, keep_old: &Path) -> Result<(), String>
pub fn open_again(install: &Install) -> Result<(), String>
// mod.rs
/// Before Chromium loads. True: another copy is taking over, so stop here.
pub fn at_launch(args: &[String]) -> bool
/// The last thing Tangle does.
pub fn on_quit()
pub fn restart_after_quit()
```

- [ ] **Step 1: Write the failing tests** (Linux, temporary folders)
  - `the_new_file_takes_the_same_path`: contents new, permissions as before, `keep_old` holds the old contents, nothing else in the folder
  - `a_missing_target_is_not_created`: `Err`, and the folder stays empty
  - `a_failed_copy_leaves_the_old_one`: `new` missing gives `Err`, the old contents are in place, no temporary file is left
  - `addresses_survive_a_switch`: what `at_launch` stores in `updates/launch.json` is given back once to the next launch, and then gone
- [ ] **Step 2:** `cargo test update::switch`. Expected: does not compile.
- [ ] **Step 3:** Implement `replace` for the AppImage: check the target exists, copy it to `keep_old`, copy `new` to `.tangle-update` beside the target with the target's permissions, `sync_all`, rename over. `open_again` starts the AppImage without `APPIMAGE`, `APPDIR`, `ARGV0` and `OWD` in its environment.
- [ ] **Step 4:** In `main.rs`:
  - `--version` prints the version and exits, next to `--write-icon`. On a Mac it loads the Chromium framework first and fails if that fails.
  - Before the Mac framework loads, and never for a process with a `--type=` argument, call `at_launch`. It takes `running.lock` in the data folder with `File::try_lock` and holds it for the life of the process. Not getting it means `alone: false`.
  - After `cef::shutdown()`, call `on_quit()` on Linux and Windows. It lets go of the lock before `open_again`.
  - `on_quit` does nothing unless a version is waiting and updates are on. It calls `begin`, saves the record, calls `replace`, and on success sets `attempt.old` to `updates/old` and saves again. `at_launch` does the same for `Switch`. For `PutBack` it calls `replace` with the old copy as the new one, then `open_again`.
- [ ] **Step 5:** Before an update counts as ready, run `<file> --version` with a 60 s limit and expect the release's version. For the AppImage set `APPIMAGELAUNCHER_DISABLE=1`, so AppImageLauncher shows nothing. A failure counts as one try.
- [ ] **Step 6:** `cargo test update`. Expected: all pass.
- [ ] **Step 7:** Write `packaging/update-test.sh <old> <new>` (Linux part). It makes a fresh `TANGLE_HOME` with a board of two pages, serves a signed `update.json` and `<new>` from a local folder laid out as in Task 6, starts `<old>`, and reads `updates/log.txt`. `on_quit`, `at_launch` and `first_frame` each log one line with the running version, and the test depends on them. It passes when:
  - the log shows the first frame of the new version
  - the file at the old path has the new file's hash
  - the board has the same cards and addresses
  - `updates/` holds only `log.txt` and `record.json`

  Run it with two AppImages built with a throwaway key in `TANGLE_UPDATE_KEYS`, the old one with `version = "0.0.1"`. Do that in a separate worktree, so the version change never touches this tree.
- [ ] **Step 8:** Run these cases with the same script, each its own argument: `restart` (the default, through `TANGLE_UPDATE_RESTART`), `quit` (no restart, then a second launch), `killed` (killed while ready, so the next launch switches, and an address given to that launch opens), `second` (a second start while one is open does not switch), `broken` (the new version is a build that exits before its first frame, so the third launch is the old one again).
- [ ] **Step 9: Commit** `Replace the AppImage with the new version on quitting`

### Task 9: Switch the Mac app

**Files:** Modify `src/update/switch.rs`, `src/app/mod.rs` (`on_exit`)

**Interfaces:**
- Produces: `#[cfg(target_os = "macos")] pub fn prepare(dmg: &Path, dir: &Path, running: &Path) -> Result<PathBuf, String>`, the extracted and checked `.app`

- [ ] **Step 1:** `prepare`: `hdiutil attach -nobrowse -readonly -noautoopen -mountpoint <dir>/mount`, `ditto` the `.app` to `<dir>/new/`, always detach, delete the `.dmg`. Then `codesign --verify --deep --strict`, and compare `TeamIdentifier` from `codesign -dv` with the running bundle's. Both unset is a match, so ad hoc builds can test themselves. One set and one not is a refusal.
- [ ] **Step 2:** `replace` for `Mac`: rename the bundle to `keep_old`, rename the new one in, and rename back if the second fails. If a rename fails because the folders are on different disks, `ditto` to a hidden name beside the target first.
- [ ] **Step 3:** `open_again`: a detached `/bin/sh` that waits for this process to end and then runs `open -n <bundle>`. The process number and the path are passed as arguments, never put into the script's text.
- [ ] **Step 4:** Call `on_quit()` as the last line of `on_exit`, on a Mac only: Cmd+Q never comes back to `main`.
- [ ] **Step 5:** Tests that run on a Mac: `the_new_app_takes_the_same_path`, `a_failed_second_move_puts_the_old_app_back`.
- [ ] **Step 6:** Extend `update-test.sh` to take two `.dmg` files and install the old one into a temporary folder first. Lint for the Mac target here. The tests themselves run in Task 12.
- [ ] **Step 7: Commit** `Replace the Mac app with the new version on quitting`

### Task 10: Switch on Windows

**Files:** Modify `src/update/switch.rs`

**Interfaces:**
- Consumes: Task 1's command line

- [ ] **Step 1: Write the failing test** `what_the_installer_is_told`, for `fn installer_args(restart: bool) -> Vec<&'static str>`: exactly Task 1's switches, with `/relaunch=1` only for a restart
- [ ] **Step 2:** Implement. `replace` starts the installer detached and does not wait. It does nothing while `GetSystemMetrics(SM_SHUTTINGDOWN)` (0x2000) is not zero, and that is not a try. `keep_old` stays unused, so `Attempt.old` is `None`. There is no `--version` run on Windows.
- [ ] **Step 3:** A switch at launch always passes `/relaunch=1`. `at_launch` returns true, and the addresses wait in `launch.json`.
- [ ] **Step 4:** Extend `update-test.sh` to take two `-setup.exe` files: install the old one with `/VERYSILENT /DIR=<temporary folder>`, and uninstall at the end. Lint for the Windows target here.
- [ ] **Step 5: Commit** `Run the installer on quitting on Windows`

### Task 11: Sign what a release holds

**Files:** Create `packaging/update-manifest.sh`. Modify `.github/workflows/release.yml` (publish job), `docs/releasing.md`

**Interfaces:**
- Consumes: secrets `UPDATE_KEY` (the minisign secret key file) and `UPDATE_KEY_PASSWORD`; `packaging/update-keys.txt`
- Produces: `packaging/update-manifest.sh <folder> <version>` writes `update.json` in Task 2's format and `update.json.minisig` into the folder

- [ ] **Step 1:** Write the script. It reads the key from the file named by `UPDATE_KEY_FILE` and the password from standard input, and checks the result with `minisign -V` against line 1 of `update-keys.txt`, or of `TANGLE_UPDATE_KEYS` when that is set. It fails if any of the three downloads is missing.
- [ ] **Step 2:** Test it by hand with a throwaway key: right key passes, wrong key fails, missing `.dmg` fails. Then feed its output to `manifest::read` in a test that reads a folder named by `TANGLE_TEST_MANIFEST` and is `#[ignore]` without it.
- [ ] **Step 3:** In the publish job: check out the repository, install `minisign` with apt, write the key to a file only that step uses, run the script before `SHA256SUMS` is made, delete the key. With no `UPDATE_KEY` the job fails with `::error::No UPDATE_KEY secret, so installed copies would not see this release.`
- [ ] **Step 4:** `docs/releasing.md`: how the two keys are made (`minisign -G`), where each half goes, that publishing sends the release to everyone within about a day, what unpublishing does and doesn't stop, that boards must stay readable by the version before, and how the spare takes over.
- [ ] **Step 5: Commit** `Sign each release for the updater`

### Task 12: Update for real on all three systems

**Files:** Modify `.github/workflows/release.yml`

- [ ] **Step 1:** Add a job `update`, needed by `publish`, on the same three machines. It makes a throwaway key, builds and packages the app as `0.0.1` and again as the real version, both with that key in `TANGLE_UPDATE_KEYS`, and runs `packaging/update-test.sh` with them. It gets no secrets, so the Mac app is signed ad hoc.
- [ ] **Step 2:** On Linux it runs all of Task 8's cases, on the Mac `restart`, `quit` and `broken`, on Windows `restart` and `quit`. `updates/log.txt` is kept with the run when it fails.
- [ ] **Step 3:** With his yes, push a scratch branch and run the workflow by hand until all three pass. Then break it on purpose once, with a wrong key, to see the job fail.
- [ ] **Step 4: Commit** `Update an old version to the new one before each release`

### Task 13: Source installs and the docs

**Files:** Create `update.sh`. Modify `README.md`, `docs/using.md`, `docs/development.md`, `docs/status.md`

- [ ] **Step 1:** `update.sh`: stop if `git status --porcelain` prints anything, `git fetch --tags`, pick the newest `vX.Y.Z` tag, and say "Already on the newest version" if that is what is checked out. Otherwise check it out, run `export-cef-dir --force "$CEF_PATH"` if `cef-dll-sys` changed in `Cargo.lock`, then run `./install.sh`. It says which version it left and which it is on.
- [ ] **Step 2:** Test it in a clone in the scratchpad with `PREFIX` set to a temporary folder: with a local change (stops), on the newest tag (says so), and from `v2.0.0` (moves to `v2.0.1` and installs).
- [ ] **Step 3:** Docs. `docs/using.md` gets "Updates": which copies update themselves, when they switch, that Tangle asks GitHub once a day and sends nothing about you, how to turn it off, and that the `.tar.xz` and `.zip` are updated by hand. `README.md` gets one line. `docs/status.md` says what was tested where. `docs/development.md` gets `./update.sh`.
- [ ] **Step 4: Commit** `Add an update script for source installs`

### Task 14: Before the first release with this

Alejandro does these, or says yes to each. None is a commit.

- [ ] **Step 1:** He makes the two keys and stores both, with their passwords, outside GitHub. The first key's private half and password go in as `UPDATE_KEY` and `UPDATE_KEY_PASSWORD`. Both public halves go in `packaging/update-keys.txt`, commit `Add the keys that sign updates`.
- [ ] **Step 2:** On his machine, with a copy of his AppImage in `~/Applications` and `TANGLE_HOME` set to a temporary folder: after an update, AppImageLauncher shows no window, and the menu has one Tangle entry that opens the new version.
- [ ] **Step 3:** On a Mac, with two signed and notarized builds in Applications: update once with "Restart now" and once with Cmd+Q. No permission question, no warning, and the next launch is the new version.
- [ ] **Step 4:** On the Windows PC, the same with Tangle itself doing the download.
- [ ] **Step 5:** Release it as 2.1.0. People install that one by hand. A small 2.1.1 soon after is the first to arrive by itself: watch it arrive on each system.
