### Fixed

- `render.py` and `_common/timeline.py` now refuse negative `transition.duration` values (which previously emitted inverted transition/source ranges across XMEML, FCPXML, EDL, and OTIO) and reject zero or empty `clips[i].speed`, `frame.fps`, `frame.width`, and `frame.height` instead of falling back via truthiness checks.
