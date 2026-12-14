### Fixed

- `probe.py` reports `video.field_order`, and every tool's probe names an interlaced source (and `deinterlace.py`) without changing the picture (#696).
- Test timeouts are checked by a marker the hung ffmpeg would write, not by wall-clock time under a parallel run (#696).
- CI's `doctor` check fails the job when a required capability is missing, and `run_parallel.py` fails when too many tests skip (#696).
