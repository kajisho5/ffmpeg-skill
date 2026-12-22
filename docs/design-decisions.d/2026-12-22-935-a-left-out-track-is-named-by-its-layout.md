## After 4.40.43 — a loudness pass keeps the layout of the first track, and says which tracks it left out (#935)

- **The first audio track is the one normalised, whatever the default flag says.** A file whose
  first track is mono and whose second, default track is stereo gives a mono output with
  `verified: true`: the loudness was measured on the track that was written (`PROBED_AUDIO`, A110).
  Following the default flag would make `probe.py`'s `audio` and the written sound two different
  tracks. `verified` does not depend on the tracks left out, as it does not on `source_carry`.
- **The warning gives the layouts.** `audio_tracks_dropped` reads "the source has 2 audio tracks
  (mono, stereo); this output kept 1 (mono)", because a count alone let a mono first track read as
  a downmix. The code and its fields are unchanged. No path that normalises folds a stereo track,
  so there is no channel step in `verification`. Code: `emit._report_dropped_audio_tracks()`,
  `probe.track_layouts()`. Tests: `LoudnessChannelsTests`.
- **A tool with no single output is compared by its first file.** `loudness.py --versions` makes
  every file from one source in one way, so one comparison (tracks, HDR10, bit depth,
  `source_carry`) stands for all. A file the run wrote and then measured is not a second source.
  Code: `emit.emit()`, `emit._several_sources()`. Test:
  `test_a_result_never_says_less_than_the_output_lost`.
