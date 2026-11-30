Hand-written notes on a Grbl pen plotter.

![VecScribe while writing](https://raw.githubusercontent.com/xinitkey/VecScribe/main/docs/demo.gif)

**New in 0.3.2**

- **Engineering drawings.** DXF, SVG and vector PDF, true to scale: line types, thick lines
  in two passes, filled arrow heads, hatching, dimensions. Lettering in a new technical font
  after GOST 2.304.
- **Photos.** Drawn as lines, waves or hatching.
- **Text of a photo.** A photo of a page becomes text to correct and to write by hand. The
  computer reads it itself, nothing is uploaded.
- **Pause.** It finishes the stroke and lifts the pen. While paused the pen heights, speeds
  and axes can be changed and the zero set anew; what is left is planned again with them.
- The sheet on screen is no longer stretched in a low window.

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
