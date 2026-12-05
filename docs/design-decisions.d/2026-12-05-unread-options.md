## After 4.40.6 — an option this call does not read is refused, by one shared step (#873)

- **3.8.5's rule is applied from each tool's own condition.** `runner.refuse_unread()` takes, per
  option, whether this call reads it and what would make a call read it ("with --fit crop and a new
  size, or --zoom"). An option given away from its default that this call does not read is refused
  (`kind: input`) with that text. The default given explicitly is not refused, as under 3.8.5.
- **The condition is what the arguments decide, not what the input holds.** An option read only on
  some inputs (`--emoji` on a cue with emoji, `color.py --force` on an HDR source, `fit.py --smooth`
  on a slow-down, `--tonemap` on a PQ source rather than a BT.2020 SDR one) is accepted on every input
  of its mode: whether it applies is known after a probe or a measurement, and a refusal that depends
  on the file would make one command line work on one clip and fail on the next.
- **Two inputs that give the same thing are refused together.** `silence.py --transcribe` with
  `--words`, and `redact.py --rect` with `--x/--y/--width/--height`, each dropped one of the two without
  a word. `caption.py --srt` beside `--text` is kept: `--text` supplies the cues, as
  `test_caption_karaoke_text_keeps_its_own_word_timing_source` pins.
- `tests/unread_options.py` and `test_no_tool_takes_an_option_this_call_does_not_read` give every
  option of every tool in tests/sweep.py's table one value away from its default; an option whose
  dry-run plan does not change is listed in its `READ_AT_RUN` with where it is read instead.
- Not changed here: `caption.py --language` is not checked to be a language code outside `--mode mux`.
