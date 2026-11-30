Hand-written notes on a Grbl pen plotter.

![PlotScribe while writing](https://raw.githubusercontent.com/xinitkey/PlotScribe/main/docs/demo.gif)

**New in 0.2.0**

- A tutorial on the first start, from connecting to the first written sheet. The
  *Tutorial* button opens it again.
- Calibration step by step. The carriage moves 6 cm to each side from the middle of the
  sheet and you answer where it went; answers that disagree are asked again. The area is
  measured by driving to two corners, the pen height by lowering it until it writes.
- If the program does not come back after an update, the page says so and picks it up as
  soon as it is started again.

Version 0.1.1 updates itself to this one: press *Update*.

| System | File |
|---|---|
| Windows 10/11 | `PlotScribe-windows-x64.exe` |
| macOS, Apple silicon | `PlotScribe-macos-arm64.tar.gz` |
| macOS, Intel | `PlotScribe-macos-x64.tar.gz` |
| Linux x64 (glibc 2.35+) | `PlotScribe-linux-x64.tar.gz` |
| Linux ARM64 | `PlotScribe-linux-arm64.tar.gz` |
| Any, with Python 3.10+ | `pip install` the `.whl` |

Start the file and the interface opens at `http://localhost:8765`. No plotter? Choose
`demo` as the port.

The builds are not signed. On Windows press *More info*, then *Run anyway*. On macOS
run `xattr -d com.apple.quarantine PlotScribe PlotScribe-bridge` in the folder first.

`PlotScribe-bridge` (or `bridge.py`) goes on the computer the plotter is plugged into
when PlotScribe runs on another one. It has no password: listen on a VPN address.

Keep a hand near the power switch while calibrating: the plotter has no limit switches.
