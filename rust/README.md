# VecScribe in Rust

The same program as in the folder above, written anew: one file, no Python, a window of its own instead of a page in the browser. It is being tried out and is not released yet.

```sh
cargo run --release -p vecscribe-app                 # the window
cargo run --release -p vecscribe-cli -- write --help # the command line
python tools/dump_strokes.py .. target/strokes       # once, for the tests: needs the Python version, `pip install ..`
cargo test --workspace --release                     # checks itself against ../golden
```

- `crates/app` is the window, `crates/cli` the command line, `crates/bridge` the program beside a plotter on another computer; the other crates are the parts they share.
- In **My handwriting**, choose a squared notebook sheet or the printed form. Follow the guide for the selected alphabet, photograph the whole frame and check the letters before saving the font.
- The command line accepts `--set natural=1` (the default) to vary the shapes of letters. Use `--set natural=0` to turn off this extra variation. A fixed `--set seed=45` repeats the same strokes when you run the same command again.
- The tests compare strokes against the Python version in `../golden` with `natural=0`. For PDF files, set `VECSCRIBE_PDFIUM` to the path of the pdfium library from `pypdfium2`.
- `tools/package.py` builds the programs as they are given to people. Only these ask about voluntary statistics, see `packaging/legal` and `server`. If you build your own, remove `packaging/stats.json` or write your own server and name there.
- On Windows with Inno Setup 6 it also makes an installer (`packaging/windows`); `tools/try_setup.py` installs, updates and removes the program with it. The single file that needs no installing stays beside it: the Python versions update themselves with that one.
- The folder `tools` also has the scripts that compared both versions on random input.

MIT licence, as the Python version; the licences of everything inside are in `packaging/THIRD-PARTY-LICENSES.txt`.
