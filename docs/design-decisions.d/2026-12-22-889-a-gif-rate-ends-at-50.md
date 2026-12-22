## After 4.40.44 — a GIF's rate ends at 50 (#889)

- **`export.py --preset gif --gif-fps` takes 0.1 to 50, not 60.** A GIF times each frame in hundredths of a second, and
  browsers hold a frame shorter than two of them for ten. At 60 fps a third of the frames are one hundredth long, which
  makes 5.6 s of a 2 s clip by that rule. 50 is the last rate at which no frame is that short. `--gif-colors 2` writes
  both entries as colours (`reserve_transparent=0`); from 3 up one entry is the transparent one that unchanged pixels
  are written with. Code: `export.main()`. Test: `test_export_gif_writes_the_rate_and_the_palette_asked_for`.
