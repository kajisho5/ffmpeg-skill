## After 4.37.0 — a started bed keeps its own clock (#816)

- **With `--music-start` or `--effects-start`, a bed-targeted gain envelope's `t` is the bed's own time, not output time.** The envelope runs before `adelay`, so `t=0` is where the bed's sound begins. Code: `audio.main()`. Test: `test_a_started_bed_gain_envelope_keeps_the_beds_own_clock` (tests/test_audio.py).
- Its bound is one pass for a non-looped bed, unlimited by a pass when music loops, and always cut at the output's end.
