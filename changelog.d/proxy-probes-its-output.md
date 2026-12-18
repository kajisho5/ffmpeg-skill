### Fixed

- `proxy.py` says what its output lost again: it read its own output back as an input, so the output counted as a second picture and sound source, and the `audio_tracks_dropped` warning (a second audio track left out), the lost-HDR10 report and the 10-bit-to-8-bit note never appeared for a proxy. `cut.py`'s stream-copy check reads the segment it wrote as an output too.
