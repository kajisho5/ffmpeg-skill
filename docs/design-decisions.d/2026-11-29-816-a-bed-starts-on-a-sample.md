## After 4.34.0 — a bed starts on a sample, not a millisecond (#816)

- **`audio.py --music-start` / `--effects-start` count the offset in samples at the main track's rate.**
  The filter is `aresample=R,adelay=<round(seconds*R)>S:all=1` (R the rate amix mixes at), the form
  `_common/decision.py` already uses, not `adelay=<ms>`, which rounds to a thousandth of a second (48 samples at 48 kHz).
  The bed is resampled to R first so the count is the bed's own whatever rate its file has. Measured: an impulse bed started
  at 1.2345678 s lands on sample 59259 = round(1.2345678 * 48000), from a 48 kHz and from a 44.1 kHz bed.
- **The delay comes before the bed's level, trim and fade, so the bed's clock is the output's.** `--music-fade-out`
  still ends at the output's end and a bed's own length is counted from its start (`+ --music-start`).
- **A start at or after the main track's end is refused, never clamped** (`bed_starts_after_end`, `kind: input`): a
  clamped start would play the bed somewhere the caller did not ask for, and a bed started past the end is never heard.
  The end is the output's (`--length-samples` when given). A start without its bed is refused like `--music-volume`;
  a negative or over-86400 start by the shared range step.
- **With `--sample-rate` the position holds in time, not on a sample of the new rate:** the mix is resampled after the
  beds are placed, as every stage after the mix is. Code: `audio.bed_delay()`. Test: `test_a_bed_starts_on_the_sample_asked`.
