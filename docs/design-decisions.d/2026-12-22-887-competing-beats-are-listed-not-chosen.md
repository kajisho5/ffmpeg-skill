## After 4.40.44 — competing beats are listed, not chosen (#887)

- **`scenes.py --beats` lists other tempos and the off-beat in `beat_grid.alternatives` and keeps the grid it chose.**
  Which of several real periods is "the beat" is a listener's answer: a half-time groove and its double both fit the
  same hits. On 96 drum patterns with 2 to 12 ms of human timing the chosen grid was the beat in 37, and the beat was
  chosen or listed in 72. `cut.py --snap beats` moves points to the chosen grid only, so no cut moves because a list was
  added. Noise and speech have alternatives too, beside a low `confidence`. Code:
  `decision.beat_grid(report_alternatives=True)`. Tests: `test_scenes_beats_reports_competing_tempo_peaks`,
  `test_beat_alternatives_hold_the_true_tempo_of_played_patterns`.
