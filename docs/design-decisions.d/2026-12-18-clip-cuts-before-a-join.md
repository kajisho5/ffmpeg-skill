## After 4.40.24 — clip cuts before a join are intermediates

- **Two or more clips run their cuts at `--intermediate-preset`, with or without an export.**
  render.py never joins with `--copy`, so join.py re-encodes every clip it is given. The cut
  before it is an intermediate, as 2.15 described for the stages before an encoding export. Only
  the `clips` stage (each `cut.py --accurate` and a clip's speed `fit.py`) takes it. The join and
  every later stage keep `medium` unless the export rule also applies.
- **Measured.** Two 4 s 1080p HEVC clips joined into a 1080x1920 fade with loudness, on FFmpeg 6.1:
  37.4 s → 25.0 s. SSIM against the same pipeline cut losslessly was 0.99681 at medium and
  0.99659 at superfast (PSNR 50.48 → 50.20 dB). That is the size of difference 2.16 accepted.
- **Not taken:** with one clip (its cut can be the delivery), with an audiogram (it replaces the
  join), with `--stop-after clips`, with `--intermediate-preset medium`, with `--fast`, or with a
  house preset. `intermediate_preset` reports the preset whenever a stage received it.
  Test: `test_render_clip_cuts_before_a_join_use_the_intermediate_preset`.
