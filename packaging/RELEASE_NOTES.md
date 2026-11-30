Hand-written notes on a Grbl pen plotter.

![VecScribe while writing](https://raw.githubusercontent.com/xinitkey/VecScribe/main/docs/demo.gif)

**New in 0.3.3**

- **Motors cool down.** They hold the pen while the program is connected. Disconnecting,
  *Quit the program*, closing its window, updating or leaving it without an open page for ten
  minutes puts the board's own setting back and switches them off.
- **Measure the area again** without the rest of the calibration, and a note under the sheet
  when the sheet is larger than the area.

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
