### Fixed

- `sync.py` and `multicam.py` now compute the full overlap range in `refine()` when correlating unequal-length clips, instead of truncating both envelopes to `min(len(ref_e), len(oth_e))`.
