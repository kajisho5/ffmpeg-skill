# Where the time goes

Asked on 2026-12-25: does the program itself waste time, and would the rules of Blood (borrow instead of copying, flat data)
or the allocator that Rattle is built on make it quicker? The rule was set before measuring: only what takes 20 % of the
whole or more is worth it, one idea at a time, and the result has to stay the same.

## What was found

All tools were run once and the program's own share of the processor's time was read. For the 41 tools it is 0 to 8 %: FFmpeg
does the work. Two things were over 20 %: listening, and cleaning a sound (0.5 s in all, left as it is).

Listening to 150 s of a meeting, four cores, the middle of three runs:

| | Seconds | Memory |
|---|---|---|
| before | 25.7 | 1817 MB |
| an allocator that keeps its memory (mimalloc, in the Linux program) | 19.0 | |
| what the model remembers is lent to it, not copied: 110 MB for every word | 18.2 | |
| both | 15.9 | 1424 MB |

The words heard are the same to the letter.

## What came of it besides

- The model always worked out 30 s of sound, however short the sound was. Now it works out as much as there is and a little
  silence: about 30 % less time for 900 s of meetings, with as many words right, and less than half the time for a clip of a
  few seconds.
- One picture out of a video looked for faces in all of the video. It looks around its own moment now: 13.0 s before, 2.1 s
  after.

## What was tried and is not in it

Newer processor instructions, the model's numbers sorted beforehand, idle cores lent to a busy window: no gain, or other words.
