### Added

- `audio.py --gain-envelope FILE` / `--gain-point T=DB` ride the level over time, per sample: a list of (time, dB) points with `linear_db`, `linear_amplitude` or `step` between them (`--gain-interpolation`), applied to the main track or, with `--gain-envelope-target music|effects`, to a bed before it is mixed. Refusals before ffmpeg runs (`gain_envelope_invalid`, `_order`, `_range`, `_past_end`, `_conflict`); the result's `gain_envelope` and, where the envelope alone changes the level, a `gain_envelope` step measured in windows (#808).
