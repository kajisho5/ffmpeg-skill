### Fixed

- Every tool that encodes the picture of a source marked interlaced names it in `notes`, once, in a dry run too, and says to run `deinterlace.py` first: an encode makes one frame of its two fields. Only `fit.py` said so. `probe.py` reports `video.field_order` and marks the file in `--compact`; `check.py` names an interlaced delivery. The picture itself is not changed (#696).
- `silence.py --profile` and `verify.py --profile` print what the run noted (`notes`, `diagnostics`) in their result; only stderr had it.
- Test timeouts are checked by a marker the hung ffmpeg would write and a completion bound, not by wall-clock time under a parallel run (#696).
- CI's `doctor` check fails the job when a required capability is missing, and `run_parallel.py` fails when a run skipped more tests than its limit (a skipped class counts as its tests; `--max-skips`) (#696).
