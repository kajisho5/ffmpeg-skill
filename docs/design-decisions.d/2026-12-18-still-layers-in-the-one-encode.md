## After 4.40.27 — still and text layers read into the one-pass render (#357)

- **An image, logo or text overlay no longer makes a template render staged.** Before, any
  `overlays` entry blocked the one-pass render. Now each layer plans itself the way fit, caption
  and loudness do: overlay.py runs up to its encode, against the frame fit plans. A text layer is
  one more drawtext chain. A still layer is an input and a graph: render renames the graph's
  labels per layer, numbers its input after those already taken, and joins it to the picture so
  far. The export then reads the whole picture from one `-filter_complex` instead of `-vf`
  (`runner._graph_command`).
- **A video or keyed layer stays staged** (`overlays_stage`), and so does a layer whose plan reads
  another stream, carries an audio filter, or refused. The reason code is the existing one, with
  its text widened.
- **A looped still is bounded on its input.** The staged layer ends its output at the main
  input's length with `-t`. In the one graph that bound goes on the still itself (`-loop 1 -t T`),
  or the export never ends.
- **The text a layer draws is written into render's work directory.** drawtext reads it from a
  file. A planning child used to write it to a directory removed when the child exited, before
  the export read it. It is written there only while planning.
- **Measured.** A reels template of a 7.85 s 1080p talk with captions, loudness, a logo and a
  timed text layer took 22.6 s fused against 41.9 s staged. That is one video encode instead of
  five. Both renders were verified, and the logo and text land on the same pixels. The fused
  render keeps the source's 235 frames. The staged one has 236, because its overlay stage holds
  the last frame out to the audio's 7.850 s.
  Test: `OnePassRenderTests.test_a_still_and_a_text_layer_read_into_the_one_encode`.
