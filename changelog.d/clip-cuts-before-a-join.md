### Changed

- `render.py`: with two or more clips, the clip cuts run at `--intermediate-preset` (default `superfast`) even without an export stage, since the join re-encodes every clip. A two-clip 1080p render took 25.0 s instead of 37.4 s, at the same quality (SSIM 0.9966 against 0.9968). `--intermediate-preset medium` keeps the old behaviour.
