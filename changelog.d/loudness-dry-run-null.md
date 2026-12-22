### Fixed

- `loudness.py --dry-run` on a file that does not exist yet reports null in `measured`, not an invented -20 LUFS, in every mode; the planned command's stand-in values are named as such.
