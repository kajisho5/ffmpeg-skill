### Fixed

- `audio.py`: `--track-name` / `--track-lang` without `--track` now label the input's own sound (track 0) through the track write path, instead of being refused as a switch that is off; a one-track delivery can carry its name and language without a dummy `--track`. Refusals that remain beside the labels alone (a flag that rebuilds the sound, a container that holds one stream) name the label flags rather than `--track` (#807).
