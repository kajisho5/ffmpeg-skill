### Added

- `export.py --preset gif` takes `--gif-fps N`, `--gif-dither bayer|sierra2_4a|floyd_steinberg|none` and
  `--gif-colors N` (2..256); the defaults keep 12 fps, bayer at `bayer_scale=5` and 256 colours, so existing
  calls plan the same command (#889).
