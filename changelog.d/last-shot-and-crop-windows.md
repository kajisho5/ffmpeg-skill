### Fixed

- `multicam.py --auto N` no longer ends on a flash of the next camera when the clip is a little longer than a multiple of N.
- `cropdetect.py` reads no second of a clip shorter than `--duration` twice; `windows` says how many windows fit.
