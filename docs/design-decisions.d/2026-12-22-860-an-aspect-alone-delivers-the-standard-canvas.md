## After 4.40.43 — an aspect alone delivers the standard canvas (#860)

- **An aspect with no width/height delivers that aspect's standard canvas, in 4.x.** This
  reverses the After 4.3.4 decision that `fit.py --aspect` alone keeps the source's size (a
  1280x720 clip made 9:16 was 406x720, with a note naming the `--width` for the usual frame).
  The reason for reversing it in 4.x, rather than waiting for 5.0, is the repeated reports
  that the small frame was a surprise: the one-flag vertical is a delivery request, and the
  file it wrote then failed frame-size checks. 9:16 is 1080x1920, 16:9 1920x1080, 1:1
  1080x1080, 4:5 1080x1350; another aspect keeps the source's long side. A named width or
  height is used exactly as before.
- **The rule lives in `frame_size()`** (`scripts/_common/decision.py`), not in fit.py alone,
  so render.py's fit stage, its join crop and preview, and the sequence frame
  `--export-timeline` writes all size an aspect-alone frame the same way: the rendered file
  and the exported sequence agree.
- **`frame_smaller_than_source` warns only on the aspect-alone path**, when the standard
  canvas has fewer pixels than the source frame (a 4K clip made 9:16). An explicit
  `--width 640` is the size asked for and is not warned about.
- Code: `decision.frame_size()`, `decision.default_canvas()`. Tests:
  `test_fit_aspect_alone_delivers_the_standard_canvas`,
  `test_rendered_frame_and_exported_sequence_agree_on_an_aspect_alone_frame`.
