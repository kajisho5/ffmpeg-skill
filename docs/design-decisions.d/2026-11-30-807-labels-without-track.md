## After 4.35.0 — `--track-name` / `--track-lang` without `--track` label the input's own sound (#807)

- **The #420 refusal of the labels alone ("as a switch that is off") is reversed.** The help text
  always said the labels apply "in track order (the input's own sound first)", and a one-track
  delivery that must carry a name or a language had no way to say so: `audio-production-skill`
  worked around it by feeding a stream-less metadata file as the input and passing its one real
  mix as a `--track`. `--track-name` / `--track-lang` with no `--track` now take the `write_tracks()`
  path with the input's sound (`--audio-stream`) as the only track: the picture is stream-copied,
  the sound is written as PCM in `.mov` / `.mkv` and AAC in `.mp4`, exactly as track 0 of a
  `--track` run, so an existing `--track` run's output and JSON are unchanged.
- **What is still refused beside the labels alone is refused in their name.** A flag that rebuilds
  the sound (`track_rebuilds_sound`) and a container that holds one stream (`track_container`)
  used to name `--track`, which the caller had not given — the `.wav` refusal even sent them to
  add a `--track` they did not want. Both refusals now name `--track-name` / `--track-lang` when
  no `--track` is given; the messages beside an actual `--track` are unchanged. Labelling a
  processed track (the labels beside `--gain` and the rest) stays out of scope: the track path
  runs no filter, so the refusal stands, with the hint to process first and label the result.
- **The count check is the existing one.** More names or languages than the one track is
  `track_labels`, counted by `write_tracks()` against its sources (the input's sound plus each
  `--track`), so the labels alone inherit it rather than growing a second check.
  Tests: `test_labels_without_track_name_the_inputs_own_sound`,
  `test_track_refusals_name_their_reason_and_run_under_a_dry_run`.
