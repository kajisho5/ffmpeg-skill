### Fixed

- The true-peak limiter (`audio.py --limit-mode true-peak`) and `loudness.py` keep the 20 kHz third octave (#842): their 4x round trips, `audio.py --sample-rate` and the drift correction of `sync.py` and `multicam.py` resample with a longer filter (`filter_size=128:cutoff=0.995`) instead of swresample's default, which took 0.4 to 0.6 dB off it.
- A true-peak limiter driven hard holds its ceiling (#842): when the written true peak is over `--limit-ceiling`, the run is repeated with the 4x limit lowered by the excess (up to three runs), and a file still over then fails with `kind: verification` instead of reporting `completed`.
