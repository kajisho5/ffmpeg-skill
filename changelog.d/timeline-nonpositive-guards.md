### Fixed

- `_common/timeline.py` now refuses negative `transition.duration` values (which previously emitted inverted transition/source ranges across XMEML, FCPXML, EDL, and OTIO) and rejects non-positive `frame.fps`, `frame.width`, and `frame.height` (`0`, `0.5`, etc.) instead of falling back via truthiness checks.
- Both `_common/timeline.py` and `render.py` now validate `clips[i].speed` with `is not None` so empty-string `speed: ""` is refused while preserving `speed: 0` / `0.0` as "no speed change" per `docs/design-decisions.md`.
