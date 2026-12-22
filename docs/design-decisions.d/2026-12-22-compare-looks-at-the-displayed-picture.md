## After 4.40.43 — check.py --compare looks at the displayed picture

- **Both files are scaled to square pixels before SSIM and PSNR, as `--expect-changed` scales them.** 1440x1080 at 4:3
  pixels is compared with its 1920x1080 copy, and two files of one stored size shown at two shapes are "not compared".
  The resolution row still judges the stored short side, and gives the displayed size beside it when the two differ.
  Code: `probe.compare_pictures(squares=)`. Test: `test_compare_squares_the_pixels_of_both_pictures`.
