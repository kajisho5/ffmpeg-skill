## After 4.34.0 — a gain envelope is an expression of the sample's own time (#808)

- **`audio.py --gain-envelope` / `--gain-point` is applied with `aeval`, per sample, not with `volume=eval=frame`.**
  `volume`'s `eval=frame` evaluates once per audio frame (1024 samples by default), so a 200 ms ramp is steps of
  21 ms and a `step` point lands up to a frame late. `aeval=exprs='val(ch)*G':channel_layout=same` evaluates `G(t)`
  for every sample on any channel layout. Measured against 48 kHz PCM: the jump of a `step` point is at the sample
  `ceil(t * 48000)` to within one sample, and the middle of a 200 ms `linear_db` ramp is -3.0 dB (-23 against -20 dBFS).
  `sendcmd` was not used: it applies a command to the frame whose time reaches it, which is the per-frame accuracy this avoids.
- **The expression is a balanced tree, not a chain.** The stretches between points are leaves of a binary tree of
  `if(lt(t,T),left,right)`, so a sample costs log2(points) comparisons, where a chain costs one per point and a
  10000-point envelope (an automatic mixer's output) would cost thousands per sample. Its text is still linear in the
  points (about 25 characters each); one argument over the command line's limit goes to ffmpeg in a file as every long
  graph does (`runner.long_filters_in_files`), so there is one path for two points and for 6000. Code:
  `audio.gain_envelope_filter()`, `audio.gain_segments()`. Test: `test_a_long_envelope_is_one_balanced_expression_and_still_lands`.
- **Before the first point and after the last the end values hold; a point is its own sample's gain.** `linear_db`
  interpolates the dB, `linear_amplitude` the linear gain, `step` holds a point until the next; equal times are a
  jump and are accepted for `step` only (the later value holds from that time), refused as `gain_envelope_order` for
  the others, where they would divide by a zero-length stretch. Gain is -96..24 dB and refused outside it
  (`gain_envelope_range`), never clamped: a clamp would hide an automatic mixer's overshoot. Test:
  `test_gain_envelope_step_changes_on_the_sample_of_each_point`, `test_gain_envelope_interpolations_differ_where_the_midpoint_says`.
- **`t` is the input's clock, so `--tempo` is refused beside it.** The envelope runs where `--gain` does, before the
  dynamics and before `--tempo`, so a `t` after a retime would mean the retimed sound's clock for some stages and the
  source's for others; the refusal (`gain_envelope_conflict`) is cheaper than saying which. `--gain` is added (it is applied
  first, in dB), `--fade-in`/`--fade-out` come after the envelope as the issue asks, `--duck` stays sidechain-keyed and an
  envelope on the music bed is applied before the duck. A point after the end of the media is refused
  (`gain_envelope_past_end`, 10 ms of slack for a container's rounded length) rather than held with a note, because
  a point that can never be reached is a time in the wrong unit; an input a dry run cannot measure is not checked.
- **The verification measures the written file against the source, and only where that comparison means something.**
  The `gain_envelope` step compares the RMS of the source and of the output in the same window, so the sound's own level
  and phase cancel out, with the envelope's gain at the window's middle (+ `--gain`), within 0.5 dB, in up to six
  windows, one per stretch of the envelope of at least 4 ms. When the run also changes the level some other way (a voice
  chain, dynamics, a bed mixed in, a fade, a channel change) or rides a bed, that comparison would say nothing about the
  envelope: `measured` is `false` in the result and no step is added, which is not `not_measured` (a measurement that
  was tried and failed, `ok: false`). A dry run has no step. Code: `audio.gain_envelope_step()`. Test:
  `test_gain_envelope_holds_the_levels_and_lands_the_ramp`, `test_gain_envelope_rides_a_bed_before_it_is_mixed`.
