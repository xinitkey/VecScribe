Hand-written notes on a Grbl pen plotter.

![VexScribe while writing](https://raw.githubusercontent.com/xinitkey/VexScribe/main/docs/demo.gif)

**New in 0.3.0**

- PlotScribe is called VexScribe now. Download it once by hand: the old program does not
  find this version. Your calibration, fonts and settings are taken over on the first
  start; then the old file can be deleted.
- A tutorial on the first start and calibration step by step, both new in 0.2.0.

| System | File |
|---|---|
| Windows 10/11 | `VexScribe-windows-x64.exe` |
| macOS, Apple silicon | `VexScribe-macos-arm64.tar.gz` |
| macOS, Intel | `VexScribe-macos-x64.tar.gz` |
| Linux x64 (glibc 2.35+) | `VexScribe-linux-x64.tar.gz` |
| Linux ARM64 | `VexScribe-linux-arm64.tar.gz` |
| Any, with Python 3.10+ | `pip install` the `.whl` |

Start the file and the interface opens at `http://localhost:8765`. No plotter? Choose
`demo` as the port.

The builds are not signed. On Windows press *More info*, then *Run anyway*. On macOS
run `xattr -d com.apple.quarantine VexScribe VexScribe-bridge` in the folder first.

`VexScribe-bridge` (or `bridge.py`) goes on the computer the plotter is plugged into
when VexScribe runs on another one. It has no password: listen on a VPN address.

Keep a hand near the power switch while calibrating: the plotter has no limit switches.
