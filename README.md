<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo-dark.svg">
    <img src="docs/logo-light.svg" alt="VecScribe" height="92">
  </picture>
</p>

<p align="center">Handwritten notes on a pen plotter</p>

<p align="center">
  <a href="https://github.com/xinitkey/VecScribe/actions/workflows/rust.yml"><img src="https://github.com/xinitkey/VecScribe/actions/workflows/rust.yml/badge.svg?branch=main" alt="checks"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-1d46c4" alt="MIT license"></a>
</p>

<p align="center"><b>English</b> · <a href="README.ru.md">Русский</a></p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/window-dark.png">
    <img src="docs/window.png" alt="The window of VecScribe: the text on the left, the sheet as it will look in the middle, the plotter on the right" width="920">
  </picture>
</p>

VecScribe turns a text, a table, a photo or a drawing into lines and has a pen plotter write them on a sheet of your
notebook. You see the sheet before anything moves. It runs on Windows, macOS and Linux, in Russian and English, and
works without a plotter too: a simulated one is built in.

## What it can do

- **Write notes.** Type Markdown or open a TXT, Word, Excel, OpenDocument, CSV or PDF file. Letters are single
  strokes, no two quite alike, and stand on the lines of your grid or ruled paper.
- **Formulas, tables, graphs, QR codes.** Formulas are typed as LaTeX or read from Word. Tables have an editor of
  their own and go on over several sheets.
- **Draw photos** as lines, contours, waves, hatching, shading or a pen drawing.
- **Draw DXF, SVG and vector PDF drawings** to scale, with dashed and thick lines and technical lettering after GOST
  2.304.
- **Arrange things on the sheet.** Drag pictures and tables to any place, the text goes around them; pull an edge to
  change the size.
- **Read the text of a photo**, to correct it and have it written by hand. Your own computer does this.
- **Write in your own hand.** Write the letters on a squared notebook sheet, take a photo, and the program makes a font
  of them. No printer is needed.
- **Write like a person.** No letter is repeated exactly and the line wanders a little. The manner is yours to choose:
  neat, natural or careless.
- **Change pens.** Headings, formulas, tables and pictures can each have a pen of their own. The plotter stops and asks
  for it.
- **Keep your texts** by name and with earlier versions, in *My notes*, and search in all of them at once.
- **Save the sheets** as PDF or G-code, and all notes with the settings as one backup file.
- **Go on with a sheet** that was cancelled or broke off, also after the program was closed.

<p align="center"><img src="docs/drawing.png" alt="A flange in two views with dimensions, hatching, centre lines and technical lettering" width="560"></p>

Ten fonts with single-line letters are included. Add your own TTF or OTF font and it is turned into single lines; it
stays on your computer.

## Download

Take the file for your system from the [latest release](https://github.com/xinitkey/VecScribe/releases/latest).
Nothing else has to be installed.

| System | File |
|---|---|
| Windows 10 and 11 | `VecScribe-setup-windows-x64.exe` installs the program, no administrator password is needed.<br>`VecScribe-windows-x64.exe` is the same program as a single file that needs no installing. |
| Mac with Apple silicon | `VecScribe-macos-arm64.app.zip` |
| Mac with an Intel processor | `VecScribe-macos-x64.app.zip` |
| Linux on x64 | `VecScribe-linux-x64.tar.gz` |
| Linux on ARM64 | `VecScribe-linux-arm64.tar.gz` |

macOS 11 or newer is needed, and on Linux glibc 2.35 (Ubuntu 22.04 or newer) with a desktop. The other files of a
release are for special cases: the [command line](#command-line) and a [plotter on another
computer](#plotter-on-another-computer).

### The first start

The programs are not signed with a paid certificate, so the system asks before it opens them for the first time.
Download them only from the page above; `SHA256SUMS.txt` there holds the checksums.

- **Windows.** "Windows protected your PC" appears: press *More info*, then *Run anyway*.
- **macOS.** Unpack the archive, move VecScribe to *Applications* and open it. macOS refuses. Open *System Settings*,
  *Privacy & Security*, scroll down and press *Open Anyway* next to VecScribe, then confirm. This is needed once.
- **Linux.** Unpack the archive and start `VecScribe`. If it does not start with a double click, make it executable:
  `chmod +x VecScribe`. To use a plotter you may have to join the group that owns the port, on Ubuntu and Debian
  `sudo usermod -aG dialout $USER`, and log in again. If no window opens, some libraries of the desktop may be
  missing: `sudo apt install libxkbcommon-x11-0 libx11-xcb1 libxcursor1 libxi6 libxrandr2`.

The buttons that open files use `zenity` or `kdialog` on Linux; dropping a file on the window works without them.
Reading the text of a photo needs `tesseract-ocr` there; Windows and macOS have a reader of their own.

### New versions

The program asks GitHub now and then whether a new version is out and shows a link to it. It downloads and installs
nothing by itself. The check can be switched off in the settings.

## Try it without a plotter

1. Start the program. It shows the terms, and asks whether it may send statistics; *Do not send* changes nothing in
   how it works. After that a tutorial is offered.
2. Type a few words. The sheet in the middle shows how they will look.
3. Press *Start simulator* on the right, then *Set here* and *Write sheet 1*. The sheet fills with ink the way a real
   plotter would write it.

## With a plotter

What the plotter must have:

- a control board with **GRBL 1.1**, connected by USB. VecScribe is developed on a Grbl_ESP32 1.3a board; other boards
  with GRBL 1.1 speak the same protocol but have not all been tried. Boards with other firmware (EBB of the AxiDraw,
  Marlin) do not work;
- two axes, one along each edge of the sheet;
- a pen that is lifted by a motor (Z axis) or by a servo (`M3 S`).

Limit switches are not needed: the program does not rely on them.

Choose the port and press *Connect*; nothing moves yet. Then press *Set up* and keep a hand near the power switch.
Small moves are made, and you answer what the pen and the carriage did. So the program learns how high the pen is
lifted, which way the axes go and how far the carriage reaches. This is done once. After every connection put the
carriage at the corner of the sheet and press *Set here*. *Trace outline* follows the edge of the sheet with the pen
up, a good check before the first line.

**Safety.** Every program is checked before it is sent: only a few commands are allowed, and only within the sheet and
the measured area. The first error stops the work. *STOP* halts the plotter at once, but does not replace the power
switch. Do not leave a working plotter alone.

**Sleep.** When nobody has used the plotter for 15 minutes its motors are switched off, so that they do not stay hot;
the settings take 1 to 90 minutes. They are also let go when the program closes or fails. Any command wakes the
plotter; set the zero again then. A paused sheet is held for 90 minutes at most.

**Several pens.** Under *Pens* on the left choose what writes the text, the headings, the formulas, the lines of tables
and the pictures. The plotter writes everything of one pen, lifts it, goes back to the zero and asks for the next one.
Change it at the same height without moving the carriage and press *The pen is in, go on*. The motors must hold the
carriage meanwhile: if the board releases them, press *Keep the motors on* where the plotter is set up.

## A font from your handwriting

You need a sheet of a notebook with 5 mm squares, a ruler and a dark pen. On the left, under the choice of the font, press
*Write in my handwriting*: the same steps are there, with a picture of the sheet.

1. Draw a frame on the lines of the paper, 27 squares wide and 34 high. Fill in squares in its top left corner: one on the
   sheet of Russian letters, two on that of digits and signs, three on that of Latin letters.
2. Write the letters as the picture shows, in the same order and the same rows. There is no need to count squares exactly,
   only leave some space between letters and between rows. Small letters are about one square high, capitals and digits
   two. Write as you always do, and skip what you do not need.
3. Photograph every sheet with the whole frame in the picture, and choose the photos. From above, near and in even light is
   best, but a picture taken at an angle is read too. The program shows the letters it has found and a line written with
   them. You can leave out those that failed. What your font does not have is written with the program's own.

When a sheet is filled in two or three times, its letters take turns and the writing looks more alive. A printed form will
do instead of a notebook: download it in the same place or let the plotter write it.

Your own computer reads the photos; they are not sent anywhere.

## Plotter on another computer

`VecScribe-bridge` goes on the computer the plotter is plugged into. For Windows it is a file of the release, for
macOS and Linux it is in the `.tar.gz`.

```
VecScribe-bridge --list
VecScribe-bridge --port COM3 --listen ADDRESS_OF_THIS_COMPUTER:7000
```

In VecScribe choose *Another address…* as the port and type `socket://ADDRESS_OF_THAT_COMPUTER:7000`. The bridge lifts
the pen when the connection is lost. It has no password: use it in your own network or over a VPN.

## Markup

| You type | You get |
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

A fenced block with the word `qr` holds what a QR code says, one with the word `graph` holds functions such as
`y = sin(x)` and ranges such as `x: -6..6`. The buttons above the text insert most of this.

## Hot keys

| Keys | What they do |
|---|---|
| Ctrl+P | write the sheet |
| Ctrl+Shift+P | pause and go on |
| Ctrl+. | STOP |
| Ctrl+O, Ctrl+N, Ctrl+Shift+O | open a file, new note, my notes |
| Ctrl+F, F3 | find and replace, next found |
| Ctrl+Shift+E | the sheets as PDF |
| Ctrl+= and Ctrl+- | everything in the window larger and smaller |
| Ctrl+/ | all of them |

On a Mac press Cmd instead of Ctrl. Each can be changed: *Settings*, *Hot keys*.

## Command line

On Windows this is `VecScribe-cli-windows-x64.exe`, on macOS and Linux `VecScribe` from the `.tar.gz`.

```
VecScribe write lecture.md --dry-run            G-code and a picture, no plotter
VecScribe write lecture.md --dry-run --pdf      the sheets as a PDF too
VecScribe write lecture.pdf --pages 1-3 --port COM3
VecScribe write part.dxf --drawing scale=0.5 --port COM3
VecScribe query --port COM3                     read-only status and settings
VecScribe write --help
```

## Your data

Texts, photos and drawings stay on your computer. Settings, notes and the calibration are in the folder `.vecscribe`
in your home folder; delete it to delete them. Over the internet goes only this:

- the question to GitHub whether there is a new version, which can be switched off;
- statistics, if you have allowed them: at most once a day the version, the system, the language and the country from
  the settings of the system, and how many sheets were written. *What is sent* in the settings shows it word for word;
- a report of a problem, if you write one and send it yourself.

The full texts: [terms](rust/packaging/legal/terms.en.md), [privacy](rust/packaging/legal/privacy.en.md),
[statistics](rust/packaging/legal/stats.en.md).

## Building from source

Rust 1.95 or newer, a C compiler and CMake are needed; with NASM photos open faster on x86 processors.

```
git clone https://github.com/xinitkey/VecScribe
cd VecScribe/rust
cargo run --release -p vecscribe-app
```

PDF files need the pdfium library; how to give it to the program, how the tests run and how the released files are
made is in [rust/README.md](rust/README.md).

Up to version 0.3.12 VecScribe was a Python program with its page in the browser. Its source is still in `src`: the
tests compare the strokes of both versions. It is not developed further.

## Licence

Code and the technical font: [MIT](LICENSE). The other fonts: SIL Open Font License 1.1. The licences of everything
the programs contain are in [THIRD-PARTY-LICENSES.txt](rust/packaging/THIRD-PARTY-LICENSES.txt).

VecScribe grew out of work on [CNCDraw](https://github.com/jiangmuran/CNCDraw) by jiangmuran. It contains no code or
fonts from it.
