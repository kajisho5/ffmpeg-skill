## After 4.40.40 — a value is what it says: empty, zero, a negative time and Python's number syntax

- **An option typed with nothing in it is refused.** `--end ""` (an unset shell variable, or a
  caller that wrote the key with no value) was read as the option left out on 70 options of 21
  tools: `speedramp --end ""` ran to the clip's end, `multicam --switch ""` fell through to
  `--auto`, `caption --srt ""` burnt nothing. `apply_common` refuses an empty or blank value, as it
  refuses a number outside its range, unless the option's help says what empty means
  (`metadata --title ""` clears the tag). Code: `runner.apply_common()`. Test:
  `test_no_tool_reads_an_empty_value_as_not_given`.
- **A time or a length read by `time_arg()` is 0 or more.** The time grammar took a sign: `look
  --at -1` wrote a frame stamped `-1:59:59.000` as `<stem>_-1.000s.png`, and `graphics`,
  `overlay --start/--end` and `look --compare-at` planned a negative; `cut`, `pad`, `probe
  --keyframes-near` and `freeze` refused it each in its own words. `time_arg()` refuses it for
  every flag (their own checks are gone). An offset that may be negative reads its sign first
  (`signed_time_arg()`, `caption --offset`), and a `cut --remove` range may still start before 0,
  where it is clamped. Not changed: a project's times in `render.py` are read with `parse_time()`
  and checked there. Test: `test_no_tool_takes_a_negative_time`.
- **Zero is decided by the help on the tools swept by hand too.** The #749 rule was tested on the
  sweep's table only. `insert --width/--height 0` sized the frame from the still, `join
  --width/--height/--sample-rate 0` took the first clip's, `multicam --auto 0` answered "give
  --switch or --auto", `multicam --max-offset 0` reported an offset it never searched for (the
  A190 defect `sync.py` refused), and `--analyze-seconds 0` failed in ffmpeg. Those helps, `grid
  --font-size` and `sync --drift-window` state `> 0`; sync's own two checks went with it. Test:
  `test_the_tools_swept_by_hand_take_no_number_outside_their_help`.
- **Python's number syntax is not a value.** `int()` takes a sign, spaces and underscores:
  `look --tiles 1_0x1` was a 10x1 sheet, `overlay --position 1_0,10` a position, `check
  --expect-changed 0-1@0,0,1_0,10` a rectangle, and `fit --aspect +16:9` an aspect. These read
  plain whole numbers (`decision.whole_numbers()`), and an aspect side is above 0: `0:9` was
  documented as "no aspect" but gave `--width 200` a 200x200 frame. The 2.2.1 reason for keeping
  them (a patch release refuses nothing fit.py took) was about that patch release. Not changed:
  `render.py`'s `frame_from_preset()` keeps its looser match, which only picks a preset's size.
  Tests: `test_a_value_read_as_another_is_refused`, `test_fit_aspect_reads_plain_whole_numbers_above_zero`,
  `test_the_export_and_fit_py_read_one_aspect_grammar`.
- **A word that stood for "not given" is one option's.** `fit.py --rect` refuses every other
  option, and counted any option holding the word `crop` as unset, so `--rect 100:100 --duration
  crop` passed; only `--fit crop` is what `--rect` does. And `speedramp --speed` rebuilt its span
  with `repr()`, which writes `1e-05`, a text its segment grammar cannot read: `--end 0.00001`
  is now refused as a span that holds no frame. Same test.
- **A list of inputs is read around the options between them.** argparse ends a positional list at
  the first option, so `sync.py a b --json c` refused `c` while `a --json b c` ran, and join,
  multicam, grid, probe and verify refused both. A parser with a `*` or `+` positional parses
  intermixed (`runner.add_common()`; `_contract._capture_parser()` captures that call as well),
  except after `--`, which Python 3.11's intermixed parse drops (`probe.py --json -- -report`).
  Test: `test_an_option_between_two_inputs_does_not_end_the_list`.
- **`cropdetect.py` and `insert.py` plan on an input an earlier stage writes.** cropdetect decoded
  the missing file under `--dry-run` and failed as `kind: ffmpeg`, and insert called the probe
  stub "a video, not a still image" (the stub has a sound entry). cropdetect skips the
  measurement (`measurement_input_pending`) as scenes and check do; insert plans a placeholder
  frame and says so in `notes`. Not changed: `silence`, `crop`, `freeze`, `loop`, `redact`,
  `speedramp` and `multicam` still refuse a dry run on a pending input (the 3.8.6 entry). Test:
  `test_cropdetect_and_insert_plan_on_an_input_an_earlier_stage_writes`.
