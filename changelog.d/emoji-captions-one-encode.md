### Changed

- `render.py`: a template render whose captions draw emoji from PNG assets now renders in one encode (`render_path: fused`) instead of falling back to the staged path (`captions_not_one_picture_chain`). The emoji land on the same pixels as in the staged render.
