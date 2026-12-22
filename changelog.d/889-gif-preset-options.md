### Fixed

- `export.py --preset gif` no longer hard-codes 12 fps, `bayer:bayer_scale=5` and a 256-colour palette:
  `--gif-fps N`, `--gif-dither bayer|sierra2_4a|floyd_steinberg|none` and `--gif-colors N` (2..256) choose
  them, and each is refused without `--preset gif`; the defaults keep the old chain byte for byte (#889).
