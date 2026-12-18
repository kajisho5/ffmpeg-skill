### Changed

- `render.py`: a template render with image, logo or text `overlays` now renders in one encode (`render_path: fused`) instead of falling back to the staged path. A 7.85 s 1080p reel with captions, loudness, a logo and a text layer took 22.6 s instead of 41.9 s (one video encode instead of five). A video or keyed layer still renders staged (`overlays_stage`).
