Hand-written notes on a Grbl pen plotter.

![PlotScribe while writing](https://raw.githubusercontent.com/xinitkey/PlotScribe/main/docs/demo.gif)

**New in 0.1.1**

- The program updates itself: when a new version is out, press *Update*. This is the
  last one to download by hand.
- The port is a real list now. Before, a PC with a COM1 on its mainboard showed only
  that one and hid the plotter's port. USB ports come first, with the adapter's name.
- The list updates by itself when the plotter is plugged in; *Another address…* takes
  a bridge or any other port.
- "Port in use", "no such port" and "no answer" are explained, in both languages.
- After an update the browser no longer mixes the new page with old cached files.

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
