### Added

- `render.py --export-timeline edit.xml` exports `image`, `logo` and `video` entries from `overlays[]` onto upper XMEML video tracks with timing, `position`, `scale` and `opacity`, leaving `text` overlays and unexported overlay options (`chromakey`, `fade`, or unmappable geometry) in `timeline.not_exported` while keeping FCPXML, EDL and OTIO unchanged (#849).
