## After 4.40.25 — a stage that only draws copies AAC sound

- **caption.py, graphics.py and overlay.py copy the sound when it is AAC and the output is an
  MP4, MOV, M4V or MKV.** They draw on the picture, map the sound with no filter, and used to
  encode it again at AAC 192k. A staged render passed one AAC stream through up to seven
  encodes. Measured on the demo clip: seven 192k generations and one 128k left −41.9 dB of
  difference from the source, against −48.4 dB for the single 128k encode (signal −21.3 dB).
  Copying also keeps the source's own bitrate.
- **Anything else is encoded as before.** That covers PCM, MP3, Opus and other codecs, and an
  output in another container. The `--alpha-codec` paths keep their own audio line.
  `decision.kept_audio_args()` decides this.
- **Length and sync are unchanged.** None of the three filters or retimes the sound. overlay.py's
  `-t` at the main input's length bounds a copied track at its own end, as it did the encoded one.
  Test: `test_a_stage_that_leaves_the_sound_alone_copies_aac`.
