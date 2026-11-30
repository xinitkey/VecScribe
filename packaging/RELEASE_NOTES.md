Hand-written notes on a Grbl pen plotter.

![VecScribe while writing](https://raw.githubusercontent.com/xinitkey/VecScribe/main/docs/demo.gif)

**New in 0.3.4**

- **Tables from files.** Excel (.xlsx), OpenDocument (.ods), CSV, Word and PDF, with merged
  cells, dates and numbers the way the spreadsheet shows them. Cells copied from a spreadsheet
  can be pasted into the text; a photo of a page keeps its tables.
- **Table editor.** Add, move and delete columns and rows, set widths, merge, split, align,
  undo. *Edit its text and tables* turns an opened file into a text that can be changed.
- **Better layout.** Every line is drawn once, wide tables get smaller letters before words
  break, long ones go on over the next sheets under their header.

Version 0.3.0 and later update themselves: press *Update*. PlotScribe (before 0.3.0) does not
find this version: download it once, your calibration and settings are taken over.

| System | File |
|---|---|
| Windows 10/11 | `VecScribe-windows-x64.exe` |
| macOS, Apple silicon | `VecScribe-macos-arm64.tar.gz` |
| macOS, Intel | `VecScribe-macos-x64.tar.gz` |
| Linux x64 (glibc 2.35+) | `VecScribe-linux-x64.tar.gz` |
| Linux ARM64 | `VecScribe-linux-arm64.tar.gz` |
| Any, with Python 3.10+ | `pip install` the `.whl` |

Start the file and the interface opens at `http://localhost:8765`. No plotter? Choose
`demo` as the port.

The builds are not signed. On Windows press *More info*, then *Run anyway*. On macOS
run `xattr -d com.apple.quarantine VecScribe VecScribe-bridge` in the folder first.

`VecScribe-bridge` (or `bridge.py`) goes on the computer the plotter is plugged into
when VecScribe runs on another one. It has no password: listen on a VPN address.

Keep a hand near the power switch while calibrating: the plotter has no limit switches.
