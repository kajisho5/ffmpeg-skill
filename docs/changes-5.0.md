# What 5.0 changes for a caller

Each old call beside the new one. `tests/changes.py` holds the same as code, and `tests/changed.py` runs
the new side of it.

## Rules behind the list

- A name that worked and was not misleading keeps working. A guess that runs beats a guess that is
  corrected.
- A value that would silently mean something else is refused with the whole new call written out, never
  reinterpreted.
- A result says one fact once, as a number where it is a number, and `null` where it was not
  measured.

## Options

| Tool | 4.x | 5.0 |
|---|---|---|
| `redact` | `--rect X:Y:W:H`, the other order than `fit` and `crop` | refused, and the refusal writes the call with `--x --y --width --height` filled in |
| `audio` | `--denoise-strength N`: a higher number removes less | `--denoise-floor DB`, the level under which sound is noise (-60 to -20); the old name is refused with the new call |
| `check` | no platform means YouTube, and a stated `--lufs`, `--tp`, `--aspect` or `--max-duration` only warns | no platform means none: what the caller states fails when missed, and everything else is measured and shown (`INFO`), not judged |
| `check` | a missing subtitle track or podcast chapters count as a warning | shown, not counted; a track without a language tag still warns |
| `export` | `--preset reels` (x, tiktok, shorts, linkedin) cuts a longer video at the platform's length | writes the whole video and says how much is over; `--duration` cuts |
| `batch` | `--timeout` limits one step, and with `--jobs` the whole batch | `--timeout` is one FFmpeg run, as in every tool; `--total-timeout` is the whole batch, and there is none unless it is asked for |
| `batch` | a file a recipe names is looked for in three folders | in the recipe's own; one that lies only in the working directory is refused, with the path to write |
| `silence` | `--filler` removes `é` (pt), `este` and `esto` (es), which are ordinary words | not unless `--filler-extra` names them |
| `join` | `--allow-silent 1` counts from 1 while results count from 0 | takes the path, or the number results use (repeatable); a number whose clip is not silent is refused |
| every tool | some time options take only seconds | every time option takes `90`, `1:30`, `0:01:30.5`, `1m30s` and `500ms` |
| every tool | a number is a bare number | it may carry its own unit: `-3dB`, `-14LUFS`, `50%`, `30fps`, `2x` |

Taken now where 4.x refused, so nothing breaks: a colour by its name in `caption`, `graphics`, `make short` and
brand files (`--color yellow`, `navy`, `#fd2`), and `overlay --logo logo.png`, the way `edit` takes it.

Options that did nothing are still taken and no longer shown: `cut --keep-hevc` and `--edit-list`,
`export --normalize` and `--allow-long`, `freeze --mode`, `caption --wrap`, `graphics --wrap`, and
`--fast` in the 11 tools that encode no video. Such a result is not marked a `preview` any more.

Kept as they are: `crop`, every second spelling (`--size`, `--language`, `--seconds`, ...),
`pad --start/--end` (with `--before/--after` added), `caption --size` and the sizes in brand files
and projects (relative to the frame, so one file serves every size), the words `--filler` removes in
Japanese, `cut --no-keep-hevc`, `overlay --emoji`.

An emoji in the text of `caption` and `graphics` is drawn in colour from the emoji face the machine has (Apple Color
Emoji, Segoe UI Emoji, Noto Color Emoji); 4.x needed a folder of pictures (`--emoji-assets`, which still works and goes
first) and left the emoji out without one. It stands in its own gap: libass is asked where the gap came to be, where 4.x
reckoned it from average letter widths and laid the picture beside the gap or over a letter in Japanese, Arabic and any
bold or narrow face. It is as large as the letters beside it in every face, a box behind the line goes on behind it, and
it slides up with its line.

Every tool now reads a value below zero whatever its unit is (`--gain -3dB`, `--sound-delay -500ms`); 4.x took
a bare number only. `multicam --switch 4` changes the camera every four seconds (`--auto 4` still does).

## One call in place of several

The single tools stay. What 4.x needed several of them for, one after the other, is one call of `edit`, one encode and
one check of the result:

| 4.x | 5.0 |
|---|---|
| `silence`, `fit`, `caption` with a hand-shifted SRT, `loudness` | `edit talk.mp4 -o out.mp4 --for reels --no-pauses --captions talk.srt` |
| `cut --segments`, then `caption --shift` for each cut | `edit in.mp4 -o out.mp4 --cut 5-8,15-19 --captions in.srt --captions-to out.srt` |
| `join --transition`, `audio --music`, `fit` | `edit a.mp4 b.mp4 -o out.mp4 --size 1920x1080 --crossfade 1 --music m.wav --fade-out 1` |
| `audio --clean`, `loudness`, `metadata --chapters FILE --title` | `edit in.wav -o out.mp3 --trim --clean --lufs -16 --title T --chapters "0:00 Intro, 0:20 Talk"` |
| `overlay --logo`, `overlay --text`, `loudness`, `export --max-mb` | `edit in.mp4 -o out.mp4 --logo l.png --text "ANNA@1-4" --lufs -14 --max-mb 3` |

Captions, chapters and tags move with whatever is cut out or played faster. A sound of one channel stays one, as loud as
it was.

## Several agents, one video

In 4.x two agents that worked on the same thing at the same time did it twice, or wrote over each other. In 5.0:

| What is shared | How |
|---|---|
| what is heard and seen in a file | the first run finds it out, the others wait for it and have the same answer |
| the captions of one video | `caption --split 4` divides it at silences, with about as much talk in each part; every part is a file of its own; `caption --merge` checks all of them and puts them together |
| reading a long talk | `make short --sentences --part 2/4`; the numbers are those of the whole |
| looking through a video | `look --part 2/4`, `look --from 10:00 --to 15:00` |
| a folder of files | the same `batch` call by every agent: each file is made once, and every run reports all of them. In 4.x four at once made each file four times, and most rows ended as errors |

`--merge` writes nothing while a part is missing, a caption lies outside its part or over another, a line cannot be read,
somebody talks for eight seconds or more without a caption (`--allow-gaps` when that is meant), or a name is written
another way than in the glossary. It names the part and the caption, and only that part has to be done again.

Measured on 15 minutes of talk, 224 captions that one small model puts into another language: 99 s for one agent, 74 s
for two, 55 s for four. Every caption was there in the end, and no time had changed. Hearing the 15 minutes takes 110 s on
four cores whoever asks, and is done once.

## Said twice, or never done

- A wish of `edit` that is said twice adds up where it can: `--cut 1-2 --cut 5-6`, `--only`, `--chapters`, `--flip h --flip v`,
  `--gain -6@0:30-0:40 --gain 3`, and `--captions en.srt --captions ja.srt --captions-to track`, which makes a track of each.
  Anything else, two titles for one, is asked about. The tools take the last one, as 4.x did, and now say so.
- `join --sample-rate` was not heeded, and nothing said about it, when the clips had a picture. It is now.
- A time over a thousand hours and a sample rate that nothing plays (under 1000 Hz) are refused. 4.x worked on them for days.
- `tests/odd.py` tries every option of every tool by itself, kills every tool at five moments, and throws options
  together that nobody would write, thousands of times. It looks for a call that ends in a defect, hangs, says that it
  wrote what is not there, or leaves something half done.
- Every file goes through one door, `src/files.rs`: written whole under a hidden name, then named. The rest of the
  program cannot write, copy or rename a file any other way: `cargo clippy` refuses it (`clippy.toml`).

## A command that is proven before it is run

`ffmpeg-skill prove "ffmpeg ..."` is new. It runs a command, or several with `&&` between them, on doubles of the
files: films in which every picture is one flat colour and the colour is the picture's number, with a sound whose
pitch is the time. What comes out says which second of which file is seen and heard when, which part of the picture it
is, how long and how large it gets, and what is likely not meant: sound and picture out of step, a picture that is
squeezed, a copy that starts at the key picture before, a command that never ends. No file is read but for its length
and size, and none is written. A double is not encoded but written bit by bit, so five minutes of video are proven in
some seconds.

The same goes for a call of this program: `ffmpeg-skill prove "ffmpeg-skill edit ..."`. `tests/proven.py` throws
wishes together at random and holds each `edit` against them this way. It found that `--speed` together with `--fps`
(or a speed like 1.5) chose the pictures unevenly, so that the motion limped; they are even now.

## The same call twice, and what goes wrong half-way

- The same `edit` or `make short` once more gives the same answer in a tenth of a second and makes nothing again, as
  long as the files are as the first call left them. While the first one is still at it, the second waits for it. A
  caller whose shell lost patience just asks again.
- `tests/faults.py` lets FFmpeg fail at its first start, its second, and so on, and kills calls at random moments. A
  sound that could not be read made a silent video that "passed all checks"; a look for faces that failed counted as
  "nobody is there", and was remembered. Both end with an error or a warning now.
- A file is written under a hidden name and gets its own when it is whole. A call that is killed leaves no half of a
  video behind that looks like a finished one, on Linux its FFmpeg ends with it, and the next call sweeps up.
- A file that is written while its check fails is named: it is there, and it is not checked.

## A correction in seconds

`make short` encodes the picture in stretches and keeps them. Another title, or another word in a caption, and only the
stretches are encoded in which something changed: 21.9 s became 8.0 s for a clip of 65 s of talk. The first time takes as
long as before, and the pictures are the same. A run that was stopped goes on where it was, and two runs that need the same
stretch make it once. The stretches lie in the cache folder, for their owner alone, for seven days and up to 1 GB;
`--no-cache` or `FFMPEG_SKILL_CACHE=off` keeps none.

## A whole video in one picture

`look IN --strip` draws time from left to right, a row for every two minutes, and lists the moments at which the picture
becomes another one (`changes` with `--json`). Of 17 joins in a film of three and a half minutes it names all 17 to a tenth
of a second. Past five minutes only key pictures are read: ten minutes of 1920x1080 take 14 s.

## Somebody before a green screen

`edit IN -o OUT --behind PHOTO_OR_VIDEO` puts them before something else, their sound stays. The colour, green or blue, and
how close to it a pixel has to be are read from the picture's edges; white and grey always stay. A file without such a
screen is refused. `--text-color` colours the captions too; before, it said nothing and left them white.

## Two people, and faces that are none

- With two people of whom only one fits into the frame, `make short` and `edit` say so; `make short --who left` (or
  `edit --focus left`) chooses.
- One sighting of a face in a whole shot, a lamp or a wet road, no longer decides where the frame stands.

## What was reported, tried again

`tests/issues.py` makes the situation of every open issue and pull request of ffmpeg-skill again and tries it with 5.0: 16
groups, all right. On the way: `edit` and `make short` say when a file has several sound tracks and only the first is
used; an MCP tool refuses a key it does not know; captions that last until the end of the picture stay on it.

## Hearing and seeing less often

- What was heard is known by its sound: a copy, another name or another picture over the same sound is not listened to
  again.
- Faces are looked for where something changes. Where somebody sits still, a quarter of the looks is enough: half the
  work for the same frame.
- Captions from speech name the words the listener was not sure of, with their times. A size limit that costs
  sharpness says what it would take to keep the picture as large as it was.

## Stretches in any order, captions side by side

- `edit --only 5:00-5:20,0:10-0:40` puts the later moment first; the earlier one was dropped without a word.
- Captions that are up at the same time stand above each other; the second one was hidden before.

## Smaller

`edit --smaller` no longer takes one strength for every video. It tries a few moments at two strengths at once, goes
by the slope between them, and takes the last one at which nothing shows.

## Subtitles that are in the picture already

4.x did not notice them: a clip brought to 9:16 with new captions said everything twice, and every check passed
([#902](https://github.com/kajisho5/ffmpeg-skill/issues/902)). 5.0 finds lines that come back in the same rows with
other words, while it looks for faces.

| What is asked | What happens to the old ones |
|---|---|
| `make short`, or `edit` with another `--frame` and `--captions` | the frame ends above (or begins below) them, and the answer says so |
| the same, where that would take more than 30% of the picture's height | `make short` writes no new captions over them and says so; `edit` writes what it was told to and warns |
| `edit --captions` in the same frame | they stay, with a warning; `--old-captions cut` zooms in until they are outside |
| another `--frame` without new captions | they stay, with a warning that the sides may cut them off |

`--old-captions cut` and `--old-captions keep` decide it by hand. A name tag, a logo that never changes, a ticker and a
slide full of words are not subtitles.

## Projects, plans and brand files

| 4.x | 5.0 |
|---|---|
| `template`, `export.preset` and `check.platform` each name the destination | one `platform`; what is exported, what is checked and where a letter may stand follow from it, and `export` or `check` may still name their own |
| the picture's size in `frame` or in `fit` | in `frame`: aspect, fit, width, height and fps; `fit` holds duration, method and smooth |
| a value nothing reads is accepted: `export` settings without a preset, two caption sources, two layers in one, another size in `fit` than in `frame` | refused, naming both |
| `loudness` beside an `export` that already sets it | in a template only where there is no export |
| a saved plan runs under whatever version reads it | carries its version; a 4.x plan is refused with the call that makes a new one |
| a cache entry made by another version is served | made again |
| `caption` and `styles.caption` in a brand file, `color` and `colour` | `caption`, `color` |

What 4.x called otherwise (`template`, a size in `fit`, `styles.caption`, `colour`) is still read.

## Results

| 4.x | 5.0 |
|---|---|
| "not measured" in seven spellings, one of them a false `0.0` | `null`, with the reason in `unmeasured` |
| `"-inf"` for a silent track | `null` beside `silent: true` |
| `loudness`: strings named `input_i`, `input_tp`, for the output too | `{lufs, tp, lra, silent}` as numbers, in `measured` (the source) and `result` (the written file) |
| what the output lost: up to seven places | `source_carry: {kept: [...], dropped: [{item, reason}]}`; a reason is `container`, `encode`, `one_track`, `several_sources` or `not_carried` |
| `cut`: five values under two names each | `precision`, `start_snapped`, `expected_duration`, `duration_delta_seconds` |
| `probe`: `audio_streams` a list, `subtitle_streams` a number, `hdr` and `hdr_signal` | lists for both, every count in `stream_counts`, `hdr` |
| `probe a b`: an array | `{status, files: [...]}` |
| `sync` and `multicam`: three shapes for an offset | `{reference, sources: [{path, offset_seconds, confidence, meaning, drift}]}` |
| a portrait phone clip described as landscape, and pixels that are not square as if they were | the size and aspect a player shows, beside the stored ones; a sentence says both: `320x240 (stored 352x240)` |
| `scenes`: `0.0` for the loudness of a clip without sound | `null` |
| `waveform`: `waveforms`, or `planned_waveforms` in a dry run | `waveforms` |
| `commands` a list, or a number with `--json-brief` | always a list; `command_count` in the brief form |
| a missing encoder and a missing filter under two kinds | `missing_tool`, with `details: {component, names}` |
| `check`'s rows in prose | `id`, `measured`, `limit`, `unit` beside the sentence |
| `batch` names an output it did not write | `null`; the text says why a file has none |
| `report` does not say which file it wrote | `output` |
| `doctor` fails when any one of 41 tools cannot run | says whether this machine is ready, and for what is missing what to run |

Kept: `error.code`, `verified: false` in a dry run, `[start, end]` pairs, `mode: hybrid`, the three
encoder keys.

## Setting it up

| 4.x | 5.0 |
|---|---|
| Python 3.10 or newer, and FFmpeg | FFmpeg |
| `npx ffmpeg-skill` copies the scripts into each agent's folder of skills | `npx ffmpeg-skill setup` puts one program in a place of its own and onto PATH, and a single page of text into each agent's folder. `npx ffmpeg-skill` alone, and the options of 4.x's installer (`--cursor`, `--codex`, `--all`, `--project`, `--dir`, `--uninstall`), still work |
| on a Mac: `brew install ffmpeg-full`, and an `export PATH` line in the shell profile | `brew install ffmpeg`: `edit`, `make` and `review` draw their letters themselves. `caption`, `graphics` and `overlay --text` still need the fuller build |
| `--uninstall` removes the skill | it removes the program and the speech model too, unless an agent is named |
| `python3 scripts/_contract.py doctor --usage` | `ffmpeg-skill doctor --usage` |
| `doctor` lists what FFmpeg can do | says in a few lines: ready or not, what is missing and what to run, and which agents have the skill, of this version or another |

A folder of that name that holds something else is left alone, and `setup` says so.

## Speech

| 4.x | 5.0 |
|---|---|
| `--transcribe` runs a speech engine you installed (whisper.cpp, faster-whisper, openai-whisper, Parakeet) | the program listens by itself; `ffmpeg-skill setup speech` fetches its model once |
| `--engine NAME` picks one of them | taken, so that an old call runs, and not used; `FFMPEG_SKILL_LISTENER` holds the command line of another program that listens ([docs/listeners.md](listeners.md)) |
| `--model`: a Whisper model's name or file, or a Parakeet model | `small`, `base`, or a folder that holds one |
| `FFMPEG_SKILL_ASR_ENGINE`, `FFMPEG_SKILL_ASR_MODEL`, `PARAKEET_MODEL`, `PARAKEET_CPP_MODEL` | not read any more |

## While a file is written

- An output on a drive that knows no links (exFAT, FAT, some network shares) is written like any other.
- What a killed run left beside an output is taken over by the next run, as in 4.x; it stands in the result's
  `diagnostics.fallbacks`, and there is no log file for it any more.
- A git or vendor build of FFmpeg, or one newer than the tests know, works. The single tools warn on each run as 4.x
  did; `edit`, `make` and `review`, which measure what they made, leave it to `doctor` and to the result document.

## The MCP server

| 4.x | 5.0 |
|---|---|
| `python3 mcp/server.py`; the 12 core tools listed by default, 41 on request | `ffmpeg-skill mcp`; four tools: `edit`, `make_short`, `look`, `tool` (the 41 by name, called as on a command line) |
| an answer as JSON, in `content` and again in `structuredContent` (#853) | the few lines the command prints; `"json": true` among the wishes gives JSON |
| `look` answers with a path | `look` answers with the picture |
| MCP 2024-11-05 | 2026-07-28 (no handshake, `server/discover`), and every version from 2024-11-05 to 2025-11-25 |

A client's settings change from `"command": "python3", "args": [".../mcp/server.py"]` to
`"command": "npx", "args": ["-y", "ffmpeg-skill", "mcp"]`. `FFMPEG_SKILL_MCP_TOOLS` and `FFMPEG_SKILL_MCP_FULL` do nothing any more.

## The review page

| 4.x | 5.0 |
|---|---|
| a page that shows a finished file and takes notes, to be handed to an agent | an editor: the words are listed while the program still listens, and striking one cuts the picture |
| a change is seen after the agent has made the file again | seen at once over the source: the program's own planner answers in 0.2 ms inside the page, 12 ms from the program for a source of seven minutes |
| a note in prose, up to a page of JSON | one line: `ffmpeg-skill make short talk.mp4 --edit '{"cut":[[4.03,4.22]]}'` |
| needs an agent to do anything | "Make it" runs the job from the page: no agent, no tokens |
| captions drawn by the browser, near what they will be | the very pictures the clip will have, when the program serves the page |
| the page needs its video beside it | `--page` writes one file with the planner, the letters and a small copy of the video in it: it works from a phone, and can be sent to somebody who has nothing installed |

Closing the tab ends the program, and what was changed is printed as the call that makes it.

What an edit names it names by time, not by number: a word belongs to the stretch its middle lies in
and is never cut in two. So an edit made in the page holds when only a part of the source is listened
to again, or with another speech model.
