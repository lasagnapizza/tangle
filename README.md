<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="brand/lockup.svg">
    <img src="brand/lockup-light.svg" alt="Tangle Browser" width="420">
  </picture>
</h1>

The browser that knows how you got here.

![A Tangle Browser window. Five Wikipedia pages sit on a dark canvas as cards, each joined by a thread to the page it was opened from. The page in use shows its address, and the thread back to the first page is red.](docs/screenshot.png)

Every page is a card on a canvas. Click a link and it opens as a new card,
tied to the page it came from. Your browsing turns into a map you can
rearrange, write notes on and come back to.

Written in Rust, with no Electron: egui draws the canvas and Chromium renders
the pages.

## Install

| System | Download | Then |
| --- | --- | --- |
| Linux, x86_64 | [AppImage][linux] | Make it executable, then open it. Or take the [.tar.xz][linux-tar], which has an install script. |
| Windows 10 or 11 | [Installer][windows] | Run it. |
| macOS 13 or newer, Apple Silicon | [.dmg][macos] | Drag Tangle Browser to Applications. |

Windows warns you the first time, because the download is not signed. Choose
More info, then Run anyway.

After 2.0.1, these copies [update themselves](docs/using.md#updates), except the
`.tar.xz`.

Ubuntu needs one more step to run pages in [the sandbox](docs/sandbox.md).

You can also [build it from source](docs/development.md).

[linux]: https://github.com/lasagnapizza/tangle/releases/latest/download/tangle-browser-linux-x86_64.AppImage
[linux-tar]: https://github.com/lasagnapizza/tangle/releases/latest/download/tangle-browser-linux-x86_64.tar.xz
[windows]: https://github.com/lasagnapizza/tangle/releases/latest/download/tangle-browser-windows-x64-setup.exe
[macos]: https://github.com/lasagnapizza/tangle/releases/latest/download/tangle-browser-macos-arm64.dmg

## The basics

| Do this | To |
| --- | --- |
| Click a link | Open it as a new card and go there |
| Middle-click a link | Open it beside, for later |
| Double-click a page's title | Read it in the whole window. Esc goes back. |
| Alt+Left | Go back, all the way to the card you came from |
| Double-click the canvas | Write a note |
| Ctrl+K | Find any card, board or command |
| Ctrl+0 | See the whole board |

On a Mac, Cmd takes the place of Ctrl. The rest is in
[Using Tangle](docs/using.md).

## Where it stands

Version 2.2. Tangle is built and tested on Linux. The Windows and macOS builds
are new and have hardly been used. DRM video (Netflix, Spotify) does not play,
and input methods (IME, dead keys) do not work yet. [Status](docs/status.md)
has the whole list.

## More

- [Using Tangle](docs/using.md): the shortcuts, and where your data lives
- [Status](docs/status.md): what works and what does not
- [Development](docs/development.md): building it, how it works, the code
- [Releasing](docs/releasing.md): making the downloads
- [Brand](BRAND.md): the logo, Bobbin the mascot, colours and voice
- [tangle.lasagna.pizza](https://tangle.lasagna.pizza): the landing page

## Licence

GPL-3.0 (`LICENSE`). Use it, change it and share it. If you pass it on, pass
on the source under the same terms. Chromium, CEF, the Rust crates and the
fonts ship under their own licences.

The name, the mark and Bobbin are how people recognise this project. If you
distribute a changed version, please give it a name and a face of its own.
