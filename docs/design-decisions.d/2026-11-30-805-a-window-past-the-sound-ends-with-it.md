## After 4.37.0 — a band window past the sound ends with it (#805)

- **`--end` beyond the sound is the sound's end; `--start` at or after it is not measured, not refused.** The blocks the
  bands are measured in are sized from the window, and the window is the sound's own length when `--end` reaches past it:
  `--end 1000` already measured, `--end 100000` sized one block longer than the clip and read every band as null, and
  `--end 1000000000` made ffmpeg fail. A start at or after the end holds nothing to measure; it stays a `completed`
  result with every level null and the reason in `notes` ("the window starts at or after the end of the sound"), as a
  window shorter than one block already does, rather than a refusal: a script that measures a list of windows of one
  file gets one answer shape per window. Test: `test_a_window_that_reaches_past_the_sound_reads_as_one_that_ends_with_it`,
  `test_a_start_at_or_after_the_end_of_the_sound_is_not_measured_and_says_so`.
- **`fit.py --crop-path` keeps its 100000-point cap although a path far denser than the clip is slow.** Probed with
  every edge of the path file (empty, one point, huge or negative times, a window of 0, of half a pixel, past the frame,
  NaN, equal and descending times, 3000 and 100000 points): each is refused with its reason or runs. Only a path of
  100000 points on a 4 s clip did not finish in 60 s: ffmpeg's `sendcmd` reads the command file by the point, not by the
  frame (40000 points on 4 s: 15 s). At a density a clip can show, 25 points a second, the time is the encode's and
  linear: 1500 points on 60 s took 2.1 s, 15000 on 600 s took 31 s. A point beyond one per frame cannot move the
  window more often than the frames show it, so the cap is left where #803 put it.
