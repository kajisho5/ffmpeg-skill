# Contributing

Issues and pull requests are welcome, in English or Japanese.

Use synthetic or consented fixtures. [Isolate untrusted media](SECURITY.md#untrusted-uploads)
before probing or editing. Submit security reports privately. Redact logs and examples.

## Build it

Use stable Rust and FFmpeg with ffprobe 6.1 or newer. Python 3 runs the comparison
and documentation checks. Node.js 18 or newer with npm runs the packaging checks.
Basic editing with a built executable requires neither Python nor Node.js.

```bash
rustup target add wasm32-unknown-unknown   # the review page carries a small planner of its own
cargo build                                # FFMPEG_SKILL_IN_PAGE=none cargo build leaves it out, and is quicker
target/debug/ffmpeg-skill doctor
```

## Where things are

| | |
|---|---|
| `src/edit` | `edit`: what can be wished for (`wish.rs`), what is to be done (`work.rs`), picture, sound, output, checks |
| `src/make` | `make short` and `review`: listening, looking, planning, one encode, checks, the page |
| `src/tools` | the 41 single tools, one file each |
| `src/usage.rs` | what each command is for, in one line; `--help`, the README and the MCP server say it from here |
| `crates/editing` | from words, faces and an edit to every frame: no files, no FFmpeg. The page runs the same code |
| `crates/senses` | finding faces, hearing speech, drawing letters |
| `skills/ffmpeg-skill/SKILL.md` | instructions embedded by setup and distributed to agents |
| `src/mcp.rs` | server instructions and the MCP tools |
| [Feature map](docs/feature-map.md) | Rust modules and tests for the specialist workflows |
| `brand` | how it looks, and the pictures |

## Test it

```bash
cargo test
cargo clippy --all-targets -- -D warnings
python3 tests/edit.py --program target/debug/ffmpeg-skill   # everyday requests, awkward clips, guessed calls
python3 tests/odd.py --program target/debug/ffmpeg-skill    # every option, every tool killed on its way, odd calls by the thousand
python3 tests/readme.py --check                             # the READMEs say what the program says
python3 .github/scripts/out.py fetch target/out             # the version that is out, to compare with
python3 tests/compare.py --before target/out --now target/debug --tool cut  # the 41 tools, file by file
```

For changes to user instructions, verify what ships in addition to checking the source.

```bash
python3 npm/manifests.py --check
python3 tests/issues.py --program target/debug/ffmpeg-skill
python3 npm/build.py --try target/debug/ffmpeg-skill
python3 site/build.py target/site
```

Check examples and relative links across the README translations. Keep the MCP instructions,
installed skill, site, privacy policy and security guidance consistent with the behavior
of built-in tools and any optional dependencies.

## What a change brings with it

- **A test that fails without it.** For a fix, the call that went wrong.
- **The cause, not the one place.** Look for the same mistake in the other commands and fix what they share.
- **Files through the one door.** `src/files.rs` writes a file whole and then names it. `cargo clippy` refuses
  `std::fs::write`, `rename` and the like anywhere else.
- **Words a person understands.** An error says what is wrong and what to write in its place. If only one thing can be
  meant, do it and say so.
- **Numbers that were measured.** A claim in the README names how it was measured.
- **No more to read.** `skills/ffmpeg-skill/SKILL.md` stays under 7,000 characters: something new takes the place of something else.

It edits video and sound on your machine with FFmpeg. What makes pictures, sends them somewhere or needs an account belongs
in another skill.
