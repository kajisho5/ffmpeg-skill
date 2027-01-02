# For agents working on this repository

This is ffmpeg-skill 5, one Rust program. [docs/port.md](docs/port.md) says what it is made of and how a change is
held against the version that is out, [docs/plan-5.0.md](docs/plan-5.0.md) what is left to do.

- The version that is out is the reference: what the single tools answer and write stays as it is there. A difference
  that is meant gets a line in `tests/meant.txt` and a test of its own in `tests/changed.py`. Any other is a defect.
- An option that would now mean something else is refused with the whole new call (`args::replaced`).
- While writing, ask `cargo check` whether it compiles (19 s after a change of the library; `cargo build` takes 94 s), and run
  only the tests of what you changed (`cargo test --lib NAME`). `cargo build --release` before a
  comparison, which reads `target/release`, and before a push.
- While working, compare the tool you changed: `python3 .github/scripts/out.py fetch target/out`, then
  `python3 tests/compare.py --before target/out --now target/release --tool T`. CI compares the others.
- A check that passed is not run again while nothing it depends on has changed, on a pull request or on `main`, whose
  round after each merge is what the next pull request starts from. The checks, their
  commands and what each is about are in `.github/scripts/once.py`: a new check goes into its table and into `ci.yml`,
  and one that reads a file no table names would be left out wrongly, so name it there. The weekly round and one
  started by hand run everything.
- **Do not wait for a check the change cannot reach**, and do not name a time before you have looked: `once.py` says what
  each check is about. A change of pages needs `tests/readme.py`, `tests/issues.py` and `npm/build.py --try`, minutes by hand.
  The comparison with the version that is out needs a change of the library (`src` without the commands of `src/main.rs`, `crates`). A release
  tries what it ships on all five systems by itself and publishes nothing unless they all pass.
- CI runs FFmpeg 8. Where Python chooses by FFmpeg version, also compare through a PATH wrapper that
  reports that version; a local 6.1 never takes those paths.
- What differs between Linux, macOS and Windows goes in `src/os.rs`, and so does every path: join, cut
  and compare paths with its functions (`path_join`, `dirname`, `isabs`, ...), never on `'/'`. A text
  file Python writes in text mode is written with `os::write_text`. Without the other systems at
  hand, `cargo check --target x86_64-pc-windows-gnu` and `--target aarch64-apple-darwin` still build.
- Put code only one tool needs in a module of its own, so ports made in parallel merge cleanly.
- Every tool is a module of `src/tools/` listed in `src/tools/mod.rs`; `src/main.rs` runs the one the
  first word names. A tool that starts another tool calls `runner::sibling_tool()`.
- Before a push: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` (also with `--target
  x86_64-pc-windows-gnu` and `aarch64-apple-darwin`), `cargo test`, `cargo build --release`.
