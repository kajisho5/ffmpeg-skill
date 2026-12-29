# From 4.x to 5.0

See [Updating one media feature](feature-map.md) for file ownership and focused tests.

5.0 began as a port of ffmpeg-skill 4.x, which is Python. Every one of its 41 tools is here with every mode it has. What
5.0 does another way on purpose is in [changes-5.0.md](changes-5.0.md). Up to 5.2.2 every change was held against 4.x,
file by file; what the two had in common is now what the version that is out does.

## How a change is held against the version that is out

`tests/compare.py` runs both on the same inputs and compares all they leave: whether the call succeeds,
the kind of the error, the result document, every line on stderr, the bytes of every file written (or its
decoded frames, where an encoder does not repeat itself), and what else lies in the folder afterwards.
A difference that is meant has a line in `tests/meant.txt`; any other is a defect.

```sh
cargo build --release
python3 .github/scripts/out.py fetch target/out                                   # the version that is out, for this system
python3 tests/compare.py --before target/out --now target/release                 # every tool
python3 tests/compare.py --before target/out --now target/release --tool fit --only blur
```

`--twice` runs the version that is out on both sides, which shows that the comparison itself is steady. CI runs every
case on Linux and a sample on macOS and Windows; for a pull request every third case.

| Test | What it holds |
|---|---|
| `tests/compare.py` | each tool against the version that is out, `render` and `batch` with cases of their own |
| `tests/changed.py` | what 5.0 does and 4.x does not: the calls and answers of `changes-5.0.md` |
| `tests/text.py` | how wide a text is, its script and where its lines break, in 24 languages, as `tests/text.jsonl.gz` holds it |
| `tests/compare_words.py` | the same words drawn by both: the font, the subtitle file, every frame |
| `tests/emoji.py` | an emoji stands in its gap, and no letter under it |
| `tests/edit.py` | `edit`: each wish measured in the file that comes out |
| `tests/mcp.py` | the MCP server, spoken to as a client speaks |
| `tests/readme.py` | every command the README shows runs |
| `cargo test` | the logic with no file in it |

Differences that stay, because 5.0's answer is the better one and no caller can depend on the other:

- A value below zero may follow its option (`--threshold -30`, also `-1e7`); 4.x read some as options.
- Where 4.x ended in a traceback, 5.0 refuses in words, with a document under `--json`.
- `NaN`, `Infinity` and half a character are no JSON.
- A sum of many times can differ after the eleventh digit.

## What it is made of

One program. `src/main.rs` runs the tool its first word names, and so does a link with a tool's name.

- `src/tools/`: one module per tool, listed in `mod.rs`. A tool that starts another calls
  `runner::sibling_tool()`.
- `src/edit/`: `edit`. Wishes are read (`wish.rs`), worked out to frames (`work.rs`), and become one
  filter graph and one encode.
- `src/make/`: `make short` and the review page. Facts of a source are found once and kept
  (`facts.rs`), a plan is made from them, and only then is anything rendered.
- `crates/editing`: the plain logic of an edit, with no file and no FFmpeg in it. `crates/in-page` builds
  the same code for the browser, so the review page plans exactly as the program does.
- `crates/senses`: seeing and hearing without anything to install: faces, speech, words, letters.

What the tools share is in `src/`, a module per subject, and its first lines say what it is for. Those met
first: `args` (the command line, ranges and times), `probe` (what a file is), `bounds` (where a run may read
and write), `runner` (starting FFmpeg, checking inputs and outputs), `decision` (the encoder's settings),
`emit` (the result document), `state` (the run's flags, warnings and failures), `os` (what differs between
systems, every path among it), `old` (what 4.x took and 5.0 does not).

`src/helps.rs` holds the help of every option of the single tools, `src/text_tables.rs` what a character is. Both were
written from 4.x and from Unicode 15.1, and are kept by hand now. The range a number may have is read from its help text.

## Systems

Linux, macOS and Windows. Python ends a line it prints on Windows with CR LF, 5.0 with LF. At `--timeout`
5.0 ends FFmpeg with everything it started; where a package manager's shim starts the real program, Python
ends the shim and waits for the other.
