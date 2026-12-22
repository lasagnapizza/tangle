# Tangle Browser brand

The look, the mascot and the voice of Tangle Browser. The files are in `brand/`.

**Status:** the app wears it, and the landing page is built in `site/`. It
still needs the repository address and the licence.

## Name

- The product is **Tangle Browser**. Use the full name in titles and the first
  time it comes up, then **Tangle**.
- In the logo the name is lowercase: `tangle browser`. Nowhere else.
- The command, the data folder and the environment variables stay `tangle` and
  `TANGLE_*`.

## The idea

Browsing is not a row of tabs. One page leads to another, and the path between
them is the part you forget. Tangle keeps that path: every page is a card, and
every link you follow leaves a thread back to where you were.

So the brand is the thread. One red line draws the logo, the mascot and the
links between cards.

Line to lead with: **The browser that knows how you got here.**

Others that fit:

- Tabs forget. Threads don't.
- Get lost on purpose, then follow the thread back.
- Every page is a card. Every link leaves a thread.

## Logo

The mark is a thread that loops twice on its way somewhere else. Each loop is
an eye and the dip between them is a smile.

| File | Use |
| --- | --- |
| `brand/lockup.svg` | The mark and the name, on Night or any dark ground. The default. |
| `brand/lockup-light.svg` | The same on Chalk or white. |
| `brand/mark.svg` | The mark alone, on dark. |
| `brand/mark-light.svg` | The mark alone, on light. |
| `brand/mark-mono.svg` | One colour, taken from `currentColor`. Stamps, stickers, embroidery. |
| `brand/icon.svg` | The app icon, 48 pixels and up. |
| `brand/icon-32.svg` | The app icon from 24 to 47 pixels: a thicker line. |
| `brand/icon-16.svg` | Under 24 pixels: thicker again, no pupils. |

Rules:

- Leave one eye of empty space around the logo.
- Draw it as one stroke with round ends, in one colour.
- The two loose ends stay open. Never tie them together.
- Never tilt it, and never give it a body.
- On Thread, the line is Chalk and the pupils are Night.
- On a light ground Thread is for the mark only. It is too pale there for text
  (2.7 to 1 on Chalk).

The mark is a curve, so anything can draw it:

```
x(t) = a*t - bx*sin(t)      y(t) = -by*cos(t)      t from -ext*pi to (2 + ext)*pi
```

| Cut | a | bx | by | ext | Used for |
| --- | --- | --- | --- | --- | --- |
| Wide | 0.92 | 2.35 | 2.1 | 0.8 | The mark and the lockups |
| Icon | 0.78 | 2.2 | 2.15 | 0.82 | The app icon, which is squarer |

`python3 brand/make.py` draws every file in `brand/` again from those numbers.
With `--font` and the Fredoka variable font it also draws the lockups, with the
name turned into outlines.

## Bobbin

The mark is also the mascot. Bobbin is the loose thread you leave behind when
you follow a link.

| Mood | File | When |
| --- | --- | --- |
| Curious | `brand/bobbin-curious.svg` | The default. Looks where you are heading. |
| Looking back | `brand/bobbin-back.svg` | Back, undo, where you came from. |
| Pleased | `brand/bobbin-pleased.svg` | Saved, installed, done. |
| Dozing | `brand/bobbin-dozing.svg` | A page that went to sleep. |
| Startled | `brand/bobbin-startled.svg` | A dead link or an error. |
| Wink | `brand/bobbin-wink.svg` | A tip, or an undo that worked. |

Rules:

- Bobbin is the thread, not a creature holding one. No arms, no legs, no speech
  bubbles.
- It looks at what matters: the new card, the button, the way back.
- One Bobbin per screen.
- It shows up when a place is empty or something went sideways. It stays out of
  the way while you read.

## Colour

A night sky, one red thread and a drawer of yarn. `brand/tokens.css` has these
as CSS variables.

| Name | Hex | For |
| --- | --- | --- |
| Deep | `#0F1123` | Wells and inputs |
| Night | `#15172B` | The canvas and the page |
| Panel | `#1D2040` | What floats over the board: pills, menus, dialogs |
| Card | `#23274A` | Card headers |
| Edge | `#343968` | Borders |
| Dot | `#2B2F58` | The dotted grid |
| Chalk | `#F6F1E7` | Text on Night |
| Soft | `#D9D6EA` | Long paragraphs on Night |
| Dim | `#A9ADCB` | Quiet text |
| Hover | `#242850` | A row under the pointer |
| Row | `#2A2E58` | The row that is picked, and buttons |
| Faint | `#50558C` | A button that does nothing right now |
| Loose | `#6F74A8` | A thread you are not on. An outline that has to be found. |
| **Thread** | `#FF5A4A` | The brand. Main buttons, the thread you are on, focus. |
| Thread, lit | `#FF9A8E` | A link that is picked, a card pointed at from the outline |
| Sun | `#FFC94A` | Yarn |
| Mint | `#4FD8B0` | Yarn |
| Sky | `#62B8FF` | Yarn |
| Pink | `#FF8FC0` | Yarn |
| Lilac | `#B8A4FF` | Yarn |
| Fog | `#A9ADCB` | Yarn |
| Ice | `#9BDCF5` | Frozen pages |
| Ember | `#C92D42` | Delete, with Chalk text |

How to use them:

- Thread is one colour doing one job. If two things on a screen are Thread, one
  of them is the thread you are on and the other is the main button.
- Yarn colours are for notes and for threads that are not the one you are on.
  A note is a solid yarn colour with Night text.
- Text on Thread or on any yarn colour is Night, never Chalk.
- Edge is decoration (1.6 to 1 on Night). A control that has to be found by its
  outline uses Loose or brighter.
- Ember is close to Thread on purpose, so a delete button also says what it
  deletes in words.

Measured contrast: Chalk on Night 15.7, Dim on Night 8.0, Dim on Card 6.5,
Thread on Night 5.7, Night on Thread 5.7, Night on the yarn colours 8.0 to
11.5, Chalk on Ember 4.7, Loose on Night 4.0.

There is no light theme yet. The light lockup and mark exist so the logo can
sit on paper and on other people's pages.

## Type

| Face | For | Weights |
| --- | --- | --- |
| Fredoka | Headlines, buttons, the name, note headings | 500, 600, 700 |
| Nunito | Everything you read or click | 600, 700, 800 |
| JetBrains Mono | Code and commands | 500 |

All three are under the SIL Open Font License and are on Google Fonts.

| Style | Face | Size and line height |
| --- | --- | --- |
| Display | Fredoka 600 | 62 / 1.04 |
| Heading | Fredoka 600 | 36 to 48 / 1.05 |
| Small heading | Fredoka 600 | 20 to 26 / 1.1 |
| Body | Nunito 600 | 17 to 20 / 1.5 |
| Interface | Nunito 700 | 13.5 |
| Label | Nunito 800, capitals, spaced 0.12em | 11.5 |
| Code | JetBrains Mono 500 | 14 / 1.75 |

Fredoka is for 16 pixels and up. Below that, Nunito at 700 or 800 reads better.

## Voice

Friendly, plain, a little cheeky.

- **Plain first.** Say what happened, then what you can do about it.
- **One wink per screen.** A joke is a treat. Two is a bit.
- **Thread words are for links.** Thread, pull, follow, loose end, tangle.
  Never for a warning. Anything that deletes or loses work is said straight.
- Sentence case. "You", never "the user". No exclamation marks.

| Instead of | Say |
| --- | --- |
| No items | Nothing here yet. Pull a thread. |
| Tab closed | Page closed. Undo brings it back. |
| ERR_NAME_NOT_RESOLVED | This thread goes nowhere. Check the address? |
| Operation completed successfully | Saved to Downloads. |
| Are you sure? | Delete "Weekend trip"? Its 12 cards go with it. |
| Page frozen | Frozen. It stays exactly like this. |

## Threads and shape

- A link between two cards is a thread: one smooth curve, round ends, a dot
  where it leaves and an arrow where it lands.
- The thread you are on is Thread. Every other one is Loose, or a yarn colour.
- In pictures a thread may carry one loop. In the app, threads stay plain.
- Corners are round: 13 pixels on cards, 22 to 28 on panels, a full pill on
  buttons and toasts.
- The canvas is Night with a dotted grid in Dot.
- Motion: a thread draws itself from where it starts. Bobbin may blink or
  follow the pointer. Nothing moves when the reader asks for reduced motion.

## In the app

The colours, the fonts and egui's style are in `src/app/theme.rs`, under the
names used here: `NIGHT`, `PANEL`, `CARD`, `EDGE`, `CHALK`, `DIM`, `LOOSE`,
`THREAD` and so on. Its tests hold every pair of text and ground to 4.5 to 1.

- **Notes** are a solid yarn colour with Night ink. The six are Sun, Mint, Sky,
  Pink, Lilac and Fog, in the order boards have always saved them.
- **Threads**: the way back from the card in use, every link from the first
  page to it, is Thread. A note's tie is the note's yarn colour. Every other
  link is Loose. A link that is itself picked is Thread, lit.
- **Fonts**: Fredoka and Nunito ship in the binary, one file each. A weight is
  a setting on the same file. Nunito 600 is the text, Nunito 800 the small
  titles, Fredoka 600 the headings from 16 pixels up and Fredoka 700 the name.
- **Icon**: `src/icon.rs` draws the icon cut of the curve on a Thread card, in
  code. The curve is in `src/mark.rs`.
- **Name**: the window and the app-menu entry say Tangle Browser. Top left, the
  mark sits beside the board's name. Settings shows it beside `tangle`.
- **Bobbin** sits on an empty board ("Nothing here yet. Pull a thread.") and
  nowhere a page is being read.
- **Shape**: cards have 13 pixel corners, floating panels 14 to 24. The pieces
  that float over the board are pills, and so are toasts. What a toast offers
  is its one Thread button.

Closing a page removes its links today, so the app says "Closed" and offers
Undo. It does not say the thread stays.

## On the landing page

It is in `site/`: one static page with no build step. It loads one thing from
elsewhere, the script that counts visits and downloads. The page is a board: Night with the dotted grid from top to
bottom, and one thread that runs the whole way down, looping between the
parts. It tells one night's rabbit hole, with a time on every stop.

1. **The lead.** One centred column: the line, two short sentences, the button
   (Get Tangle), and under them, wide, the film: one night in the app itself,
   in half a minute, with real websites in the cards, from an empty board to
   the thread that leads back.
2. **Meanwhile, in a normal browser.** A tab bar squeezed until each tab shows
   two letters. "Which one was the bridges thing?"
3. **11:04 pm. It starts with one page.** Drawn as a page card, with what you
   can do to a card: move, resize, tie, read full size.
4. **11:19 pm. Then one link.** The keys, drawn as keys: a click, a middle
   click, Alt and left.
5. **12:02 am. You have a thought.** Drawn as a Sun note, written the way notes
   are written. The six colour dots work: pick one and the note takes it.
6. **12:41 am. You find a keeper.** Drawn as a frozen card, with frost. Below
   it, Bobbin dozing: pages that are not looked at go to sleep.
7. **1:30 am. By now it is a mess.** A tangled little board and one button,
   Arrange as tree, that really sorts it.
8. **2:07 am. How did I get here?** "Like this", and the night as a trail of
   five stops. Then three facts: it is still here tomorrow, Ctrl+K finds
   anything, copy the board as Markdown.
9. **What is in it.** A label in the style of a food label: Rust, egui,
   Chromium, and none of Electron. Beside it, "Built the stubborn way."
10. **Pull the thread.** Where the thread ends it ends in three: a download
    card each for Linux, Windows and macOS, tied to the heading the way three
    cards opened from one are. Under them, the commands to build from
    source, folded away.
11. Bobbin winking, a line inviting issues and pull requests, and the licence.

Each stop is drawn as the thing it describes, so no two parts share a layout.
One action on the page, repeated: Get Tangle.

- The parts you can play with (the note's colours, the tree) are hidden
  checkboxes and radio buttons with labels. They need no script and work from
  the keyboard.
- The page's own script does three things. It draws each stretch of
  thread to the page's real width and lets it out along its own length as you
  scroll to it, the way a thread is pulled. It picks out the download for the
  visitor's computer: that thread stays Thread, the other two go Loose like a
  link you are not on, and Bobbin sits on that card. And it plays the film,
  silent and in a loop, while the film is on screen. Without the script the
  thread is simply there, whole, the three downloads are alike, and the film is
  a plain player.
- Where the browser can, each stop arrives as you scroll to it. Nothing moves
  for a reader who asks for reduced motion except the film, which is silent
  and has a Pause button. The film waits for Play only when the browser asks
  to save data.
- `site/lockup.svg` and `site/favicon.svg` are copies of `brand/lockup.svg` and
  `brand/icon.svg`. The two fonts in `site/fonts` are the brand's, cut down to
  Latin letters. `site/og.png` is the picture a shared link shows.
- `site/film.mp4` is the film and `site/film.webp` its first frame, shown until
  it plays.

The download buttons point at the latest release on GitHub
(`releases/latest/download/` and the file's name).

Visits and downloads are counted with Umami, served from
`good.lasagna.pizza`. Each download link sends a `download` event that names
its system and its file. Only the page at `tangle.lasagna.pizza` counts: a
copy somewhere else, or a local preview, sends nothing.
