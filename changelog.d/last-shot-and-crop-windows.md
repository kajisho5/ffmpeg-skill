### Fixed

- `multicam.py --auto N` no longer ends on a flash of the next camera when the clip is a little longer than a multiple of N.
- `cropdetect.py` reads a clip shorter than `--duration` once from end to end, no second of it twice; `windows` says in how many windows.
