### Fixed

- An exception a tool does not catch in its main thread no longer ends the run with a traceback and
  nothing on stdout: it is printed as a failure document, `kind: internal` (`code: INTERNAL_ERROR`,
  exit 1), with the traceback kept on stderr and the files the run left on disk named.
- Values that crashed are refused with `kind: input`: a time flag past 9007199254740 s, where a time is no longer held
  to the millisecond (`loop
  --crossfade 1e308`, `pad --start`, `overlay`/`graphics --end`, `caption --offset`), an empty
  `caption --offset`, a `--fps` below 0.0005 (`fit --fps 0.0001`), a non-ASCII digit in `join
  --allow-silent` and `FFMPEG_SKILL_ENCODE=quality=`, `fit --aspect 0:N` with `--crop-path`,
  `speedramp --speed 1` over a clip of no length, `insert --duration` under a millisecond, and a
  still A-roll in `broll.py`. `caption --fps` under 0.5 no longer divides by zero.
- `audio.py --limit --limit-mode true-peak` without `--limit-ceiling` runs its second pass when the
  first overshoots 0 dBTP, instead of failing with a traceback and leaving the first pass's file.
- An output written with no stream at all is `kind: output` before the tool reads its probe.
