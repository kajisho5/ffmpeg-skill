## After 4.31.0 — a true-peak limiter runs at four times the sample rate (#806)

- **`audio.py --limit-mode true-peak` oversamples 4x, limits, and returns to the input rate; `sample` stays the default.**
  `alimiter` looks at samples, and a decoder's resampler (or a true-peak meter) reconstructs the
  peaks between them: a 12 kHz sine at 48 kHz, 45 degrees, amplitude 1.4 has samples of +-0.99 and was
  limited at -1 to +2.6 dBTP. At 4x (BS.1770-4's own factor for measuring a true peak) the in-between peaks are
  samples, so the same limiter holds them: -1.0 dBTP measured. The default stays `sample` because it is
  the limiter every caller already has, byte for byte (measured with sha256 against main); a mode that
  costs two resamplings and changes the sound by the resampler's error is asked for, not imposed.
  `--voice strong`'s built-in limiter stays a sample limiter.
- **Latency is compensated where it arises and nowhere else.** `alimiter`'s `latency=1` (#476) removes
  the look-ahead in time, so it holds at 192 kHz as at 48 kHz; `aresample` trims its own filter delay.
  Measured: a click at sample 4800 comes out at 4800, the length in samples unchanged.
- **Sound already under the ceiling is not bit for bit.** It goes through 48 -> 192 -> 48 kHz, which
  is not exact: a null test of four tones from 440 Hz to 15 kHz measured -92 dBFS RMS (at most 103 of
  32768 on a sample). The claim is "within the resampler's error", not "unchanged".
- **The verification measures the written file, not the plan.** The `true_peak` step runs
  ebur128 (`peak=true`, 4x) over the output's audio and is `ok` at or under the ceiling + 0.1 dB, the
  resampler's slack. So a lossy encoder that overshoots after the limiter (as with `--limit` on AAC) fails the step
  instead of passing on the limiter's own arithmetic. Not measured is `ok: false`, `reason: not_measured`. A
  `--dry-run` runs no ffmpeg and has no step; an input whose rate it cannot read is planned at 48 kHz.
  Code: `audio.true_peak_limiter()`, `audio.true_peak_step()`. Test: `test_true_peak_limiter_holds_the_ceiling_between_the_samples`,
  `test_true_peak_limiter_adds_no_delay_and_keeps_the_length`, `test_limit_mode_sample_is_the_limiter_it_always_was`.
