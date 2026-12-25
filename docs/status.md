# Status

Version 2.0.

| System | Where it stands |
| --- | --- |
| Linux | Where Tangle is built and tested. |
| Windows | Builds and starts on CI. Nobody has used it by hand yet. Not signed. |
| macOS | Opened and used once, on an Apple Silicon Mac, and it worked. Signed and notarized. |

There are no builds for Intel Macs, or for Windows or Linux on ARM.

## Not working yet

- Ubuntu 23.10 and newer don't allow Chromium's sandbox until you
  [say so](sandbox.md). Tangle runs without it there, and tells you.
- Input methods (IME, dead keys). Plain typing works.
- DRM video (Netflix, Spotify). Stock CEF has no Widevine.
- A page that went to sleep reloads when you come back, and loses what you
  typed into its forms.
- A frozen page is one picture of what was on screen, not the whole page.
- A page never sees a middle-click. Tangle turns it into a Ctrl-click.
- Touchpad scrolling has no glide.
- DOM `event.code` is empty.
- Windows: a file path typed as an address is not opened as a file, and a file
  named in a terminal needs its whole path.
- macOS: letters beyond Latin have no font in titles and notes, and the
  shortcut hints say Ctrl where they mean Cmd.

## How it is tested

The tests and the linter run on every push to `master`. Each release build
also runs the tests on all three systems, then starts the packaged app to see
it draw a frame and load a page, in the sandbox. On Linux, the features were also driven with
scripted mouse and keyboard on a virtual screen.

Updates have their own test: a packaged old version updates itself to a new one.
It has passed on GitHub's Linux, Mac and Windows machines, and runs again before
each release. Nobody has yet tried an update on an ordinary home PC, so how
Windows' own protection treats the unsigned installer there is not known.
