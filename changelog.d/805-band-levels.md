### Added

- `loudness.py --measure-only --bands octave|third_octave [--per-channel] [--stereo-width] [--start T --end T]` measures the average level per fixed frequency band (unweighted dBFS, ISO 266 centres, the edges used are in the result) and the L/R correlation and side-to-mid ratio, as `bands` and `stereo_width` beside the unchanged `measured`. One decode, an 8th-order Butterworth band-pass per band, a gate (-70 dBFS, then 20 dB under the rest) so silence does not pull the average down; a level that could not be measured is `null` with a note (#805).
