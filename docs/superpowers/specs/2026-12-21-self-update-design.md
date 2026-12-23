# Tangle updates itself

Status: approved by Alejandro on 2026-12-21, and built. No release has a key yet,
so no copy looks for updates until the first one that does.

Each point is marked **(asked)** when Alejandro said it, or approved it when he
picked approach 1, and **(call)** when it was filled in here and is open to
change.

## Why

People who use Tangle should not have to think about updates. Today nothing
tells them a new version is out, and getting it means downloading 120 to
160 MB by hand. Tangle carries its own copy of Chromium, so an old Tangle is
also an old Chromium, with its known security holes.

## Goals

- The AppImage, the Mac app and the Windows installer's copy update
  themselves. **(asked)**
- The download happens in the background, the switch happens on quitting, and
  Tangle never restarts by itself. **(asked)**
- An update that was tampered with is refused. **(asked)**
- If a new version doesn't start on Linux or a Mac, the old one comes back by
  itself. On Windows this is not promised (see "When the new version doesn't
  start"). **(call)**

## Not part of this

- Source installs don't update themselves. They get a script. **(asked)**
- The `.tar.xz` and `.zip` folders don't either. **(call)**
- Smaller downloads that carry only what changed. This can come later.
- Beta versions, a slow rollout, or choosing to go back to an older version.
- Signing the Windows installer.

## What would make it a failure

- A Tangle that no longer opens after an update.
- A lost board, or an update that skips saving on exit.
- Pop-ups about updates while someone is reading.
- An install that quietly stops updating and never says so.

## What people see

**Normally:** nothing until the next launch, then one note: "Updated to 2.2.0",
with a "What's new" button that opens the release page as a card. **(call)**

**Left open for days:** when an update has been ready for two days and Tangle
has not been closed, a note says "Tangle 2.2.0 is ready", with "Restart now".
It shows at most once a day. **(asked; the two days and once a day are calls)**

A restart does what quitting and opening do today. Boards, cards and scroll
positions come back. Text typed into a page's form and not sent does not.

**Settings** gets one row, "Updates", with a checkbox and one line under it.
**(call)**

```
Updates            [x] Keep Tangle up to date
                   You have the newest version.
```

| When | The line says |
| --- | --- |
| Nothing newer | You have the newest version. |
| Downloading | Getting 2.2.0, 40% |
| Ready | 2.2.0 is ready for the next time you open Tangle. [Restart now] |
| Another copy was updated last and not opened since | 2.2.0 is here, and waits for another copy of Tangle that is being updated. |
| Can't switch here | 2.2.0 is out, and this copy can't update itself. [Get it] |
| Failed three times | 2.2.0 could not be installed. [Get it] |
| Last check failed | Couldn't check. Last time it worked: 3 days ago. |
| Source or folder install | No checkbox. This copy is updated by hand. [Releases] |

The line is remembered, so it is right again after a relaunch. A version that
failed three times also gets one note, with the same words and "Get it".

The checkbox is on by default. Off means no check and no download. "Restart to
update" is also in the Ctrl+K list while an update is ready.

**Windows, after quitting:** the installer shows its small progress window.
Opening Tangle while its files are being replaced could fail, so the window is
there to say what is going on. **(call)**

## Approaches

1. **An updater of our own, using the files already published.** Picked by
   Alejandro. Installers and Mac signing stay as they are, and Tangle decides
   when to switch. The swap code is ours to maintain, and every update is a
   full download.
2. **Velopack.** Downloads only what changed. It replaces the Windows installer,
   ships a `.pkg` on the Mac unless we build the `.dmg` ourselves, and checks
   updates by checksum only.
3. **cargo-packager-updater.** Has the key check and the swaps. It expects an
   NSIS or MSI installer where we have Inno Setup, and on Windows it ends the
   app at once, before Tangle saves.

## How it works

### Which copy is this

| Copy | How Tangle knows | Updates itself |
| --- | --- | --- |
| AppImage | `APPIMAGE` is set, and the program runs from inside `APPDIR`. Both, because programs started from another AppImage inherit its variables. | Yes, if the file and its folder can be written |
| Mac app | It runs from an `.app` | Yes, if the bundle and its folder can be written, and it isn't running from the disk image or from the temporary place macOS puts an app that was never moved |
| Windows installer | Inno Setup's uninstaller is next to the program | Yes, if the folder can be written |
| Anything else | None of the above | No, and it makes no requests |

A copy of the first three kinds that can't be written still checks, and shows
the "can't update itself" line and one note per version. On a Mac outside
Applications, the note says to move Tangle there.

### What a release adds

Two small files beside the downloads:

- `update.json`: the version and, for each system, the file's name, size and
  SHA-256.
- `update.json.minisig`: its signature, made with minisign.

The existing AppImage, `.dmg` and `-setup.exe` are the updates. No new
download is added.

The publish job makes and signs both files. It then checks the signature
against the public key in the source, and fails if the key is missing or does
not match. That job runs no code from dependencies. It waits until a person
agrees, and takes only files with the SHA-256 that the build jobs gave. A release
is built without caches. It fails if installed copies don't know its key, or if
its programs don't have that key in them.

A copy reads only the entry for its own system and passes over fields it doesn't
know, so later lists can say more.

Publishing the draft release is what sends the update to everyone. To stop a
bad release, unpublish it. Copies that already took it need a newer one.

### Checking

- One minute after launch, then once a day while open. The time of the last
  check is kept, so opening Tangle ten times a day is still one check.
- It fetches the two files from `releases/latest/download/`.
- The signature is checked before anything in the file is read. The version
  must be newer than the running one, so an old signed file can't take anyone
  backwards.
- The download address is built from the signed version
  (`releases/download/v2.2.0/<name>`), so a release that lands halfway through
  can't mix files.
- Requests carry no identifier, no Tangle version and no cookies. GitHub sees
  an IP address, as with any download.
- The two files get two minutes together. A download may take as long as it
  likes, but one that brings less than 3 KB a second for three minutes is left for
  later.
- With no network, or with an answer that doesn't check out, Tangle tries
  again the next day. Settings says when a check last worked. After 30 days
  without one, a single note offers the download page. If the last check
  worked and Tangle was then closed for a month, the 30 days begin at the next
  check. **(call)**
- If a check finds that the version waiting to be installed is no longer the
  latest, because it was unpublished, the waiting one is thrown away. There is
  no extra check at the moment of switching, so a copy that closes before its
  next daily check still takes it. **(call)**

### Downloading

- In the background, to `updates/` in the data folder, off the UI thread.
- An interrupted download goes on from where it stopped, in the next session
  too.
- Size and SHA-256 must match before the update counts as ready. A file that is
  wrong counts as one of the three tries.
- The signed list is kept with the update, and right before the switch everything
  is checked again: the signature, the version, and the SHA-256 of the very bytes
  that are installed. The Mac app was unpacked by then, so there it is
  the app's own signature and version.
- If a newer version appears first, it replaces the older one.

### Trying it before switching

On Linux and the Mac, the new program is started once with `--version`. It has
to load Chromium's library, print the expected version and exit. This catches
a system too old for the new build before the working copy is touched. The Mac
app must also pass `codesign`, which has to find that Apple's certificate for the
running copy's team signed it. On Windows, the installer checks the system version, which needs a `MinVersion`
in `installer.iss` to match Chromium's.

AppImageLauncher steps in when an AppImage starts and watches some folders for
new ones. The trial run must not open its window, and the temporary file must
not end up in the menu.

### Switching

The switch happens after boards are saved, Chromium has shut down and the profile
is free. On a Mac, Cmd+Q ends the program right after the app's own exit step
(`on_exit`), and nothing later in `main` runs. So there the switch is the last
thing that step does, once boards are saved. Either way the window is off the
screen first, because the last look at the new version can take seconds.

- **AppImage:** copied next to the current file under a temporary name with
  the same permissions, then renamed over it. The path stays the same, so menu
  entries keep working.
- **Mac:** the app is copied out of the `.dmg` ahead of time, so the switch is
  two renames: the old bundle moves aside and the new one moves in. If the
  second fails, the old one goes back. The bundle is never changed in place,
  as Apple advises.
- **Windows:** Tangle starts the installer silently and exits. The installer
  waits for Tangle to end, then reuses the folder and choices from last time.
  Tangle doesn't start it while Windows is shutting down, or while another
  Tangle is running from the same folder.

The old AppImage or Mac app is kept until the new one has drawn its first
frame, then deleted. There is room for one, so copies that share a data folder
wait for the one that was switched last, for a week at most.

"Restart now" does the same and then opens Tangle again, once the old one has
fully ended. On Windows the installer does the opening, which it skips today
when it runs silently.

### When Tangle never got to quit

Many people shut the computer down with everything open. If an update was ready
and the last session didn't end normally, Tangle switches at the next launch,
before the window opens. Any address it was started with still opens. On
Windows this shows the progress window and adds the time the installer takes.

### When the new version doesn't start

On Linux and the Mac, Tangle notes each start before it loads Chromium and
clears the note at the first frame. If a freshly installed version fails to get
there twice, the next start puts the old copy back, opens it, and doesn't try
that version again. For this to work, a release has to leave boards and
settings readable by the version before it. **(call)**

On Windows there is no old copy to go back to. A power cut in the middle of the
installer, or a version that doesn't start, means downloading Tangle again.
Boards are not in that folder, so they are safe. Closing this gap means
installing each version beside the last, which is a bigger change to the
installer. **(call)**

### When it fails

- Each version gets three tries. After that Tangle stops trying it and offers
  the download page. A newer version starts the count again.
- `updates/` is emptied once the new version has started.
- Every step is written to `updates/log.txt`, kept small, so a bug report has
  something to go on.

## The signing key

- Tangle carries two public keys and accepts either. The first key's private
  half signs releases on GitHub. The spare's stays off it. **(call)**
- If the first is lost or leaks, the spare takes its place for good: it signs
  every release from then on, and Tangle gets a new spare. Old copies already
  know that key, so they keep updating however long they were closed.
- Alejandro keeps both private keys and their passwords outside GitHub.
- The key is in an environment on GitHub that only `v*` tags reach, and only after
  a person agrees.
- This protects against a swapped download. It does not protect against bad code
  in a tagged commit that somebody agrees to.

## Source installs

`./update.sh` in the source tree moves to the newest published release, fetches
Chromium again if its version changed, and runs `./install.sh`. It stops if
there are local changes, or if it would have to replace a Chromium that it didn't
fetch. **(call)**

## Testing

- **Unit tests:** reading and refusing `update.json` (bad signature, wrong key,
  older version, missing system), telling the copies apart, resuming a
  download, counting tries.
- **On CI, all three systems, before every release:** build an older version,
  let it update from a local server to the new one through the real path, and
  check that the new version starts with its boards intact. Tests use their own
  key, set at build time. A release build only knows the real ones.
- **By hand, before the first release with this:**
  - Windows, on an ordinary PC: that a silent update from an unsigned installer
    is let through. Some PCs may block it and others not, so each copy finds
    out for itself: an update that was started and left the old version in
    place counts as a failed try, and after three the person gets the link.
  - Mac: that replacing itself in Applications asks for no permission.
  - Linux: an AppImage managed by AppImageLauncher, as on Alejandro's machine,
    keeps one menu entry that works.

The Windows check comes first. If ordinary PCs block it, signing the installer
becomes part of this work, or Windows starts out with only the note. Alejandro
has an ordinary Windows PC for it, or knows someone who does.

## Getting there

The first version with the updater has to be installed by hand. The one after
it is the first to arrive by itself, so a small release soon after is the real
test.

`README.md`, `docs/using.md`, `docs/releasing.md` and `docs/status.md` each get
the few lines this changes, including that Tangle now contacts GitHub once a
day and how to turn that off.

## Left to the builder

- The HTTP client and hashing crates, module layout, and how the background
  thread talks to the UI.
- How the installer waits for Tangle, and how launch addresses are carried
  over.
- The exact wording of notes, within `BRAND.md`.
