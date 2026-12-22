# VecScribe in Rust

The program people get since version 1.0.0: one file, no Python, a window of its own instead of a page in the browser.

```sh
cargo run --release -p vecscribe-app                 # the window
cargo run --release -p vecscribe-cli -- write --help # the command line
python tools/dump_strokes.py .. target/strokes       # once, for the tests: needs the Python version, `pip install ..`
cargo test --workspace --release                     # checks itself against ../golden
```

- `crates/app` is the window, `crates/cli` the command line, `crates/bridge` the program beside a plotter on another computer; the other crates are the parts they share.
- In **My handwriting**, choose a squared notebook sheet or the printed form. Follow the guide for the selected alphabet, photograph the whole frame and check the letters before saving the font.
- The command line accepts `--set natural=1` (the default) to vary the shapes of letters. Use `--set natural=0` to turn off this extra variation. A fixed `--set seed=45` repeats the same strokes when you run the same command again.
- The tests compare strokes against the Python version in `../golden` with `natural=0`. For PDF files the tests and the programs need pdfium: set `VECSCRIBE_PDFIUM` to the path of the pdfium library from `pypdfium2`.
- `tools/package.py` builds the programs as they are given to people. Only these ask about voluntary statistics, see `packaging/legal` and `server`. If you build your own, remove `packaging/stats.json` or write your own server and name there.
- On Windows with Inno Setup 6 it also makes an installer (`packaging/windows`); `tools/try_setup.py` installs, updates and removes the program with it. The single file that needs no installing stays beside it: the Python versions update themselves with that one.
- The folder `tools` also has the scripts that compared both versions on random input.

## A release

1. Write the version into `Cargo.toml` (`cargo check --workspace` brings `Cargo.lock` up to date) and what is new into `../packaging/RELEASE_NOTES.md`.
2. Start the workflow `release` by hand, on GitHub under *Actions*: it does everything but the draft.
3. Push the tag `v` and the version, such as `v1.0.0`. The workflow builds, checks and tries the programs on all five systems, looks the packages up in the list of known vulnerabilities and, if nothing failed, makes a **draft** with the files, `SHA256SUMS.txt` and the notes.
4. Read the draft, try the files, and publish it as the latest release. From then on every program in use finds it: the Python versions 0.3.0 to 0.3.12 download it and put it in their own place, the newer ones show a link.

The names of the files must not change, nor what `--version` prints: the Python versions look for them. `../packaging/update_check.py` lets the last Python version replace itself with the packed files. A known vulnerability that does not concern the program is excepted in `.cargo/audit.toml`, with the reason.

MIT licence; the licences of everything inside are in `packaging/THIRD-PARTY-LICENSES.txt`.
