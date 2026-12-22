## After 4.40.43 — the source's own rate is written exactly

- **`decision.source_rate()` gives the rate a tool takes from the source, with its exact text.** `probe()`'s `fps` is
  29.97 for 30000/1001, and a filter or `-r` written from it is read back as 2997/100. The rate is `r_frame_rate` where
  it agrees with `fps`, else `avg_frame_rate` (field-coded video states its field rate in the first). A variable-rate
  source has an average only: it is written rounded, as `cfr_args()` writes it, and so is `broll.py`'s B-roll over such
  an A-roll. Test: `test_no_command_rounds_the_sources_own_rate`.
