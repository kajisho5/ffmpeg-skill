# What a small model makes of it

**English** · [日本語](README.ja.md)

A skill is only as good as what the smallest model does with it. So Claude Haiku 4.5, at effort medium, got three ordinary
requests and nothing to go by but the installed skill: no hints, no examples, no second try. What went wrong became 5.11.0.

![Made, refused calls, turns, time and cost with each version](chart.svg)

| Request | What was asked for | 5.8.0 | 5.11.0 in work | 5.11.0 |
|---|---|---|---|---|
| 1 | an upright video for reels | yes | yes | yes |
| 1 | captions of what is said | yes | yes | yes |
| 1 | pauses cut out | yes | yes | yes |
| 1 | the title at the top | yes | yes | yes |
| 1 | a second one with one word of the captions changed | yes | **no**: not made: it wanted to write the subtitle file by hand, which the test does not let it, and did not find --fix | yes |
| 2 | the first 3 seconds of the opening, then the talk | **no**: took the opening from second 3 on, not up to it | **no**: took the opening from second 3 on, not up to it | yes |
| 2 | a soft change between them | yes | yes | yes |
| 2 | quiet music, lower under the voice | yes | yes | yes |
| 2 | a small logo at the top right | yes: made the whole picture half as large to get a small logo | yes | yes |
| 2 | 3 MB or less | yes | yes | yes |
| 2 | a thumbnail | yes | yes | yes |
| 3 | the address at the top left hidden | yes: blurred; a mosaic was asked for | yes | yes |
| 3 | seconds 4 to 8 three times as fast | yes | yes | yes |
| 3 | no sound | yes | yes | yes |
| 3 | two see-through caption videos that look different | **no**: the second one is on green, not see-through | yes | yes |
| 3 | whether the black video meets the rules for a YouTube Short, and put right if it does not | **no**: said the black video is ready for YouTube | **no**: said that it cannot be put right because the picture is black, but checked the rules for a wide YouTube video, not for a Short, and so did not say that it has to be upright | **no**: the same; made it larger and louder all the same |
| | **Made, of 16** | **13** | **13** | **15** |

Yes means that what was asked for is in the result. Where it got there in another way, such as a blur for a mosaic, the cell says so.

![What each version made: the logo, the hidden corner, both caption videos, the changed word](made.jpg)

Nothing was made for the last picture of the middle row, so it shows the first video.

| | 5.8.0 | 5.11.0 in work | 5.11.0 |
|---|---:|---:|---:|
| Calls ffmpeg-skill refused | 7 | 1 | 2 |
| Calls the test did not allow | 8 | 6 | 1 |
| Turns | 44 | 36 | 31 |
| Seconds | 206 | 141 | 171 |
| US dollars | 0.322 | 0.279 | 0.269 |

**One run of each.** Another run can come out differently, and small differences in time and cost say nothing.
"5.11.0 in work" is the first half of what 5.11.0 changes and was never published. 5.11.0 was tried before its last
corrections, which are in parts these requests do not use. Times and costs are those the command line reports, on one Linux machine with 4 cores.

## What changed because of it

| What happened | Since 5.11.0 |
|---|---|
| A black video was called ready for YouTube | `check --platform`, `edit` and `make short` look at the picture, and do not pass a black one |
| `opening.mp4@3-` was "not found", then the wrong part was taken | `a.mp4@3-` and `a.mp4@-3` work, and the result says what was taken and what was left out |
| The whole picture was halved to get a small logo | `--logo-size 10%`, and `--size` beside a logo says what it does |
| `--no-pauses`, `--mute` or `--for` was refused where another command has it | the same word works, or the refusal has the whole call that does it; the tests run each of those calls |
| The one call for one wrong word was hard to find | `make short` ends with it |
| Most of the instructions were about something else | they are a fifth shorter; two long parts became `ffmpeg-skill guide takes` and `guide agents` |

## The first look

Before that, Claude Haiku 5.5 (effort medium) did the same requests with 5.8.0 and was asked to report where the instructions left it
stuck. Two of its test videos were black by mistake. That is how it came out that a black video passed every check. Its three
reports are in the data too, in Japanese as they were written.

## All of it

- [runs.json](runs.json): every call of every run, what was refused and why, each answer word for word, tokens, time and cost.
  Folder names of the test machine are taken out, and error messages are cut after 600 characters.
- [chart.py](chart.py) draws the chart out of it.

The three requests, word for word:

```text
1. interview.mp4 をインスタのリール用に縦にして、話してる言葉の字幕つけて。しゃべってない間はカットして。上に『大事な話』ってタイトルも出して。できたら、字幕の fellow って単語だけ FRIENDS に直した別のやつも欲しい
2. opening.mp4 の最初の3秒のあとに talk.mp4 をつなげて、つなぎ目はふわっと切り替えて。全体に music.wav を小さめに流して、しゃべってる所ではもっと下げて。右上に logo.png を小さく出して。最後に LINE で送れるように 3MB 以下にして。サムネも1枚ほしい
3. A: screen.mp4 の左上にメアドが映ってるから、そこ（左上の300×80くらい）をモザイクで隠して。4秒から8秒は退屈だから3倍速にして、音は消していい。 B: short.mp4 の字幕だけの透過動画を、見た目ちがいで2つちょうだい。Premiereで重ねる。 C: black.mp4 はYouTubeショートの決まりを満たしてる？だめなら直して
```

The videos: somebody talking for 11 seconds (640x360), 8 seconds of test pattern as the opening, a tone as music, an orange rectangle as
the logo, 12 seconds of test pattern as the screen recording, and 11 seconds of black with a voice. Allowed were `ffmpeg-skill`, `ls` and reading files,
and what Claude Code lets through by itself because it only reads, such as `| grep`:

```bash
claude -p "REQUEST" --model MODEL --effort medium --setting-sources "" --allowedTools "Bash(ffmpeg-skill:*)" "Bash(ls:*)" Read --output-format stream-json --verbose
```
