# Timestamp grammar

Timestamp flags (`--start`, `--end`, `--at`, `broll.py --from`, `--duration`, `--offset`, and the times in cue and chapter files) take seconds, `mm:ss(.fff)`, `hh:mm:ss(.fff)` or SMPTE `hh:mm:ss:ff` with `@fps` (`00:01:02:15@29.97`) — an NLE cue sheet pastes as-is. A `;` drop-frame timecode (`00:01:02;15`) works in a `--text` cue file at 29.97 or 59.94 fps and is refused in a flag. Length flags (`--min-silence`, `--margin`, `--fade`) are plain seconds. `render.py --from` takes a stage name, not a time.
