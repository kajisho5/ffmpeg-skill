---
name: verifying-finished-media
description: Before calling a change to an ffmpeg-skill tool done, make the same video with the code from before and after it, have check.py say where the two differ, open them side by side with look.py, and try input meant to break the tool — because a wrong picture or a thinner sound still comes back as completed and verified true, and the agent that called the tool never sees the file. Use after changing anything under scripts/ and before reporting it finished, above all after touching scripts/_common/, whose steps many tools share; also when passing tests are about to be the only evidence that a video is right.
---

# Verifying Finished Media

The worst thing a tool here can do is write a wrong video and answer `completed` and
`verified: true`. The agent that called it has not seen the video, so nobody notices. Passing
tests do not rule it out. Before saying that a change is done, make the file, compare it, and look
at it.

Two faults put into `scripts/_common/decision.py` on purpose show it: the picture 4 px too low
between its bars, and the sound at 128k in place of 192k. `fit.py` answered `completed` and
`verified: true` both times.

Everything below uses tools that are on `main`. `fit.py` and its options are the example: put the
tool you changed there, with the options your change acts on. For a bug fix, use the same kind of
video as the report.

## 1. Make the same video before and after

```sh
git fetch origin main
git worktree add --detach /tmp/v/main origin/main
ffmpeg -v error -i demos/footage/ai_talk_en.mp4 -t 3 -c copy /tmp/v/clip.mp4
python3 /tmp/v/main/scripts/fit.py /tmp/v/clip.mp4 --aspect 9:16 --fit pad -o /tmp/v/before.mp4
python3 scripts/fit.py /tmp/v/clip.mp4 --aspect 9:16 --fit pad -o /tmp/v/now.mp4
```

On a branch that is behind `main`, name `$(git merge-base origin/main HEAD)` in place of
`origin/main`, or what others merged since shows up as yours.

## 2. Ask whether only what should change did

```sh
python3 scripts/check.py /tmp/v/now.mp4 --compare /tmp/v/before.mp4 --expect-changed none --expect-audio-changed none
```

- `none` says that nothing should have changed. Where something should, give the seconds:
  `--expect-changed 1-2`.
- `change_scope` or `audio_change_scope` at FAIL: something changed that was not meant to.
- When nothing should have changed, PASS is not enough, because both rows let small differences
  through. `similarity` must read `SSIM 1.0000` and `PSNR identical`, and `audio_change_scope` must
  read `largest unchanged window None dB`. Any number there is a small change: the 128k sound above
  passed with `-27.2 dB`, and a sound 1 dB quieter with `-19.1 dB`.

## 3. Look at it

```sh
python3 scripts/look.py /tmp/v/before.mp4 --compare /tmp/v/now.mp4 --at 1 -o /tmp/v/sheet.png
```

Before is on the left, after on the right. Open the picture and put into words what changed and
whether it is what you meant.

## 4. Check the tools you did not touch

After a change in `scripts/_common/`, do 1 to 3 for other tools that use it as well: at least fit,
cut, caption, audio and export. A change to a shared step can move the picture or the sound of a
tool nobody was thinking of.

## 5. Try to break it

```sh
python3 tests/edge_values.py --only fit
```

This gives every numeric option 0, -1 and a very large value (`.claude/skills/edge-probe/SKILL.md`
says how to read the rows that ran). Then try these by hand:

- a video without sound, a sound without a picture, a video with an odd width or height
- an empty file, a file cut off in the middle
- a file name with spaces and Japanese in it
- a time after the end of the video
- an output that is already there, an output that is the input

It passes if it works, or refuses and says what to do instead. It fails if it ends in a traceback,
hangs, or changes the input file.

## 6. Say what was done and what was seen

Put into the report the commands you ran, what the comparison said and what you saw in the
picture. For a step you did not do, write "not done".

Then clean up, or the next run finds these files in its way:

```sh
git worktree remove --force /tmp/v/main
rm -r /tmp/v
```
