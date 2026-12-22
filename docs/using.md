# Using Tangle

A board is a canvas. A card on it is a page or a note. On a Mac, Cmd takes the
place of Ctrl.

## Pages

| To | Do this |
| --- | --- |
| Open a page | Ctrl+T, type an address or a search, Enter |
| Use a page | Click it. Esc, or a click on the canvas, leaves it. |
| Go to another address | Click the address on the card, or Ctrl+L |
| Go back and forward | Alt+Left and Alt+Right, or the arrows in the card's header. Back at the start of a page's history goes to the card it came from. |
| Reload | The button in the card's header |
| Read in the whole window | Ctrl+E, or double-click the card's title. Esc, or the mark at the top left, goes back. |
| Find in the page | Ctrl+F |
| Change the text size | Right-click the page, "Text size" |
| Freeze a page | The snowflake in its header. A frozen page is a picture: it never reloads or scrolls. The snowflake again brings it back. |
| Open files | Drop them on the canvas |
| Close a page | The × in its header, or Ctrl+W |

## Links

| To | Do this |
| --- | --- |
| Open a link as a new card | Click it |
| Open it beside, for later | Middle-click it |
| Follow links in the same card | Click the board's name, top left, and turn off "Links open as new cards". Ctrl-click still opens a new card. |
| Link two cards by hand | Drag from the dot on a card's right edge to another card |
| Remove a link | Click it, then Delete |

## Notes

| To | Do this |
| --- | --- |
| Write a note | Double-click the canvas, or press N. `# ` makes a heading and `- ` a bullet. |
| Edit a note | Double-click it |
| Colour a note | Right-click it |

## Cards

| To | Do this |
| --- | --- |
| Select | Click a card. Shift-click adds one. Shift-drag draws a box. Ctrl+A takes all. |
| Move | Drag the header |
| Resize | Drag the bottom-right corner |
| Delete | Delete or Backspace |
| Undo, redo | Ctrl+Z, Ctrl+Shift+Z |
| Tidy up | Arrange, bottom left |

## Getting around

| To | Do this |
| --- | --- |
| Pan | Drag the canvas, or scroll |
| Zoom | Ctrl+scroll, or pinch. Ctrl+1 is 100%. |
| See the whole board | Ctrl+0 |
| Jump | Click the minimap, or a card in the list under the board's name |
| Step through cards | Tab and Shift+Tab |
| Find anything | Ctrl+K finds cards, boards and commands |
| Move the window | Drag the top row of the window, between its floating pieces. Double-click it to fill the screen. |
| Resize, minimize, close | Drag an edge of the window. The buttons at the top right minimize, maximize and close it. |

## Boards and the rest

| To | Do this |
| --- | --- |
| Make a board | Click the board's name, top left, then "+" next to BOARDS. Double-click a board to rename it, right-click to delete it. |
| See your boards and this board's cards | Click the board's name, or Ctrl+B (Ctrl+Shift+B while you are in a page) |
| Copy the board as Markdown | Ctrl+K, "Copy board as Markdown" |
| Change settings | Ctrl+, |
| Quit | Ctrl+Q |

Downloads go to your Downloads folder.

## Updates

The AppImage, the Mac app and the Windows installer's copy update themselves.
Versions up to 2.0.1 don't, so install the next one by hand once. While open,
Tangle looks for a new version once a day, downloads it in the background, and
switches when you quit, or at the next launch if it never got to quit. It never
restarts on its own. "Restart now" in Settings, or "Restart to update" under
Ctrl+K, switches right away. A note offers "Restart now" once a version has
waited two days.

It asks GitHub for the newest release's version list and signature, then for the
download. Nothing about you is sent: no identifier, no version, no cookies.
GitHub sees your IP address, as with any download. To turn it off, untick "Keep
Tangle up to date" in Settings.

After three failed tries at a version, a note says that it could not be installed
and links to the download.

A `.tar.xz`, a `.zip` or a Linux package is updated by hand, and a source tree
with `./update.sh`. If Tangle may not replace itself, it says so and links to
the download. On a Mac, keep it in Applications.

Two data folders sharing one Mac or Windows install can trip over each other's
updates, so quit both before updating. Copies that share one data folder take
turns: the next one is updated once the last one has been opened again, or after a
week.

## Your data

Everything is in one folder. Settings shows where it is.

| System | Folder |
| --- | --- |
| Linux | `~/.local/share/tangle` |
| macOS | `~/Library/Application Support/tangle` |
| Windows | `%APPDATA%\tangle` |

Each board is one JSON file in `boards/`. Cookies and logins are in
`profile/`. Set `TANGLE_HOME` to keep it all somewhere else.
