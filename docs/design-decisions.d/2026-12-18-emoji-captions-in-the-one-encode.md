## After 4.40.29 — captions with emoji PNGs read into the one-pass render (#357)

- **Emoji drawn as PNGs no longer make a template render staged.** caption.py draws an emoji it
  has an asset for (`--emoji-assets`, the project key, brand.json or `FFMPEG_SKILL_EMOJI_ASSETS`)
  as an overlay of its own input, so its plan is a filter graph, not a chain. Before this change
  that sent the render to the staged path (`captions_not_one_picture_chain`). The caption plan is
  now read by the same step as a still layer's (`render._graph_stage`, through the one `take()` in
  `render_fused`): its PNG inputs are numbered after those already taken, its labels get the
  stage's prefix, and its graph joins the picture so far. The note of 4.40.x that listed "emoji
  drawn as PNG overlays" among the staged reasons no longer holds.
- **`captions_not_one_picture_chain` still exists.** It now means a caption plan with a sound
  filter, or a graph that reads a stream other than the source's picture and stills.
- **A PNG is one frame, not looped.** The overlay holds its last frame (`eof_action` repeat, the
  default), in the one graph as in caption.py's own encode, so no `-t` bound is added.
- **Measured.** A 6 s 640x430 talk to a reels frame with two emoji cues and an image layer took
  15.1 s fused against 17.1 s staged: one video encode instead of four. The emoji land on the same
  pixels (a mean difference of 1.27 of 255 over the frame, the encoder's noise).
  Test: `OnePassRenderTests.test_captions_with_emoji_drawn_as_pngs_read_into_the_one_encode`.
