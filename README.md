<p align="center">
  <a href="https://kajisho5.github.io/ffmpeg-skill/"><img src="brand/hero.webp" width="960" alt="ffmpeg-skill 5. Say what should change. Video editing for AI agents. A harbour at night, and on the wet stone a 5 made of 120 sheets of clear glass, one behind the other, the way a video is a stack of frames. A green laser runs through all of them."></a>
</p>

<h1 align="center">Video editing for your AI agent</h1>

<p align="center">
  You say what should change. One command makes it, in one encode, and checks the file it wrote.<br>
  <sub>Built-in editing runs locally with FFmpeg · no account or API key required</sub>
</p>

<p align="center">
  <a href="https://www.npmjs.com/package/ffmpeg-skill"><img src="https://img.shields.io/npm/v/ffmpeg-skill?color=07111C&labelColor=07111C&label=npm" alt="npm version"></a>
  <a href="https://www.npmjs.com/package/ffmpeg-skill"><img src="https://img.shields.io/npm/dm/ffmpeg-skill?color=07111C&labelColor=07111C" alt="npm downloads per month"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-07111C?labelColor=07111C" alt="MIT license"></a>
  <a href="https://github.com/sponsors/kajisho5"><img src="https://img.shields.io/badge/sponsor-%E2%99%A5-07111C?labelColor=07111C&logo=githubsponsors&logoColor=2CE683" alt="Sponsor"></a>
</p>

<p align="center">
  <a href="https://trendshift.io/repositories/211415"><img src="https://trendshift.io/api/badge/repositories/211415" alt="kajisho5/ffmpeg-skill on Trendshift: GitHub Trending, repository of the day" width="200" height="44"></a>
  &nbsp;
  <a href="https://www.star-history.com/kajisho5/ffmpeg-skill"><img src="https://api.star-history.com/badge?repo=kajisho5/ffmpeg-skill&type=rank" alt="Star History: global rank among GitHub repositories" height="44"></a>
</p>

<p align="center"><b>English</b> · <a href="README.ja.md">日本語</a> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.ko.md">한국어</a> · <a href="README.pt-BR.md">Português</a></p>

Use Node.js 18 or later for `npx`. The standalone program needs no Node.js for basic edits.
**Before opening untrusted media**, even with `ffprobe`, [isolate the job](SECURITY.md#untrusted-uploads).
Your own recordings need no isolation. On most Linux systems, FFmpeg is [shut in](SECURITY.md#ffmpeg-shut-in) while it works,
except on a graphics card (`--hw`): a second wall, and no replacement for an isolated job. Review the
[privacy notes](PRIVACY.md) before using external workers, renderer projects or a hosted agent.

```bash
npx ffmpeg-skill setup
```

It puts the skill where the agents on your machine look for it (Claude Code, Cursor, Codex, Gemini CLI, GitHub Copilot,
OpenCode, Muse Code), and gets FFmpeg when it is missing. Then ask your agent for what you want. Another agent that
reads skills: `npx ffmpeg-skill setup --dir ITS_FOLDER_OF_SKILLS`.

To caption what is said, and to take the ums out, it needs something to listen with. Once, choose one:

- **Whisper small**, which runs on your machine, without Python: `npx ffmpeg-skill setup speech` (250 MB)
- **any listener you like**, whisper.cpp, faster-whisper or Parakeet for one: [one setting](docs/listeners.md)

Everything else works without it.

**A new version:** `ffmpeg-skill update`, or ask your agent to do it. The program and its instructions change together or not at
all, `update --rollback` goes back, and `update --auto on` lets it do so by itself, about once a day, when ffmpeg-skill is used. That is off until you turn
it on, and it never happens in CI or where `FFMPEG_SKILL_ROOTS` limits the folders.

<details>
<summary>For an app without a shell: the same as an MCP server</summary>

```json
{"mcpServers": {"ffmpeg-skill": {
  "command": "npx", "args": ["-y", "ffmpeg-skill", "mcp"],
  "env": {"FFMPEG_SKILL_ROOTS": "/Users/me/Movies"}}}}
```

Four tools (`edit`, `make_short`, `look`, `tool`), under 1,000 tokens for the whole list. `FFMPEG_SKILL_ROOTS` names the
folders it may read and write; leave it out to allow all.

</details>

## New in 5.6

[Cut between two speakers](docs/interview.md) using approved screen positions and a turn list
or a saved diarization result. Preview the switches before rendering. Use `--caption-clock source`
for a subtitle file timed to several original clips. The [command lookup](docs/legacy-commands.md)
shows which older workflows still need their original tools.

Choose the opening from one take and the answer from another. Compare repeated lines in the transcript,
time a title to a word and check every join in the finished video. The [local takes workflow](docs/takes.md)
brings the editing steps of video-use into the Rust program.

**My 19 separate skills are in this one now.** I used to publish subtitles, colour, sound, transcription, thumbnails, delivery checks
and the rest as a repository each. [Many of their operations are built in here](docs/changes-5.6.md#the-19-skills), so one installation covers
camera matching, audio reference matching, subtitle layout, OTIO exchange and more. [Which command became which, and what still needs its own skill](docs/legacy-commands.md).
Run `ffmpeg-skill contract --json` to see what is available. External models and renderers are optional.

## You say it, it is done

Left of the green line is what you have. Right of it is what you get.

<table>
<tr><td width="50%"><img src="brand/example-1.jpg" alt=""><br><b>“Cut the pauses, make it vertical, add captions.”</b></td><td width="50%"><img src="brand/example-2.jpg" alt=""><br><b>“Put her in front of the harbour.”</b></td></tr>
<tr><td width="50%"><img src="brand/example-3.jpg" alt=""><br><b>“It looks grey. Give it some colour.”</b></td><td width="50%"><img src="brand/example-4.jpg" alt=""><br><b>“Make one film of these, and call it The boat.”</b></td></tr>
</table>

For the first one your agent makes one call:

```bash
ffmpeg-skill make short talk.mp4 --title "Say what should change"
```

and reads the answer:

```
talk_short.mp4
1080x1920, 5.6 s, all 7 checks passed
took out 7.4 of 13.0 s: 5 ums and the pauses
face in the frame in 28 of 28 looks
2 captions from whisper small
title over the first seconds
loudness -14.1 LUFS
before and after: talk_short.png
```

<p><img src="brand/short.png" alt="The picture written beside the clip. Before: a wide shot, 1280×720, 13.0 s, with the part that was kept outlined in yellow. After: two upright moments, 1080×1920, 5.6 s, with the word being said in yellow. Under them a bar of what was kept and what was taken out."></p>

It listened for where nobody talks, kept the speaker in an upright frame, wrote each word as it is said, set the
loudness the apps play at, and then measured the file. That picture is written beside every clip, so you see at a
glance what was done.

## Three commands

### `edit`: say what should be different

Any number of wishes in one call, in any order. The picture is encoded once, however many there are.

```bash
ffmpeg-skill edit talk.mp4 -o out.mp4 --from 0:15 --to 0:25 \
  --frame 9:16 --captions auto --logo logo.png --lufs -14
```

| You want | You add |
|---|---|
| a part of it, or without a part | `--from 0:10 --to 0:40` · `--last 5` · `--only 0:05-0:09,1:00-1:04` · `--cut 12-15` |
| several clips in one | `edit a.mp4 b.mp4@5-12 -o out.mp4`, each melting into the next with `--crossfade 1` |
| another shape, following a face (of several, the one that fills most of the picture) | `--frame 9:16` · `1:1` · `4:5`, or all of it with `--bars` or `--fit blur`; not a face but this: `--focus left` · `350,360`; from 4 s on something else: `--bars --focus right@4` · `all@4-6` |
| it ready for a place | `--for tiktok` · `reels` · `shorts` · `x` · `linkedin` · `youtube` |
| words on it | `--captions subs.srt` · `--captions auto` · `--title "..."` · `--text "ANNA@1-4"` · `--text-vertical` · `--logo logo.png --logo-size 10%` |
| somebody out of a green screen | `--behind harbour.mp4`, or a photo |
| other sound | `--lufs -14` · `--clean` (hum and noise out) · `--music song.mp3` · `--audio new.wav` · `--gain 6` · `--sound-delay 0.2` · `--mute` |
| no pauses, no ums, another speed, fades | `--no-pauses` · `--no-ums` · `--trim` (silence at the ends) · `--speed 2` · `--fade 1` |
| other light | `--brightness +10%` · `--contrast +10%` · `--saturation -20%` · `--grayscale` |
| chapters and tags | `--chapters "0:00 Intro, 0:20 Talk"` · `--tag artist=Anna` · `--no-tags` |
| a small file | `--max-mb 10` · `--smaller` · `--size 720p` |
| something that is not a video | `-o clip.gif` · `-o sound.mp3` · `-o frame.jpg --at 4` · `-o talk.srt` (what is said) |

`ffmpeg-skill edit --help` has all of them.

To find something in a long video, `ffmpeg-skill look talk.mp4 --strip` puts all of it into one picture and names the moments at
which something changes. `look talk.mp4 --lines talk.srt` shows what is seen while each line is said, with the words under it.

To finish the captions in another editor, `ffmpeg-skill caption talk.mp4 --srt talk.srt --captions-only` writes them alone, on
nothing (`.mov`, `.webm`) or on a green screen (`--captions-only green`). If you have the script that was read out, `caption
talk.mp4 --script talk.txt` spells them as it does and times them by the voice. Where one of the two
says "not" and the other does not, the captions follow the voice and the place is named. `--spoken-only` leaves out every word of the script that nobody said. `--write-words words.json` keeps the whole comparison, word by word.
`ffmpeg-skill make short talk.mp4 --script talk.txt` does it for a short, and where a line was said twice only the last take stays.

For a song, `ffmpeg-skill caption song.mp4 --lyrics words.txt --karaoke` lights up its words **letter by letter as they are sung**
(English word by word). The voice is taken out of the music for it, on your machine; `--animate beat` lets the letters swell with the music, and lines that
may be at a wrong time are named. `ffmpeg-skill setup lyrics` fetches the models once (445 MB). [How exact it is](docs/lyrics.md).

Before a video goes out, `ffmpeg-skill redact talk.mp4 --faces` covers every face and follows it, and writes a picture of what
was hidden to look over. `--list-faces` shows them with numbers, `--except 2` leaves that one. `--words "Ann Example, 090"`
puts a beep over these words, and `--captions talk.srt` writes the subtitles again without them. A face from behind, in
profile or half covered, and a word the speech model hears as another one, can be missed: look and listen before you publish.

### `make short`: a talk becomes a clip

Too long for the place? It writes nothing, lists the sentences by number, and your agent picks the ones worth keeping:

```
$ ffmpeg-skill make short talk.mp4 --max-seconds 8
1 (1.7 s) Hey, hello there.
2 (1.6 s) Well, good morning.
3 (1.5 s) Hope you're having a good day.
4 (3.2 s) Artificial intelligence is changing how we work with video.
5 (2.7 s) Today, we'll look at three practical examples.
6 (5.4 s) The first thing that matters is looking closely at your footage.
without its pauses this is 20.7 s and may be 8 s: name the sentences to keep
ffmpeg-skill make short talk.mp4 --keep NUMBERS
```

Captions come from what is said, in the language it is said in. That needs a speech model on your machine, once:
`ffmpeg-skill setup speech` (250 MB). Without one you still get the clip, and are told what is missing.
Would you rather have whisper.cpp, faster-whisper or Parakeet listen? [One setting](docs/listeners.md) plugs any of them in.

### `review`: do it by hand, or have the last word

```bash
ffmpeg-skill review talk.mp4
```

<p><img src="brand/review.jpg" alt="The editor in the browser: the words on the left with one struck out, the upright picture with its caption in the middle, captions, title, pauses, framing and loudness on the right, and the timeline below with the kept stretches outlined in yellow."></p>

It opens in your browser. Strike a word and the picture is cut there; type a title, drag the frame, pick a colour, and
see it at once. **Make it** writes the file with no agent and no tokens. For a review copy, add `--page --json` to `make short`.
Check `page_media.embedded` before sharing. When true, the HTML includes a preview of the **entire
source**, including removed scenes. A reviewer can send back the edit as a line of text.
For originals over 300 seconds or a failed preview, the page needs the original at
`page_media.required_source`. Keep the same relative layout. An absolute file link works only where
that path exists. The finished export always stays separate. [What the page can reveal](PRIVACY.md).

To be able to change one thing later, add `--record`. It writes how the clip was made beside it: what was cut and why, the
captions, every check. `ffmpeg-skill record talk_short.record.json` reads it in plain words, and

```bash
ffmpeg-skill make short talk.mp4 --from-record talk_short.record.json --fix "HEARD=RIGHT" -o fixed.mp4
```

corrects that word and leaves the cuts, the sound and every other caption as they were. The record has no folders in it, but it
does have what is said and where faces are.

Your agent can use the browser to ask you. When it cannot decide how the clip should begin, it puts two or three openings
on one screen (`review --ask`). You play them, pick one, and it goes on from your answer. Nothing is rendered before that,
and "You decide" is always an answer.

Click **Source** under a transcript row to hear it in the original recording. **Copy cut times** lists each
source and clip range in elapsed time. Use **Individual pauses** to restore one automatic cut. The timeline’s **Only this** action
keeps the selected interval and clears previous manual cuts. Chinese text can occupy several rows with
the same sentence number. For a corrected transcript, start with `ffmpeg-skill review talk.mp4 --captions corrected.srt --language zh`.

**Check Mandarin terms locally.** Put `口播素材` and `改到滿意` on separate lines in a UTF-8 file, then run
`ffmpeg-skill review talk.mp4 --language zh --glossary terms.txt`. Review can suggest `口播素材` for `口播素菜`.
Use **Source** to check the recording and **Apply** to accept one spelling. Undo works as usual.
The same file works with `make short --sentences --json` and `make short --details --json`.
[How matches work, limits and the private benchmark](docs/mandarin.md).

## Checked, not assumed

Every file that is written is opened again and measured: its size and shape, its length, its frame rate, whether the
sound is there and as loud as it should be, whether it stays under the limit you gave. What did not come out right is
said first, and what cannot be measured is reported as not measured. A file that is already there is replaced only when
you say `--overwrite`, and your source is never touched.
[What happens when a file is too big, a dubbed line too long or a camera drops frames](docs/questions.md).

## Why not let the agent write FFmpeg itself?

It can. This is what it costs. The same 24 everyday requests, three times each way; the files were measured, what the
agent said about them was not read.

| | right | the agent wrote | it took | commands |
|---|---|---|---|---|
| FFmpeg alone | 70 of 72 | 20,129 tokens | 3 min 32 s | 39 |
| ffmpeg-skill 4.40 | 67 of 72 | 24,666 tokens | 5 min 30 s | 51 |
| **ffmpeg-skill 5.0** | **72 of 72** | **6,157 tokens** | **2 min 16 s** | **27** |

<sub>Averages for all 24 in one sitting, with a small, inexpensive model, the three ways at the same time on one machine
(2026-12-23). The requests are older than 5.0 and were known while it was written. The files were graded by their shape,
length, format and streams, and in part by their content; since 5.6.12 the graders look at the picture and the sound
of every one but the pauses, where they look at the sound and the length. These runs have not been repeated with them.
[What was asked and how it is graded](benchmarks/three_ways.py) · [every run](benchmarks/results/2026-12-23.json)</sub>

**With the smallest model too.** Claude Haiku 4.5, effort medium, with nothing but the installed skill: of 16 things asked for
in three requests it made 13 with 5.8.0, 15 with 5.11.0 and all 16 with 5.13.0 and 5.14.0, in one run each.
[The chart, every call and every answer](benchmarks/small-models/README.md)

### And how much quicker than 4.x is it?

The same jobs on the same files with all three versions, four processor cores, the middle of three rounds: 65 seconds of talk
(1920x1080), for the first row 8 seconds of it at 2560x1440, and for the short clip 5 seconds at 640x360.

<!-- speed: written by tests/readme.py from benchmarks/speed.json -->

| | 4.40 | 5.0 | 5.5 | since 4.40 |
|---|---|---|---|---|
| All of the picture, then close from 4 s on | 19.7 s (5 calls) | 6.1 s (3 calls) | **2.1 s (1 call)** | 9.5× |
| Cut, vertical, captions and loudness together | 90.7 s (3 calls) | 18.6 s (1 call) | **18.3 s (1 call)** | 5.0× |
| The loudness set | 17.7 s | 5.1 s | **4.8 s** | 3.7× |
| Pauses taken out | 45.8 s | 17.1 s | **17.3 s** | 2.6× |
| Vertical for Shorts | 74.8 s | 33.0 s | **31.8 s** | 2.4× |
| 30 seconds of it, to the frame | 27.5 s | 11.8 s | **10.9 s** | 2.5× |
| Captions on the picture | 59.5 s | 31.3 s | **31.8 s** | 1.9× |
| One picture of its moments | 4.8 s | 3.0 s | **3.0 s** | 1.6× |
| The sound louder, a short clip | 0.87 s | 0.80 s | **0.43 s** | 2.0× |
| A part of the picture, a short clip | 1.24 s | 1.11 s | **0.79 s** | 1.6× |

<!-- /speed -->

A long encode takes as long in 5.5 as in 5.0: there it is FFmpeg that works. What came down since is everything around it, and
the number of calls. An agent that edits what an edit made is told the one call that does it all, where that makes the same.

Another title, or a word corrected in the captions of a clip `make short` made: only the stretches that changed are encoded, 6 s instead of 24 s. [Measure it yourself](benchmarks/speed.py).

## What is inside

One program. It brings its own eyes (it finds faces), its own ears (it hears where somebody speaks, and with a speech
model what they say) and its own letters (text in any script your fonts have). Basic editing needs FFmpeg and ffprobe 6.1 or newer. It works offline without Python or a GPU.
Optional models, renderers and third-party projects have their own requirements.

<details>
<summary><b>41 more tools</b>, for when one thing has to be exactly so</summary>

`ffmpeg-skill NAME --help` says what each can do.

<!-- tools: written by tests/readme.py from src/usage.rs -->

| | |
|---|---|
| `audio` | Clean up a voice, lay music under it, change level, fades, pan and channels |
| `background` | A clip of one colour or a gradient, also see-through |
| `batch` | The same steps for every file of a folder; what is made is not made again, by any run |
| `broll` | Show another clip for a while, and come back; the first one's timeline stays |
| `caption` | Captions from SRT, ASS, text or speech, burned in or a track; agents can share the work |
| `check` | Does a file meet a place's rules, or yours: length, shape, size, loudness |
| `color` | Exposure, contrast, white balance, curves, LUTs, HDR to SDR, wrong colour tags |
| `crop` | Keep one rectangle of the picture: `fit --rect` under a name of its own |
| `cropdetect` | Find black bars, and the rectangle without them |
| `cut` | Keep one stretch or several, without encoding where it can; by time, beat or word |
| `deinterlace` | Make interlaced footage progressive |
| `denoise` | Less noise and grain in the picture |
| `export` | A file for delivery: a place's settings, a codec, or a size it may not pass |
| `fit` | Another size, shape or length: crop, bars, blur, zoom, turn |
| `freeze` | Hold one frame for some seconds |
| `graphics` | Titles, name tags, chapters, countdowns and progress bars, drawn and animated |
| `grid` | Several clips side by side in one picture |
| `insert` | A still picture as a clip, with a slow zoom or drift |
| `join` | Clips one after the other, with transitions; sizes, rates and sound are matched |
| `look` | One picture that shows what is in a video, or in a part of it |
| `loop` | Repeat a clip so many times or to a length, back and forth, or without a seam |
| `loudness` | Set the loudness in two passes (EBU R128), or only measure it |
| `metadata` | Chapters, title, artist and other tags; nothing is encoded |
| `multicam` | Line up several cameras by their sound and cut between them |
| `overlay` | Lay a logo, a text or another video on the picture; green screen |
| `pad` | Black and silence before or after a clip |
| `probe` | What a file is: length, size, rate, codecs, colour, keyframes |
| `proxy` | A small copy to work with |
| `redact` | Hide faces, words or a rectangle |
| `render` | A whole edit, written down in one project file |
| `report` | A page about a delivery: before and after, loudness, checks, commands |
| `reverse` | Play backwards, the sound too |
| `scenes` | Find cuts, loud moments, speech and beats, and suggest highlights |
| `sequence` | Numbered pictures become a video |
| `silence` | Take silences and filler words out, or only list them |
| `speedramp` | Different speeds along one clip |
| `sphere` | A flat view out of a 360° video |
| `stabilize` | Steady a shaky picture |
| `straighten` | Turn a tilted picture by any angle |
| `sync` | Line up two recordings by their sound |
| `verify` | Run the tools on your own footage and see what passes |
| `waveform` | The sound as a moving picture: wave or spectrum |

<!-- /tools -->

</details>

<details>
<summary><b>Settings</b>, for a whole machine</summary>

Environment variables. None has to be set.

<!-- settings: written by tests/readme.py from src/usage.rs -->

| | |
|---|---|
| `FFMPEG_SKILL_ROOTS` | Folders, with `:` between them (`;` on Windows): everything read or written has to lie in one of them |
| `FFMPEG_SKILL_SANDBOX` | `on` unless set: on Linux, where the machine can do it (`ffmpeg-skill doctor` says so) and without `--hw`, FFmpeg sees only the files of its own run, and no network. `off` leaves that out, `require` starts no FFmpeg that is not shut in |
| `FFMPEG_SKILL_READ_ONLY` | `1`: `probe`, `check` and `cropdetect` write no file at all |
| `FFMPEG_SKILL_TIMEOUT` | Seconds one FFmpeg run may take: 1800 unless set, `0` for no limit |
| `FFMPEG_SKILL_HW` | `1`: the single tools encode on the graphics card, as with `--hw` |
| `FFMPEG_SKILL_ENCODE` | How the single tools encode: `codec=h264,quality=18,preset=medium,hw=0`; with `locked`, no call may ask for something else |
| `FFMPEG_SKILL_EMOJI_ASSETS` | A folder of emoji pictures (`1f389.png`) for `caption` and `graphics`, in place of the system's |
| `FFMPEG_SKILL_CACHE` | Where is kept what was heard and seen in a clip; `off` keeps nothing |
| `FFMPEG_SKILL_EXTENSIONS` | Absolute folder of trusted compatibility providers for the CLI |
| `FFMPEG_SKILL_ENGINE` | Path to the current binary set by the CLI when starting a compatibility provider |
| `FFMPEG_SKILL_WORKERS` | Absolute folder of trusted local inference workers, one executable per domain |
| `FFMPEG_SKILL_MODEL_PYTHON` | Absolute Python interpreter for optional model packages when no worker folder is configured |
| `FFMPEG_SKILL_HYPERFRAMES_CLI` | Absolute path to a trusted hyperframes.mjs entry point for rendering |
| `FFMPEG_SKILL_MODELS` | Where the speech models lie |
| `FFMPEG_SKILL_LISTENER` | Another program that listens in place of the model ffmpeg-skill brings, as its command line: `whisper-cli -m small.bin -ojf -of {out} -l {language:auto} -f {wav}` ([more](docs/listeners.md)) |
| `FFMPEG_SKILL_RELEASES` | Where `update` gets a new version from, in place of GitHub: an `https://` or `file://` address of a copy laid out the same way |
| `FFMPEG_SKILL_USAGE_LOG` | `1`, or a file of your own: a line for each run, which `doctor --usage` counts. Nothing is recorded unless it is set |

<!-- /settings -->

</details>

## Coming from 4.x

| | 4.x | 5.0 |
|---|---|---|
| to run it | Python 3.10 and FFmpeg | FFmpeg |
| a request with five wishes | five tools, or a project file | one `edit`, one encode |
| what an agent reads first | 15,475 characters | 14,667 characters |
| the review page | shows a finished file and takes notes | an editor that makes the file |
| an upright frame | the middle, or a path you give | follows the face |
| captions from speech | an engine you install | `setup speech` |

The 41 tools are still there under their names: `python3 scripts/cut.py in.mp4 --start 5` is now
`ffmpeg-skill cut in.mp4 --start 5`. What else changed, option by option: [docs/changes-5.0.md](docs/changes-5.0.md).

## Also on Halfdesk

https://github.com/user-attachments/assets/c7bc958c-5f8d-4d01-b463-31cec1891d79

Prefer a window over the terminal? [Halfdesk](https://halfdesk.io/suites/transcript-cutter?ref=repo-ffmpeg-skill) makes Transcript Cutter, a free third-party desktop app based on the method of `ffmpeg-skill` 4.40. Strike lines out of the transcript, frame the picture, clean the sound, and get one checked file for each platform.

[![Add to Halfdesk](https://halfdesk.io/add-to-halfdesk.svg)](https://halfdesk.io/add/transcript-cutter)

## More

- [skills/ffmpeg-skill/SKILL.md](skills/ffmpeg-skill/SKILL.md): all an agent has to read
- [CONTRIBUTING.md](CONTRIBUTING.md) and [SECURITY.md](SECURITY.md)
- Behind it: Kajiyama, S. (2026). *What Is Verification-Driven Coding? A Discipline for Not Trusting Generation.*
  Zenodo. [doi.org/10.5281/zenodo.23720216](https://doi.org/10.5281/zenodo.23720216)

If it saves you time, you can help keep it going through [GitHub Sponsors](https://github.com/sponsors/kajisho5).

[MIT](LICENSE). FFmpeg runs as a program of its own and has [its own licence](https://ffmpeg.org/legal.html); builds with
x264 or x265 are GPL. The people in the pictures do not exist: the clips are AI-generated.
