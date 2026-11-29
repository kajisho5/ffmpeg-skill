### Added

- `audio.py --music-start SECONDS` and `--effects-start SECONDS` begin a bed at a given time of the output, counted in samples at the main track's rate (`adelay=<round(seconds*rate)>S:all=1`); a start at or after the end of the main track is refused (`bed_starts_after_end`) (#816).
