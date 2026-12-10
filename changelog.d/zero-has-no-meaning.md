### Fixed

- `--fps 0` (or below) is refused by every tool that takes it, through the one shared range step (`kind: input`). `caption.py` used to read 0 as "not given". `caption.py --auto-seconds 0` and `fit.py --max-speed 0` are refused up front instead of failing later at a cue or a speed factor.
