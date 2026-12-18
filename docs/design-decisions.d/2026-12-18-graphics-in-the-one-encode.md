## After 4.40.29 — graphics templates read into the one-pass render (#357)

- **A `graphics` entry no longer makes a template render staged.** Each entry plans itself the
  way a layer does: graphics.py runs up to its encode, against the frame fit plans. Of the nine
  templates, chapter, countdown, bug, sticker and meme plan one filter chain; lower-third, title,
  progress and hook plan a graph whose extra pictures are `color=` sources inside it, with no
  input of their own. Both shapes go through the same `take()` in `render_fused` as captions and
  overlays, in the staged order: captions, graphics, overlays.
- **The arguments are built once.** `render.graphics_argv()` serves the staged loop and the
  one-pass plan, as `overlay_argv()` does for layers, so the two paths cannot drift apart.
- **`graphics_stage` stays as a reason.** It now means a template whose plan refused or failed, or
  does not read into the one graph; the staged path then runs it and says why.
- **Measured.** A 4.87 s 1080p clip to a reels frame with a title, a lower third, a progress bar,
  a text layer and loudness took 22.4 s fused against 43.0 s staged: one video encode instead of
  six. Both renders were verified; at 1 s and 4 s the frames differ by a mean of 1.0 and 1.6 of 255
  (the encoder's noise) and look the same side by side.
  Test: `OnePassRenderTests.test_graphics_templates_read_into_the_one_encode`.
