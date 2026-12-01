# Golden files

What VecScribe answers, kept so that every later version, in any language, can be held against it.
A case is a question (a text, a file, settings, a plotter); its golden files are the answer, down to
the exact G-code.

    python golden/golden.py check                    does this version still answer the same?
    python golden/golden.py check photo table/wide   only these (the beginning of a name is enough)
    python golden/golden.py check --from DIR         do the answers another program wrote into DIR?
    python golden/golden.py make                     write the answers anew, after a change that was meant
    python golden/golden.py list

They say what the program does, not what would be best. A fault that is found is mended in the
program, and the files are made anew: `git diff golden/expected` then shows everything it changed.

## What lies where

| | |
|---|---|
| `cases.py` | the questions |
| `inputs/` | the files they are about; `inputs.py` made them, but the files are the reference |
| `expected/GROUP/CASE.json` | `case`: the question, `answer`: everything but programs |
| `expected/GROUP/CASE.1.gcode` | the program of sheet 1, then 2, ... |
| `expected/GROUP/CASE.1.rest.gcode` | the program of a sheet gone on with (group `rest`) |
| `expected/GROUP/CASE.blocks.jsonl` | what was read, before it is laid out: one block per line, defaults left out |
| `expected/GROUP/CASE.strokefont` | a font made of a TTF (group `typeface`) |
| `compare.py` | how near two answers are; knows nothing of the program |

Groups: `plain markdown formula table picture qr graph document` (what is written), `style sheet font`
(how), `photo drawing typeface`, `machine rest` (the plotter and its axes), `check` (programs the
safety check must refuse or let pass), `refused` (what has to be turned down, with its code), `parts`
(single functions, for finding where a difference begins).

## A program in another language

It reads `case` of every file in `expected/`, answers it, and writes the same files into a folder of its
own; `check --from` judges them. A case has

- `source`: `{text, format}`, `{file}` (in `inputs/`) or `{bytes, name}`; or `gcode`, `font_file`, `part`
- `font`, `sheet`, `overrides`, `style`, `pages`, `trace`, `photo`, `drawing`, `draw_pictures`, `optimize`
- `profile`: a patch of the default machine profile; `rest`: `after` how many strokes of every sheet the
  rest begins, and another `profile` for it

Pictures a text mentions lie in `inputs/`. No font of the system is used: letters of a DXF are measured
with `technical.ttf` beside the stroke fonts. Random numbers: `random.Random(seed)` of Python (MT19937) for
handwriting, `numpy.random.default_rng` (PCG64) for shaded photos and the gaps of graphs, and
`random.seed(0)` before every case, which only the hatches of ezdxf use.

| level | |
|---|---|
| exact | the same bytes |
| close | the same commands, numbers apart by 0.01 mm |
| same | the same ink within 0.1 mm, strokes in another order or direction |
| alike | as much ink in every square of 3 mm (shaded photos) |
| different | |

Whatever the level, the same commands have to follow each other: the pen is up before it travels, the
speeds, the dwells, the end of the program.

`check` wants everything exact. `check --elsewhere`, which the tests use, lets photos, traced pages,
drawings and converted fonts differ as far as another processor, another version of numpy, Pillow or
ezdxf, or, for a PDF without its font, the fonts of the system make them (`ELSEWHERE` in `golden.py`);
everything else has to be exact there, too.
