## After 4.40.44 — an interlaced source is named where its picture is encoded (#696)

- **`notes` name a source marked interlaced (`field_order` tt, bb, tb or bt) only when a command encodes its picture.**
  The encode makes one frame of its two fields, which combs where something moves, and only `fit.py` said so. A stream
  copy keeps the fields, `loudness.py --measure-only` writes no picture and `deinterlace.py` takes them apart: advice
  there sends an agent to repair what is whole. `probe.py` and `check.py` say it of the file they were asked about. No
  tool deinterlaces by itself. Code: `runner._note_interlaced_sources()`, `probe.interlaced_advice()`. Test:
  `test_an_interlaced_source_is_named_where_its_picture_is_encoded_696`.
- **CI fails when `doctor` fails, and when a run skips too many tests.** `doctor` used to be echoed and passed over
  because Homebrew's `ffmpeg` had lost libass; CI installs `ffmpeg-full` since, and on 2026-12-19 it passed on
  Linux, macOS and Windows alike, so a failure is news. A skipped test is not a tested one: the limit is a tenth of the tests run (15% on Windows,
  where a `#!/bin/sh` stand-in for ffmpeg cannot run), at least 25. Code: `.github/workflows/ci.yml`,
  `run_parallel.skip_limit()`. Test: `test_ci_parts_cover_every_test_module_exactly_once`.
