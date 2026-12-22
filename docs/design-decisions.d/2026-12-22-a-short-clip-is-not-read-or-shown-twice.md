## After 4.40.43 — the end of a clip that is not a whole number of windows or shots

- **`multicam.py --auto N` folds a last shot shorter than both `--min-shot` and half of N into the one before it.** A
  sound that ends some milliseconds after its picture ended every whole-second take on a flash of the next camera. Not
  `--min-shot` alone: at its default of 1.5 s, `--auto 1` would lose a whole last shot. Test:
  `test_multicam_auto_does_not_end_on_a_flash_of_the_next_camera`.
- **`cropdetect.py` reads as many windows as fit the clip without overlap, and `windows` is that number.** Spread over a
  4 s clip, five 2 s windows counted its middle three times, in `confidence` and as repeated `motion_centre` points. The
  windows keep their length (a 0.8 s one gives `--motion-centre` one point or none) and stay separate decodes (a damaged
  stretch costs one window, not the measurement). Test: `test_cropdetect_reads_no_second_of_a_short_clip_twice`.
