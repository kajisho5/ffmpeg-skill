# What it does when things do not fit

Short answers to questions people asked, with what is measured and what is not.

## The file has to stay under a size

`edit --max-mb 10` tries again by itself. It encodes at good quality first. If that is too big, it works out how much
each second may take and encodes again, up to four times. Where the picture would get muddy it is made smaller, and the
answer says so, with the size the whole picture would need. A limit that cannot be met at all is refused before
anything is written. The size of the finished file is checked, and one that is over the limit is reported as failed.

With `--size` the picture keeps the size you gave.

## Captions after pauses are taken out

Give the captions of the original to the call that cuts: `edit talk.mp4 --no-pauses --captions talk.srt`. Each caption
moves with its words. One that goes across a cut gets shorter by what was cut out of it, and the answer counts the
captions that were shortened or dropped. The same holds for `--from`, `--cut`, `--only` and `--speed`.

The text of a caption stays whole. One that goes across a cut can still hold words that were cut out: read those over.

Captions added to a video that was cut before have to be timed on that video. A file timed on the original does not fit
it, and nothing in the file says so.

## A dubbed line is longer than its place

`dubbing/timing` plans, and moves no cut. It speeds a line up only as far as `max_tempo`, lets it run over by at most
`max_overrun` and never into the next line, and never slows one down. A line that still does not fit is listed under
`unfit` with the speed it would need, for you to shorten the words. `max_tempo: 1` rules out any change of speed. The voice itself
comes from an engine you set up.

## Several cameras, and one of them drops frames

`multicam` lines the cameras up by their sound.

- Missing frames that left a gap in the times: every shot still starts and ends in its place.
- A camera that began late: the first camera is shown until there, and the answer says where.
- A camera that stopped early: the first camera is shown from there, and the answer says where.
- The first camera stopped early: its last picture stays wherever it is chosen after that, and the answer says where.
- Frames that are gone while the times go on as if nothing happened: this cannot be put right from outside. The picture
  is then shorter than the sound, and that is reported. Look at the lips in the shots of that camera.
- Clocks that run at different speeds over a long recording: `--fix-drift`.

Lip sync itself is not measured. The answer lists it under `unverified`.

## The frame follows a face

`edit --frame 9:16` does this without being asked. Where the picture cuts, the face is chosen anew. Of several faces it
follows the one that fills most of the picture, not the one who speaks. After a short disappearance the same face is
taken up again when it is the only likely one. To say who is shown and when: `--focus left --focus right@2`, or
[a list of speakers and their places](interview.md).

## Chinese captions

In the captions of `edit` and `caption`, rows break at punctuation and between words, not inside one that fits the row.
`text/compose` can break inside a word. How well the words are heard depends on the speech model,
and no error rate is claimed here. [Check the terms of your project](mandarin.md), and measure your own recordings with
the script described there.

## Chinese fillers

`silence --filler` takes out 嗯, 呃 and 唔, and so do the ranges proposed for [several takes](takes.md). 那个, 这个, 就是 and
然后 stay: they are ordinary words as well, and taking them all out breaks sentences. Name the ones to take out with
`--filler-extra 那个`, and see the list first with `--filler-list`. A transcript that names no language is read as
English: add `--filler-lang zh`. A sound that the listener did not write down is
not found.

## A silence in which something happens on the screen

Silences are found by the sound alone, so the two seconds after a click go too. `silence --list` shows what would be
taken out and writes nothing.

On a screen recording add `--keep-moving`, to `silence` or to `edit --no-pauses`: a pause in which the picture changes
stays as it is. `silence --list --keep-moving` names those pauses under `kept_moving`, with the moment of the change.
A pointer that moves is no change; a menu, a page or a window is. Somebody in front of a camera always moves, so there
nearly every pause would stay.

When the seconds in which nothing moves are the point, as where a program hangs in a video of a bug, name them: `edit
IN.mp4 --no-pauses --protect 0:12-0:20` leaves that stretch whole, silent or not, and the rest is still shortened. `make short`
takes `--protect` too. With `--keep-moving` the result of `edit` names the long pauses it took out because nothing moved in them.
What `--cut` names goes all the same. Or take out only the ones that may go, with `cut --remove`, or give more room around
speech with `--margin-tail 2`.

## Letters on a light picture

What is behind them is not measured. `edit --title` puts them on a plate and `edit --text` gives them a dark edge, so
both can be read on white. `overlay --text` has a thin edge only: add `--box`.

## Remotion and HyperFrames

`remotion-ffmpeg/render` runs the Remotion in your own project. It fails unless the file has exactly the size, rate and
number of frames that were asked for, decodes to the end, has sound where sound was asked for, and, for a layer with
transparency, is neither empty nor opaque all through. Whether the design looks right is not checked: look at it.
