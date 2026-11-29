### Added

- `audio.py --limit --limit-mode true-peak` holds `--limit-ceiling` as a true peak in dBTP: the limiter runs at 4x the sample rate and returns to the original rate, with no delay and the same length. The result gains `limiter` and a `true_peak` verification step that measures the written audio. `--limit-mode sample` (the default) is the limiter as it was, byte for byte (#806).
