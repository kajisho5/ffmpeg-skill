---
name: verify
description: Run a change to ffmpeg-skill for real before calling it done — every tool as it was and as it is now on the same clip, whose picture or sound came out different, sheets of before and after to look at, and input meant to break the tool. Use after a change to scripts/ or templates/ and before its pull request is merged. Not for a change to documents or tests alone.
user-invocable: true
---

# Verify a Change

The worst failure here is an output that is wrong while its document says `completed` and
`verified: true`: the agent that called the tool never sees the picture. The tests know what their
authors thought of. So run the change, compare what it made, and look at it.

1. **Before and now.** Name the tools you meant to change, or `none` for a refactor:

   ```bash
   python3 tests/before_after.py --expect fit,pad    # two and a half minutes on two cores; --only fit while working
   ```

   It makes 56 calls with the code this branch left main with, the same calls with the working tree, and
   compares every decoded frame, the sound, the streams and the result document. `NOT MEANT TO CHANGE` is a
   finding however small the difference: a shared step reached a tool you did not think of.

2. **The call the change is about.** Those calls go the ways most used, not through every option. Run
   yours too; for a fix, the call in the report, on the kind of input it names:

   ```bash
   python3 tests/before_after.py --call 'fit.py {clip} --aspect 9:16 --fit crop --crop-x 0.2' --clip report.mov
   ```

3. **Look.** Open every sheet named after `look:`: three frames before, the same three now, and their
   difference, brightened. Say what is different and whether that is what was meant. A sound that differs:
   `python3 scripts/loudness.py FILE --measure-only` on both of the files named after `kept:`.

4. **Try to break it.** `python3 tests/edge_values.py --only fit` gives every number of the tool a 0, a -1 and
   a billion. Then by hand, with the option you changed: a clip without sound, a sound without picture, an
   odd-sized frame, an empty file, one cut off in the middle, a name with spaces and Japanese in it, a time past
   the end, an output that exists, an output that is the input. Each works, or is refused with a message
   that says what to do, with nothing written and the input as it was. Never a traceback, never a hang.

5. **The review page** (`scripts/_review.py`, `scripts/_review.html`) is looked at in a browser: "Verifying a
   change" in `.claude/skills/review-page-ui/SKILL.md`.

6. **Say what you ran and what it showed**: which calls differ and why, the sheet you looked at, what was
   refused. A step you did not run is named as not run, a command that did not start is given with its error.
   This machine has one FFmpeg; the other versions, macOS and Windows are CI's, a hardware encoder nobody's.

This is not the review and not the test suite: `.claude/skills/code-review/SKILL.md` has the first, `npm test`
the second.
