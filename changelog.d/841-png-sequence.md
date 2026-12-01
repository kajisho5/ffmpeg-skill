### Added

- `export.py --preset png-sequence` (#841): every frame of an alpha source as numbered RGBA PNGs (16 bits a channel for a source deeper than 8) in a new folder, with `manifest.json` (frame count, rate, start timecode, sha256 per file). The frame count and each frame's alpha are checked against the source's; `--alpha-mode straight|premultiplied` as for the other alpha presets.
