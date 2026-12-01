Hand-written notes on a Grbl pen plotter.

![VecScribe while writing](https://raw.githubusercontent.com/xinitkey/VecScribe/main/docs/demo.gif)

**New in 0.3.12**

- On the sheet itself: pull a corner of a picture, QR code, graph, formula, table or photo to change its size, and the
  border between two columns; drag pictures, QR codes, graphs and tables to a side. A double click opens, *Delete*
  removes, *Ctrl+Z* takes back.
- Rulers in centimetres along the sheet; *Ctrl* and the wheel, or the buttons under it, bring it nearer.
- A double click on a word leads to it in the text. A file may be dropped anywhere on the page.
- A line like `width = 9` inside the content of a QR code no longer changes its size.
- Do not open a text with these in 0.3.11 or earlier: there the side of a QR code becomes part of what it says, a graph with a
  side is an error, and the size of a formula is written as text.

**0.3.11** brought:

- *Go to zero after a sheet* can be switched off: the raised pen stays where it ended.
- Safer with the plotter: a half-sent line of another program never runs, *Stop* overtakes a write that hangs, and an
  outline stops sooner after a cancel.
- Turned PDF pages, hidden Word text, nested SVG, 16-bit pictures and odd numbers in tables are read rightly; the
  lettering of DXF drawings no longer depends on the fonts of the computer.
- Settings written by a newer version no longer stop the program. If the pen is told to stay, 0.3.10 and earlier do not
  read the settings: tick *Go to zero* again before going back.

**0.3.10** brought:

- *Pen drawing*: portraits and paintings as a draughtsman would do them, with clear lines for the features and
  strokes that follow the form; *contours* does a portrait in minutes.
- The program tells a drawing from a photo and chooses how to draw it; before, every photo was traced like a diagram.

**0.3.9** brought:

- Five more fonts: Propis, Playpen Sans, Yomogi, Klee One, Great Vibes. *Samples* shows your words in all of them.
- *My notes*: texts kept by name, with earlier versions; nothing a person typed is lost when a file is read.
- A bar for bold, lists and headings, a palette of formulas, and keyboard shortcuts.
- QR codes and graphs of functions in a text.
- *Skip lines at the top* goes on with a sheet that is written already; *Start the ink* draws a snake on scrap paper.
- Handwriting, paper, grid and margins, pen, axes and speed can be put back to the defaults.
- The time of all sheets, and a question in the middle of the page when the next one is due.

**0.3.8** let the text of a picture put into the text be read, and lifted the pen at once after a cancel of a hold.

**0.3.7** brought:

- Real formulas: fraction bars, roots, limits, matrices, systems, vectors. Word formulas are read.
- Pictures between the lines of a text, also those of a Word or PDF file.
- Photos can be shaded until the dark is really dark.
- A sheet that was not finished can be gone on with, and a part of a sheet written alone.
- No two letters are quite alike; letters can be joined.
- The text is kept by itself, the computer stays awake while a sheet is written, and a notice
  tells when it is done.
- The Windows programs carry the logo; macOS has an application.

**0.3.6** put photos over the whole sheet, showed changes while a sheet is written and kept the
slanted lines of a photo.

**0.3.5** replaced Bad Script by Caveat and keeps points clear of figures.

**0.3.4** brought tables from Excel, OpenDocument, CSV, Word and PDF, and a table editor.

Version 0.3.0 and later update themselves: press *Update*. PlotScribe (before 0.3.0) does not
find this version: download it once, your calibration and settings are taken over.

| System | File |
|---|---|
| Windows 10/11 | `VecScribe-windows-x64.exe` |
| macOS, Apple silicon | `VecScribe-macos-arm64.app.zip`, for the terminal `VecScribe-macos-arm64.tar.gz` |
| macOS, Intel | `VecScribe-macos-x64.app.zip`, for the terminal `VecScribe-macos-x64.tar.gz` |
| Linux x64 (glibc 2.35+) | `VecScribe-linux-x64.tar.gz` |
| Linux ARM64 | `VecScribe-linux-arm64.tar.gz` |
| Any, with Python 3.10+ | `pip install` the `.whl` |

Start the file and the interface opens at `http://localhost:8765`. No plotter? Choose
`demo` as the port.

The builds are not signed. On Windows press *More info*, then *Run anyway*. On macOS
open the application once, then press *Open Anyway* under *Privacy & Security* in the settings
(for the terminal: `xattr -d com.apple.quarantine VecScribe VecScribe-bridge`).

`VecScribe-bridge` (or `bridge.py`) goes on the computer the plotter is plugged into
when VecScribe runs on another one. It has no password: listen on a VPN address.

Keep a hand near the power switch while calibrating: the plotter has no limit switches.
