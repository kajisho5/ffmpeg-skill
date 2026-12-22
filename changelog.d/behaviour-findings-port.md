### Fixed

- `export.py --crf` is refused by a preset whose encoder takes none (prores, dnxhr, qtrle, ...), takes 52..63 for vp9-alpha and youtube-av1, and keeps youtube-hdr's HDR offset.
- An odd-sized frame is scaled to even by `freeze`, `graphics`, `loop`, `overlay`, `redact`, `reverse`, `silence`, `speedramp` and `multicam` as by the other tools (`odd_dimensions_scaled_even`), not refused; so is one that `cut.py --segments` or `silence.py` reads in several ranges, and every tool does it with `--codec hevc` and `av1` too, which failed in the encoder.
- A rational `--fps` (30000/1001) is written exactly by `waveform.py`, `fit.py --smooth interpolate` and `multicam.py`.
- `export.py --preset png-sequence --dry-run` records the command a real run starts (with `-protocol_whitelist file`).
- `waveform.py --at` names each option it cannot use, `--platform` included; it named `--fps`, which the platform had set, or none.
- `grid.py --label none` refuses `--font`, `--font-size` and `--font-color`, which it does not read.
