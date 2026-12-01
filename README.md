<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo-dark.svg">
    <img src="docs/logo-light.svg" alt="VecScribe" height="92">
  </picture>
</p>

<p align="center">Hand-written notes on a Grbl pen plotter</p>

<p align="center">
  <a href="https://github.com/xinitkey/VecScribe/actions/workflows/tests.yml"><img src="https://github.com/xinitkey/VecScribe/actions/workflows/tests.yml/badge.svg" alt="tests"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-1d46c4" alt="MIT license"></a>
  <img src="https://img.shields.io/badge/python-3.10%2B-1d46c4" alt="Python 3.10+">
</p>

<p align="center"><b>English</b> · <a href="README.ru.md">Русский</a></p>

<p align="center"><img src="docs/demo.gif" alt="A note is typed, the plotter is connected and writes it; the sheet on screen fills with ink" width="920"></p>
<p align="center"><sub>The interface while a sheet is written: the plan in pencil, finished strokes in ink, the red ring is the pen. Recorded with the built-in demo plotter, sped up.</sub></p>

Type Markdown, or open a Word, Excel, PDF or text file, a photo or an engineering drawing. See
it on your own notebook sheet. Let the plotter write it.

- **Looks written.** Single-line fonts, optical spacing, slant, no two letters quite alike,
  joined ones if you like, Russian and Latin hyphenation.
- **Sits on the grid.** Baselines land on the printed lines of grid or ruled
  notebooks. Headings, lists, tables, quotes, formulas with fraction bars, roots and
  matrices, pictures between the lines.
- **Draws, too.** Photos as lines, waves, hatching or shading. DXF, SVG and PDF drawings true to
  scale, with line types, thick lines and technical lettering.
- **Does not crash the carriage.** Cheap plotters have no limit switches, so every
  program is checked before it is sent, and the first error stops the job.
- **Shows the pen live.** The sheet on screen fills with ink as the plotter writes.

| While writing | Dark theme | Calibration |
|---|---|---|
| ![Writing a sheet](docs/writing.jpg) | ![Dark theme](docs/dark.jpg) | ![Calibration](docs/calibration.jpg) |

## Install

Download a file for Windows, macOS or Linux from
[Releases](https://github.com/xinitkey/VecScribe/releases/latest) and start it. Or, with
Python 3.10 or newer:

```
pip install git+https://github.com/xinitkey/VecScribe
vecscribe
```

The page opens at `http://localhost:8765`. No plotter yet? Choose `demo` as the port.

The files are not signed, so Windows and macOS ask before the first start. Windows: *More info*,
then *Run anyway*. macOS: *Privacy & Security* in the settings, then *Open Anyway*. For macOS there
is an application (`.app.zip`) and a program for the terminal (`.tar.gz`).

**Updates.** A downloaded program tells when a new version is out: press *Update*, it
downloads, checks and replaces itself and comes back on the same page, with the text
you were writing. It never installs anything unasked or while the plotter draws. To
look, it asks GitHub for the latest release and sends nothing about you; the
*Updates* section turns that off. A pip install shows a link instead.

## First run

On the first start a tutorial leads from connecting to the first written sheet; the
*Tutorial* button opens it again. It also works with the simulated plotter.

Developed on a Grbl_ESP32 1.3a plotter; other Grbl 1.1 boards speak the same
protocol. Choose the port and press Connect; for a bridge choose *Another address…* and
type `socket://host:7000`. Connecting only reads, nothing moves. Then press **Set up** and
keep a hand near the power switch.

1. **Pen.** It moves 1 mm and you say which way it went. Then lower it step by step until
   it writes. If it hops back up by itself, the board releases its motors: press *Keep
   the motors on*. They then hold the pen while the program is connected; disconnecting or
   *Quit the program* puts the board's setting back and lets them cool down.
2. **Axes.** Put the carriage in the middle of the sheet. It moves 6 cm to each side and
   back, and every time you answer where it went; answers that disagree are asked again.
   Then drive it to two corners with the arrows, which measures the area: what the plotter reaches, not the sheet. Nothing here
   trusts `$3` or `$130`/`$131`.
3. **Zero.** Park the carriage at the sheet corner, pen up, *Set here*. Repeat after
   every connect. *Trace outline* follows the sheet with the pen up.

All numbers can also be typed under *Calibration*.

Then *Write sheet 1*. **STOP** resets the controller at once; nothing is sent after
it until you press Unlock. *Cancel* lifts the pen and goes home.
Without *Go to zero after a sheet* the raised pen stays where it ended, after a cancel, too.

**Go on later.** A sheet that was cancelled, stopped or lost its connection can be gone on with,
also after a restart: the program shows what should be on the paper, you move the border if
it looks different, and the pen writes from there. *Part of the sheet* writes only what you
draw a box around. The computer does not fall asleep while a sheet is written, and tells
you when it is done if you want it to. The text you write is kept by itself, under *My notes* by
name and with its earlier versions.

## What you can write

| Source | Result |
|---|---|
| `# Title`, `## Part` | centred title, underlined heading |
| `**bold**`, `*italic*`, `~~no~~` | underline, wavy line, strike |
| `- item`, `1. item`, `- [ ] task` | lists and boxes |
| `> quote`, `\| a \| b \|` | side bar, ruled table |
| `$x^2 \leq \frac{a}{b}$` | formula in a line |
| `$$\int_0^1 x\,dx$$` | formula on a line of its own |
| `![Fig. 1](cat.jpg){width=60}` | picture with a caption |
| `-> text ->`, `-> text <-` | right, centred |
| `\newpage` | next sheet |

**Formulas.** LaTeX as notes use it: fractions, roots, sums and integrals with limits, matrices,
systems, vectors, braces, arrows. Formulas of a Word file are read as they are. A command the
program does not know is reported, never dropped in silence.

**Pictures in the text.** *Insert a picture*, or paste or drop one into the text field: a photo, DXF or
SVG. Its button below the text sets the width, the place, the caption and how it is drawn.
Pictures of a Word or PDF file come along; a box switches them off.

**QR codes and graphs.** A fenced block with the word `qr` holds what the code says, one with the
word `graph` holds functions, such as `y = sin(x)`, and ranges, such as `x: -6..6`.

**On the sheet itself.** Drag a corner of a picture, QR code, graph, formula, table or photo to
change its size, and the border between two columns; drag a picture, QR code, graph or table to a
side. Double click opens it, Delete removes it, Ctrl+Z takes it back: all of it stands in the text.
Double click on a word leads to it in the text. Rulers count centimetres from the corner; the
buttons under the sheet, or Ctrl and the wheel, bring it nearer. A file may be dropped anywhere.

**Tables.** Open an Excel, OpenDocument or CSV file, a Word or PDF document with tables, or
paste cells from a spreadsheet into the text field. *Edit its text and tables* turns any of
them into a text you can change, and every table in the text has a button that opens an
editor: add, move and delete columns and rows, set widths, merge cells, align. A table that
is too wide gets smaller letters; a long one goes on over the next sheets under its header.

A PDF can be re-written by hand, traced as it looks, or taken as a drawing. A scan has no
text, so it can only be traced.

**Photos.** The program tells a drawing from a photo. *Pen drawing* for portraits and paintings,
*contours* for a portrait in minutes, *lines* for drawings, diagrams and handwriting, *waves* and *hatching*
for a look of their own, *shading* for a drawing worked out until the dark is really dark (a full sheet takes
about an hour); the whole picture, or the sheet filled by cutting its edges or stretching it.
*Read the text* turns a photo of a page into text you can correct and have
written by hand. The computer reads it itself, nothing is uploaded: macOS and Windows
bring the reader along, on Linux install `tesseract-ocr`.

**Drawings.** DXF, SVG and vector PDF, at a scale you choose (1:1, 1:2, …) or as large as
the sheet allows. Dashes stay dashes, thick lines are drawn in two passes, arrow heads
are filled. The lettering is written in a technical font after GOST 2.304.

<p align="center"><img src="docs/drawing.png" alt="A flange in two views with dimensions, hatching, centre lines and technical lettering" width="620"></p>

## Fonts

Bundled: Caveat, Neucha, Pangolin, Shantell Sans, Playpen Sans, Yomogi, Klee One, Great Vibes and
Propis (after Marck Script), traced to single
lines, all under the SIL Open Font License, and a technical font after GOST 2.304. Add any TTF or OTF in the interface (or
`vecscribe fonts --add file.ttf`); it stays on your computer. Stroke fonts are plain
JSON, see [strokefont.py](src/vecscribe/fonts/strokefont.py).

## Plotter on another computer

`src/vecscribe/bridge.py` is one file that needs only pyserial. Copy it to the
computer the plotter is plugged into:

```
py -m pip install pyserial
py bridge.py --port COM3 --listen ADDRESS_OF_THIS_PC:7000
```

A plain serial-to-TCP bridge makes the pen stutter, because the controller buffers
only 127 bytes. This one queues next to the plotter, lifts the pen if the link drops,
and works with other Grbl senders too. It has no password: listen on a VPN address.

## Command line

```
vecscribe write lecture.md --dry-run       g-code and a picture, no plotter
vecscribe write lecture.pdf --pages 1-3 --port COM3
vecscribe write grades.xlsx --pages 1 --port COM3
vecscribe write part.dxf --drawing scale=0.5 --port COM3
vecscribe write face.jpg --photo mode=waves --dry-run
vecscribe query --port COM3                read-only status and settings
vecscribe profile --set pen.z_down=3.5
```

## How it keeps things safe

- Only a short list of commands may be sent: `G0 G1 G4 G17 G21 G54 G90 G94`,
  `M3 M5 M7 M8 M9`. No arcs, offsets, homing or `$` settings.
- Every coordinate must be on the sheet and within the measured travel. Anything else
  is refused, never clamped.
- No fast moves with the pen down; every program ends with the pen up.
- `error`, `ALARM`, a reset or silence stops the job. A failed line is never skipped:
  it may be the one lifting the pen.
- The page answers only to this computer, and not to other web sites.

## Development

```
git clone https://github.com/xinitkey/VecScribe && cd VecScribe
pip install -e ".[dev]"
pytest
```

All tests run without hardware, against a simulator that behaves like the real board
(down to answering CRLF with two `ok`). The layers, from pure to impure: `document`,
`layout`, `fonts` → `geometry` → `gcode` → `device` → `studio` → `server`, `cli`.

## License

Code and the technical font: [MIT](LICENSE). The other bundled fonts: SIL OFL 1.1, texts
next to the fonts.

VecScribe was called PlotScribe before 0.3.0. It grew out of work on [CNCDraw](https://github.com/jiangmuran/CNCDraw) by
jiangmuran. It contains no code or fonts from it.
