### Added

- `audio.py --eq BAND`, `--eq-file FILE` and `--eq-max-gain DB`: a typed parametric EQ (peak, low and high shelf, high-pass and low-pass bands, each with a frequency, a gain of -24..+24 dB and a Q), or a curve on the octave or third-octave grid. Everything is range-checked before ffmpeg runs and a band over `--eq-max-gain` is refused, never clamped. The filters are IIR biquads, so the sound is not delayed and the length is kept. The result lists the bands applied (`eq`, `eq_curve`), and a boost that clips the written file fails the new `eq_peak` verification step (#804).
