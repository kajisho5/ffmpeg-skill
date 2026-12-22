### Changed

- `fit.py --aspect` with no `--width`/`--height` delivers the aspect's standard canvas (9:16 1080x1920, 16:9 1920x1080, 1:1 1080x1080, 4:5 1080x1350; another aspect keeps the source's long side) instead of a frame fitted inside the source's short side; render.py and the exported timeline sequence take the same canvas, and that canvas smaller than the source frame warns as `frame_smaller_than_source` (#860). A frame of your own is `--width`/`--height`, as before. `batch.py` serves files it made before the update from its cache: `--force` makes them again.
