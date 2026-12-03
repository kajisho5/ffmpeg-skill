### Fixed

- The placement check that `caption.py`, `overlay.py` and `graphics.py` run after a burn read each sampled render 256 times instead of once; a 4-cue 1080x1920 caption burn took ~41 s, ~37 s of it here (#861, reported by tj537). The measured box is unchanged.
