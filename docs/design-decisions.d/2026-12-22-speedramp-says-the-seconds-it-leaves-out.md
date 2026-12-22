## After 4.40.43 — speedramp.py says the seconds it leaves out

- **The last segment's stated end is the cut, and what is left after it is named.** The coverage check takes an end up
  to 0.5 s before the clip's, for a caller who rounded the length, and the tail is not drawn at the last factor. The
  seconds after it went without a word; a `notes` line names them and the end that keeps them, in the plan as in the
  run. Within 50 ms of the clip's end nothing is cut and nothing is said. Test:
  `test_speedramp_last_segment_inside_the_coverage_slack_keeps_its_end`.
