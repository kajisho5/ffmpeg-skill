## After 4.37.0 — a band window past the sound ends with it (#805)

- **`--end` beyond the sound is the sound's end; `--start` at or after it is not measured, not refused.** The blocks the
  bands are measured in are sized from the window, and the window is the sound's own length when `--end` reaches past it:
  `--end 1000` already measured, `--end 100000` sized one block longer than the clip and read every band as null, and
  `--end 1000000000` made ffmpeg fail. A start at or after the end holds nothing to measure; it stays a `completed`
  result with every level null and the reason in `notes` ("the window starts at or after the end of the sound"), as a
  window shorter than one block already does, rather than a refusal: a script that measures a list of windows of one
  file gets one answer shape per window. Test: `test_a_window_that_reaches_past_the_sound_reads_as_one_that_ends_with_it`,
  `test_a_start_at_or_after_the_end_of_the_sound_is_not_measured_and_says_so`.
