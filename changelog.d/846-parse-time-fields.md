### Fixed

- A time written as `mm:ss`, `hh:mm:ss` or `hh:mm:ss:ff` is refused, `kind: input`, when a field is not a plain number or its minutes or seconds are 60 or more. Before, `--start 1:-30` cut from 30 s, `1:90` was read as 150 s and `0:1e1` as 10 s. In a `caption.py --text` cue file such a time stops the run instead of the line being auto-timed. A time in seconds and the hours (or the minutes of `mm:ss`) are read as before, and an `.srt` file's own times are read as FFmpeg reads them (#846, by divya0795).
