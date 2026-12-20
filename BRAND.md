# Tangle Browser brand

The look, the mascot and the voice of Tangle Browser. The files are in `brand/`.

**Status:** designed, not applied. The app still uses its first colours and
icon, and there is no landing page yet. "In the app" and "On the landing page"
below say what changes when it is applied.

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
| Panel | `#1D2040` | Toolbar, sidebar, menus |
| Card | `#23274A` | Card headers |
| Edge | `#343968` | Borders |
| Dot | `#2B2F58` | The dotted grid |
| Chalk | `#F6F1E7` | Text on Night |
| Soft | `#D9D6EA` | Long paragraphs on Night |
| Dim | `#A9ADCB` | Quiet text |
| Loose | `#6F74A8` | A thread you are not on. An outline that has to be found. |
| **Thread** | `#FF5A4A` | The brand. Main buttons, the thread you are on, focus. |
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
| Tab closed | Page closed. The thread stays. |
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

Not done yet. What changes:

| Today (`src/app/mod.rs`) | Becomes |
| --- | --- |
| `BG` | Night |
| `DOT` | Dot |
| `CARD` | Card |
| `CARD_EDGE`, `PANEL_EDGE` | Edge |
| `PANEL`, window fill | Panel |
| Extreme background | Deep |
| `TEXT` | Chalk |
| `DIM` | Dim |
| `ACCENT` | Thread |
| `EDGE` (a link at rest) | Loose |
| `ICE` | Ice |
| Note colours: yellow, green, blue, pink, purple, gray | Sun, Mint, Sky, Pink, Lilac, Fog |
| The delete button's red | Ember |

- **Notes** become a solid yarn colour with Night text. Today they are a dark
  card with a tint and a coloured strip.
- **Fonts**: Fredoka and Nunito ship inside the app. Today it reads Inter or
  Noto from the system. `strong()` becomes Fredoka 600 for 16 pixels and up
  and Nunito 800 below.
- **Icon**: `src/icon.rs` draws the icon cut of the curve on a Thread card, in
  code as it does today.
- **Name**: the window title and the app-menu entry say Tangle Browser. The
  sidebar shows the mark beside `tangle`.
- **Words**: the welcome board, the empty board ("Nothing here yet. Pull a
  thread.") and the toasts take the voice above.
- **Bobbin** sits on the empty board, and nowhere a page is being read.

## On the landing page

Not built yet. The design is one page, and the page is a board: Night with the
dotted grid from top to bottom, and one thread that runs the whole way down,
looping between the parts. It tells one night's rabbit hole, with a time on
every stop.

1. **The lead.** The line, two sentences on what it is, the button (Get
   Tangle), and a small board that grows: three pages, two links, a note and
   Bobbin. A visitor can start it over and click the links in the cards to grow
   it themselves.
2. **Meanwhile, in a normal browser.** A tab bar squeezed until each tab shows
   two letters. "Which one was the bridges thing?"
3. **11:04 pm. It starts with one page.** Drawn as a page card, with what you
   can do to a card: move, resize, tie, read full size.
4. **11:19 pm. Then one link.** The keys, drawn as keys: Ctrl and click, middle
   click, Alt and left.
5. **12:02 am. You have a thought.** Drawn as a Sun note, written the way notes
   are written, with the six colours.
6. **12:41 am. You find a keeper.** Drawn as a frozen card, with frost. Below
   it, Bobbin dozing: pages that are not looked at go to sleep.
7. **1:30 am. By now it is a mess.** A tangled little board and one button,
   Arrange as tree, that really sorts it.
8. **2:07 am. How did I get here?** "Like this", and the night as a trail of
   five stops. Then three facts: it is still here tomorrow, Ctrl+K finds
   anything, copy the board as Markdown.
9. **What is in it.** A label in the style of a food label: Rust, egui,
   Chromium, and none of Electron. Beside it, "Built the stubborn way."
10. **Pull the thread.** The install commands, where the thread ends, and
    plainly that it runs on Linux today.
11. Bobbin winking, a line inviting issues and pull requests, and the licence.

Each stop is drawn as the thing it describes, so no two parts share a layout.
One action on the page, repeated: Get Tangle. The moving parts work without a
script, and nothing moves for a reader who asks for reduced motion.

Still to fill in: the repository address and the licence.
