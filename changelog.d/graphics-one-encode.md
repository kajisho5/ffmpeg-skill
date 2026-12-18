### Changed

- `render.py`: a template render with `graphics` (any of the nine templates) now renders in one encode (`render_path: fused`) instead of falling back to the staged path. A 4.87 s 1080p reel with a title, a lower third, a progress bar, a text layer and loudness took 22.4 s instead of 43.0 s (one video encode instead of six). `graphics_stage` now names a template whose plan was refused.
