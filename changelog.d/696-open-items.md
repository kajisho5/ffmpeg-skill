### Fixed

- `probe.py` reports `video.field_order`, and every tool's probe names an interlaced source (and `deinterlace.py`) without changing the picture (#696).
- Test timeouts are checked by a marker the hung ffmpeg would write and a completion bound, not by wall-clock time under a parallel run (#696).
- CI's `doctor` check fails the job when a required capability is missing, and `run_parallel.py` fails when the tests a run skipped (a skipped class counting as its tests) exceed the bound (#696).
