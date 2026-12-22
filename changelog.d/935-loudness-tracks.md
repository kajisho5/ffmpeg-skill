### Fixed

- `loudness.py --versions` and `loop.py` say when the source had more audio tracks than the file they wrote (`audio_tracks_dropped`). Both left the other tracks out with `verified: true` and no word. The warning now gives each track's channel layout on every tool, so a mono first track beside a stereo one does not read as a downmix; a stereo track stays stereo on every loudness path. `loop.py` and `--versions` also report lost HDR10 metadata and a lower bit depth, as the other tools do (#935).
