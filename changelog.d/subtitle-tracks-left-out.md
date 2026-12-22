### Fixed

- `reverse.py` on a file without sound (or with `--no-audio`), and `sync.py --trim-second` of a picture it moves, no longer keep a subtitle track at the source's times; they leave it out and say so. `sync.py`, `multicam.py`, `grid.py` and a render of several clips say when a source's subtitle track is not in the output (`source_items_dropped`).
