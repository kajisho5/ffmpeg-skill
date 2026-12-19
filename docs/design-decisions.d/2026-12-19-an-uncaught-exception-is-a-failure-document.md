## After 4.40.40 — an exception no tool caught is a failure document, and a time is held to the millisecond

- **An exception no tool caught ends in `die()`, `kind: internal`** (in the main thread, after
  `add_common()` has run, which every tool calls before it parses its arguments). Every other ending
  of a run prints one document (`emit()` or `die()`); a traceback printed none, so a `--json` caller
  read an empty stdout and exit 1. `add_common()` installs `emit.internal_error` as
  `sys.excepthook`: the traceback still goes to stderr (it is what a report needs), then `die()`
  prints the document with the exception's name and message and the files the run wrote and left on
  disk. `code` is `INTERNAL_ERROR`, which the contract's enum already listed. A kind of its own, not
  `input`: the caller did nothing wrong that a changed flag would fix, and the usage record already
  counted these runs as `kind: internal` (#689). It is the floor, not the fix: a value that reaches
  one is refused where it is read. Code: `emit.internal_error()`, `runner.add_common()`. Test:
  `test_an_exception_no_tool_caught_ends_in_a_failure_document`.
- **A time flag past 2^53 / 1000 s (9,007,199,254,740 s) is refused**, because past it a float no
  longer holds a time to the millisecond, the precision every time is read and written at; 1e308 s
  made an infinite frame count in loop, pad, overlay, graphics, caption --offset and broll --from.
  The bound is that fact and not #645's million: "a band window past the sound ends with it" (#805)
  keeps `loudness --end 1000000000` as the sound's end and `--start 1000000000` as not measured,
  and both still are. Its "whatever its size" now stops at this bound. `time_arg()` reads the time
  flags; a project's or a cue file's times go through `parse_time()` and are not held to it.
  **`--fps` states `0.0005..1000000`**: below 1/2002 fps `timeline.exact_rate()` reads the rate as
  0/1, a TimelineError in fit and join. Code: `decision.time_arg()`, `decision.fps_value.range`.
  Tests: `test_a_value_that_ended_in_a_traceback_is_refused_as_an_input`, and the guard
  `NumericGuard.test_no_tool_ends_in_a_traceback_on_an_edge_value`.
