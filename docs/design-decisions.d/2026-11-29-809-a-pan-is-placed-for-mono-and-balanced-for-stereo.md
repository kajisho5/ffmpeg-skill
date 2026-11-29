## After 4.34.0 — a pan places a mono source and balances a stereo one, under a stated law (#809)

- **`audio.py --pan P` is a placement for a mono track and a balance for a stereo one; it never sums the sides.** A mono
  source becomes stereo with the law's gains (`-3`: cos/sin of (P+1)pi/4, so P=0 is -3.01 dB a side and the output is
  what `--stereo` wrote); a stereo source keeps each side in its own channel and the far side falls by the law's gain
  over its gain at the centre, capped at 1, so the near side is untouched and `--pan 0` is a null (measured at or below
  -90 dBFS). A "true pan" of a stereo source that sums L and R is a different operation and is not offered: nothing is
  silently mixed across the image. Code: `audio.pan_plan()`. Test: `test_a_stereo_source_is_balanced_not_summed`,
  `test_a_mono_source_at_the_centre_loses_3_dB_a_side_as_stereo_does`.
- **The laws are four named numbers, not a free dB.** `-3` constant power (default), `-6` linear, `-4.5` the geometric
  mean of those two, `0` no loss at the centre (each side min(1, 1 -+ P)); any other value is refused (`pan_range`)
  because a pan law is a convention the mixer has to name. Every law puts the whole level on one side at P=+-1 (the
  other side is exactly zero, not a very quiet value). Test: `test_a_mono_source_follows_each_pan_law_and_the_constant_power_law_keeps_its_power`,
  `test_a_full_pan_puts_the_whole_level_on_one_side_and_nothing_on_the_other`.
- **The order is stated, not refused: channel or downmix, then widening, then the pan.** `--channel N` leaves one channel
  that the pan places; `--downmix` folds 5.1 to stereo and the pan balances the fold-down; `--stereo-widen` runs first so
  the position asked is the position written (widening after a balance would move it). More than two channels without
  `--downmix` is refused (`pan_channels`), as `--stereo-widen` does. `--pan` beside `--mono` or `--stereo` is refused
  (`pan_conflict`): the pan already decides the layout. The pan comes after the dynamics, and it only lowers a side, so a
  limiter's ceiling still holds. Test: `test_the_order_is_channel_or_downmix_then_widening_then_the_pan`.
- **A bed is panned where it enters the graph.** `--music-pan` and `--effects-pan` run before the bed's level, the ducking
  key and the mix, with the `--pan-law` of the run; a bed of more than two channels is refused rather than folded. Under a
  `--dry-run` a bed that does not exist yet is planned as stereo. Test: `test_a_bed_is_panned_before_it_is_mixed_and_ducked`.
- **`--pan` is a number here and a direction in `insert.py`, and both keep the name.** `insert.py --pan left|right|up|down`
  drifts the visible window of a zoomed picture; `audio.py --pan P` places a sound between the speakers. #809 names the
  audio flag `--pan`, which is the word a mixer uses, and renaming it would hide it from the caller who looks for it. The two
  never meet in one call, so the name is listed in `SAME_NAME_TWO_MEANINGS` (the list of names decided to carry two
  meanings) rather than renamed. Test: `test_option_names_do_not_grow_apart`.
