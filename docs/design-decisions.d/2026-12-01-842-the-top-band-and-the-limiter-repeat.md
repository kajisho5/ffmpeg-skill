## After 4.38.0 — a rate change keeps the top band, and a hard-driven true-peak limiter runs again (#842)

- **`KEEP_TOP_BAND` (`filter_size=128:cutoff=0.995`) on every resample a tool writes.** Measured on 20 s of
  pink noise at 48 kHz, FFmpeg 6.1.1: 48k -> 192k -> 48k with swresample's default lost 0.59 dB in the 20 kHz
  third octave; `filter_size=64:cutoff=0.99` lost 0.03 dB, and 128/0.995 nothing measurable. soxr is not in
  every build, so it is not used. A 48 -> 44.1 kHz change lost nothing in the bands that fit under 22.05 kHz
  either way, but carries the setting too, so one rule covers every graph. `export.py`'s `-ar 48000`/`44100`
  presets are left: they encode AAC at 128k to 192k, whose own low-pass sits under 20 kHz. Rates set for a
  measurement (speech recognition, envelopes, silence detection) write no deliverable and are left.
- **A longer filter rings more on the way back from 4x, so the limiter can run again.** With it, 25 dB of drive
  into a -1.1 dBTP ceiling came back at -0.6 dBTP (the default filter: -0.8). The true peak of the 4x stage
  itself was -1.1: the excess is what the way back restores above the old Nyquist. When the `true_peak` step
  is over, the graph is run again with the 4x limit lowered by the excess plus 0.05 dB, at most three runs in
  all; the drives tried (18, 25, 32 dB) needed two. A file still over then fails with `kind: verification`,
  output kept, as `loudness.py` does when its re-encodes cannot hold `--tp`. The step's `expected` stays the
  caller's ceiling; the lowered limit is said on stderr, not in a new result key.
- Code: `_common.decision.KEEP_TOP_BAND`, `audio.true_peak_limiter()`, the pass loop after the write in
  `audio.main()`, `loudness.measure()` and `encode()`, `sync.py`'s and `multicam.py`'s drift chains. Tests:
  `test_a_true_peak_limiter_that_does_not_engage_keeps_the_top_third_octave`,
  `test_loudness_keeps_the_top_third_octave_against_the_rest`,
  `test_a_true_peak_limiter_driven_hard_holds_its_ceiling`, `test_every_rate_change_a_tool_writes_keeps_the_top_band`.
