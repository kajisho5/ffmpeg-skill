### Fixed

- A refusal under `--json` names an option once, as typed: `straighten.py --degrees nan` said `--degrees/--degrees`.
- Range checks the shared step already made, which no caller could reach, are gone from 17 tools, and `stabilize.py --shakiness`/`--smoothing` and `audio.py --duck-threshold`/`--duck-attack`/`--duck-release` state their range in the help, so an out-of-range value of each is refused by that one step with one message.
- A dry run's `would write` line no longer prints the unmeasured `0.000s, 0x0, None` of a file it did not write (22 tools).
- `export.py --crf` out of range no longer names the x264/x265 scale for a ProRes, DNxHR or VP9 preset.
- JSON files the tools write (`multicam.py`/`render.py --write-project`, a PNG sequence's `manifest.json`, `doctor --json`) keep a non-ASCII name as typed, as the result document does, instead of `\u` escapes.
- Planned commands no longer write a value of `-0` (`color.py --correct`, `sync.py --replace-audio`, `audio.py --duck-amount 0`), and `loudness.py` no longer prints an `--end` not given as `None s`.
