# Changelog

## 5.15.0

- **FFmpeg is shut in while it works, on Linux.** Every `ffmpeg` and `ffprobe` the program starts can read its own inputs and the
  system's libraries and letters, write its own output, and nothing else: no other file of yours, no network, no look into another program.
  A clip made to break a decoder finds nothing there. It is on by itself, nothing has to be installed, and the pictures and
  the sound stay what they were. [What it holds back, and what not](SECURITY.md#ffmpeg-shut-in).
- `ffmpeg-skill doctor` says whether FFmpeg is shut in on this machine, and why not where it is not: on macOS and Windows, and where
  `ffmpeg` is a snap or a script of your own. A run that encodes on a graphics card (`--hw`) is not shut in either.
  `FFMPEG_SKILL_SANDBOX=require` starts no FFmpeg that is not shut in; `off` leaves it out.
- `ffmpeg-skill update` and `setup` on Windows: a virus scanner that looks at the new program for a moment no longer ends them;
  they wait for it, up to ten seconds.

## 5.14.0

- **A still screen that stays.** `ffmpeg-skill edit IN --no-pauses --protect 0:12-0:20` leaves that stretch whole, silent or not:
  the seconds in which a program hangs are often what a video of a bug is about. It goes with `--no-ums` and `--trim` too, and
  `make short` takes it as well. With `--keep-moving`, the result names the long pauses that went because nothing moved in them.
- **Your script in a short.** `ffmpeg-skill make short talk.mp4 --script talk.txt` spells the captions as the text that was read
  out and times them by the voice. Of a line said twice the last take stays, and the result says which seconds went;
  `--protect` keeps another one, and `--cut` takes out the last. A last take that breaks off is named, not cut.
  With `--record`, the record says "said twice" of what went for that.
- `make short --fix "ninety nine dollars=$99"`: a caption that is written for several words stays until the last of them is said.
- FFmpeg 9.1: its new way to encode AAC can go on for ever, seen at 16 kHz where sound follows a silence. The tools kept clear of
  it, but not the sound of `make short` and the preview of `--page`. Those are at 48 kHz, where it was not seen; now no sound is
  encoded that way.

## 5.13.1

- `ffmpeg-skill edit` says so when a video made of one with an alpha channel has none.
- Two containers that share a folder, or two threads of one run, could very rarely both write the same output at once: one that
  only looked whether an output was being written could keep the other from marking it. It is marked before anybody can see it now.
- A picture with a sound under it: the length to write for the whole sound is right with `--sound-delay` too, and `--from` and
  `--to`, which cannot stand beside it, are named as what to leave out.
- Lyrics with `--offset` and `--fit-size-scope cue`: each line keeps the size that was found for it also where a line before it
  is over before the picture begins.
- [The page about lyrics](docs/lyrics.md) says to which kanji a reading in 《 》 belongs.

## 5.13.0

- **Lyrics, letter by letter.** `ffmpeg-skill caption song.mp4 --lyrics words.txt --karaoke` puts the words of a song on the
  video while they are sung, each letter at its own moment, or in English each word. The voice is taken out of the music for it, on your machine.
  `ffmpeg-skill setup lyrics` fetches the models once (445 MB). [How to write the words, and how exact it is](docs/lyrics.md).
- **Lines that may be wrong are named.** The song is heard in two ways; a line on which they do not agree is called doubtful.
  Words of another song are refused.
- **Letters that swell with the beat.** `--animate beat` follows the music, for any captions.
- Words on an upright video stay clear of the buttons of TikTok, Reels and Shorts also when no place is named with `--for`.
- A face that is followed is not lost for another one beside it where the picture was without a face for a moment, and it is
  followed in videos with one picture a second.
- **A Chinese script meets the words at the right moment.** Speech models often write 識別 for 识别, or another sign of the same
  sound; `caption --script` now lays them side by side by their sound as well, also where English names stand between them.
- `edit --text` without a place stands in the middle of the picture, however many lines it has.
- `setup` and `update` wait for each other, and an update puts a program back that has gone missing.
- A picture and a song given to `edit` are answered with the call that makes a video as long as the song, a picture that ends before its song says so, and `check --platform youtube` says
  of an upright one of three minutes at most that it becomes a Short, with rules of its own (`--platform shorts`). These are where Claude Haiku 4.5 went wrong in [our test](benchmarks/small-models/README.md).

## 5.12.0

- **Updates in one command.** `ffmpeg-skill update` puts the newest release in the place of the one `setup` put there, the
  program and the instructions of every agent together. If any part of it cannot be done, all of it stays as it was.
  `--check` only looks, `--rollback` goes back to the version before, and once more returns. Run `setup` once to get 5.12.0;
  it can update itself from then on.
- **By itself, for those who ask for it.** `update --auto on` looks about once a day, when ffmpeg-skill is used, and takes a new
  version when no edit is running. It is off unless you turn it on. The next run says what happened. A version you rolled back is
  not taken again by itself.
- An edit that is running is never changed under way: the update waits for it, or says so.
- An update that is stopped half way, by a power cut for example, is undone and done again by the next one. `--rollback` only
  undoes it.
- A folder given with `setup --dir` is updated too, when this version or a later one put the skill there. A project's own copy (`setup --project`), a linked folder, a plugin and an npm installation are left alone: each is updated the way it was put there.
- A download that stops coming is given up after a minute, here and in `setup speech`.

## 5.11.0

- **A black video is never passed.** `check --platform`, `edit` and `make short` look at the picture itself: where nothing of it
  can be seen, they say so and do not pass it; `make short` also where only its own captions stand on black. Every picture is looked at before
  a video is called black. A plain `check` warns, and `edit` says it where words on black may be what is wanted.
- **What a refusal says to write can be run.** A wrong option is answered with the whole call that does it, and each of those
  calls is run in the tests. Mistakes that were seen: `redact --region`, `caption --burn`, `check --for`, `make short --text`,
  `grid` with too few inputs.
- **The result has the next call.** `make short` ends with the call that puts one word of the captions right and leaves the
  rest as it is (`to_fix_a_word`).
- **Parts without knowing the length.** `edit a.mp4@3- b.mp4` is a clip without its first 3 seconds, `a.mp4@-3` only those.
  The result says what was taken of each clip and what was left out.
- **The logo has a size of its own.** `edit --logo logo.png --logo-size 10%` (of the width of the picture); `--size 50%` with a
  logo says that it makes the whole picture smaller.
- `make short` takes the words `edit` has for what it does by itself (`--no-pauses`, `--no-ums`, `--captions auto`).
- **`redact --faces --except` in a video with few pictures a second.** Where two people changed places in a gap of 0.2 seconds or
  more and stood about a face or more apart, the number of the one who stays visible could go to the other (5.9.0 and 5.10.0).
  Both get new numbers now and are hidden. Whoever used `--except` on such a video should make it again.
- A clip made again from its record shows no caption of a pause that was cut off at its end, and "No. 5" where "number five" was
  said is not reported as a "no".
- `ffmpeg-skill guide takes` and `ffmpeg-skill guide agents`: two longer pages that came out of `SKILL.md`, which is a fifth
  shorter for it and says first what setup the speech model needs.

## 5.10.0

- **How a clip was made, in a file beside it.** `make short talk.mp4 --record` also writes `talk_short.record.json`: what was
  taken out and why, the captions, what could not be done and every check. `ffmpeg-skill record talk_short.record.json` reads
  it in plain words. The clip is the same as without it, and a clip that fails a check has its record too.
- **Change one thing and leave the rest.** `make short talk.mp4 --from-record talk_short.record.json --fix "HEARD=RIGHT" -o fixed.mp4` uses
  the cuts, the words and the faces of the record: nothing is listened to or chosen again. Cuts, length, sound and every
  other caption stay; a caption comes apart only where the new word does not fit. `--cut`, `--title`, `--style` and the other
  looks go with it too. It stops when the video is not the one the record is about, and the new clip has a record that names
  the one it corrects. A record that is there already is never written over.
- A record has names of files and no folders. It does have what is said in the clip and where faces are.
- **A "not" the script does not have is never lost.** `caption --script` left a short word out without a word about it when the
  script does not have it, a "not" of under half a second too. A negation now stays in the captions however short it is, and
  one that only the script has is left out of them: they say what was said. Every other word that is left out is named with
  its time (`not_in_script`, `shown`), and each sentence where the script and the voice may say the opposite ("will" and
  "won't" too) is listed under `opposite`, to be listened to. Only where nearly the same word was heard ("can" for "can't")
  the script is believed, and both are named. Found and measured by Jace Li.
- `caption --script FILE --spoken-only` leaves out every word of the script that nobody said, a single one in the middle of
  a sentence too.
- `caption --script FILE --write-words words.json` keeps everything: each word of the voice and of the script once, with when it
  was said, what was heard, what the script has, what the captions have, and why (`same`, `as_written`, `as_heard`, `not_heard`,
  `not_said`, `not_in_script`, `said_twice`, `hesitation`).
- An "um" is no longer taken for the word of the script that was skipped there, and a word said twice is not put into the
  captions a second time.

## 5.9.0

- **Faces hidden wherever they go.** `redact talk.mp4 --faces` looks for faces in every picture, covers them with a coarse
  mosaic (`--mode blur`, `--mode solid`) and follows them. A face that is lost for a moment stays covered, and the moment is
  looked at again with pictures twice as large. `--list-faces` writes one picture with every face and its number,
  `--except 2,5` leaves these. Somebody who comes back after a cut has a new number and is hidden. A picture of what was
  hidden is written beside the video.
- **Words taken out of the sound.** `redact talk.mp4 --words "Ann Example, 090"` listens for when they are said and puts a beep
  or silence (`--over-words silence`) there; the picture is copied as it is. `--captions talk.srt` writes the subtitles again with
  stars in their place, with or without the accents of a name. Words that were not heard are named, and the answer has all
  that was heard.
- With either of them the file's title, tags, chapters, place, cover picture and subtitle tracks do not go along: they may say
  what was hidden.
- `redact --mode solid` fills a rectangle with black.

## 5.8.0

- **Captions as a clip of their own.** `caption talk.mp4 --srt talk.srt --captions-only` writes the captions and nothing
  behind them, as large, as quick and as long as the video, to lay over it in another editor:
  `-o NAME.mov` is ProRes 4444, `-o NAME.webm` VP9. `--captions-only green`, or any other colour, makes a screen to key
  out, in any kind of file. Karaoke, animations and emoji go with it.
- **Captions spelled as the script is.** `caption talk.mp4 --script talk.txt` listens for when each word is said and takes
  the spelling from the text: names, numbers and products come out right. What the script has and nobody said is left out,
  a remark that is not in it keeps its caption, and both are named. A script of something else is
  refused. `-o talk.srt` writes the file for `edit` and `make short`.
- **A picture for every spoken line.** `look talk.mp4 --lines talk.srt` makes one sheet with what is seen while each line is
  said, and the words under it. Without a file it listens by itself.
- `check --expect-changed` takes a picture that begins late for changed as a whole when all of the picture was declared,
  and not only when the time before it was declared too.
- The next call `make short --sentences` offers leaves out an option that was written short (`--senten`), as it does the
  whole one.

## 5.7.1

A check of the whole program, area by area. What it found and what is put right:

- **`color --lut-strength` between 0 and 1 did the opposite: 0.25 gave 75 % of the look.** It now gives as much of it as
  it says. 0 and 1 are as before. A value that was chosen by eye with an earlier version is now one minus that value.
- A file that was there before is there again when `cut` or `loudness` writes its output a second time and that does not
  come through: a time limit, Ctrl-C, a refusal. It was gone, or the first try stood in its place.
- `render PROJECT -o OUT` writes to OUT. It wrote over the output the project names.
- `check --content` fails a file that is cut short or whose data is damaged, and counts what a track leaves empty at
  its beginning and end as silent or standing still. Times in an MPEG-TS file are the player's.
- `check --expect-changed` and `--expect-audio-changed` fail where the picture or the sound as a whole has moved. They
  compared each from its own first moment and saw nothing.
- `edit --lufs` on an MPEG-TS file kept the picture back by its own start: sound and picture are in step.
- Sound that starts later than the picture: what `broll` and `audio --music` lay over it is heard when it was asked for,
  not later by as much. `fit --fade-in` fades a picture that comes late.
- `cut` of an AV1 file away from a keyframe encodes: a copy showed the pictures from before the cut. `loop` does not play
  what lies before the beginning of a clip that was cut without encoding.
- A Matroska file whose clock does not start at 0 is as long as it plays, in `edit`, `make short`, `fit`, `reverse` and
  `loop`.
- `make short` keeps the last picture for as long as the sound goes on, and asks about a picture or a page that is there
  before the work. The next call it offers has the captions and all else in it. So have the offers of `edit`.
- `loudness` writes .opus from 44.1 kHz and .mp3 from 96 kHz, and does not call a right .mp3 too long.
- `batch` does not take a rough `--fast` file for the finished one. A plan whose check fails exits 1, as a project does.
- `setup --uninstall` leaves what setup did not write in the skill's folder, and says so.
- A name of 80 Japanese letters can be written, a chapter's title may end in a backslash, WebVTT's `&amp;` is `&`, an
  output that a killed container was writing is free again, a picture with odd sides is written by `redact`, and
  `prove "COMMAND" --json` answers in JSON.
- `review --ask`: an answer given while a new question comes does not replace that question, and a question can be asked
  again on the same port.

A second look at what the first had not read, and at these repairs themselves:

- Pictures: `sequence` shows every picture of a row in which one has another size (all after it were frozen). `look`
  shows what stands on the screen at that time where pictures are far apart, not the one that comes next. `export
  --duration` is as long as asked with `gif`, `key-fill` and `png-sequence`, and compares the transparency of the same
  stretch. A frame sequence from a phone's uneven clip has the rate it says. `insert --zoom` does not jump back on its
  last frame. `loop --boomerang` plays an uneven clip at its own speed there and back.
- Sound: `edit --trim` and `make short` hear a sound that starts late, or lies in MPEG-TS, when it is there, and cut
  it in the right places. `sync` loses no sound to a picture that comes late. `speedramp` reads MPEG-TS whose sound
  starts with silence. `loudness` turns down first what is above 0 LUFS.
- Captions: words timed by a listener belong to the caption they were said in, none is lost at a pause, and two who
  speak at the same time are both read. A line break in a title is one. ❤️, ☀️ and other signs that ask for
  colour get it, and the flags of England, Scotland and Wales are flags. `--fix` on overlapping captions changes the one
  that was meant. `--only` on a stretch without a caption makes that stretch.
- `edit --smaller` says so where what it made is no smaller than its source.
- A run that is stopped while it still checks what it wrote puts back the file that was there.
- The page saves its edit beside one that was there before, as `NAME.edit-2.json`. Closing one of two tabs of a question
  is no answer.
- `prove` keeps logos apart, hears the sound of a list with `inpoint` and `outpoint`, and does not take one more
  picture for a drift.
- The document `motion-graphics/lower_thirds` writes is one `motion-graphics/run` takes, with the second line. How wide a
  name may be is still not carried out, and that is said.
- A source with an alpha channel whose output has none: `source_carry` and a note say so. `verify`, and `look` with
  several times, are `verified` when all of it was written. A late picture is no unreadable sound.
- A listener of your own (`FFMPEG_SKILL_LISTENER`) may print braces before its answer. Offered commands quote the
  names of files. `MATCH_CAMERA` says which clip is too small for it.

## 5.7.0

- An agent can ask the person instead of guessing. `review talk.mp4 --ask '{"opening":[...],"unsure":[17]}'` opens one
  screen with two or three ways to begin and the words it is not sure about, and returns at once. The candidates play
  from the original, cut and captioned as they would be made, before anything is rendered. `review talk.mp4 --answer`
  brings the choice back as an edit for `make short`. "You decide" is always there, and the agent's own choice is
  marked first. Where no browser can open, the candidates are one numbered picture, and the answer is a number in the
  chat: `--answer 2`. `--words` lists what is said with the number of every word. The question stays on this machine.
- `review --json`, and `review --words`, `--ask` and `--answer` through MCP.
- `make short --keep` and `--drop` cut by the times of `--captions` where no voice is found in the sound. They took only the
  captions out, left the picture as long as it was, and said the sentences were gone.
- `edit --text-vertical`: a column at a point low in the picture (`--text-at 50%,80%`) is no longer cut off at its edge,
  numbers with a space between them stay upright, and a column keeps off one face among many.

## 5.6.16

- Write from top to bottom: `edit --text-vertical` turns `--title` and `--text` into columns, the first one at the
  right, as Japanese stands on a sign. The long vowel mark, brackets and full stops take their upright forms, a
  number of one or two digits stays upright in one square, and Latin words are turned. What is too long for the frame
  goes on in the next column, and columns keep off faces and captions. Captions stay as they are.
- Refuse `edit --no-pauses --keep-moving` for a sound without a picture also when nothing can be heard in it.

## 5.6.15

- Leave the pauses in which the screen changes: `--keep-moving`, for `silence` and for `edit --no-pauses`. On a screen
  recording the seconds after a click are silent and are what the viewer waits for. `silence --list --keep-moving`
  names them before anything is cut. Without the option everything is as it was.

## 5.6.14

- Edit the words of the review page without a mouse. Tab goes to the words, the arrows from word to word and from line
  to line, Shift with them chooses several, Enter corrects, Delete takes out or puts back, and Escape lets go. A screen
  reader is told the word and what became of it. With the pointer everything is as it was.

## 5.6.13

- Say to agents that your own recordings, and files you trust, are edited right here without a sandbox. The advice on
  untrusted media did not say what is trusted, and agents refused to open people's own clips. For uploads from
  strangers and downloads of unknown origin it stays as it was.
- Show a camera in `multicam` from where its picture began. One that began 0.01 s after the shot was left out of the
  whole shot, and one whose picture came later than its sound stood still until then. There is no flash of another
  camera before it or after it.
- Find the beat with `scenes --beats` in a fifth of the memory: an hour of sound took 1,067 MB and takes 204.
- Say in `SKILL.md` that a copy keeps every sound track of a video; of a file that is sound alone it keeps the first.

## 5.6.12

- Keep `multicam` in time to the end. A camera that lost frames near a cut made every later picture late or early, one
  that stopped before the others left a film with 25 s of picture and 40 s of sound, and cuts between two frames
  added up. Where a camera has ended the first one is shown, where the first one has ended its last picture stays,
  and a picture shorter than its sound is reported.
- Refuse a verb that does not say how: `trim`, `resize`, `rotate`, `speed`, `volume` and the like without a value
  gave back a copy and called it done. The refusal shows the whole call.
- Leave the sounds 嗯, 呃 and 唔 out of the ranges proposed for several takes, as `silence --filler` does.
- Say in `did` everything an `edit` did: black and white, mirrored, without sound, louder, another sound or music,
  the loudness, the rate.
- Keep the language of the sound in `edit` when the track is written anew, and say when it cannot be kept.
- Refuse `--text-at` outside the picture or in a unit that is no pixel and no percent.
- Take `check --aspect` in any spelling of a shape: `1920:1080` and `1.78:1` are `16:9`. What is no shape is refused.
- Read long recordings in `scenes` and `silence` a piece at a time: half an hour of sound takes 50 MB, not 619.
  Hash the files of `export --preset key-fill` the same way, and fail when one cannot be read.
- Say in `contract` that `check`, `metadata`, `scenes`, `sync` and `waveform` take a file with only sound.
- Find Claude Code in `setup` where `CLAUDE_CONFIG_DIR` says, also beside other agents.
- Judge FFmpeg the same way in `setup` and `doctor`: an old build is `unsupported` in both, `ffmpeg` is asked for its
  own version and not only `ffprobe`, and `doctor` names the one of the two that is missing.
- Put the licences of everything built into the program beside it, in every package: `THIRD_PARTY_NOTICES.txt`.
- List every format in `edit --help`, and what happens to further sound tracks. Lead from `timelapse` to
  `edit --speed`, and say which megabyte `check --max-mb` counts.
- Say in one page what happens over a size limit, to captions across a cut, to a dubbed line that is too long, when a
  camera drops frames, and what of a Remotion render is checked: `docs/questions.md`.
- Grade the benchmark by what is seen and heard. A black picture or silence of the right size and length passed in 13 of
  the 24 requests. The published runs were graded before this and have not been repeated.

## 5.6.11

- Keep the file that was there when `cut --cut-params` or `--ripple` with `--overwrite` does not hold.
- Keep every frame of a 24 fps Matroska file with AAC in `edit` and `make short`: a third was lost.
- Keep sound between the steps of an audio project in floating point. `MIX` followed by `NORMALIZE`, or a
  gain up and down again, no longer distorts. Sound that is still over full scale at the end is reported in
  `notes`, and `AUTOMIX` takes 96 kHz sources.
- Convert BT.601, BT.2020 and full-range sources to BT.709 in `video-editing/takes`. The film was labelled
  BT.709 without a conversion, which shifted the colours of SD, 4K and some phone footage.
  Layers in RGB and coloured captions keep their colour too, and no frame of the film shows between two
  layers that follow each other.
- Plan what `suggest` proposes in `video-editing/takes` when the words have no gap between them. The cut
  lands less than a frame inside the dropped word, under the fade, and the wanted words stay in full.
- Stay on the speaker during a pause or an overlap shorter than the `minimum` of `edit --speaker-plan`. It
  went to the wide view, and stayed there for the whole minimum.
- Put the ranges of `CONDENSE` and `PUNCH_IN` on whole frames once. No picture comes twice, the sound
  has no hole at the joins, and the timeline is as long as the film.
- Hold the last picture for as long as the sound goes on, and fail `edit` when the picture stops
  before the sound.
- Read the sound before a picture that starts late. `cut`, `edit` and `fit --from-center` lost it when they
  began before the first picture, up to a second. `cut` of several parts from there no longer brings one
  picture too many, and the picture starts at 0 with FFmpeg 9 as well.
- Keep the word times of a project right when the picture starts late, when speech goes on after the last
  picture, and for Matroska in and out. Words moved by the late start, and some of these projects were
  refused with "render differs from timeline".
- Keep the chapters through `PUNCH_IN` and a `CONDENSE` that plays faster, at their new times. A project says in
  `notes` and `source_carry` which subtitles, chapters or sound tracks a step leaves out.
- Show words in braces in the captions of `video-editing/takes`; `{note}` vanished. Take a last word that ends up to
  half a second behind the picture, where the sound is longer, and a source that names no colour primaries.
- Leave no single frame behind the last word when `transcription/select` removes it.
- Write `<` in SRT from `subtitle/generate` as it is. Players showed `&lt;`.
- Refuse a `PUNCH_IN` or a faster part of `CONDENSE` that falls between two frames, with its times.
- Refuse a clip with `speed` or `reverse` in `nle-bridge/otio`, and carry a disabled track. They were lost
  without a word.
- Keep file dates and empty folders in `ingest/copy`, and the level through the crossfade of `sound-design/loop-bed`,
  which dipped by 3 dB on wind, rain and other noise.
- Say the right number of frames for a Matroska clip in `join`, and play the silence before a late sound at the
  new speed in `fit --method speed`.

## 5.6.10

- MCP: refuse the whole `edit` when one input is not a file name (#1010), list every range field of
  `look` (#1016), and return its measured change times next to the picture (#1031). JSON answers
  come alone, also as `structuredContent`, with warnings in a block of their own (#1030).
- MCP: read the help of `edit` and `make` through `tool` (#1032). `contract --names --json` lists
  every operation in 4 KB and `contract NAME --json` describes one. The full contract is 290 KB.
- Answer an unknown wish of `edit --json` in JSON (#1025).
- Keep the captions file in what the review page copies for the agent (#1036), and keep the page
  inside a 320 px wide screen.
- Keep chapters with the sound when `freeze` holds the end of a file whose picture starts late. They were
  up to one frame early.

## 5.6.9

- Preserve early and late audio when `freeze` and `reverse` receive tracks that start
  at different times. Hold the boundary picture and fill missing sound with silence (#1008).
  A difference under one frame, as in every ordinary Matroska file with AAC, is left as it was.
- Start the picture on a whole frame there and move the sound with it, so that a 24 fps file keeps
  every frame, and keep its chapters inside the film.
- Count overlapping turns from the same speaker only once in `diarization/assign`.
  Leave a tied word unassigned (#1009).
- Keep user files and subfolders on `setup` reinstall. Preview the managed files
  that will be replaced with `--dry-run` (#1014).
- Put a folder in place of a linked skill folder without touching what the link points to, and
  name what version 4 left beside the skill.
- Fail `check` with a reason when an explicit `--aspect`, `--levels`, `--lufs` or
  `--tp` requirement cannot be measured, including with `--no-loudness` (#1024).

## 5.6.8

- Process long `edit` audio in local blocks, including gain and loudness adjustment (#975,
  #1002). No network service is involved. `--clean` and `--music` still buffer the track.
- Check Mandarin terms against a local `--glossary` in `review` and `make short` (#1057).
  Listen at the source timestamp and accept individual suggestions without retiming words.
  Copied commands retain the caption, language and speech model options.
  Keep the full recording's word times for corrections after narrowing a review
  selection. Limit the last caption's display time to the clip duration.
- Add a private [Mandarin benchmark](docs/mandarin.md) that scores uncorrected speech
  recognition separately from glossary suggestions and caption layout.

## 5.6.7

- Jump from a transcript row to the original recording and copy each cut's source and clip times.
  The times are elapsed from the start of each file (#1054).
- Restore individual automatic pauses without undoing other edits (#1055). Split long Chinese
  transcript rows at cue boundaries and natural breaks while preserving sentence numbers (#1056).
- Show undo, redo and help on narrow screens (#1038). Offer manual copying if clipboard access fails
  (#1039). Keep a finished render associated with the edit that produced it (#1041).
- The timeline’s **Only this** action selects the entire interval and clears previous manual cuts consistently (#1037).
  Preserve quoted filenames in the missing-output hint for multi-file edits (#1040).

## 5.6.6

- Verify requested container tags before replacing a delivery. Report lost values and
  AVI's album mapping to `product`. Write, replace and clear Ogg and Opus comments on each
  track. Clean up the staged file if inspection times out (#1004).
- Reject fractional, out-of-range or overflowing SMPTE fields. Decimal seconds remain
  valid in ordinary timestamps (#1005).
- Keep npm's unpacked executables separate by version, OS and CPU, including when the
  package directory is read-only (#1006).
- `make short --page --json` reports whether the full source preview was embedded and
  which files the reviewer needs. The editor explains when the source exceeds 300 seconds
  or a preview failed. [Check the contents before sharing](PRIVACY.md) (#1007).

## 5.6.5

- Restore the missing Velisa logo on both website languages and check local links and JSON examples across the documentation.

- `setup --uninstall` preserves custom model directories. If you set
  `FFMPEG_SKILL_MODELS`, upgrade before uninstalling. Use `--dry-run --json`
  to inspect the removal list.

- Put [isolation guidance](SECURITY.md#untrusted-uploads) before the first command in
  the installed skill, including probes and previews of untrusted uploads (#1000).
  MCP also announces the precautions. Neither entry point creates a sandbox or changes FFmpeg.

## 5.6.4

- Keep the last copied audio packet when reframing an entire clip. On Windows the test
  interview previously ended at 4.992 s instead of 5 s.

- [Switch interview shots](docs/interview.md) from reviewed speaker turns and screen
  positions with `edit --speaker-plan turns.json`. Preview the cuts with `--dry-run --json`
  and override a switch with timed `--focus`. Edit can also suggest switches from saved
  `diarization/infer` output. Both paths work without loading a model in edit (#991).
- Use `--caption-clock source` to move an SRT or WebVTT file timed to several uncut
  inputs through the edit. The existing output-clock default for multiple inputs stays
  available. JSON reports dropped or shortened cues with original IDs and times (#995).

## 5.6.3

- `edit --frame` samples the actual source timestamps and includes each detected cut. A short
  shot no longer borrows a face from across a cut. Cached observations are refreshed (#989).
- The camera can reconnect a single moving face after a brief obstruction. Close competing
  matches are flagged, and a pan is limited to one picture width per second within a shot (#990).
- In `edit --json`, `framing_plan` reports sample counts and half-open output frame intervals.
  `part` counts planned pieces starting at one, including splits for crossfades. A fallback
  from the same shot can guide a short trim and is excluded from measured counts.
  Visible and reacquired intervals describe the selected track at sample times. Review lost,
  ambiguous or unmeasured spans with timed `--focus` overrides such as `all@2-3` or `right@3`.
  A null `output_face_check` means the encoded result has not been checked for face retention.

## 5.6.2

- `diarization/score` returns a null error rate and a reason when reference speech covers zero
  scoring ticks. Absolute times, including false alarms, remain available (#992).
- `detection/score` requires some intersection even at threshold zero. Touching and disjoint
  rectangles no longer count as matches (#993).
- OCR, worker and renderer calls identify missing dependencies separately from invalid requests.
  Execution and output verification errors have their own kinds. The exit code stays 2 (#994).

## 5.6.1

### Find a line in a transcript

- Search one or more transcripts with `transcription/find` in the CLI or through MCP. A phrase can
  span words and segments. Results include the matched text, timing, speaker information and nearby
  lines. Japanese width variants, punctuation and case are handled locally in Rust (#987).
- Overlapping word times now give the full interval of the match. An explicit unknown speaker stays
  unknown when you select words. Search and selection reject invalid word numbering and out-of-range
  timestamps.

### Repeatable H.264 proxies

- `ingest/proxy` uses one libx264 encoding thread to prevent intermittent differences between frames
  from repeated encodes. This also applies when a GPU encode falls back to libx264. High-resolution
  proxies may take longer to encode.
- Standalone `proxy` keeps its defaults. Use `--x264-single-thread` for the same behavior (#987).

## 5.6.0

### Edit a conversation across takes

Pick the opening from one recording, the answer from another and the last line from a third. The new local
`video-editing/takes` workflow brings the editing steps of [video-use](https://github.com/browser-use/video-use/tree/43cfc566833548093455c9d4a46bd69913b7e552)
into the Rust program (#980, #981, #982).

- Read a shoot folder, transcribe locally or import word times. Compare repeated lines across takes and see
  words, pauses and pictures together. Check the proposed cuts before rendering.
- Keep whole words at cuts, grade each shot and fade the sound at joins. Time titles, typing and sound effects
  to a spoken word. Export the edited word times, captions and optional per-frame dialogue peaks.
- Check the actual render at cuts and overlays. Each revision keeps its own edit decisions, notes and measurements.
  [Walk through an edit](https://github.com/kajisho5/ffmpeg-skill/blob/v5.6.0/docs/takes.md).

### My 19 separate skills in one

Until now each had a repository of its own: subtitles, colour, sound, transcription, thumbnails, delivery checks and the rest.
Many of their operations are built in here; `docs/legacy-commands.md` says which still need the skill they came from.

- `edit` remains the usual way to cut. `cut --cut-params` accepts ordered frame cuts. `cut --ripple` maps words
  and SRT or WebVTT cues onto the shortened video. Multi-source projects can use a shot more than once (#979).
- Match a camera or a reference recording, set Japanese ruby, exchange EDL and OTIO timelines, verify a card
  copy, and check for missing streams. `contract --json` lists supported operations and inputs.
- [See what came from each skill](https://github.com/kajisho5/ffmpeg-skill/blob/v5.6.0/docs/changes-5.6.md).
  The built-in editing paths use Rust with FFmpeg and ffprobe. Optional engines, renderers and older skill
  commands have their own dependencies. The takes workflow and external engines are local CLI operations.

### Fixed

- Music ducking now feeds the music and speech detector in matching blocks. Repeating a mix with PCM inputs
  could give different samples on FFmpeg 7.1. The final block keeps its original length.

## 5.5.2

### Fixed

- Speech was not heard at all, not a word of it, on a PC or an Intel Mac whose processor knows AVX2 but not AVX-512 VNNI:
  Intel's Core of the 12th to 14th generation, AMD's Ryzen up to Zen 3 and others. The first two layers of the speech model
  are worked out in floats now, which is the same on every processor. No model has to be fetched again (#977).

## 5.5.1

### Fixed

- `edit --chapters chapters.txt --captions-to chapters.txt --overwrite` wrote the captions over the list of chapters. The
  file is an input like any other now, and no input is written.
- `edit --only 1-2 --first 0.5`, and `in.mp4@1-2 --first 0.5`, showed the first half second of the file and not of the
  stretch. `--first`, `--duration` and `--last` count within the stretches now; `--from` and `--to` beside them are refused.
- A single picture out of a stretch (`--only 0-0.5 -o cover.png`, `--last`, `--to`, `--cut`) could show a moment outside it.
  It is taken from what is used. `--at` beside such a wish is refused: it is a moment of the input as it is.
- `edit` dropped the subtitle tracks that somebody can switch on, without a word. They stay, with their languages, where the
  times are what they were, in .mp4, .mov, .mkv and .webm. Where they cannot stay it is said before anything is made.
- The one call that `edit` says for several (5.5.0) could make something else than they did: a picture of another moment
  after a cut, a fade that fell on a new sound, two fades at one end, another brightness after a contrast. It is said
  only where the order makes no difference. `tests/chains.py` makes both ways of 3,000 pairs of wishes and compares them.
- A program or a script in `FFMPEG_SKILL_LISTENER` that was changed where it lies is asked again. Before, what it had heard
  the last time came back.

### Changed

- A wish that has nothing to change in the file that is made is named in `notes`: `--gain: there is nothing in a .png for it
  to change`. What the file cannot hold is refused before anything is written: `--captions-to track`, `--tag` and
  `--chapters` where there is no place for them, `--mute` for a file that is nothing but sound.

## 5.5.0

### Added

- An edit of what an edit made says the one call that does it all: `cut.mp4 was made by edit: one call does all of it,
  and encodes the picture once instead of 3 times: ffmpeg-skill edit talk.mp4 -o out.mp4 --cut 1-2 --frame 9:16 --title Hi`.
  Where the order of the steps counts, nothing is said. The one call makes the same, or what was meant: after
  `--for shorts` letters also keep clear of the app's buttons, which a second call knows nothing about.

### Changed

- A file that was read is not asked about again while it is the same file: `crop`, `audio`, `denoise` and others start
  three programs where they started six, and a tool that calls other tools hands on what it knows already.

## 5.4.0

### Added

- `edit --focus right@4`: what is seen changes on the way, in one call and one encode. `all@4-6` shows all of it, `face@6`
  follows the face. `edit tut.mp4 -o short.mp4 --frame 9:16 --bars --focus right@4` starts wide and is close from 4 s on.
  Three calls did that before: 5.0 s, now 2.0 s, and the picture is encoded once and not twice.

### Changed

- Every command that starts FFmpeg is 0.1 to 0.2 s quicker: a picture out of a video takes 0.26 s, not 0.38 s. What a
  build of FFmpeg can do is asked only when something is missing, and its version together with the first file.

## 5.3.0

### Changed

- `scenes --beats` and `cut --snap beats` hear the beat of real music (#887). Of 60 made songs with a known tempo, 5.2.2
  found the tempo, or half or double of it, in 49 and was sure of 10. Now it is 60 and 58. Playing without a beat, talk
  and noise are no longer taken for music: 5 of 25 were, now none.
- `check` names what it did not look at: what the picture shows, such as the same words twice (#902).

## 5.2.2

### Fixed

- `make short` and `review` ran out of memory and died from about 28 stretches to cut out: every cut doubled what was
  kept in mind. 280 cuts are planned as quickly as ten now.

### Changed

- `review` with a file of captions shows the words at once and listens for the pauses behind them. For an hour of talk
  that is 0.2 s, not 38 s; the first plan is there after 25 s, not 43 s.
- The review page answers faster when there is much to show: with an hour and 10,800 words a stroke takes 89 ms, not
  160 ms.

## 5.2.1

### Fixed

- The same `edit` or `make short` once more gave the first answer although a file had changed: the word times that lie
  beside captions (`talk.words.json`), and any file whose size and time were what they had been. Every file a call reads
  is known now, a small one by what is in it.
- `make short --no-cache` gave the answer that was kept of the call before.

### Changed

- `edit --no-pauses --captions auto` takes the sound out of the file once, not twice.

## 5.2.0

### Added

- `prove` says how fine it sees. What came out is spoilt on purpose, its pictures so and so much too late, and read once
  more: "would have been noticed: sound beside its picture by 0.03 s". What would not have been noticed is said too.
- `prove` says too: the first second shows nothing while its sound runs; a small picture and its sound come at different
  times; one single picture for a whole song; `-itsoffset` is lost in a file with a sound alone; the files of a list have
  other samples or clocks than the first; `zoompan` holds a video still; `-itsoffset` freezes what stands beside it; `-r`
  behind numbered pictures leaves most of them out; and why `concat:` plays only the first of several MP4 files.
- `tests/prove_faults.py`: 25 made-up mistakes, 33 that people asked about on Stack Overflow and Super User, and 31
  commands that are right. 5.0.0 pointed out 15 of the 25, and 14 of the first 25 real ones.

### Fixed

- `prove` told a wrong length for clips with different clocks joined with `-c copy`: 10 s where ffmpeg makes 58 s.
- `prove` said that the last seconds have no sound where a shorter sound was mixed into a longer one.
- `prove` could not open numbered pictures (`f%03d.png`).
- `prove` told sound out of step where `-copyts` lets a file start late: both are counted from the 0 of the file now.
- `prove` looks at every stretch of the picture by itself: one stretch out of step among several was not told.
- Sound that is 0.04 s off is told (it was 0.1 s), and where speed or the number of pictures is changed no more is told
  than can be seen there.
- What `silenceremove`, `mpdecimate`, a choice by scene and the like would take out is not known on a double: the length
  is "at most" so much, the line says "less what silenceremove takes out", and where it goes out of the sound alone, that
  picture and sound come apart behind it.
- `trim` without `setpts` was not told where the sound had its `asetpts`.
- A Matroska file whose sound starts late was given a double with too long a sound.

## 5.1.0

### Added

- `setup` finds Gemini CLI, GitHub Copilot, OpenCode and Muse Code too, beside Claude Code, Cursor and Codex, and says for
  whom it put the skill where: `--gemini`, `--copilot`, `--opencode`, `--muse`. These four and Codex read one folder,
  `~/.agents/skills`, so one copy serves them all. `doctor` names them.
- `setup --uninstall` with the name of one of them says who else reads that folder.
- READMEs in Simplified Chinese and Korean.

### Fixed

- The skill's description, the READMEs and the plugin's text said that a narrower frame follows whoever speaks. It follows
  a face: of several, the one that fills most of the picture.

## 5.0.0

One program in place of 41 scripts, and nothing to install but FFmpeg. You say what should change, your agent makes one
call, and the file is measured after it is written. Everything 5.0 does another way than 4.x, call by call, is in
[docs/changes-5.0.md](docs/changes-5.0.md).

### Added

- `edit`: any number of wishes in one call and one encode: parts, joins, shape, captions, title, text, logo, sound, speed,
  size, fades, chapters. Captions, chapters and tags move with every cut.
- `make short`: somebody talking becomes an upright clip: pauses and ums out, the face kept in the frame, words lit up as
  they are said, loudness set. Too long for the place, it lists the sentences by number to choose from.
- `edit --behind PHOTO_OR_VIDEO` puts somebody out of a green or blue screen before something else.
- `edit --smaller` finds the strength at which a picture starts to suffer, and stays one step before it.
- `review` is an editor in the browser: strike a word and the picture is cut there. `make short --page` writes it as one
  file that can be sent to somebody.
- `prove "ffmpeg ..."` says what an FFmpeg command of your own would make, before it touches a file.
- `look --strip` draws a whole video as one picture and names the moments at which something changes.
- `setup`, `setup speech` and `doctor`. Speech is heard by the program itself; no other engine is needed.
- `edit --no-ums` and `make short` take the hesitating out and leave the words beside it whole. Where an "um" ends is read from
  the sound itself (English; other languages by what is heard).
  In 15 minutes of English meetings with 339 ums, 72 % of them go and 95 % of the cuts are ums; of 1,622 words 12 are lost
  and 48 lose an edge, and another listener understands the result as well as the original.
- The spoken language is found out by itself: right for 48 of 48 talks in 13 languages, English with a Dutch accent among them.
- Several agents can hear, correct and caption one video, or work through one folder, at the same time
  (`caption --split`, `--part`, `--merge`). 15 minutes of talk, 224 captions put into another language by one small model:
  99 s for one agent, 74 s for two, 55 s for four; all captions there and no time changed. Hearing the 15 minutes takes
  110 s on four cores whoever asks, and is done once.
- Another program can do the listening, whisper.cpp, faster-whisper or Parakeet for one: `FFMPEG_SKILL_LISTENER` holds its
  command line ([docs/listeners.md](docs/listeners.md)).
- `edit --captions en.srt --captions ja.srt --captions-to track`: several languages to choose from. `edit --gain -6@0:30-0:40`:
  quieter or louder for a while.
- Subtitles that are in the picture already are found, and left out of a cropped frame (#902).

### Changed

- Quicker, on 65 seconds of 1920x1080 talk and four cores: cut, vertical, captions and loudness together 83.3 s → 17.3 s;
  loudness 15.6 s → 4.1 s; pauses out 38.2 s → 15.2 s; captions 49.0 s → 25.2 s. A title or a word corrected in a clip of
  `make short`: 24 s → 6 s (`benchmarks/speed.py`).
- What an agent reads first is 6,614 characters, down from 15,475. The 24 everyday requests of `benchmarks/tasks.py` take
  6,157 written tokens, down from 24,666, and come out right 72 times of 72, up from 67.
- The MCP server is `ffmpeg-skill mcp`: four tools, plain schemas (#948), one form of a call (#853).
- Results say one fact once, as a number, and `null` with a reason where something was not measured.
- An option whose old value would silently mean something else is refused with the new call written out: `redact --rect`,
  `audio --denoise-strength`, `join --allow-silent N`.
- `check` judges only what you state or the place you name. `export` no longer cuts a video to a place's length by itself.
- A tool asked for by another name (`blur`, `slowmo`, `pip`) answers with the call that does it, and so does an option of
  `edit` that belongs to a tool of its own (`--split-screen`, `--audio-track`).
- A wish said twice adds up (`--cut 1-2 --cut 5-6`) or is asked about; the 41 tools say that only the last one counts.

### Fixed

- `fit --aspect 9:16` gives 1080x1920 instead of a small picture with bars (#860, #936).
- A caption without a place to break (Chinese between Japanese lines, Korean without spaces, a long address) goes on in the
  next line; a long word drawn smaller keeps its first and last letters.
- `edit --frame 9:16` gives 1080x1920 from 720p on, and an upright video stays upright with `--for x`, `linkedin` and `youtube`.
- A second sound track that is left out is named by every command (#935, #939).
- A mono cutaway in a 5.1 video is heard where it is placed (#947).
- `render --init` and `--write-project` write nothing in a dry run (#942); six more from #940.
- `join --sample-rate` counts for videos too; a time over a thousand hours or a sample rate nothing plays is refused at once
  instead of running for days; `h265` is taken for `hevc`.
- Thai, Hindi and other stacked scripts are shaped in every caption (#879); emoji are drawn in colour.
- Beats: other tempos that fit are named (#887, #895). GIF: frame rate, dither and palette size (#889, #892).
- Chapters follow a change of speed; interlaced and 10-bit sources are named (#696, #894).

### Removed

- Python. The scripts, `scripts/_contract.py` and `mcp/server.py` are gone: `ffmpeg-skill NAME`, `ffmpeg-skill tools --json`
  and `ffmpeg-skill mcp` take their place.
- Other speech engines (`--engine` is taken and not used) and their environment variables.

### Thanks

To the people whose reports and pull requests are in this release. The program is new, so their code could not be taken as it
was; what it was for is here, and tested.

- @iiankitsingh: `fit --aspect 9:16` alone gives a frame that can be uploaded, and the table of sizes (#936)
- @lvhaojie456: a mono cutaway in a 5.1 video is heard where it is placed (#947)
- @thejesh23: a benchmark does not count as right what it has no way to check (#951)
- @robert19001-cmyk: MCP schemas that strict clients accept (#948)
- @M-Colley: the other tempos that fit are named (#895)
- @romanized and @mr-codastic: frame rate, dither and colours of a GIF (#889, #892); @mr-codastic: interlaced sources (#894)
- @zhangkom: stacked Thai marks (#879)
- @wlzksilva: a Portuguese README (#835)

## 4.40.44

_Automated release: version and notes generated from pull requests merged since 4.40.43._

### Fixed

- The maintainer report on upload guidance (`.github/scripts/upload_guidance_report.py`) refuses a blank value in any evidence field (source, published limit, verification date, scope) and names the field. A published limit of one space counted as evidence and the row was reported as fresh; a blank scope passed too (#937).
- Refuse blank values in the upload guidance evidence (#937) (#938)

## 4.40.43

_Automated release: version and notes generated from pull requests merged since 4.40.42._

### Fixed

- A refusal under `--json` names an option once, as typed: `straighten.py --degrees nan` said `--degrees/--degrees`.
- Range checks the shared step already made, which no caller could reach, are gone from 17 tools, and `stabilize.py --shakiness`/`--smoothing` and `audio.py --duck-threshold`/`--duck-attack`/`--duck-release` state their range in the help, so an out-of-range value of each is refused by that one step with one message.
- A dry run's `would write` line no longer prints the unmeasured `0.000s, 0x0, None` of a file it did not write (22 tools).
- `export.py --crf` out of range no longer names the x264/x265 scale for a ProRes, DNxHR or VP9 preset.
- JSON files the tools write (`multicam.py`/`render.py --write-project`, a PNG sequence's `manifest.json`, `doctor --json`) keep a non-ASCII name as typed, as the result document does, instead of `\u` escapes.
- Planned commands no longer write a value of `-0` (`color.py --correct`, `sync.py --replace-audio`, `audio.py --duck-amount 0`), and `loudness.py` no longer prints an `--end` not given as `None s`.
- fix: messages and numbers say what was typed and measured (#933)

## 4.40.42

_Automated release: version and notes generated from pull requests merged since 4.40.41._

### Fixed

- An exception a tool does not catch in its main thread no longer ends the run with a traceback and
  nothing on stdout: it is printed as a failure document, `kind: internal` (`code: INTERNAL_ERROR`,
  exit 1), with the traceback kept on stderr and the files the run left on disk named.
- Values that crashed are refused with `kind: input`: a time flag past 9007199254740 s, where a time is no longer held
  to the millisecond (`loop
  --crossfade 1e308`, `pad --start`, `overlay`/`graphics --end`, `caption --offset`), a `--fps` below 0.0005 (`fit --fps 0.0001`), a non-ASCII digit in `join
  --allow-silent` and `FFMPEG_SKILL_ENCODE=quality=`,
  `speedramp --speed 1` over a clip of no length, `insert --duration` under a millisecond, and a
  still A-roll in `broll.py`. `caption --fps` under 0.5 no longer divides by zero.
- `audio.py --limit --limit-mode true-peak` without `--limit-ceiling` runs its second pass when the
  first overshoots 0 dBTP, instead of failing with a traceback and leaving the first pass's file.
- An output written with no stream at all is `kind: output` before the tool reads its probe.
- fix: a tool ends in a failure document, not a traceback (#932)

## 4.40.41

_Automated release: version and notes generated from pull requests merged since 4.40.40._

### Fixed

- An option given an empty value (`--end ""`, an unset shell variable) is refused instead of read as left out, on every tool; an option whose help says what empty means (`metadata.py --title ""` clears the tag) keeps it.
- A negative time is refused by every tool that reads a time or a length (`look.py --at -1` wrote a frame stamped `-1:59:59.000`; `graphics.py` and `overlay.py --start/--end -1` were planned); `caption.py --offset` and a `cut.py --remove` range still take one.
- 0 is refused where it meant nothing: `insert.py --width/--height`, `join.py --width/--height/--sample-rate`, `multicam.py --auto/--max-offset/--analyze-seconds/--width/--height`, `grid.py --font-size`, `sync.py --drift-window`.
- `look.py --tiles`, `fit.py --aspect`, `overlay.py --position` and `check.py --expect-changed`'s rectangle read plain whole numbers (`1_0x1` was a 10x1 sheet, `+16:9` an aspect), and `fit.py --aspect 0:9` is refused (it gave `--width 200` a 200x200 frame).
- `fit.py --rect` refuses another option whose value is the word `crop` (only `--fit crop` goes with it); `speedramp.py --speed --end 0.00001` is refused as a span that holds no frame, not as an unreadable `0.0-1e-05:2`.
- `sync.py`, `join.py`, `multicam.py`, `grid.py`, `probe.py` and `verify.py` read their inputs around an option placed between them (`sync.py a b --json c` refused `c`).
- `cropdetect.py --dry-run` and `insert.py --dry-run` plan on an input an earlier stage writes, as `scenes.py` does, instead of failing in ffmpeg or calling it a video.
- fix: refuse values a tool cannot use instead of reading them as not given (#931)

## 4.40.40

_Automated release: version and notes generated from pull requests merged since 4.40.39._

### Changed

- README FAQ: two entries say that the 41 tools are not fixed commands (each takes typed flags and builds its ffmpeg command from them and from a probe of the input), and how to run the same edit on the next clip (rerun the tool, keep the `project.json`, `batch.py`), with what a pasted command line and a `--plan` file can and cannot do there (#929).
- docs(readme): say the tools are not fixed commands, and how to rerun an edit on the next clip (#930)

Closes: #929

## 4.40.39

_Automated release: version and notes generated from pull requests merged since 4.40.38._

### Changed

- `render.py`: a template render with `graphics` (any of the nine templates) now renders in one encode (`render_path: fused`) instead of falling back to the staged path. A 4.87 s 1080p reel with a title, a lower third, a progress bar, a text layer and loudness took 22.4 s instead of 43.0 s (one video encode instead of six). `graphics_stage` now names a template whose plan was refused.
- Read graphics templates into the one-pass render (#928)

## 4.40.38

_Automated release: version and notes generated from pull requests merged since 4.40.37._

### Fixed

- `proxy.py` says what its output lost again: it read its own output back as an input, so the output counted as a second picture and sound source, and the `audio_tracks_dropped` warning (a second audio track left out), the lost-HDR10 report and the 10-bit-to-8-bit note never appeared for a proxy. `cut.py`'s stream-copy check reads the segment it wrote as an output too.
- fix(proxy): read its own output as an output, so its reports fire (#927)

## 4.40.37

_Automated release: version and notes generated from pull requests merged since 4.40.36._

### Changed

- `render.py`: a template render whose captions draw emoji from PNG assets now renders in one encode (`render_path: fused`) instead of falling back to the staged path (`captions_not_one_picture_chain`). The emoji land on the same pixels as in the staged render.
- Read captions with emoji PNGs into the one-pass render (#925)

## 4.40.36

_Automated release: version and notes generated from pull requests merged since 4.40.35._

### Changed

- A tool reads an unchanged file with ffprobe once per run instead of once per question: `fit.py --aspect 9:16 --fit crop` read its input 9 times (once per crop sample) and now reads it once, 30 ffmpeg/ffprobe calls down to 20 and 3.76 s down to 2.95 s on a 3 s 720p clip. A file that is rewritten during the run (a new inode, size or modification time) is read again.
- Read an unchanged file with ffprobe once per run (#926)

## 4.40.35

_Automated release: version and notes generated from pull requests merged since 4.40.34._

### Changed

- `caption.py`, `graphics.py` and `overlay.py` copy AAC sound into an MP4, MOV or MKV output instead of encoding it again, since they draw on the picture and leave the sound alone. A render no longer adds one AAC generation per drawing stage (seven at 192k measured 6.4 dB more noise than one). Other codecs are encoded to AAC as before.
- Copy AAC sound in the stages that only draw on the picture (#913)

## 4.40.34

_Automated release: version and notes generated from pull requests merged since 4.40.33._

### Fixed

- `batch.py`: a recipe step writes only inside the batch. Only the step's script name was
  checked, so a recipe someone else wrote could point a side file or an output (`--edl`,
  `--timemap`, `--write-srt`, `--plan`, `-o`) at `../` or an absolute path and write or replace a
  file anywhere the user can write. Such a path is now refused before anything is written, dry
  runs included (`kind: input`, `error.reason: output_outside_batch`): a step writes under the
  input folder, the output directory, the work directory or the system temp directory, symlinks
  followed. A nested `batch.py` step stays inside the inner batch and the outer one, and the audit
  record of a plan `render.py` refuses is not written beside a plan outside them. A side file
  named `-` is checked as the file of that name in the working directory, which is what gets
  written (under `FFMPEG_SKILL_ROOTS` too), and so is a `--work` or `--cache` directory named
  like a stream (`pipe:w`) for `batch.py` and `render.py`. Only `-`, the null device and `pipe:` with
  a number are streams to the directory guards; `pipe:x.json` is a file. A written path with `..`
  is held to the allowed directories at each point before a `..` and in its lexical form too, so
  `link/../x` and `missing/../../x` cannot create a directory, a lock or a log outside them; with
  `FFMPEG_SKILL_ROOTS` set, an output given as `../x` from a working directory outside the roots
  is refused even where it ends inside them (give it as an absolute path). The folder an output's
  name is in is held to them as well: a name that was a link outside them pointing in had its
  lock and staging file made beside it, and was replaced by the written file there. A recipe's `suffix` and `ext` are parts of the
  delivered file's name and are refused with a path separator: `"suffix": "/../../x"` had the
  result delivered outside `output_dir`. A recipe that wrote a side file elsewhere on purpose
  names a path under `output_dir` instead (GHSA-vp73-3mwv-x47j, reported by kasparovabi).
- fix(batch): a recipe step writes only inside the batch (#924)

## 4.40.33

_Automated release: version and notes generated from pull requests merged since 4.40.32._

### Changed

- `render.py`: a template render with image, logo or text `overlays` now renders in one encode (`render_path: fused`) instead of falling back to the staged path. A 7.85 s 1080p reel with captions, loudness, a logo and a text layer took 22.6 s instead of 41.9 s (one video encode instead of five). A video or keyed layer still renders staged (`overlays_stage`).
- Read still and text overlays into the one-pass render (#922)

## 4.40.32

_Automated release: version and notes generated from pull requests merged since 4.40.31._

- ci: move the three codeql-action steps to 4.39.7 together (#923)
- chore(deps): bump softprops/action-gh-release from 3.0.5 to 3.0.6 (#918)

## 4.40.31

_Automated release: version and notes generated from pull requests merged since 4.40.30._

### Changed

- Code: `atempo_chain` (a copy each in `fit.py` and `speedramp.py`) and `even` (one each in `insert.py`, `proxy.py` and `sequence.py`) now live once in `_common/decision.py`. No behaviour changes; shipped code is 22 lines shorter.
- Keep atempo_chain and even once, in decision.py (#916)

## 4.40.30

_Automated release: version and notes generated from pull requests merged since 4.40.29._

### Fixed

- `overlay.py --video` says when the layer has sound that the output leaves out (`audio_tracks_dropped`), and names `audio.py --replace` or `--music` to put it in. Before, the run completed with nothing in the result. `grid.py` without `--pad` adds a note when it cuts the longer cells at the shortest clip's length, naming `--pad`. Both were logged as `silent_wrong_result` in `docs/stumbles.jsonl`.
- Say when overlay --video drops the layer's sound and grid cuts a cell (#921)

## 4.40.29

_Automated release: version and notes generated from pull requests merged since 4.40.28._

### Changed

- README: the `tools/list` size table is measured again on 4.40.25 (81.4 kB default, 200.2 kB full, 27.4 kB for the five-tool list). It adds `render,probe,look,check` (17.6 kB), the smallest list for an agent that edits through a project file.
- Measure the MCP tools/list sizes again and name the smallest list (#915)

## 4.40.28

_Automated release: version and notes generated from pull requests merged since 4.40.27._

### Changed

- Development: the shipped-code ceiling in `.github/code-budget.json` is retired. It was raised 77 times in a month, from 33,187 to 38,137 lines. Each pull request's change is now reported in the CI job summary instead (`.github/scripts/code_size.py`). The fix-size limit and the feature freeze are unchanged. `AGENTS.md` now asks for a search of the design decisions before a defect report instead of a read of all 690 KB.
- Report shipped code size instead of enforcing a ceiling (#914)

## 4.40.27

_Automated release: version and notes generated from pull requests merged since 4.40.26._

### Changed

- CI: `tests/run_parallel.py` balances its three parts on durations measured on 2026-12-18 instead of the 3.0.0 figures. `test_contract`, `test_audio` and `test_guards` now run as shards, so no part waits on a single 24-minute module.
- Balance CI parts on measured durations and shard the slow modules (#912)

## 4.40.26

_Automated release: version and notes generated from pull requests merged since 4.40.25._

### Changed

- `render.py`: with two or more clips, the clip cuts run at `--intermediate-preset` (default `superfast`) even without an export stage, since the join re-encodes every clip. A two-clip 1080p render took 25.0 s instead of 37.4 s, at the same quality (SSIM 0.9966 against 0.9968). `--intermediate-preset medium` keeps the old behaviour.
- Cut clips at the intermediate preset when a join re-encodes them (#911)

## 4.40.25

_Automated release: version and notes generated from pull requests merged since 4.40.24._

### Changed

- README: the review page's round trip is stated. Several marks go into one instruction. The page is rebuilt from the new result after a render, and the instruction you composed is not carried over. The viewer plays the rendered file, so more tracks do not slow the preview (#909).
- Say how the review page behaves across rounds (#910)

## 4.40.24

_Automated release: version and notes generated from pull requests merged since 4.40.23._

### Changed

- `.gitignore` ignores `.env` files (keeping `.env.example`), `*.pem`, `*.key` and `id_rsa*`, so a key file left beside the checkout is not committed by accident.
- Ignore secret files in .gitignore (#908)

## 4.40.23

_Automated release: version and notes generated from pull requests merged since 4.40.22._

### Fixed

- `render.py --export-timeline edit.xml`: an overlay with a `platform` and a written `margin` of `24` keeps the destination's safe margins, as the render does. `overlay.py` and the export now read a layer's default position, opacity, margin and width through one function (#849).
- Read a layer's defaults through one function in overlay.py and the export (#907)

## 4.40.22

_Automated release: version and notes generated from pull requests merged since 4.40.21._

### Fixed

- The corpus downloader can refresh an existing cache on Windows, including
  `--force` downloads and replacement of truncated files. The downloaded size
  and any pinned digest are checked before replacing the cached file.
- fix: refresh existing corpus caches on Windows (#893)

## 4.40.21

_Automated release: version and notes generated from pull requests merged since 4.40.20._

### Fixed

- `render.py --export-timeline edit.xml`: with a brand file, an overlay that writes out a logo's position `top-right`, opacity `1` or a margin of `24` is placed with the brand's values, as the render places it; a video layer with no frames in its window is still checked before it is left out (follow-up to #880, #849).
- Export brand defaults on XMEML overlays as the render reads them (#906)

## 4.40.20

_Automated release: version and notes generated from pull requests merged since 4.40.19._

### Fixed

- The plugin's generated `skills/ffmpeg-skill/SKILL.md` says what to do when `../../scripts/` is missing because a skill manager copied the file alone (use a `scripts/` next to it or in the plugin cache, else stop and ask for a whole-plugin reinstall), and the README plugin section says to install the plugin as a whole (#896).
- Say what to do when a skill manager copies the plugin's SKILL.md alone (#896) (#905)

## 4.40.19

_Automated release: version and notes generated from pull requests merged since 4.40.18._

### Changed

- `references/gotchas.md` says what to do when a source already has burned-in subtitles before a reframe and new captions (#902). They survive the reframe, no check sees them, and the same line ends up shown twice. Look at a frame first, then crop the band away or cover a known box with `redact.py`, then caption.
- Say what to do when a source already has burned-in subtitles before a reframe (#902) (#904)

## 4.40.18

_Automated release: version and notes generated from pull requests merged since 4.40.17._

### Fixed

- XMEML overlay tracks use the rendered frame window and keep video layers on their original clock (#880).

### Added

- `render.py --export-timeline edit.xml` exports `image`, `logo` and `video` entries from `overlays[]` onto upper XMEML video tracks with timing, `position`, `scale` and `opacity`, leaving `text` overlays and unexported overlay options (`chromakey`, `fade`, or unmappable geometry) in `timeline.not_exported` while keeping FCPXML, EDL and OTIO unchanged (#849).
- feat(render): export image, logo and video overlays to XMEML tracks (#849) (#880)

## 4.40.17

_Automated release: version and notes generated from pull requests merged since 4.40.16._

### Fixed

- README.md and README.ja.md say plainly in Requirements, and at the top of the GPU entry, that ffmpeg-skill ships no language model and needs no GPU or VRAM: FFmpeg runs on the CPU by default, `--hw` is the opt-in, and the calling agent may be a cloud service or a local model (#897).
- docs: clarify CPU-only requirements and per-codec hardware fallback (#901)
- chore(deps): bump actions/setup-node from 7.1.0 to 7.2.0 (#888)

## 4.40.16

_Automated release: version and notes generated from pull requests merged since 4.40.15._

### Fixed

- `color.py --lut-strength` without `--lut` is refused instead of ignored. The check that finds an option one mode reads and another drops now tries a value inside each option's stated range, so it sees options like this one.
- Refuse color --lut-strength without --lut, and try ranged options inside their range (#886)

## 4.40.15

_Automated release: version and notes generated from pull requests merged since 4.40.14._

### Fixed

- A refusal names an option the way the caller typed it. `freeze.py --duration 0` used to say `--hold must be > 0`. `cropdetect.py`/`verify.py --duration` said `--seconds`, `straighten.py --angle` said `--degrees`, and `loop.py --count` said `--times`. The same holds for every option with two spellings, in every error message and hint.
- Name an option in a refusal the way the caller typed it (#884)

## 4.40.14

_Automated release: version and notes generated from pull requests merged since 4.40.13._

### Fixed

- A language code that is not one is refused wherever it is read. Before, it was checked only as a mux track's tag. `caption.py --language X` outside `--mode mux` and `graphics.py --lang 'XYZ!'` were taken, and silently meant "no hint" to the font pick and the line breaker. The locale form `ja_JP` stays accepted as a hint.
- Refuse a language code that is not one wherever it is read (#885)

## 4.40.13

_Automated release: version and notes generated from pull requests merged since 4.40.12._

### Fixed

- `--fps 0` (or below) is refused by every tool that takes it, through the one shared range step (`kind: input`). `caption.py` used to read 0 as "not given". `caption.py --auto-seconds 0` and `fit.py --max-speed 0` are refused up front instead of failing later at a cue or a speed factor.
- Refuse --fps 0 and a 0 that means nothing, in the shared range step (#883)

## 4.40.12

_Automated release: version and notes generated from pull requests merged since 4.40.11._

### Fixed

- `caption.py` draws Thai, Lao, Khmer, Myanmar and Indic cues through the generated ASS with
  `shaping=complex`: the `subtitles=` filter shapes simply and silently dropped Thai tone marks
  above upper vowels (`ที่` came out `ที`) (#877).
- fix(caption): burn Thai and other complex scripts with shaping=complex (#882)

## 4.40.11

_Automated release: version and notes generated from pull requests merged since 4.40.10._

### Fixed

- `_common/timeline.py` now refuses negative `transition.duration` values (which previously emitted inverted transition/source ranges across XMEML, FCPXML, EDL, and OTIO) and rejects non-positive `frame.fps`, `frame.width`, and `frame.height` (`0`, `0.5`, etc.) instead of falling back via truthiness checks.
- Both `_common/timeline.py` and `render.py` now validate `clips[i].speed` with `is not None` so empty-string `speed: ""` is refused while preserving `speed: 0` / `0.0` as "no speed change" per `docs/design-decisions.md`.
- ci: publish to npm with trusted publishing instead of NPM_TOKEN (#878)

## 4.40.10

_Automated release: version and notes generated from pull requests merged since 4.40.9._

### Fixed

- `sync.py` and `multicam.py` now compute the full overlap range in `refine()` when correlating unequal-length clips, instead of truncating both envelopes to `min(len(ref_e), len(oth_e))`.
- fix(sync): use full overlap range in refine() for unequal-length clips (#875)

## 4.40.9

_Automated release: version and notes generated from pull requests merged since 4.40.8._

### Added

- Pin the cached Android screen recording and check its decoded frame intervals in an optional offline release check. (#851)
- test: check a cached Android recording with variable frame intervals (#874)

## 4.40.8

_Automated release: version and notes generated from pull requests merged since 4.40.7._

### Fixed

- An option the call does not read is refused instead of dropped (#873): `fit.py --crop-x` without `--fit crop` or `--zoom`, `graphics.py --subtitle` on a template with no subtitle, `caption.py --karaoke-style` without `--karaoke`, `cut.py --snap-tolerance` without `--snap beats`, `metadata.py --scene-threshold` without `--auto-chapters`, and the other options of 16 tools that only one mode reads, each named with what makes a call read it. `silence.py --transcribe` beside `--words` and `redact.py --rect` beside `--x/--y/--width/--height` (or not four numbers) are refused for the same reason: one of the two was dropped.
- Refuse an option the call does not read, in one shared step (16 tools) (#873)

## 4.40.7

_Automated release: version and notes generated from pull requests merged since 4.40.6._

### Fixed

- A side file a tool writes itself (`scenes.py`/`multicam.py`/`silence.py --edl`, `multicam.py`/`render.py --write-project`, `metadata.py --chapters-out`/`--description-out`, `caption.py --write-srt`/`--write-ass` and its shifted ASS, `render.py --export-timeline`/`--pack`/`--init`, `verify.py --report`, `report.py`'s output) is checked again under its output lock before it is written, as an output is: a file another process created or edited at that path during the run is refused (`kind: input`, `reason: output_exists`) unless `--overwrite`, and left as it was. An existing side file is written in place, keeping its inode, permissions and links (a write that fails part way can leave it cut short); a new one is written beside it and put in place whole (#696; first done by pinewhite in #743).
- fix: a side file a tool writes itself is rechecked and written like an output (#872)
- chore(deps): bump sigstore/cosign-installer from 4.1.3 to 4.1.4 (#871)
- chore(deps): bump softprops/action-gh-release from 3.0.4 to 3.0.5 (#870)

## 4.40.6

_Automated release: version and notes generated from pull requests merged since 4.40.5._

### Added

- `render.py project.json --export-timeline edit.xml` writes Final Cut Pro 7 XML (XMEML) for Premiere Pro and DaVinci Resolve (#849).
- feat(render): --export-timeline edit.xml writes Final Cut Pro 7 XML (XMEML) for Premiere Pro (#849) (#865)

## 4.40.5

_Automated release: version and notes generated from pull requests merged since 4.40.4._

### Fixed

- A time written as `mm:ss`, `hh:mm:ss` or `hh:mm:ss:ff` is refused, `kind: input`, when a field is not a plain number or its minutes or seconds are 60 or more. Before, `--start 1:-30` cut from 30 s, `1:90` was read as 150 s and `0:1e1` as 10 s. In a `caption.py --text` cue file such a time stops the run instead of the line being auto-timed. A time in seconds and the hours (or the minutes of `mm:ss`) are read as before, and an `.srt` file's own times are read as FFmpeg reads them (#846, by divya0795).
- fix: a composite time's fields are plain numbers, and minutes and seconds stay under 60 (#866)

## 4.40.4

_Automated release: version and notes generated from pull requests merged since 4.40.3._

- ci: run CodeQL on a PR only when shipped code changes (#869)

## 4.40.3

_Automated release: version and notes generated from pull requests merged since 4.40.2._

### Fixed

- `--fps` takes a rational such as `30000/1001` as well as a number, in every tool that has the option, and the rate is written exactly. Before, `--fps 29.97002997` was written as `29.97`, which reads back as `2997/100`: a `background.py` canvas, or a clip conformed by `fit`, `grid`, `insert` or any tool's constant-rate output, was off an NTSC programme's time grid (#840; first reported and fixed for `background.py` by dgtlchika in #843).
- fix: --fps takes a rational and every tool writes the rate exactly (#867)

## 4.40.2

_Automated release: version and notes generated from pull requests merged since 4.40.1._

### Fixed

- `audio.py`: `--track-name` / `--track-lang` without `--track` now label the input's own sound (track 0) through the track write path, instead of being refused as a switch that is off; a one-track delivery can carry its name and language without a dummy `--track`. Refusals that remain beside the labels alone (a flag that rebuilds the sound, a container that holds one stream) name the label flags rather than `--track` (#807).

### Changed

- Track provider upload-guidance sources and review dates per destination and field in repository metadata. The maintainer report flags stale or unknown evidence without changing media checks or delivery presets.
- Report documentation bytes separately for maintained guides, translations, generated copies, and history. The English and Japanese READMEs keep their quick starts and link to the full execution and MCP diagrams.
- audio.py: --track-name / --track-lang without --track label the input's own sound (#829)
- docs: pilot documentation size reporting (#859)
- docs: track source and review date for upload guidance (#864)

## 4.40.1

_Automated release: version and notes generated from pull requests merged since 4.40.0._

### Added

- `setup --preview` lists detected skill destinations and the FFmpeg install action without installing anything or running doctor (#854).
- feat(installer): preview setup without installing (#863)

## 4.40.0

_Automated release: version and notes generated from pull requests merged since 4.39.3._

### Added

- `audio.py --music-start` and `--effects-start` take 0..100000 seconds and place a bed on the output timeline; a non-zero start is sample-aligned when the mix rate is known (#816).
- feat: audio.py --music-start / --effects-start place a bed at a sample-accurate time (#816) (#823)

## 4.39.3

_Automated release: version and notes generated from pull requests merged since 4.39.2._

### Fixed

- Soft-subtitle muxing ignores the brand karaoke default, while explicit `--karaoke` still requires burn mode. (#848)
- fix(caption): ignore brand karaoke defaults when muxing (#858)

## 4.39.2

_Automated release: version and notes generated from pull requests merged since 4.39.1._

### Fixed

- `join.py` accepts `--duration` with `--transition none` again: `0` agrees with no transition, and a non-zero value is ignored with a note in the result naming it (negative and non-finite values are still refused), instead of the refusal 4.26.0 added. Callers that always pass both flags (an explicit "no transition" form) work again; a `--duration` with no `--transition` at all is still refused, as #681 decided (#812).
- fix: join.py accepts --duration with --transition none again, ignored with a note (#812) (#826)

## 4.39.1

_Automated release: version and notes generated from pull requests merged since 4.39.0._

### Fixed

- Correct stale tool counts in the Codex plugin description and current roadmap guidance (#850).
- The real-device corpus harness reports which selected samples are missing and fails when an expectation run measures no files or cannot probe a cached file (#851).
- The placement check that `caption.py`, `overlay.py` and `graphics.py` run after a burn read each sampled render 256 times instead of once; a 4-cue 1080x1920 caption burn took ~41 s, ~37 s of it here (#861, reported by tj537). The measured box is unchanged.
- fix(placement): read each render once for its background, not 256 times (#862)
- test: fail empty or unreadable real-device corpus expectation runs (#857)
- docs: keep host and roadmap tool counts aligned with the contract (#856)

## 4.39.0

_Automated release: version and notes generated from pull requests merged since 4.38.2._

### Added

- `export.py --preset png-sequence` (#841): every frame of an alpha source as numbered RGBA PNGs (16 bits a channel for a source deeper than 8) in a new folder, with `manifest.json` (frame count, rate, start timecode, sha256 per file). The frame count and each frame's alpha are checked against the source's; `--alpha-mode straight|premultiplied` as for the other alpha presets. A folder path with a `%` is refused (ffmpeg would read it as part of the frame-number pattern).
- feat(export): --preset png-sequence writes an alpha source as numbered RGBA PNGs and a manifest (#847)

## 4.38.2

_Automated release: version and notes generated from pull requests merged since 4.38.1._

### Fixed

- The true-peak limiter (`audio.py --limit-mode true-peak`) and `loudness.py` keep the 20 kHz third octave (#842): their 4x round trips, `audio.py --sample-rate` and the drift correction of `sync.py` and `multicam.py` resample with a longer filter (`filter_size=128:cutoff=0.995`) instead of swresample's default, which took 0.4 to 0.6 dB off it.
- A true-peak limiter driven hard holds its ceiling (#842): when the written true peak is over `--limit-ceiling`, the run is repeated with the 4x limit lowered by the excess (up to three runs), and a file still over then fails with `kind: verification` instead of reporting `completed`.
- fix(audio): rate changes keep the 20 kHz band, and a hard-driven true-peak limiter holds its ceiling (#844)

## 4.38.1

_Automated release: version and notes generated from pull requests merged since 4.38.0._

### Fixed

- `check.py --content`'s `black`, `frozen` and `silence` rows say where: up to five spans on the file's clock (`38% black: 0.00-1.50s, 3.00-3.80s`), as the `dropouts` and `flashes` rows already did, so the fix's `look.py --at` has a time to go to.
- fix(check): --content's black, frozen and silence rows say where (#845)

## 4.38.0

_Automated release: version and notes generated from pull requests merged since 4.37.3._

### Changed

- Python 3.10 is deprecated (#838): it keeps working through 4.x, `contract --json`'s `deprecated` lists it with `removed_in: 5.0.0`, and `doctor` and the `npx` installer print one warning line naming Python 3.11+.
- feat(doctor): Python 3.10 is deprecated for 5.0 (#839)

## 4.37.3

_Automated release: version and notes generated from pull requests merged since 4.37.2._

### Fixed

- Selecting channel 0 with a gain envelope no longer reports a false level mismatch against the full input mix.
- fix(audio): skip the whole-track gain check when channel zero is selected (#832)

## 4.37.2

_Automated release: version and notes generated from pull requests merged since 4.37.1._

### Fixed

- A first-try round on the options of 4.32.0 to 4.37.0 (12 requests an agent wrote blind from each tool's one line): `loudness.py`'s line now says it can only measure (loudness, the level per octave band, the stereo width) and `audio.py`'s says EQ, pan and level automation, so an agent asked for the level per band or the stereo width reaches for `loudness.py` and not `probe.py`. `loudness.py --duration 30` is answered with `--end` (a window end), `fit.py --track FILE` with `--crop-path` and `audio.py --level-automation` with `--gain-point`, where the answers named a tool that takes `--duration`, an audio track's `--audio-stream`, and nothing. Help strings only: no option was added, renamed or accepted under a new name.
- fix(help): the words a first-try round showed an agent reaches for (4.32.0 to 4.37.0 options) (#833)

## 4.37.1

_Automated release: version and notes generated from pull requests merged since 4.37.0._

### Fixed

- `loudness.py --measure-only --bands` with an `--end` past the end of the sound measured nothing (`--end 100000`: every band null) or failed in ffmpeg (`--end 1000000000`), because the measuring blocks were sized from the requested end. The window now ends with the sound, as `--end 1000` already did, and a `--start` at or after the end says so in `notes` instead of "the window is shorter than one block" (#805).
- fix(loudness): a --bands window that reaches past the sound ends with it (#831)

## 4.37.0

_Automated release: version and notes generated from pull requests merged since 4.36.0._

### Added

- `audio.py --gain-envelope FILE` / `--gain-point T=DB` ride the level over time, per sample: a list of (time, dB) points with `linear_db`, `linear_amplitude` or `step` between them (`--gain-interpolation`), applied to the main track or, with `--gain-envelope-target music|effects`, to a bed before it is mixed. Refusals before ffmpeg runs (`gain_envelope_invalid`, `_order`, `_range`, `_past_end`, `_conflict`); the result's `gain_envelope` and, where the envelope alone changes the level, a `gain_envelope` step measured in windows (#808).
- feat(audio): --gain-envelope and --gain-point apply a time-varying gain per sample (#825)

Closes: #808

## 4.36.0

_Automated release: version and notes generated from pull requests merged since 4.35.0._

### Added

- `audio.py --eq BAND`, `--eq-file FILE` and `--eq-max-gain DB`: a typed parametric EQ (peak, low and high shelf, high-pass and low-pass bands, each with a frequency, a gain of -24..+24 dB and a Q), or a curve on the octave or third-octave grid. Everything is range-checked before ffmpeg runs and a band over `--eq-max-gain` is refused, never clamped. The filters are IIR biquads, so the sound is not delayed and the length is kept. The result lists the bands applied (`eq`, `eq_curve`), and a boost that clips the written file fails the new `eq_peak` verification step (#804).
- feat(audio): --eq, --eq-file and --eq-max-gain apply a typed parametric EQ (#827)

Closes: #804

## 4.35.0

_Automated release: version and notes generated from pull requests merged since 4.34.0._

### Added

- `audio.py --pan P` places a mono track in the stereo field or balances a stereo one (-1 full left, 0 centre, +1 full right) under `--pan-law` (-3 constant power by default, -4.5, -6, 0), and `--music-pan` / `--effects-pan` do the same to a bed before it is mixed. A stereo source is balanced, not summed: no left-to-right bleed, and `--pan 0` is a null. The result gains `pan` (position, law, mode, gains_db per source); a position outside -1..1, a layout flag beside a pan, or more than two channels without `--downmix` is refused (`pan_range`, `pan_conflict`, `pan_channels`) (#809).
- feat(audio): --pan, --pan-law, --music-pan and --effects-pan place a mono source and balance a stereo one (#824)

Closes: #809

## 4.34.0

_Automated release: version and notes generated from pull requests merged since 4.33.0._

### Added

- `fit.py --crop-path FILE` moves the `--fit crop` window over time (#803): a `detection-skill/reframe@1` document or `{"width", "height", "points": [{"t", "x", "y"}]}`, with `--crop-path-interp step|linear` between points. Two points at one time, or a new shot, are a cut. The window is scaled to the output size; a path shorter than the clip holds its first and last points and says so. The result's `crop_path` reports it; a path that is not followed (odd or outside-the-frame window, a size that is not `--aspect`, times going back, an empty path) is refused before ffmpeg runs. `--crop-x/-y`, `--rect`, `--zoom`, `--duration`, `--rotate` and `--flip` are refused beside it.
- feat(fit): --crop-path moves the crop window over time (#821)

Closes: #803

## 4.33.0

_Automated release: version and notes generated from pull requests merged since 4.32.0._

### Added

- `loudness.py --measure-only --bands octave|third_octave [--per-channel] [--stereo-width] [--start T --end T]` measures the average level per fixed frequency band (unweighted dBFS, ISO 266 centres, the edges used are in the result) and the L/R correlation and side-to-mid ratio, as `bands` and `stereo_width` beside the unchanged `measured`. One decode, an 8th-order Butterworth band-pass per band, a gate (-70 dBFS, then 20 dB under the rest) so silence does not pull the average down; a level that could not be measured is `null` with a note (#805).
- feat(loudness): band levels, stereo width and per-channel levels in --measure-only (#822)

Closes: #805

## 4.32.0

_Automated release: version and notes generated from pull requests merged since 4.31.0._

### Added

- `audio.py --limit --limit-mode true-peak` holds `--limit-ceiling` as a true peak in dBTP: the limiter runs at 4x the sample rate and returns to the original rate, with no delay and the same length. The result gains `limiter` and a `true_peak` verification step that measures the written audio. `--limit-mode sample` (the default) is the limiter as it was, byte for byte (#806).

### Changed

- The defect ledger's `test` class no longer lists #786 as pending. #685's form and the evals matcher's form have their guards; #659's form (a test that asserts an outcome without the condition it rests on) is a judgement, so it is a sentence under question 12 of the code review's list instead.
- feat: audio.py --limit-mode true-peak holds the ceiling between the samples (#806) (#820)
- docs: the test class's last form is a review question, and #786 is closed (#819)

Closes: #786, #806

## 4.31.0

_Automated release: version and notes generated from pull requests merged since 4.30.0._

### Added

- `--hw` encodes SDR H.264/HEVC on NVIDIA NVENC off macOS when `ffmpeg -encoders` lists `h264_nvenc`/`hevc_nvenc`, as it uses VideoToolbox on Apple Silicon (#694, from Har150n's patch and measurement). No new flag: `--hw` means VideoToolbox on macOS and NVENC elsewhere. An encoder the build lacks, an HDR source, ProRes and AV1 stay on the CPU with a note in `hw.notes`; a job the driver or GPU refuses is re-encoded on the CPU and reported in `hw.fallback`; an NVENC encode adds a `notes` line that it is not the CRF encode. `doctor`'s `hw.platform_ok` is true off macOS when the build lists an NVENC encoder.
- feat: --hw uses NVIDIA NVENC off macOS (#694) (#810)

Closes: #694

## 4.30.0

_Automated release: version and notes generated from pull requests merged since 4.29.1._

### Fixed

- **`silence.py` suggests a `--threshold` that finds the pauses, not one that removes the speech
  (#684).** When nothing sat below the threshold, the hint named the track's mean level + 6 dB; on a
  talk whose room sits above -35 dBFS that is above the speech (`--threshold -9` removed 18.8 s of a
  20 s talk). It names the peak of the quietest `--min-silence` stretch and the threshold 3 dB above
  it now, which on the same talk removes the four pauses and keeps the talk, and the `hint` is the
  third key of the result, after `status` and `wrote`. SKILL.md's "cut out the pauses" row says to
  run again with that threshold.

### Added

- **A with/without-skill benchmark in the repository, and its page (#677).** `python3 benchmarks/run.py
  MODEL --arm skill|raw --runs 3` gives 24 ordinary requests to a model through any OpenAI-compatible
  endpoint named in `BENCH_API_URL` / `BENCH_API_KEY` (never committed), with one `bash` tool and a
  limit of 20 calls, grades every output by measuring the file, and writes one results file under
  `benchmarks/results/`. `--dry-run` lists the tasks and the requests with no endpoint. The page,
  [docs/benchmark.md](https://github.com/kajisho5/ffmpeg-skill/blob/bd7d720e2ff84d33c46bb2af58151c457adafa9e/docs/benchmark.md) and the Pages site, is generated from those files and shows
  the latest result per model and arm with date, release, correct count, calls per request and cost.
  It carries the figures published on 2026-11-21 (#633, #670, #675, #677, #684), each with its
  source; a figure the source did not state reads "not measured". The `benchmark` workflow runs it
  by hand after a release and needs two secrets the maintainer adds; CI does not call a model.
  `benchmarks/calls.py` counts where each task's calls go from the transcripts (#684).
- feat: a with/without-skill benchmark with its page, and silence.py's hint names the threshold that finds the pauses (#677, #684) (#770)

## 4.29.1

_Automated release: version and notes generated from pull requests merged since 4.29.0._

### Fixed

- A SIGTERM or Ctrl-C that reached a tool while it was making or removing an output lock left the
  lock beside the output (`.NAME.ffskill-lock`): a `verify.py` step stopped by its `--timeout`
  could leave it in `--out`, which made a macOS CI run fail once. A signal that arrives then, or
  between a child's start and the moment the tool starts tracking it, is now handled once that
  step ends, so the lock is removed and the child (ffmpeg, a sibling script under `run_tool()`,
  a `verify.py` step, a `batch.py` step) is stopped with its partial output instead of running on
  (#465).

### Changed

- CI runs in two stages: the macOS and Windows test jobs start only after the Linux jobs pass on a pull request, so a change that breaks a test costs Linux minutes only; on `main` every job still runs (#680).
- `tests/run_parallel.py --first ITEM[,ITEM]` starts the test modules of the changed files first (a test module, a file, or `git:REV`); the map from each tool to its test modules is read from the tests. CI passes `git:HEAD^1` (#680).
- The "ffmpeg next" workflow runs the probe and the whole suite every week on the newest FFmpeg on the Windows feed, and opens or comments on one issue with the version and the failing tests' names when it fails (#680).
- A test command killed at the harness limit has its ffmpeg killed first, so the failure message carries the tool's own report with ffmpeg's stderr tail; on Windows the whole tree is ended before the pipes are read (#680).
- fix: a step stopped for its time limit removes its own output lock (#465) (#811)
- ci: macOS and Windows after a green Linux stage, the changed area first, a weekly run on the next FFmpeg (#680) (#772)

## 4.29.0

_Automated release: version and notes generated from pull requests merged since 4.28.1._

### Fixed

- A usage error's `try:` line is printed only when the tool's own parser takes the corrected command: 10 of the taught first-try mistakes were answered with a command that failed its own usage check (`caption.py --soft` given as `--mode`, `--size 1920x1080` as `--width`, `color.py --grade` as `--source-alpha-mode`), and `color.py --correct --brightness 0.1` with `--peak 0.1`, which ran (#676).

### Added

- `speedramp.py --speed FACTOR [--start TIME] [--end TIME]`: one span at that speed and the rest at 1x, the same command as the three `--segment` pieces it stands for (#676). A `--speed` that is not one factor is refused with the `--segment` form.
- `color.py` and `batch.py` answer more first-try names: `--grade` (`--correct`), `--brightness` (`--exposure`, `--gamma`), `batch.py --config` (`--recipe`), `--parallel`/`--workers` (`--jobs`), `--no-cache` (`--force`); recorded in `docs/stumbles.jsonl` (#676).
- `--platform reels`, `tiktok` and `shorts` keep text clear of the UI a phone draws today: Reels' safe zone is 13 % at the top, 22 % at the bottom and 17 % on the right (was 8/20/12 %), so a title or logo no longer sits under the status bar, the Reels header or the like/comment column. TikTok's top and right edges and Shorts' top, bottom and right edges were raised the same way.

### Added

- `tests/caption_delivery.py`: caption delivery checked on a phone capture you supply (an argument or `$FFMPEG_SKILL_PHONE_CAPTURE`, only read) and on a 30000/1001 CFR control it generates: accurate cut, caption mux and copy export, each cue's delivered start within one frame of the request, the sample rate at every step, the CFR grid and the delivery's lengths, as a JSON and a Markdown report. The control's report is in `docs/caption-delivery/`; no phone footage is committed or downloaded (#729).

### Changed

- The social card (`brand/og.png`, `site/brand/og.png`) is drawn by `brand/og.py` with the tool count read from the contract and records the line it shows; a test fails when that line, or README's alt text for the card, is not the contract's count, so a change of the count redraws the card.
- fix: the vertical apps' safe zones clear the status bar, header and icon column a phone draws (#802)
- feat: speedramp --speed/--start/--end, try: lines the tool's parser takes, a caption delivery harness (#676, #729) (#775)

## 4.28.1

_Automated release: version and notes generated from pull requests merged since 4.28.0._

### Fixed

- A frame grab or a seek into an MPEG-TS (`.ts`, `.m2ts`, `.mts`) or MPEG-PS (`.mpg`) file starts
  far enough before its time to decode from a keyframe: `look.py --at`, `--compare` and the contact
  sheet no longer fail with "not written" or show the next keyframe's picture, `cut.py --accurate`
  no longer loses the picture or starts on another frame, and the review page's stills and
  `cropdetect.py`'s readings are no longer missing (#696).
- `fit.py --duration --method trim --from-center` with `--fade-in` or `--fade-out` draws the fades
  on the frames it delivers: they ran inside the margin its seek drops, so the fade-in was lost and
  the fade-out darkened the middle and left the rest black (#696).
- `cropdetect.py` on an MPEG-TS file no longer reads the bars of the stretch before a window (#696).
- `overlay.py --image --codec prores` on an 8-bit source leaves the main picture as it was: the
  still is made YUV in the source's matrix instead of the whole picture going through RGB (#696).
- `look.py --at T` shows the frame `cut.py --start T` starts on, on an MPEG-TS or MPEG-PS file whose
  sound starts before its picture: a time read on the picture alone counted from the picture's
  first frame, not the file's start. The same held for `look.py --compare` and the contact sheet,
  the review page's stills, the times `scenes.py` gives its cuts (and `metadata.py --auto-chapters
  --from scenes`), and the windows of `cropdetect.py`, fit's crop check and `scenes.py --shots`.
  `check.py --levels` gives its worst frame's time from the file's start on every container; a
  picture that starts late was counted from its own first frame (#766).
- fix: a picture read alone counts its time from the file's start, so look --at and cut --start pick the same frame (#766) (#813)

Closes: #766

## 4.28.0

_Automated release: version and notes generated from pull requests merged since 4.27.0._

### Added

- A local, opt-in record of how the tools are used (#689). Off by default: `FFMPEG_SKILL_USAGE_LOG=1`
  (or an absolute file path) makes every tool run append one JSON line to
  `~/.local/state/ffmpeg-skill/usage.jsonl` (`$XDG_STATE_HOME`; `%LOCALAPPDATA%` on Windows) holding
  exactly the tool, the skill version, `completed` or `failed`, the failure's `error.kind` and
  `error.reason`, the names of the options given, the seconds the run took and the FFmpeg major
  version. Never an option's value, a path, a file name or text; nothing leaves the machine.
  `_contract.py doctor --usage` prints the counts as JSON. A log path that is not absolute, is outside
  `FFMPEG_SKILL_ROOTS`, is one of the run's files or cannot be written is a warning on stderr, never a
  failed run. PRIVACY.md says what is written, where, and how to delete it.

### Changed

- **A new design decision is a file in `docs/design-decisions.d/`**, one per decision, so two open
  PRs no longer conflict at the end of `docs/design-decisions.md` and in its contents list. The
  file keeps its sections and points to the directory; the site builds the directory's page from
  the files. `.github/scripts/move_decisions.py` converts a branch that appended a section.
- feat: a local, opt-in record of how the tools are used (#689) (#781)
- docs: one file per design decision in docs/design-decisions.d/ (#814)

Closes: #689

## 4.27.0

_Automated release: version and notes generated from pull requests merged since 4.26.5._

### Added

- `scenes.py --find "TEXT" --words words.json [--nth N]` says when a word or phrase is said, from the words file `cut.py --words` reads: `find.matches` holds each time's `text`, `start`, `end` (the words' own times), `confidence` and `words` (the indices `cut.py --word-segments` takes). Case, punctuation and full/half width are set aside; not said is `completed` with no match and a note; a word without timing refuses the file (#692).
- feat: scenes.py --find says when a word or phrase is said (#692) (#782)

Closes: #692

## 4.26.5

_Automated release: version and notes generated from pull requests merged since 4.26.4._

### Fixed

- A frame grab or a seek into an MPEG-TS (`.ts`, `.m2ts`, `.mts`) or MPEG-PS (`.mpg`) file starts
  far enough before its time to decode from a keyframe: `look.py --at`, `--compare` and the contact
  sheet no longer fail with "not written" or show the next keyframe's picture, `cut.py --accurate`
  no longer loses the picture or starts on another frame, and the review page's stills and
  `cropdetect.py`'s readings are no longer missing (#696).
- `fit.py --duration --method trim --from-center` with `--fade-in` or `--fade-out` draws the fades
  on the frames it delivers: they ran inside the margin its seek drops, so the fade-in was lost and
  the fade-out darkened the middle and left the rest black (#696).
- `cropdetect.py` on an MPEG-TS file no longer reads the bars of the stretch before a window (#696).
- `overlay.py --image --codec prores` on an 8-bit source leaves the main picture as it was: the
  still is made YUV in the source's matrix instead of the whole picture going through RGB (#696).
- fix: a seek into MPEG-TS or MPEG-PS decodes from a keyframe, and a still on the ProRes line leaves the main picture alone (#696) (#778)

## 4.26.4

_Automated release: version and notes generated from pull requests merged since 4.26.3._

### Fixed

- An `.avi`, `.wmv` or `.asf` output of an H.264/HEVC encode, or of a stream copy of B-frame video
  from another container, is refused before ffmpeg runs (`kind: input`, reason
  `output_container_codecs`), dry runs included (#754). These containers store no presentation time
  for B-frames, so a reader that seeks, `ffmpeg -ss 0` included, could decode no picture from the
  file: `cut`, `cut --accurate`, `export`, `loop` and `loudness` completed with `verified: false`,
  and the other tools said `verified: true` for the same video. Name a `.mp4`, `.mov` or `.mkv` output.
  An `.mpg`/`.mpeg` output of an AAC encode is refused the same way: MPEG-PS takes no AAC, and every
  re-encoding tool failed in the muxer after the encode started.
  The `.mxf` refusal's reason now says what a read-back shows: MXF stores B-frame H.264 without its
  reorder, so a read-back loses a frame (it said the muxer rejected the dts).
- An `.flv` output of an H.264/HEVC encode, or of a stream copy of B-frame video from another
  container, is refused before ffmpeg runs (`kind: input`, reason `output_container_codecs`), dry
  runs included (#762). With B-frames a seek to the file's start fails, so `ffmpeg -ss 0` decoded no
  picture from it, while 23 of the 26 single-input tools said `verified: true`. Name a `.mp4`,
  `.mov` or `.mkv` output; a copy of an FLV into FLV is still written.
- A NUT, FLV or MPEG-TS (`.ts`, `.m2ts`, `.mts`) stream's length is read from where its last
  packets end (#762). NUT and FLV state none, so `loudness.py` said "the output reports no
  duration" for a good NUT and `loop.py` read 6.061 s for 6.0. MPEG-TS states the sound's from a
  timestamp several AAC frames before its end, so a stream copy `cut.py` into `.ts` read 1.259 s of
  sound for 1.536 s and said `verified: false`.
- fix: refuse FLV outputs of B-frame video and read NUT, FLV and MPEG-TS lengths from packets (#762) (#774)

## 4.26.3

_Automated release: version and notes generated from pull requests merged since 4.26.2._

### Fixed

- An `.avi`, `.wmv` or `.asf` output of an H.264/HEVC encode, or of a stream copy of B-frame video
  from another container, is refused before ffmpeg runs (`kind: input`, reason
  `output_container_codecs`), dry runs included (#754). These containers store no presentation time
  for B-frames, so a reader that seeks, `ffmpeg -ss 0` included, could decode no picture from the
  file: `cut`, `cut --accurate`, `export`, `loop` and `loudness` completed with `verified: false`,
  and the other tools said `verified: true` for the same video. Name a `.mp4`, `.mov` or `.mkv` output.
  An `.mpg`/`.mpeg` output of an AAC encode is refused the same way: MPEG-PS takes no AAC, and every
  re-encoding tool failed in the muxer after the encode started.
  The `.mxf` refusal's reason now says what a read-back shows: MXF stores B-frame H.264 without its
  reorder, so a read-back loses a frame (it said the muxer rejected the dts).
- fix: refuse AVI/ASF outputs of B-frame video and correct the MXF reason (#754) (#771)

## 4.26.2

_Automated release: version and notes generated from pull requests merged since 4.26.1._

### Fixed

- **Windows CI installs FFmpeg 9.1.0 in place of 9.0.2, and three tests no longer rest on what a build does not promise (#659).** The time-outs on 9.1 were the AAC coder fixed in #660. `multicam --switch energy`'s test used two cameras that shared no sound, so the alignment put one 6 s late and the late picks were a tie that the encoder decided; its cameras now hear one scene. The loudness sync test's beeps measured a range of 0.1 LU, beside loudnorm's rule that a range of 0 is always dynamic; two of its beeps are now 6 dB down. `waveform.py`'s whole-argv test now expects the AAC coder the runner names from 9.1 on. The loop test allows half a frame when 9.1's AAC leaves the fixture 12 ms longer than a whole number of frames, as an MPEG-PS's repeats already do.
- **On FFmpeg 9.1 and later every AAC track is written with `-aac_coder fast` (#659).** 9.1's encoder never returned on some mono sound with `twoloop`, the coder 4.3.0 named, as well as with its new default: `fit.py --method speed` to 0.91x and `speedramp.py` at 2x ran past 900 s. `fast` ended on every case measured. Older builds are unchanged, and a command that names a coder keeps it.
- fix: on FFmpeg 9.1 the AAC coder named is fast; Windows CI on 9.1.0, and tests no longer rest on what a build does not promise (#659) (#779)

## 4.26.1

_Automated release: version and notes generated from pull requests merged since 4.26.0._

### Changed

- SKILL.md keeps only the request rows whose command is not the obvious one (80 rows to 35; 220
  lines to 175, 19.6 KB to 14.8 KB). Every request, with its variants, is in
  `references/requests.md`, which SKILL.md points to and which names every tool; the contract's
  per-tool `examples` take a tool's rows from there when SKILL.md's table does not name it. The
  SKILL.md ceiling is now 180 lines and 16,000 bytes, so the table cannot grow back (#687).
- refactor: SKILL.md keeps only the rows a model needs (#687) (#777)

Closes: #687

## 4.26.0

_Automated release: version and notes generated from pull requests merged since 4.25.0._

### Changed

- **`join.py` joins end to end by default (#681).** The default transition was a 0.5 s `fade`, so
  "join these" wrote a file 0.5 s shorter per boundary than the clips together, with the two clips
  blended across each cut. The default is now `--transition none`: the join is the clips' summed
  length, and `expected_duration` says so. This changes what an existing call without
  `--transition` writes. **To keep the old output, pass `--transition fade`** (with `--duration`
  for another length; 0.5 s is still its default). `--duration` with no transition is now refused
  (`kind: input`, the hint names `--transition fade`): with no `--transition` it was the length of
  the default crossfade, and with `--transition none` it was ignored. `render.py` projects are unchanged: a project's
  `transition` is still a 0.5 s fade unless it says otherwise, and render.py passes it to join.py
  by name.
- feat!: join.py joins without a crossfade by default (#681) (#780)

Closes: #681

## 4.25.0

_Automated release: version and notes generated from pull requests merged since 4.24.0._

### Added

- Six use-case pages on the site, linked from the top of README (#690): a vertical short with
  captions, a podcast episode as an audiogram, cleaning up a phone clip, a cut-down of a long
  recording, one master to several platforms, and a talk from two cameras. Each is one request end
  to end: what you say, the commands the skill runs on the clips in `demos/footage/`, what came back,
  the result (clips and GIFs already in the repository) and what to check.
  `test_use_case_pages_commands_are_accepted_by_the_tools` runs every command on them under
  `--dry-run`, so a renamed flag fails CI.
- `README.ja.md`, a Japanese translation of README, linked both ways and published on the site
  (#690). `test_readme_ja_keeps_the_english_headings_and_commands` keeps its headings, command
  blocks, inline code and tool count in step with README.md; the Development section and the
  agent-eval history rows stay English only.

### Changed

- SKILL.md asks for `--json-brief` on an ordinary edit (`--json` for the probe or the command lines): over eight
  ordinary edits the brief document is 0.29 of `--json`'s bytes. The brief document keeps a verification step
  that did not pass, so `verified: false` carries its reason (#682).
- feat: ordinary edits ask for --json-brief, which keeps a failed verification step (#682) (#784)
- docs: the roadmap lists what #633 leaves open after 4.x (#800)
- docs: use-case pages and a Japanese README (#690) (#773)

Closes: #682

## 4.24.0

_Automated release: version and notes generated from pull requests merged since 4.23.0._

### Changed

- `render.py` encodes a project of one uncut clip whose stages are fit, captions and loudness before a
  platform export (a `--template` render with `--cues`) once instead of once per stage: fit, caption and
  loudness plan their own filters, the captions against the frame fit plans and the loudness on the
  source, and the export reads the source through them. One lossy generation instead of three, and on a
  30 s 1080p reels render 56 % of the time with the machine loaded (31 % in two runs on a quieter machine). The result's `render_path` says `fused` or `staged`
  and `render_path_reason` why a project was staged; `--staged` keeps one file per stage (#357).
- feat: render.py encodes a template render in one pass (#357) (#785)

## 4.23.0

_Automated release: version and notes generated from pull requests merged since 4.22.5._

### Added

- `render.py --preview`: the whole project laid out at its own frame (every stage at the `--fast` preset), then
  made small by `proxy.py` (the short side 540, never enlarged) as `<output>_preview.mp4`; the output itself is
  not written, the check stage is not run, and the result says `preview: true` (#581). It refuses
  `--compare-project`, which checks a full-size delivered render.
- `cut.py --audition DIR [--audition-seconds 2]`: a small clip of each join and `DIR/index.json`, cut from the
  written cut, so a stream copy is heard at the keyframes it joined on; `audition.path` names the cut's mode (#581).
- `render.py` results and dry runs list `clips`: each clip's `speed_factor` and, for a one-clip project, the fit
  stage's `crop` or `placed`; the fit stage's `timing` too (#581).
- `fit.py --fit pad` and `--fit blur` report where the picture lands in the frame as `placed` in dry-run JSON,
  plans and results (#581).
- feat: render.py --preview, cut.py --audition, each clip's decisions and fit's placed (#581) (#783)
- chore(deps): codeql-action 4.39.5 (init, analyze, upload-sarif) and scorecard-action 2.6.0 together (#799)

## 4.22.5

_Automated release: version and notes generated from pull requests merged since 4.22.4._

### Fixed

- `caption.py` ends a cue with the picture: the default `--min-duration` no longer lengthens a short last cue past the input's picture, and a cue whose own end is past it is held there too, so `--mode mux` no longer writes a container longer than its picture (a 3.13 s picture was muxed into 3.8 s) and a burn's adjusted SRT names no time past the last frame. Each held cue is named in a note (#776).
- fix: a cue the minimum duration would carry past the picture ends with the picture (#776) (#798)

## 4.22.4

_Automated release: version and notes generated from pull requests merged since 4.22.3._

### Fixed

- `caption.py` keeps a cue whose text is only full-width or other non-ASCII digits before a timing
  line with no blank line above it; it was taken for the next cue's index and lost from every copy
  the tool wrote (#765). A timing line written in such digits, which FFmpeg's SRT reader cannot
  read, is refused as `kind: input` before any command, dry runs included, with a hint to write
  the times in ASCII digits. A `--color` alpha and a `.cube` LUT written in such digits are
  refused the same way instead of failing inside FFmpeg.
- fix: subtitle and timing readers take ASCII digits only, as FFmpeg does (#765) (#796)

## 4.22.3

_Automated release: version and notes generated from pull requests merged since 4.22.2._

### Changed

- `overlay.py` no longer takes `--emoji-assets`, `--emoji-scale` or `--emoji-max`: they never had an effect there (it draws text with drawtext), were deprecated in 4.20.2, and are removed after one whole minor as the beta rule says. `caption.py` and `graphics.py` keep them (#749). The warning code `deprecated_option`, which only they recorded, leaves `contract --json`'s `diagnostic_codes`.
- fix: overlay.py's three emoji options are removed, as the beta rule set for 4.22 (#749) (#797)

## 4.22.2

_Automated release: version and notes generated from pull requests merged since 4.22.1._

### Fixed

- The installer removes the `ffmpeg-skill.bak-<pid>` an interrupted upgrade left next to the skill, which agents loaded as a second copy (#717, thanks @thejesh23).
- fix: the installer removes an interrupted upgrade's ffmpeg-skill.bak-<pid> (carries #717) (#794)

## 4.22.1

_Automated release: version and notes generated from pull requests merged since 4.22.0._

### Fixed

- A sound-only decode of an MPEG-TS or MPEG-PS counts from the file's start, as the picture does since #766: `decode_pcm_mono` (so `sync.py`, `scenes.py`, `multicam.py`), silencedetect times (`silence.py`'s cut levels, `metadata.py --auto-chapters`), `waveform.py`'s stills, `caption.py`'s karaoke energy split and the WAV an ASR engine transcribes all read the file's clock now (#787).
- `sync.py --replace-audio` counts the second file's sound from the file's start too, and `-copyts` no longer drags the reference's own start into the written picture: a `.ts` reference at 1.467 s kept its picture there beside a sound at 0, and a trimmed head was padded back (#787).
- A sound-only render of an MPEG-TS or MPEG-PS counts from the file's start too: on a `.ts`, `.m2ts` or `.mpg` whose sound starts after its picture, `cut.py`, `loudness.py`, `audio.py` and `silence.py` wrote a `.wav` without the sound's lead (a burst at 1.0 s came out at 0.72 s), and `check.py --content` put each dropout that much early (#787).
- `loop.py` on an MPEG-PS whose sound starts late keeps its first repeat whole: the concat demuxer gives such a file's video no start time, so the sound's lead was cut off the first repeat (15.72 s for 16 s, `verified: false`) (#787).
- fix: a sound-only render of MPEG-TS or MPEG-PS counts from the file's start too (#787) (#793)
- docs: troubleshoot the installed skill copy (carries #719) (#795)

## 4.22.0

_Automated release: version and notes generated from pull requests merged since 4.21.1._

### Added

- `check.py --change-grid 32|64|96` (with `--expect-changed`): the frame in finer tiles, 30 or 20 px
  at 1080p, each grid with its own floor (24, 32, 48), so a change smaller than a 60x60 tile is
  found; the row names the grid (`floor 32 on 64x36 tiles`) and `change_scope.tile` holds it. A
  grid whose tiles would be under 20 px is refused (#442).
- The change floor surveyed across libx264, libx265, libsvtav1, libaom-av1, libvpx-vp9 and ProRes
  at 1080p, 720p and 480p (`tests/change_floor_survey.py`, `docs/design-decisions.md`): the
  default of 24 stays. Hardware encoders were not measured.

### Changed

- `check.py --change-floor` without `--expect-changed` is refused, as `--change-grid` is: neither is
  used without it (before, the floor was taken and ignored) (#442).
- feat: check.py --change-grid and the change floor surveyed across encoders (#442) (#768)

## 4.21.1

_Automated release: version and notes generated from pull requests merged since 4.21.0._

### Fixed

- A sound-only decode of an MPEG-TS or MPEG-PS counts from the file's start, as the picture does since #766: `decode_pcm_mono` (so `sync.py`, `scenes.py`, `multicam.py`), silencedetect times (`silence.py`'s cut levels, `metadata.py --auto-chapters`), `waveform.py`'s stills, `caption.py`'s karaoke energy split and the WAV an ASR engine transcribes all read the file's clock now (#787).
- `sync.py --replace-audio` counts the second file's sound from the file's start too, and `-copyts` no longer drags the reference's own start into the written picture: a `.ts` reference at 1.467 s kept its picture there beside a sound at 0, and a trimmed head was padded back (#787).
- fix: a sound-only decode of an MPEG-TS or MPEG-PS counts from the file's start (#787) (#792)

## 4.21.0

_Automated release: version and notes generated from pull requests merged since 4.20.3._

### Changed

- `crop.py` is folded into `fit.py` (#683): `fit.py --rect W:H:X:Y` cuts an exact pixel box with no scaling (`--rect W:H` is centred) and writes the file `crop.py` writes. `crop.py` stays as an alias (`alias_of: fit` in the contract): every command, its MCP name and its arguments keep working, and it leaves the tool count (now 41), SKILL.md's table and `tools/list`. `crop.py` also takes `--rect W:H:X:Y`, and `--width W --height H` without `--x/--y` (or with `--center`) is a centred box (#676). `cropdetect.py` now hands its rectangle on as `fit.py --rect`.
- feat: fold crop.py into fit.py as fit.py --rect, crop an alias (#683) (#769)

## 4.20.3

_Automated release: version and notes generated from pull requests merged since 4.20.2._

### Fixed

- `render.py --export-timeline` no longer names FCPXML formats like `FFVideoFormat1080p` (a name with no frame rate, which Final Cut Pro 13 warned about on import). Each format states its source's colour space instead: Rec. 2020 PQ or HLG from the transfer, Rec. 709 otherwise (#731).
- fix: FCPXML formats carry no name without a frame rate (#731) (#732)

## 4.20.2

_Automated release: version and notes generated from pull requests merged since 4.20.1._

### Fixed

- `overlay.py` no longer takes `--emoji-assets`, `--emoji-scale` or `--emoji-max` silently: it draws text with drawtext and never read them, so a value given there did nothing and nothing said so. Each now prints one warning and adds `deprecated_option` to the result's `diagnostics.warnings`. A guard test (tests/test_guards.py) reads every tool's parser and fails on an option nothing reads that `deprecated` does not list (#749).
- A usage error's `try:` line is a command the tool accepts. `speedramp.py IN --ramp 3:6:0.5` suggested `--segment 3:6:0.5`, which speedramp refuses (`START-END:FACTOR`): an option whose help only mentions the word, one that only shares a word with the flag, and one spelt like a flag another tool takes (`export.py --alpha-codec png` became `--alpha-mode png`, `pad.py --smart` became `--start` with no value) are named in the hint and no longer printed as the answer. A common other word for a choice is used only when it is a choice (`check.py --platform strong` suggested `ig`, the platform nearest to "high").

### Changed

- deprecated: `overlay.py --emoji-assets`, `--emoji-scale` and `--emoji-max`, which have no effect (`caption.py` and `graphics.py` keep theirs). They are listed in `contract --json` `deprecated` and go in 4.22.0 under the beta rule; remove them from overlay command lines (#749).
- fix: overlay.py's emoji options say they do nothing, and a try: line is a command the tool accepts (#749) (#764)

## 4.20.1

_Automated release: version and notes generated from pull requests merged since 4.20.0._

### Fixed

- A 0 that `export.py --duration`, `--pad-blur`, `caption.py --font-size` and `--emoji-scale` (also in `graphics.py`) cannot take is refused as outside the option's range, instead of being read as the whole clip, radius 1, the default size or scale 1.0 (#749).
- fix: a zero an option cannot take is refused (#749) (#767)

## 4.20.0

_Automated release: version and notes generated from pull requests merged since 4.19.0._

### Added

- `render.py NEW.json --compare-project OLD.json` (#442, phase 4): the expected change comes from
  the difference between the two projects, not from what the agent says it did. A changed caption
  cue, overlay or graphic is its own span, `audio`/`loudness` the whole sound, `brand`/`template`
  the whole picture, `export` both, and a later `in` on the first clip or an earlier `out` on the
  last a removed span; after the render, `check.py --compare` runs against OLD's output with those
  `--expect-changed`/`--expect-audio-changed`/`--expect-removed` values, and a FAIL fails the render.
  The result's `compare_project` holds the derived values, the differences they came from and
  check.py's document. A difference no span states (a clip added or removed, a transition, silence,
  fit, frame, audiogram or snap change) is refused before the first stage
  (`project_diff_not_derivable`).
- feat: render.py --compare-project, the change scope read from two projects (#442) (#763)

## 4.19.0

_Automated release: version and notes generated from pull requests merged since 4.18.0._

### Added

- `FFMPEG_SKILL_ENCODE` holds a project's house encoder settings (`codec=h264,quality=18,preset=medium,hw=0`): a call that leaves out `--codec`, `--quality`, an x264 `--preset` or `--hw`/`--no-hw` takes them (`export.py`'s delivery presets keep their own codec and CRF), and with `locked` a call that gives one with another value, or `--fast` where a preset is pinned, is refused before ffmpeg runs (`kind: input`, `error.reason: encode_policy`), dry runs included. Unset, nothing changes (#576).
- A result whose run encoded video records the settings its last video encode ran with, `encode: {codec, crf, preset, hw, policy}`, beside `encoder` (on `batch.py`'s rows too), and a `--fast` result says `preview: true` (#576).
- feat: house encoder settings in FFMPEG_SKILL_ENCODE, encode and preview in the result (#576) (#761)

## 4.18.0

_Automated release: version and notes generated from pull requests merged since 4.17.0._

### Added

- `silence.py --audition DIR [--audition-seconds 2]` writes a small clip of each join as the cut sounds there
  and `DIR/index.json` (`cut_index`, `source_out`, `source_in`, `output_t`, `clip`, `join_at`, the measured
  `duration`), under `--list` too, so the joins are heard before anything is cut; the result's `audition` (#581).
- `fit.py --fit crop` reports the window it keeps as `crop` (in source pixels and in the scaled frame) in
  dry-run JSON, plans and results (#581).
- feat: silence.py --audition clips of each join, and fit.py's crop window as data (#581) (#760)
- ci: drop the runner's packages.microsoft.com apt source before installing ffmpeg (#758)

## 4.17.0

_Automated release: version and notes generated from pull requests merged since 4.16.1._

### Added

- Every input of every `ffmpeg` and `ffprobe` command a tool runs carries `-protocol_whitelist file`, a second guard behind the URL and playlist refusals: a file a demuxer finds named inside another file is opened as a local file or not at all (#572).
- `FFMPEG_SKILL_ROOTS`: optional directories (`os.pathsep`-separated, absolute) that every input and output must resolve under, symlinks followed, else `kind: input`, `error.reason: path_outside_roots`, dry runs included; the system temp directory stays allowed. Unset, nothing changes. README's MCP example sets it (#572).
- SECURITY.md says what the package installs, what a tool reads, writes and refuses, what uses the network (only third-party speech engines fetching their models, and `npx`/`setup`), and how to run it scoped (#572).

### Changed

- The ffmpeg command lines in a result's `commands` (and in a plan) now carry `-protocol_whitelist file` before each input's own options, because that is what runs (#572).
- feat: a protocol allow-list on every input and FFMPEG_SKILL_ROOTS (#572) (#757)

## 4.16.1

_Automated release: version and notes generated from pull requests merged since 4.16.0._

### Fixed

- `color.py --keep-alpha --source-alpha-mode premultiplied` on a BT.709-tagged ProRes 4444 master reads the graded colour with BT.709, where it used BT.601 and shifted every opaque pixel (#740). Contributed by @pinewhite in #741.
- fix(color): the wide ProRes 4444 merge reads the graded YUV with its matrix (#740) (#756)
- ci: a fix's PR says what was swept in its Siblings section (#755)

## 4.16.0

_Automated release: version and notes generated from pull requests merged since 4.15.0._

### Added

- `fit.py --zoom in|out` makes a timed push-in or pull-out on a video clip: `--zoom-amount` (default 1.3), `--zoom-start` and `--zoom-duration` in output seconds, toward `--crop-x`/`--crop-y` (centre by default), the start zoom before the move and the end zoom held after it. Each frame is scaled and cropped back, so the zoom keeps every frame and its timestamp; the result's `zoom` reports the move and `zoom.check` compares the output's frame count, timestamps, duration and rate with the source's, or says it did not measure them (#647).
- feat: a timed zoom on video (#647) (#753)

## 4.15.0

_Automated release: version and notes generated from pull requests merged since 4.14.0._

### Added

- An FFmpeg outside the majors the test suite runs (6.x-9.x), a git or vendor build, or one whose
  version cannot be read now adds one `ffmpeg_version_untested` warning to every tool's result, and
  `doctor` reports it as `ffmpeg_tested` (#556). Nothing is refused; the run goes on as before.
- feat: say when the FFmpeg on PATH is not one the test suite runs (#556) (#752)

## 4.14.0

_Automated release: version and notes generated from pull requests merged since 4.13.0._

### Added

- `check.py --content` adds a `frame timing` row (#574): every frame's time, read from the packets,
  against the file's median step. A gap WARNs with how many frames are missing and where; a repeated
  time FAILs.
- feat: check.py --content finds dropped and repeated frames (#574) (#751)

## 4.13.0

_Automated release: version and notes generated from pull requests merged since 4.12.0._

### Added

- `check.py --expect-removed START-END` (with `--expect-changed` or `--expect-audio-changed`): a cut
  is checked against the reference with the declared spans taken out (#442, phase 3). Both
  `change_scope` and `audio_change_scope` gain `removed`; spans that do not match the cut FAIL.
- `check.py --expect-audio-changed` compares Matroska files too: they store no length per track,
  and the container's now stands for it (before, the row FAILed as not compared).
- feat: check.py --expect-removed, a cut checked against the reference minus its spans (#442) (#750)

## 4.12.0

_Automated release: version and notes generated from pull requests merged since 4.11.0._

### Added

- `cut.py --words FILE --word-segments 0-4,7-12`: cut on the words of a transcript, by index, joined with `--declick-ms`; `--margin`, `--margin-lead` and `--margin-tail` (no default), the cut on the source's frame grid, and `--onset-search SECONDS`, which moves a start to where the sound measurably rises (`measured: null` and the transcript time when it does not). The result's `word_segments` lists each range's words, transcript times, onset and the times cut (#449). `silence.py` already took `--margin-lead`, `--margin-tail` and the sentence flags.
- feat: word-timed cuts in cut.py (#449) (#748)

## 4.11.0

_Automated release: version and notes generated from pull requests merged since 4.10.0._

### Added

- `check.py --expect-audio-changed SPAN|none` (with `--compare`): the sound's side of `--expect-changed` (#442, phase 2).
  An `audio_change_scope` row and document say which 0.1 s windows of the two decoded tracks differ, graded against the
  declared spans; an untouched AAC re-encode of the same sound at 64 kbps or more is not a change.
- feat: check.py --expect-audio-changed, the sound's side of --expect-changed (#442) (#747)

## 4.10.0

_Automated release: version and notes generated from pull requests merged since 4.9.0._

### Added

- **A stream copy is verified against the span its keyframes allow, and says where it landed** (#620, the owner's decision of 2026-11-26 as a freeze exception).
  `cut.py` reports `snapped_segments` (`[[in, out], ...]`, read against `requested_start`/`requested_end`/`requested_segments`),
  holds the written length to the sum of those spans (the step `copy_span`: one frame plus the source's reorder depth per part,
  instead of `--tolerance`; a miss is `verified: false`), and adds the warning `copy_drift_large` when a copy's in or out
  sits more than 0.25 s from the request, naming `--accurate`. `docs/contract.md` states what a post-export mismatch does, tool by tool.
- feat: a copy cut is verified against its keyframe-snapped span (#620) (#746)

## 4.9.0

_Automated release: version and notes generated from pull requests merged since 4.8.4._

### Added

- **`caption.py`, `overlay.py` and `graphics.py` report where what they drew landed: `placement`** (#547).
  `{measured, x, y, width, height, frame_width, frame_height, touches_edge, samples}`, measured by rendering the run's own
  filter graph over a black and a white frame of the written size; a caption is the union of its cues (sampled at each
  cue's middle), a graphics template the union of four instants of its span. `touches_edge` names the frame edges the
  box reaches, so a caption that runs off the frame says so. A measured box removes `rendered_placement` from
  `unverified` (`legibility` stays); `render.py` keeps it.
- feat: caption, overlay and graphics report the measured box of what they drew (#547) (#745)

## 4.8.4

_Automated release: version and notes generated from pull requests merged since 4.8.3._

### Fixed

- An `.mxf` output of a re-encode (`cut.py --accurate`/`--smart`, fit, color, audio, export and the rest) is refused
  before ffmpeg runs, as `.webm` is, with `kind: input`, `reason: output_container_codecs` and a hint to `.mov` or `.mkv`. It
  failed after the encode started with "Codec 'aac' is not supported by the bitstream filter 'pcm_rechunk'" (#736).

### Changed

- A change to the changelog is a file under `changelog.d/` instead of lines under `## Unreleased`, so two open PRs no longer conflict in `CHANGELOG.md`; the release folds the fragments into the new version's section (#678).
- fix: an .mxf output of a re-encode is refused before ffmpeg runs (#736) (#744)
- chore: changelog fragments instead of editing ## Unreleased (#678), and the README says the crop window is fixed (#570) (#742)

## 4.8.3

_Automated release: version and notes generated from pull requests merged since 4.8.2._

### Fixed

- A stream-copy `cut` of an MXF keeps its start timecode: the copy's keyframe was read 3/23 s early (0.96 s for
  `--start 1.5`, where FFmpeg lands on 1.44 s), so the label was withheld and `source_carry` listed it as dropped (#696).
- fix: a stream-copy cut of an MXF keeps its start timecode (#696) (#739)

## 4.8.2

_Automated release: version and notes generated from pull requests merged since 4.8.1._

### Fixed

- A 10-bit (or deeper) source written as 8-bit now says so in the result's `notes`, for every tool,
  measured on the written file (#696). A stream copy that keeps the depth, and an 8-bit source, say nothing.
- fix: a deeper picture written as 8-bit says so in the result (#696) (#737)

## 4.8.1

_Automated release: version and notes generated from pull requests merged since 4.8.0._

- fix(fit): advise on flagged interlaced input (#730)
- chore: one file per defect-ledger entry, so two open fixes never conflict (#678) (#735)

## 4.8.0

_Automated release: version and notes generated from pull requests merged since 4.7.1._

### Fixed

- Captions and titles keep text-default pictographs such as 🌡 and 🍽 in the drawn text.
  Adding the emoji presentation selector (U+FE0F) still sends them through emoji handling (#696).

- Keep the colours of BT.709 and untagged SDR clips when mixing them in either order with
  grid, join, broll or multicam (#696).

### Added

- **`color.py --source-alpha-mode straight|premultiplied`, for a premultiplied source graded with `--keep-alpha`** (#453).
  `premultiplied` divides the colour by the alpha in RGB before the grade and multiplies it again after, so an
  offset or a non-linear grade no longer lifts or darkens partly transparent edges; the alpha is untouched.
  `straight` (default) is today's command. The result and its `alpha` step name the mode (`source_alpha_mode`);
  without `--keep-alpha` the flag is refused (`source_alpha_mode_needs_keep_alpha`). The premultiplied write
  (`--alpha-mode premultiplied`, every tool that has it) now multiplies in 16-bit RGB instead of 8-bit.
- ci: the release reads main's own commits (--first-parent), not a merged branch's (#734)
- fix: preserve colors when mixing tagged BT.709 and untagged clips (#709)
- feat: add agents plugin marketplace and Codex plugin (#673)
- fix: evals/run.py fills a slot with a whole name, not a word that contains it ("execute" ran cut) (#718)
- feat: measure, apply and verify reference pacing (#733)
- Test decoding of MP4 sweep outputs (#720)
- docs: document plugin and extension lifecycle (#726)
- test: pin selected-channel stereo PCM level and document the upmix (#727)
- test: check Japanese broadcast audio levels after delivery (#728)
- fix: preserve text-default pictographs in captions and titles (#725)
- Merge pull request #715 from kajisho5/claude/ffmpeg-skill-repo-setup-cn8xm4

## 4.7.1

_Automated release: version and notes generated from pull requests merged since 4.7.0._

- fix: isolate per-test output directories under tests/out (#685) (#707)

## 4.7.0

_Automated release: version and notes generated from pull requests merged since 4.6.5._

### Added

- **`audio.py --track FILE`: several audio tracks in one file, each with a name and a language (#420).**
  The input's own sound (`--audio-stream`) and the first audio stream of each `--track` become one audio
  stream apiece after the picture (stream-copied; an audio input writes none), in `.mov`, `.mkv` or `.mp4`.
  Each is written as it is: its own channel layout, rate and length (nothing mixed, resampled, padded or
  trimmed), as 24-bit PCM in `.mov` and `.mkv` and AAC in `.mp4`. `--track-name NAME` (also `--track-title`)
  and `--track-lang CODE` (also `--track-language`) are repeated in track order, the input's sound first;
  a language is an ISO 639-2 code of three lowercase letters. The result's `tracks` lists
  `{index, file, title, language, channels, duration}` read back from the file, a `track_tags` step
  checks the names and languages against it (`.mov` keeps only the languages QuickTime has a code for,
  and says so by failing the step), and a track longer than the picture is kept whole with a
  `track_longer_than_picture` warning. Refused, with `error.reason`: an output that is not
  `.mov`, `.mkv` or `.mp4` (`track_container`; a WAV holds one stream, and FFmpeg's MXF muxer stores no
  names or languages and cuts every track to the shortest), a flag that changes the sound
  (`track_rebuilds_sound`), more titles or languages than tracks (`track_labels`) and a language that is
  not three letters (`track_language`). A BWF or multitrack WAV with a start timecode is not written.
- feat: audio.py --track adds named, language-tagged audio tracks (#420) (#714)

## 4.6.5

_Automated release: version and notes generated from pull requests merged since 4.6.4._

### Fixed

- **The mixing tools get #711's relabel too.** `grid.py`, `join.py`, `multicam.py`, `broll.py` and
  `overlay.py` build each source's BT.709 conversion through their own helper, which 4.6.4's fix did not
  reach. On FFmpeg 9 an HDR source in them could still be written with a bt709 stream under bt2020/PQ
  container tags. One helper is now the BT.709 line's filter for every tool.

### Added

- **A guard for the colour class** (`test_guards.ColorGuard`, three ledger entries). Every tool that writes
  video runs on an HDR RGB source, and any output whose tags mix SDR and HDR fails it.
- fix: the mixing tools' BT.709 chains get the FFmpeg 9 relabel, and the colour class has a guard (#711) (#713)

## 4.6.4

_Automated release: version and notes generated from pull requests merged since 4.6.3._

### Fixed

- **On FFmpeg 9 a BT.709 preset over an HDR source wrote conflicting tags (#711).** The encoder's VUI
  said bt709 and the mp4/mov `colr` box said bt2020/smpte2084, because FFmpeg 9 takes the container's
  colour from the frames. The line now relabels the frames' primaries and transfer (`setparams`, no
  pixel changes), so both say bt709. FFmpeg 6.1 to 8 wrote bt709 already and are unchanged.
- fix: a BT.709 line's container tags agree with its stream on FFmpeg 9 (#711) (#712)

## 4.6.3

_Automated release: version and notes generated from pull requests merged since 4.6.2._

### Fixed

- **An HDR or BT.2020 RGB source is converted with the matrix its line is tagged with, and a 10-bit master keeps
  its HDR tags (#559).** `export.py --preset youtube` (and the other 8-bit presets, and `grid.py`) tag BT.709 and
  made such a source's YUV with FFmpeg's BT.601 default: the red C03028 read CE3E26 by its bt709 tag; it is now
  converted with the BT.709 matrix and reads C02E27 (the primaries and transfer are still not converted, and the
  `colour_not_converted` warning still says so). `--preset prores`, `dnxhr-*`, `prores4444`, `prores4444xq`,
  `vp9-alpha` and `graphics.py` / `overlay.py` `--keep-alpha` wrote no colour tag for it (ffprobe:
  unknown/unknown/unknown; the 8-bit DNxHR lines said bt709 over BT.601 pixels): they now carry the source's
  primaries and transfer and bt2020nc, the matrix the picture was converted with, as a YUV source does.
- fix: an HDR RGB source is converted with the matrix its line is tagged with, and a 10-bit line keeps its HDR tags (#559) (#708)

## 4.6.2

_Automated release: version and notes generated from pull requests merged since 4.6.1._
### Changed

- **Tools start faster (#679).** The FCPXML writer imports `xml.sax.saxutils`, which pulls in
  `urllib.request`, `http.client` and `ssl`, only when it writes, instead of every tool importing it at
  start-up. No tool's output changes. `cut.py --help`, median of 31 interleaved runs: 119 ms -> 83 ms.
  Importing the transcription and text-layout modules on first use saved 3 to 4 ms more and made
  `mock.patch` of a re-exported name leave the patch in place on exit, so it was left out. No probe
  cache: a run probes each input once.
- fix: audio.py --duck lifted at a random point and differed per run (#671) (#705)
- test: a killed command reports what its processes were doing (#533) (#704)

## 4.6.1

_Automated release: version and notes generated from pull requests merged since 4.6.0._

### Changed

- **Tools start faster (#679).** The FCPXML writer imports `xml.sax.saxutils`, which pulls in
  `urllib.request`, `http.client` and `ssl`, only when it writes, instead of every tool importing it at
  start-up. No tool's output changes. `cut.py --help`, median of 31 interleaved runs: 119 ms -> 83 ms.
  Importing the transcription and text-layout modules on first use saved 3 to 4 ms more and made
  `mock.patch` of a re-exported name leave the patch in place on exit, so it was left out. No probe
  cache: a run probes each input once.
- refactor: only the FCPXML writer imports the xml chain (#679) (#703)

## 4.6.0

_Automated release: version and notes generated from pull requests merged since 4.5.3._

### Added

- **`join.py --audio-lead S` (J-cut) and `--audio-lag S` (L-cut) (#675).** With `--transition none`,
  the next clip's sound starts S seconds before its picture (lead), or the previous clip's sound runs
  S seconds past the picture change (lag), at every boundary. Sync is kept, so each boundary costs S
  seconds of a clip: two clips of 8 s and 6 s with S = 0.5 join to 13.5 s. S is whole frames of the
  output rate; the result carries `audio_lead_seconds` / `audio_lag_seconds` and `expected_duration`
  is the shortened length. Refused, with `error.reason`: with a transition, with `--copy`, both
  flags together, and S under a frame or not shorter than a clip. SKILL.md routes "J-cut", "L-cut",
  "cutaway", "cut-in", "reaction cut", "insert" and "smash cut" to their tools;
  `references/requests.md` has the full table of editors' names.
- feat: J-cut and L-cut in join.py (#675) (#701)

## 4.5.3

_Automated release: version and notes generated from pull requests merged since 4.5.2._

### Fixed

- **`cut.py --segments`, `cut.py --remove` and `silence.py` move the chapters with the ranges they
  keep (#696).** A join of several ranges kept the source's chapters at the source's times, past
  the output's end. Found by the new time guard, not by a report.
- **Any tool that changes the length and leaves chapters behind now says so (#696).** The common
  result writer warns `chapters_not_retimed` when an output of another length carries chapters and
  its tool declared no time map.

### Added

- **Every class of defect fixed three times has a guard that runs every tool (#698).**
  `tests/test_guards.py` runs all the tools (the multi-input ones included) on a 16:9, 5.1,
  chaptered, subtitled clip with stdin left open, and fails on: chapters left at the source's
  times (time), a lost channel or a picture mostly bars or cropped away with nothing said
  (claim), a dry run that reports a measurement, or a record that judges a file it does not name
  (not_measured), the sound before the picture or a result whose first line is not `wrote`
  (surface), a tool that waits on an open stdin (automation). Each was checked by putting the old
  defect back. `docs/defect-guards.json` lists them, and `revert_proof.py` refuses a fix of a
  class with three ledger entries and no guard, so the next class that keeps coming back gets
  one before its fourth fix.
- fix: every class of defect fixed three times has a guard that runs every tool (#700)

## 4.5.2

_Automated release: version and notes generated from pull requests merged since 4.5.1._

### Fixed

- **A crop that keeps less than half of the picture is said (#688).** `fit.py`, `export.py` and
  `join.py` with `--fit crop` into a frame of the other shape (a 16:9 clip into 9:16 keeps 32%)
  now warn `picture_mostly_cropped` with the fraction kept, as a pad that leaves the picture small
  has since 4.3.4. The file is unchanged.
- **Chapters follow a change of time (#696).** `pad.py --start`, `reverse.py`, `speedramp.py`,
  `freeze.py` and `fit.py --method speed|trim` left a source's chapters at the source's times;
  they are now moved, mirrored or scaled with the picture, clipped to the output, and a chapter
  left with no length is dropped. MP4 and MOV still start their first chapter at 0 (the
  container's chapter track has no gap); Matroska keeps the exact times.
- fix: a crop that keeps less than half of the picture is said, and chapters follow a change of time (#697)

## 4.5.1

_Automated release: version and notes generated from pull requests merged since 4.5.0._

### Fixed

- **A forced frame rate relabels the start timecode in every tool that takes `--fps` (#470).**
  `proxy.py`, `denoise.py`, `crop.py`, `redact.py`, `straighten.py` and `sphere.py --fps 50` on a
  25 fps source starting 01:00:00:12 kept 01:00:00:12; it is 01:00:00:24 at 50 now, as `fit.py`
  already wrote.
- **`audio.py` keeps the picture as the first stream (#470).** With the picture kept (`--voice`,
  `--music`, `--replace`, ...) the sound was stream 0.
- **`broll.py --audio b|mix` keeps a 5.1 A-roll in 5.1 (#470).** It was folded to stereo with
  `verified: true`. Mono and stereo A-rolls are mixed in stereo as before.
- fix: a forced frame rate relabels the timecode, audio.py keeps the picture first, broll keeps 5.1 (#695)

## 4.5.0

_Automated release: version and notes generated from pull requests merged since 4.4.2._

### Added

- **`wrote`: the first line of a result says what was written and where it misses.** Every tool
  that writes a media file now puts one line first in its `--json` document:
  `"wrote": "7.620 s (ASKED 7.500 s: 0.120 s longer), 1920x1080, 24.0 fps, picture and sound"`.
  A stream-copied cut that lands on a keyframe said `verified: true` with the miss in
  `duration_error_ms` further down, and a caller that read the top reported the cut as exact.
- feat: the first line of a result says what was written and where it misses (#693)

## 4.4.2

_Automated release: version and notes generated from pull requests merged since 4.4.1._

### Fixed

- **`font_used.substituted` is `null` where no face was established (#663).** `caption.py
  --fonts-dir` with no face of the asked name, `--ass`, and a family looked up by name reported
  `file: null` beside `substituted: false`, which reads as "not substituted". It is `null` there
  now: `false` means the file is the asked family, `true` that it is another.
- fix: font_used.substituted is null where no face was established (#674)

## 4.4.1

_Automated release: version and notes generated from pull requests merged since 4.4.0._

### Fixed

- **A position given in milliseconds is its frame in `freeze.py`, `broll.py` and `speedramp.py` too
  (#653).** At 30000/1001, `freeze.py --at 1.902` held the frame after the one at 1.9019 s,
  `broll.py --at 1.902` began the cutaway a frame late, and a `speedramp.py` segment ending at
  1.902 changed speed a frame late. The three now read the time as `cut.py` does since 4.3.6: the
  nearest frame when it is within half a millisecond.

### Changed

- **SKILL.md: one ordinary edit is one call.** The workflow's eight steps (probe, dry-run, run,
  check, verify, look) read as the path for every request, and a model took a plain cut or resize
  through all of them. A paragraph now says which requests need one call with `--json` and which
  need the steps (a delivery, a long or overwriting job, an edit that changes what the picture
  shows). Nine routing rows are merged into their neighbours to stay inside the 220-line budget;
  no request loses its row.
- fix: a position given in milliseconds is its frame in freeze, broll and speedramp too (#672)
- docs(skill): one ordinary edit is one call (#670)

## 4.4.0

_Automated release: version and notes generated from pull requests merged since 4.3.6._

### Added

- **`audio.py --mute`: the sound is removed in one call.** The picture and subtitles are copied;
  nothing is re-encoded.
- **`fit.py --fade-in S --fade-out S`: a fade from and to black, picture and sound together.** The
  fade-out ends at the output's length, with `--duration` too. `audio.py --fade-in/--fade-out`
  stays the sound-only fade.
- **`export.py --duration S`: a delivery of the first S seconds**, for "a Reel of the first 15
  seconds" (`--preset reels --fit crop --duration 15`). `--max-mb` sizes for the shorter length.

### Changed

- **A 9:16 frame smaller than a delivery frame is said.** `fit.py --aspect 9:16` on a 1280x720
  clip keeps the source's size and writes 406x720, as before; the result now says so and names
  `--width 1080` for the usual 1080x1920. SKILL.md's "make it vertical" row asks for it.
- **An enlargement is Lanczos.** When `fit.py` or an `export.py` preset writes a frame larger than
  the picture, the scale uses `-sws_flags lanczos`; a frame of the source's size or smaller is the
  command it was.
- feat: a small 9:16 frame is said, an enlargement is Lanczos, and mute, fade and a delivery length are one call (#669)

## 4.3.6

_Automated release: version and notes generated from pull requests merged since 4.3.5._

### Fixed

- **MCP on Windows: a `tools/call` is answered while the client keeps its pipe open (#664).** From
  3.10.0 the response was written only when the client closed stdin: the tool ran and wrote its
  file, but its process had inherited the server's stdin (the client's JSON-RPC pipe) and did not
  finish exiting while that stayed open. A client that waits for the answer waited for ever. Every
  child this skill starts now gets its own stdin. Reported, traced and fixed in one word by
  @haikal2715.
- **A time given in milliseconds is cut on its frame (#653).** At 30000/1001, `cut.py --start 1.902`
  kept one frame fewer than `--start 1.9019` and `--end 1.902` one more: a boundary rounded to the
  millisecond fell just after its frame. `cut.py` now cuts a start or end on the nearest frame when
  that frame is within half a millisecond; `requested_start` and `requested_end` stay what was
  asked. By @zfareed.
- **Twenty options have their help text (#558).** `--help` showed twenty options of `graphics.py`,
  `join.py`, `look.py`, `multicam.py`, `overlay.py`, `silence.py` and others with nothing after the
  name; each now says what it takes, and a test refuses an option without help. By @zfareed.
- fix: MCP on Windows answers a tool call, a millisecond time is cut on its frame, twenty options have help (#668)

## 4.3.5

_Automated release: version and notes generated from pull requests merged since 4.3.4._

### Fixed

- **`look.py --at` no longer enlarges the frame.** Every frame was written at `--width` (default
  1280): a 720x1280 clip's frame came out 1280x2276, interpolated and over 2 MB. A frame taken to
  inspect is now at most `--width` wide and never wider than the source; contact sheets and
  `--compare` images keep the width asked. Found by a reader's test of 4.2.2.
- fix: look.py --at no longer enlarges the frame (#667)

## 4.3.4

_Automated release: version and notes generated from pull requests merged since 4.3.3._

### Fixed

- **A picture that ends up mostly bars is said (#665).** A 720x1280 clip through
  `export.py --preset youtube` was written as 1920x1080 with the picture a third of the frame,
  `verified: true`, and no word about it; the same for a landscape clip into `reels` and for
  `fit.py --aspect 9:16` with its default `pad`. `diagnostics.warnings` now carries
  `picture_small_in_frame` (the fraction, the source size, the frame) when a solid-colour pad leaves
  the picture less than half of the frame, and the message names `--fit crop` and the presets of
  the other shape. The file written is unchanged. Found by a reader's test of 4.2.2.
- fix: a picture that ends up mostly bars is said (#666)

## 4.3.3

_Automated release: version and notes generated from pull requests merged since 4.3.2._

- fix: leave unestablished fonts-dir selections unresolved (#662)

## 4.3.2

_Automated release: version and notes generated from pull requests merged since 4.3.1._

- fix: an incomplete indexed input fails before its partial output is accepted (#661)

## 4.3.1

_Automated release: version and notes generated from pull requests merged since 4.3.0._

### Fixed

- **FFmpeg 9.1: a tool that writes AAC no longer runs until its time limit (#659).** 9.1 made a new
  coder the AAC encoder's default, and on some sound it never returns: `sync.py --replace-audio`
  with a second file starting 0.1 s or 2.5 s late (mono, 192k) left a 48-byte file on Windows with
  FFmpeg 9.1.0. From 9.1 on, every AAC track is written with the coder that was the default until
  then (`-aac_coder twoloop`, visible in the plan); on older builds the commands are unchanged. A
  command that names a coder keeps it.
- fix: from FFmpeg 9.1 on, AAC is written with the coder that was the default until then (#660)

## 4.3.0

_Automated release: version and notes generated from pull requests merged since 4.2.2._

- **A wrong call is answered with the corrected command.** Where every mistake on the line has one answer, the usage error ends with `try:` and the whole command, ready to copy: `denoise.py --strength strong` gets `--strength high`, `silence.py --threshold -30dB --min-silence 0.8s` gets `--threshold=-30 --min-silence 0.8`, `cut.py --strat 1` gets `--start 1`. Nothing is suggested when a mistake has no single answer.
- **Three things most models asked for.** `proxy.py --height 360` (the width follows), `redact.py --rect 100:40:180:60` (the rectangle in one value) and `metadata.py --chapter 0:00=Intro --chapter 1:30=Main` (chapters without a file). Each came from most of nine models given the same tasks blind.
- `tests/first_try.py` gives a blind call a two-minute clip and real files for the names it invents (`b.mp4`, `music.mp3`, `a.srt`, `logo.png`), so a refusal is about the call. The strongest model's calls that run on the first try read 48 of 126 with it (39 before).
- feat: the corrected command after a wrong call, and three options most models asked for (#656)

## 4.2.2

_Automated release: version and notes generated from pull requests merged since 4.2.1._

- **An output that ffmpeg would split into files of its own naming is refused.** `-o out.m3u8` wrote `out0.ts`, `-o out.mpd` wrote `init-stream0.m4s` and `-o frame%03d.png` wrote `frame001.png` onward; files of those names that already existed were replaced without `--overwrite`, and the tool failed only afterwards (#562). Every tool now refuses such a name before anything runs, dry runs included, as `output_extension_unsupported`. A literal percent in a name (`100%.mp4`) and `look.py`'s single image are written as before. Thanks to @zfareed, whose #568 worked out which names ffmpeg expands.
- Seven range checks that the shared step of 4.1.3 had made unreachable are removed (`straighten --degrees`, `cropdetect --limit`, `overlay --opacity` and `--chromakey-blend`, `stabilize --zoom`, `audio --stereo-widen` and `--denoise-strength`); the answer for a value outside the range is the shared one.
- fix: an output ffmpeg would split into files it names is refused, and seven unreachable range checks go (#655)
- Build(deps): Bump release-drafter/release-drafter/autolabeler (#649)
- Build(deps): Bump release-drafter/release-drafter from 7.10.0 to 7.11.0 (#650)

## 4.2.1

_Automated release: version and notes generated from pull requests merged since 4.2.0._

- **A half frame rounds up in the timeline.** 0.5 s at 25 fps is frame 13 in a timeline, in its EDL and in the output's start timecode, as `decision.py` and FFmpeg count it; Python's `round()` had made it 12 (#638, contributed by @dchaudhari7177 in #644).
- **`render.py --cache DIR --dry-run` leaves the disk alone.** It created the directory and wrote and removed a file named `.writable` there, which deleted a caller's file of that name (contributed by @xunguangzlj-cloud in #561).
- **`join.py --copy` reads the whole stream when the tail was not read.** Some ffprobe builds answer the head interval and stop; the measured span then ended early (#566, contributed by @Ethereal49 in #567).
- fix: three fixes from outside contributors (half-frame rounding, dry-run cache, join span), with their ledger lines (#654)

## 4.2.0

_Automated release: version and notes generated from pull requests merged since 4.1.3._

- **Ten options take the name people reach for.** An angle is `--angle`, a length of time `--duration`, a text size `--font-size`, a strength `--strength`, the fill of a frame `--pad-color`: decided in 4.1.1, and until now a tool that held an older name answered the decided one with a hint. Now it runs: `straighten.py --angle 2` (and `--pad-color`), `freeze.py --duration 2`, `cropdetect.py --duration 5`, `verify.py --duration 6`, `caption.py --font-size 40`, `metadata.py --min-silence 1`, `stabilize.py --strength 6`, `grid.py --audio 0` (and `--pad-color`). The older spellings (`--degrees`, `--hold`, `--seconds`, `--size`, `--silence-min`, `--shakiness`, `--fill-color`, `--audio-from`, `--background`) keep working, and MCP argument names are unchanged. Eight recorded first-try stumbles are now calls that run.
- **Eight more spellings, chosen by measuring.** The same 126 tasks were given blind to nine models, from an 8B open model up; where most of them used the same word for an option a tool already has, that word now runs: `silence.py --padding` and `--min-duration`, `loudness.py --target` and `--true-peak`, `loop.py --count`, `sphere.py --fov`, `broll.py --broll` and `--start`. Calls that ran on the first try went from 33 to 39 of 126 for the strongest model, 22 to 29 for a 26B model and 2 to 6 for an 8B one. A refused number is now named by the spelling that was typed.
- feat: options take the name people reach for, as a second spelling (#652)
- docs: a new basketball take in the showcase and the gallery, and README buttons and badges (#651)

## 4.1.3

_Automated release: version and notes generated from pull requests merged since 4.1.2._

- **Edge values are probed, and the probe is a skill.** `tests/edge_values.py` gives every numeric option of the single-input tools a zero, a negative and a huge value in a dry run and lists the calls that ran or hung; `.claude/skills/edge-probe/SKILL.md` has the loop, with the few properties a tool should keep. The first round is #645: 558 calls, 344 refused, two options that hang on a huge value. Nothing in the tools changes here.
- **A number outside what an option takes is refused, on every tool.** `cropdetect.py --samples 1000000000` and `graphics.py --template countdown --from 1000000000` gave no answer; `caption.py --size -1` and `overlay.py --font-size 1000000000` wrote a file; `fit.py --width 1000000000` failed inside ffmpeg with a message that named no option (#645). One shared step now reads every numeric option: a range the help states as `a..b` is the range taken, a negative is refused unless the help names one (a level in dB, an angle, `-1 = never`), and no value is past a million (a sample count aside). The answer names the option and prints its help. Ranges that were missing are in the help: `cropdetect --samples` 1..100, `graphics --from` 0..600, `overlay --font-size` 1..2000, `audio --gain` -96..96, the widths of `fit`, `look`, `proxy` and `waveform` up to 16384; `scenes --threshold` is 0..100 as its help said. The same probe that found 213 accepted edge values now finds 104, each one a value its help describes.
- fix: a number outside what its option takes is refused on every tool (#648)
- docs: edge values are probed by tests/edge_values.py, and the probe is a skill (#646)

## 4.1.2

_Automated release: version and notes generated from pull requests merged since 4.1.1._

- **A shortened name of a shared option is refused.** `freeze.py --time 3 --hold 1` ran: argparse read `--time` as `--timeout`, the run had a three second limit, the last frame was frozen and nothing said so. `--timeout`, `--overwrite`, `--dry-run`, `--plan`, `--progress`, `--fast`, `--json-brief` and `--output` are now spelled in full (`--over`, `--dry` and `--out` are refused, with the full name). A tool's own options keep the shortening (`caption.py --lang`).
- **More guessed names are answered.** 126 calls were written by an agent shown only each tool's name and one line about it; 27 ran. Of the 64 that used an option the tool does not have, the answer named the tool's own option for 33 before and 49 after: a hint now matches words with a hyphen or a space, leaves the shared options out, and fifteen help strings use the word people reach for (`--size`, `--resolution`, `--max-size`, `--padding`, `--framerate`, `--mode`). Forty of those calls join `docs/stumbles.jsonl` (78 lines).
- **The probe is a skill.** `.claude/skills/first-try-probe/SKILL.md` and `tests/first_try.py` hold the loop: a fresh agent writes calls blind, they are run with `--dry-run`, and each miss is taught and recorded.
- **A guessed option name is answered with the right one.** Every tool now adds to its usage error, for each `--flag` it does not have: its nearest option (`--treshold`: did you mean `--threshold`?), the options whose help uses the word (`straighten.py --angle`: `--degrees` mentions 'angle'; `fit.py --ratio`: `--aspect`), and the tools that do take a flag of that name (`export.py --width`: `fit.py` and others). It is said even when a required option is also missing, where argparse named only that one. `overlay.py --position` lists its names when one is wrong.
- **First-try stumbles are recorded and replayed.** `docs/stumbles.jsonl` holds each call an agent got wrong (what it typed, what came back, what was right, the class); a line marked `taught` is run by the tests and the tool's answer must name the way out. Five stumbles where the result is wrong and says nothing are listed as `open`.
- **Option names stop growing apart.** The names for an angle, a strength, a text size, a duration and the rest are decided (docs/design-decisions.md, "one name per meaning"). Nothing is renamed while the freeze holds; a test keeps a new option from taking an older name and a shared name from meaning two things. Twenty-four more wrong calls, each another tool's name for the same thing, are in the ledger and answered.
- fix: a shortened name of a shared option is refused, and more guessed names are answered (#643)

## 4.1.1

_Automated release: version and notes generated from pull requests merged since 4.1.0._

- **A guessed option name is answered with the right one.** Every tool now adds to its usage error, for each `--flag` it does not have: its nearest option (`--treshold`: did you mean `--threshold`?), the options whose help uses the word (`straighten.py --angle`: `--degrees` mentions 'angle'; `fit.py --ratio`: `--aspect`), and the tools that do take a flag of that name (`export.py --width`: `fit.py` and others). It is said even when a required option is also missing, where argparse named only that one. `overlay.py --position` lists its names when one is wrong.
- **First-try stumbles are recorded and replayed.** `docs/stumbles.jsonl` holds each call an agent got wrong (what it typed, what came back, what was right, the class); a line marked `taught` is run by the tests and the tool's answer must name the way out. Five stumbles where the result is wrong and says nothing are listed as `open`.
- **Option names stop growing apart.** The names for an angle, a strength, a text size, a duration and the rest are decided (docs/design-decisions.md, "one name per meaning"). Nothing is renamed while the freeze holds; a test keeps a new option from taking an older name and a shared name from meaning two things. Twenty-four more wrong calls, each another tool's name for the same thing, are in the ledger and answered.
- fix: a guessed option name is answered with the right one, and first-try stumbles are recorded and replayed (#642)

## 4.1.0

_Automated release: version and notes generated from pull requests merged since 4.0.1._

- **The review page has the site's ground.** Three soft glows sit behind the panels and the panels' corners are rounder (20px). The panels stay opaque, so the small type and the check results keep their contrast; the layout is unchanged.
- **The showcase is rebuilt from 1080p footage and plays in the page's language.** Nine clips AI-generated with Google Veo and three shot on a phone (stabilised, a night shot lifted and denoised, 60 fps slowed down) replace the four earlier ones: a talk laid out with its slides (side by side, picture in picture, a cutaway, a captioned vertical short), a pause removed, a green-screen composite in a new room, a levelled horizon, colour, and speed and reframing. The talk, the composite and the reel exist in English and Japanese, and the site plays the one for the language shown. `demos/showcase.py` builds all of it; `docs/showcase.md` has the commands and what the build showed.
- **The before/after gallery (`docs/demos.md`, the README's and the site's previews) is rebuilt on real pictures.** `demos/build.py` takes its pictures from `demos/footage/` in place of colour bars and fractals; the sound stays synthetic so the measured pauses and levels hold. The waveform previews are drawn as thin bars, the source in grey and the result in the brand green running to blue, and the loudness demo measures a real voice.
- **The site and the README show the review page**, with a screenshot made from real footage in each language and the three steps to call it and send a change back.
- chore(review): the review page has the site's ground (#641)
- docs: the showcase is rebuilt from twelve clips, and the site and README show the review page (#640)

## 4.0.1

_Automated release: version and notes generated from pull requests merged since 4.0.0._

- **The Pages site has the 4.0 look and a showcase.** The landing page is dark in every theme with glass surfaces, leads with `npx ffmpeg-skill setup`, and plays five videos made from four AI-generated clips (Grok Imagine) with the skill's tools only; `demos/showcase.py` builds them and `docs/showcase.md` lists the request and the exact commands.
- **Every logo and icon file is the current mark**, the plugin listing's icon and the Cursor plugin's logo included; the link preview image is the v4 card.
- **The review page's spacing is on a 4px grid.**
- **A release after a hand-bumped major is published again.** 4.0.0's section sat on top of this file with no `## Unreleased` above it, and the release job's bump step stopped on the missing heading, so the changes merged after 4.0.0 were not released. The step now writes the new section above the first version heading when there is no `## Unreleased`.
- fix(release): a release after a hand-bumped major is published again (#639)
- docs: the 4.0 look on the Pages site, a showcase of four edited clips, and current logo files (#637)

## 4.0.0

The third deliberate break (4.0.0). What changed and how to migrate: docs/contract.md, "What 4.0 changed".

### Added

- **A review page for a render project, for standalone use (#633).** `npx ffmpeg-skill review project.json --result run.json` (or `python3 scripts/_review.py`) writes a folder with an `index.html`: one editor-style screen for a computer (16:10, three columns) with the sources and their probe facts, the work steps in order, a viewer that plays the output (in a phone frame with the platform's safe area for a tall frame, as a plain monitor otherwise), a timeline with the clips, the caption cues and the sound's waveform, and every measured row against what was expected. Each element has a number (`S1` source, `C1` clip, `T1` caption, `A1` sound, `M1` marker, `R1` range, `P1` measurement, `#1` work step); pressing one adds a row to an instruction for the agent, and "Copy the instruction" gives the text to paste, with the project, the `render.py` command and one line per row. A work step lists every flag of its tool, read from the contract, and any of the 42 tools can be added as a new step. A caption's text and its line breaks are edited in a text box and go into the instruction (`\n` for a break). A clip's in, out and speed are edited in place and "Save project" saves the edited project; rendering it again is `render.py` as before. English, Japanese, Korean and Chinese. The page needs no network and runs nothing. It is not a contract tool and the MCP server does not list it, so a caller that owns the review (Velisa) never reaches it.

### Changed

- **The stability promise is split by tool.** `contract --json` gives each tool `stability`: the 12 core tools are `stable` (the 3.x promise, for the whole of 4.x), the other 30 `beta` (an argument or output key may change in a minor release after one minor in `deprecated`).
- Delivery templates include the applicable `check.py --content` rows by default (#575).
- **`export.py`'s platform presets meet the platform's loudness by default (#579).** A quiet source exported with `--preset reels` was delivered at about -56 LUFS with a warning; it is now corrected in the same call (-14.06 LUFS on that source, `loudness.normalized: true`). `--no-normalize` keeps 3.x's measure-and-report behaviour; `--normalize` is still accepted.
- Return a verification failure when a video delivery misses a required export property (#620).
- Ask for a duration method before making a large implicit retime in `fit.py` (#582).

- **Speech nobody named is no longer transcribed as English by an English-only model.** `caption.py --transcribe` and `silence.py --transcribe` under `--engine auto`, with no `--language` (`--filler-lang`), no detectable language and only an English-only Parakeet model able to run, used to transcribe anyway and add a note saying English was assumed: Japanese speech came out as English words, and the note was read after the captions were burned. The call is now refused before anything is transcribed or written (`kind: input`, `reason: english_only`, or `engine_failed` when a Whisper engine ran and failed), and the refusal names the flag. Name the language (`--language en` for English), install a Whisper engine for other languages, or give Parakeet a multilingual (v3) model. The warning `asr_language_assumed` and `silence.py`'s top-level `notes` are gone with it.

### Fixed

- **A normalised sound stays where its picture is.** `loudness.py`, and `export.py --normalize` (now the default for platform presets), played every sound after a stretch of digital silence about 89 ms late against the copied picture on FFmpeg 6.1, and cut as much off the end: loudnorm's output frames jumped in time while its samples ran on. The samples are restamped in order from the first one's time. A gap in the source's sound (from 10 ms) is filled with silence first, so the sound after it stays in place: the restamp closed such a gap, and each later sound played early by the gap's length.
- **`waveform.py --at` refuses a flag it would ignore.** `--fps`, `--silence-threshold`, `--quality`, `--fast`, `--preset`, `--codec`, `--hw` and the audiogram layout flags shape only the video output; with `--at`, which draws PNGs, they were accepted and did nothing. Each is now refused by name.
- **`fit.py --fit crop` no longer warns about motion spread over the whole frame (#630).** A 16:9 to 9:16 crop cuts 68% of the width, so evenly spread motion (a pan, handheld footage) always had more than half of it outside and raised `crop_content_off_centre`, suggesting the `--crop-x` already in use. The motion rule now asks for an excess of 0.15 over the discarded share, as the detail rule does, and the warning no longer names the anchor the run used.
- **A stream-copy join of AAC clips no longer lets the sound fall behind (#610).** `join.py --copy`
  played each later clip's AAC priming at its seam and carried each clip's sound past its picture
  into the next: on eight 4 s clips the beep came 32 ms later at every join (224 ms by clip 8) in
  `.mp4`, `.mov` and `.mkv` alike, and the result said `verified: true`. The delay is now predicted
  from each clip's priming and decoded sound length (it matched the measured delay at all eight
  clips), and a copy join whose sound would be more than 50 ms behind, or ahead (clips whose sound
  is shorter than their picture pull it 10.7 ms earlier per join), at any clip is refused
  (`join_copy_mismatch`, `details.aac_drift_ms`); two such clips still join, three do not.
- **A still image with a `%` in its name that is not a pattern can be used (#558).**
  `overlay.py --image 'a%20b.png'` (also `50%.png`, `insert.py`, `broll.py --insert`, `probe.py`)
  failed inside ffmpeg with "Option pattern_type not found". A still with a `%` in its name is now
  opened with `-f image2 -pattern_type none`, which reads a literal `%` and a `%d` name alike as
  the one file (measured on FFmpeg 6.1.1 for `.png` and `.jpg`).
- **A relative subtitle path with a colon works (#558).** `caption.py --srt ./a:b.srt` (and
  `d:e/c.srt`) burned in failed with "Protocol not found": the `./` was dropped before the path reached the
  subtitles filter. A relative path whose first segment has a colon is written `./...` in every
  filter option (subtitles, ass, LUT, font and text files).
- **An output extension FFmpeg has no muxer for is refused before ffmpeg runs (#558).**
  `-o weird.xyz` failed as `kind: ffmpeg` after a dry run that completed. It is `kind: input`,
  reason `output_extension_unknown`, dry runs included, judged by the installed build's own muxer
  list; an extension the build knows is never refused, and one outside the common ones costs a
  one-time lookup of about two seconds.
- **An input that is empty, a directory or not media says so (#558).** Reasons `input_empty`,
  `input_is_directory` and `input_not_media`, each with a hint, in place of ffprobe's raw lines
  with a memory address in them.
- **A file the user may not read is "permission denied", not "input not found" (#558).** Reason
  `input_permission_denied`, for a file behind a directory that cannot be searched and for an
  unreadable file, in a dry run too; `join.py`, `audio.py`, `render.py` and `verify.py` name it the
  same way, and `verify.py` no longer ends in a traceback on such a path.
- **`contract --json | head` no longer prints a traceback (#558).** `scripts/_contract.py` exits 0
  quietly when the reader of its output closes the pipe (README's quick start does this).
- **An input name starting with a dash is read as a file (#558).** `probe.py -- -report` and
  `-- -dash.mp4` failed in ffprobe, and `-report` left an `ffprobe-*.log` in the working
  directory. Such a name reaches ffmpeg and ffprobe as `./name`; the default output named after it
  is written too, and `verify.py` and `report.py` pass it on as a file.

## 3.15.1

_Automated release: version and notes generated from pull requests merged since 3.15.0._

- ci: checks that stop fixes from fixing earlier fixes (#632) (#635)

## 3.15.0

_Automated release: version and notes generated from pull requests merged since 3.14.1._

- feat: add npx ffmpeg-skill setup, one command for a new machine (#634)

## 3.14.1

_Automated release: version and notes generated from pull requests merged since 3.14.0._

- fix: treat Matroska .mka output as audio (#595)

## 3.14.0

_Automated release: version and notes generated from pull requests merged since 3.13.2._

### Added

- Compare a requested source in-point with the cut's first frame using `look.py --compare-at` (#606).
- Keep common two-character words together in Chinese phrase wrapping (#569).
- Report measured picture placement after reframing in export and render results (#548).
- Treat `.mka` as audio-only. Audio encodes use FLAC, and compatible cuts can copy the original audio codec (#539).

### Changed

- Label platform-export loudness measurements with their correction status (#609).

### Changed

- Read drop-frame caption cues and warn when a cue rate disagrees with the video probe (#580).

### Fixed

- Preserve reading order and edge punctuation in generated right-to-left captions (#623).
- ci(release): the version no longer depends on a PR's title (#631)
- Preserve reading order in right-to-left captions (#625)
- Report measured picture geometry from export and render (#618)
- Keep common Chinese caption words together (#619)
- Compare a requested cut in-point with the output start (#614)

Closes: #548, #569, #606, #623
- Send live FFmpeg encode updates to MCP callers that request progress (#574).
- Check Vietnamese font coverage separately and use it for tone-marked captions (#608).
- Draw still waveforms around supplied cut points with `waveform.py --at` (#450).
- Crop checks report sampled review times for inspecting discarded motion or detail (#570).

## 3.13.2

_Automated release: version and notes generated from pull requests merged since 3.13.1._

- Document a full subtitled Reels edit from spoken footage (#616)
- Check Whisper engine startup in doctor (#592)
- Protect and bind resolved image sequence frames (#602)

Closes: #563, #577, #607

## 3.13.1

_Automated release: version and notes generated from pull requests merged since 3.13.0._

### Fixed

- **An HDR or BT.2020 RGB source is re-encoded with the matrix its output is tagged with (#544).**
  The 10-bit line that keeps such a source's colour (x265 Main10 by default, `--codec hevc`,
  `av1` and `prores`, `export.py --preset youtube-hdr` and `youtube-av1`) left the RGB-to-YUV
  conversion to FFmpeg. A source whose matrix tag is `gbr` (FFV1, PNG, qtrle and most RGB
  codecs) failed inside ffmpeg in every tool that re-encodes (`-colorspace gbr` is no encoder
  option); one with no matrix tag was written as BT.601 YUV tagged bt2020nc, so a player that
  follows the tag showed C03028 as C53525 (up to 15 of 255 off on FFmpeg 6.1.1). The conversion
  now names the matrix the line tags (bt2020nc), in the single-source tools, `join.py`,
  `multicam.py`, `broll.py` and `overlay.py --video`. YUV sources and SDR RGB sources are
  unchanged, and so are the 8-bit BT.709 lines given such a source (`export.py`'s fixed presets,
  `grid.py`) and the alpha lines. Measured on FFmpeg 6.1.1 only.
- fix: align HDR RGB conversion with its matrix tag (#560)

Closes: #544

## 3.13.0

_Automated release: version and notes generated from pull requests merged since 3.12.2._

- MCP can advertise a comma-separated selection via `FFMPEG_SKILL_MCP_TOOLS` (#573).
- fix(fit): report structured retime details (#597)
- docs: offer opt-in standalone edit review (#599)
- fix(join): accept tab-separated ffconcat directives (#598)
- feat(mcp): advertise a named selection of tools (#604)

Closes: #573

## 3.12.2

_Automated release: version and notes generated from pull requests merged since 3.12.1._

- fix: select WAV from the RIFF input header (#591)
- feat(doctor): report the FFmpeg build license (#603)
- fix: bind parsed side inputs in saved plans (#601)

Closes: #518, #564, #578

## 3.12.1

_Automated release: version and notes generated from pull requests merged since 3.12.0._

- test: retain diagnostics for open-GOP cut failures (#593)

## 3.12.0

_Automated release: version and notes generated from pull requests merged since 3.11.3._

### Added

- A completed `fit.py --fit crop` can report `crop_check`, an advisory measurement
  of discarded luma motion or detail with a suggested crop anchor (#570).
- feat(fit): report what a crop cuts away (#585)
- fix: refuse picture deliveries under audio-only filenames (#594)
- fix(render): apply crop to each clip before joining (#590)

Closes: #551, #552

## 3.11.3

_Automated release: version and notes generated from pull requests merged since 3.11.2._

- docs: explain execution guards up front (#586)
- fix(cut): verify the total duration of copied segments (#589)

Closes: #557, #571

## 3.11.2

_Automated release: version and notes generated from pull requests merged since 3.11.1._

- fix: require execution evidence for result claims (#588)

## 3.11.1

_Automated release: version and notes generated from pull requests merged since 3.11.0._

- test(export): seed the file size and loudness fixture (#587)

## 3.11.0

_Automated release: version and notes generated from pull requests merged since 3.10.2._

### Added

- `fit.py --duration` reports `large_speed_change` when the whole clip is retimed
  by a factor above 1.15 or below 1/1.15. Duration examples choose a trim or a
  speed change explicitly (#582).
- feat(fit): a large retime is never silent (large_speed_change warning) (#584)
- Build(deps): Bump sigstore/cosign-installer from 4.1.2 to 4.1.3 (#472)
- Build(deps): Bump github/codeql-action/upload-sarif (#471)

## 3.10.2

_Automated release: version and notes generated from pull requests merged since 3.10.1._

- fix(wrap): never break inside a reduplicated ideograph (看看, 试试) (#583)

## 3.10.1

_Automated release: version and notes generated from pull requests merged since 3.10.0._

### Fixed

- **A data stream the container refuses no longer costs the subtitle track beside it (#539).** The
  tools that keep a source's subtitle and data streams through one helper (`fit`, `color`, `crop`,
  `stabilize`, `graphics`, `overlay`, `audio`, `loudness`, `proxy`, `deinterlace`, `denoise`,
  `redact`, `sphere`, `straighten`, `pad --end`, `freeze` of the last frame) retried without all of
  them when one failed: an MP4 with a mov_text track and a start timecode lost the track when
  written to `.mkv`, and on FFmpeg 6.1.1 to `.mp4` too. The data stream is now retried away alone,
  as `export.py` does; the `non_av_streams_dropped` fallback carries `dropped`, the stream types
  left out, and for a source with a subtitle and a data stream `dropped_non_av_streams` is false
  when the MP4 muxer wrote the timecode track itself (a source with a data stream and no subtitle
  still reports true after its retry). `color.py --retag`'s re-encode fallback has its own copy step and is not changed.
- **`metadata.py` refuses a stream the output container cannot take as a copy, before ffmpeg runs
  (#539).** A SubRip MKV written to `.mp4` (a mov_text MP4 to `.mkv`, a timecode track to Matroska,
  an attachment outside Matroska) failed inside ffmpeg after a dry run that said completed; it is
  `kind: input` now, a dry run included, with a hint naming `export.py --preset copy`. An MP4 with
  a start timecode, which FFmpeg 6.1.1 would not copy even into `.mp4`, is written: the timecode
  track alone is left out of the copy and the muxer writes it again (`.m4v` too). `.m4a` is judged
  as the MPEG-4 family it is: sound with a SubRip track is refused there as well.
- **A tool that writes a picture refuses an audio-only output extension (#539).** `fit`, `pad`,
  `speedramp`, `reverse`, `loop` and the other picture tools completed with H.264 inside `-o x.m4a`
  and failed in the muxer for `-o x.wav`. Both are refused before ffmpeg runs (`kind: input`,
  reason `output_extension_audio_only`), dry runs included; `metadata.py` refuses it for a source
  with a picture, and `waveform.py`'s own refusal carries the same reason. A stream copy by
  `sync.py --replace-audio` is not covered.
- **An audio output of `audio.py` or `loudness.py` keeps a late sound in place (#539).** A source
  whose sound starts after its picture was written from the sound's first sample, so a `.wav`,
  `.flac` or `.m4a` extraction played that much early. The lead is written as silence, as
  `cut.py --accurate` writes it, for the track `--audio-stream` selects, and reaches the encoder in
  frames of 4096 samples (FFmpeg 9's FLAC encoder refused the one large frame the pad produced).
  Beside a copied picture nothing changes.
- **`graphics.py`'s 0.3 s fades and the lower third's slide fit a short window (#539).** In a
  `--start`/`--end` window under 0.3 s the text never faded out, and between 0.3 and 0.6 s its
  brightness jumped; the lower third's bar jumped back in a window under 0.7 s. Each fade is cut
  to half the window and the slide shares it 4:3, on drawtext and on the ASS route; the sticker's
  pop is cut with its fade on both routes, and a lower third whose slides fill the window draws no
  rest phase (its emoji showed for one frame).

Checked on FFmpeg 6.1.1 (Linux) only. Left open in #539 for a decision: `caption.py`'s burn and
`waveform.py` drop the source's subtitle track, and `cut.py -o x.mka` re-encodes a picture into the
`.mka`.
- fix: a refused stream costs only itself, and an output is what its name says (#554)

## 3.10.0

_Automated release: version and notes generated from pull requests merged since 3.9.3._

### Changed

- **A `render.py` project of several clips takes its picture size from the `fit` object, as a
  one-clip project does, in the render and in `--export-timeline` (#526).** fit.py gets the
  `fit` object's aspect, mode, width and height and the frame's only where the object has none,
  and the exported sequence (FCPXML, EDL, OTIO) is sized, and timed, from the same merge.
  Before, a multi-clip render fitted the object inside the joined picture and the export sized
  the sequence from `frame` alone, so the two disagreed. Over two 160x120 clips: frame 16:9 with
  `fit` 1:1 rendered 120x120 against a 160x90 sequence (now both 120x120); frame `{aspect 16:9,
  width 320}` with `fit {aspect 4:5, fit crop}` rendered 192x240 against 320x180 (now 320x400);
  frame 1:1 with `fit {width 200}` exported 120x120 (now 200x200, as rendered); frame
  `{width 320, height 180}` with `fit` 1:1 rendered 180x180 (now 320x180, as exported: two
  sides given are kept, as for one clip); frame 16:9 at 25 fps with `fit {fps 24}` exported a
  25 fps sequence (now 24, as rendered). A frame of one side now gives join.py the other side
  rounded as fit.py rounds it: `{width 100}` over 4:3 clips rendered 100x74 against a 100x76
  sequence (now 100x76). Where the `fit` object gives that side itself the join is sized from it
  (`{width 100}` with `fit {width 200}`: 200x150 both), and a key the `fit` object gives as `null` counts
  as not given, in the render as in the export. The clips are joined at the rate the render delivers, the
  `fit` object's where it gives one: joined at the frame's 25 fps and conformed to `fit {fps 24}`, two
  0.7 s clips rendered 35 frames against a 34-frame sequence. A multi-clip export now refuses a `fit.aspect` or `fit.fit` that fit.py
  refuses, as a one-clip export already did. One-clip projects render and export as before.
  Which multi-clip projects change is listed in `docs/design-decisions.md` ("After 3.9.3").
- feat: a render of several clips takes its size from fit, and its timeline says so (#553)

## 3.9.3

_Automated release: version and notes generated from pull requests merged since 3.9.2._
### Fixed

- **`.aif`, `.aiff` and `.caf` outputs are written; a `.wma` output the run would encode into is refused (#517).** The audio
  extensions the skill reads were wider than the ones it had a codec for, and the rest were taken
  for a video container: `cut.py` (except a stream copy of PCM), `audio.py`, `silence.py` and
  `loudness.py` given `-o x.aiff`
  (or `.aif`, `.caf`) failed inside ffmpeg (`kind: ffmpeg`) after a dry run had planned it, an
  audio `join.py` refused it as a video container and `render.py`'s podcast delivery as a copied
  `.mp4`. They are written as 16-bit PCM (`pcm_s16be`, the AIFF and CAF muxers' own codec; a
  stream copy keeps a PCM source's), lossless like `.wav`, so a bitrate is refused for them. (`cut.py --accurate` reports `precision: sample` for them, as for `.wav`.) `-o
  x.wma` completed, verified, with H.264 and AAC in an ASF file; a run that would encode into `.wma`
  is now refused as `kind: input` (reason `output_extension_unsupported`, a hint naming the
  extensions the tools write), dry runs included, whether the name came from `-o` or a `.wma`
  input's default, and before `loudness.py`'s and `silence.py`'s measuring pass. A stream copy of
  WMA sound into `.wma` (`cut.py` without `--accurate`, `--segments` too, and `metadata.py`) is
  kept, as it was; a copy that `cut.py`'s length check would re-encode is refused instead, the
  copy removed (`--tolerance -1` keeps it). A copy that fails leaves the file `--overwrite` named untouched. A `render.py` project is
  refused where it would write a `.wma`: a single uncut WMA clip no stage touches is delivered as it
  was, and a `--stop-after` preview is not refused for a delivery it does not write. Checked on FFmpeg 6.1.1 by probing the written files
  (wmav1 and wmav2 sources).
- **A still picture given to `export.py` or `join.py` is refused as an input, naming `insert.py`
  (#531).** `export.py STILL` wrote one frame (0.04 s) with `verified: true` in each preset tried
  (`youtube`, `reels`, `h265`, `prores`, `copy`, and `prores4444` from an RGBA still; `gif` failed
  in its muxer), and every preset is now refused; `join.py` joined one frame
  under `--transition none`, refused a transition as "too short" (and planned it in a dry run), and
  refused `--copy` as a stream mismatch. Each is now the refusal `cut.py` and the others give a still
  since 3.9.0, a dry run included; `insert.py STILL --duration T` makes the clip. A `render.py`
  project with a still clip meets it through its join or export stage.
- fix: aif, aiff and caf outputs are written, a .wma encode is refused; a still given to export or join is refused (#550)

## 3.9.2

_Automated release: version and notes generated from pull requests merged since 3.9.1._

### Fixed

- **A variable-frame-rate cut lays its frame grid from its start (#538).** `cut.py --start`
  (plain and `--accurate`) and `fit.py --method trim --from-center` conform a VFR picture and
  then drop their seek margin on the output side; the grid was laid from the first decoded frame,
  so the cut landed between two slots and the encoder's rate rounded the picture again. On a
  27 fps average clip `cut.py --start 0.45` showed every flash 24 ms after its beep, `--start 0.2`
  33 ms, and `fit.py --duration 3.1 --method trim --from-center` 24 ms; the grid is now laid
  from the cut (a frame takes the slot its time rounds to and stays until the next frame's
  slot, so a slot inside a gap keeps the frame before it), and the same runs measure -13, -4 and -13 ms
  (the 27 fps grid's own rounding). A constant-rate source and `fit.py --fps` are unchanged.
- **A variable-frame-rate hold or pad at the start keeps its last frame (#538).**
  `freeze.py --at 0` and `pad.py --start` without `--end` conformed after `tpad`'s start pad,
  which passes the clip's end on without the pad, so the conform ended at the last frame's start:
  134 frames of 135 for `--hold 1` / `--start 1` on a 27 fps average clip. A VFR picture is now
  conformed before `freeze.py --at 0` holds it and before `pad.py` pads it (with or without
  `--end`), and the hold or the padding ahead of the clip is whole frames of the delivered rate,
  with the sound delayed by the same frames (`--start 0.5` pads 14 frames, 0.519 s, as a
  constant-rate source pads whole frames of its own rate). Constant-rate sources are unchanged.
  Measured on FFmpeg 6.1.1; CI runs 7.1, 8 and 9.
- fix: a variable-frame-rate cut lays its grid from its start; a hold or pad at the start keeps its last frame (#549)

## 3.9.1

_Automated release: version and notes generated from pull requests merged since 3.9.0._

### Fixed

- **Caches read in a dry run and stored after the inputs changed (#540).**
  - `batch.py --dry-run` serves an item a real run would serve from the cache, as before
    (`cached: true`), but its summary line no longer counts that row's `cut.py` calls as planned:
    they are what the run that stored them measured, and the row has no
    `cut_possible_reencode_reason`. The line now says the planned calls and the cached ones apart.
    `cut_stream_copy` counts both, as a real run's does. A cached row's `verified` under
    `--dry-run` is the stored run's, which the contract now says.
  - `render.py --cache` makes a stage's key again when the stage ends and stores the artifact only
    when it is unchanged. A `--brand` logo or font (or any input) changed while the stage ran was
    drawn, stored under the old file's key, and served once the old file was put back. A stage
    whose key, made again when it ends, is not the key it started with now stores nothing and
    records a `cache_inputs_changed` skip; `batch.py` has done the same since #537. A change that
    is undone before the stage ends, the file's fingerprint restored, is not seen.
- fix: a batch dry run says a cached row's cuts apart from its plans, and render stores a stage only under the key its inputs still have (#546)

## 3.9.0

_Automated release: version and notes generated from pull requests merged since 3.8.23._

### Added

- **`fit.py` says where the picture sits in the frame it wrote (#519).** After a reframe
  (`--aspect`, `--width` or `--height`) the result carries `picture`: the picture's rectangle
  `{x, y, width, height}` in the written frame, `frame_share` (its share of the frame's area),
  `scale` (its width over the source's) and the source pixels `--fit crop` cut on each side
  (`cropped`). It is measured, not judged: ffmpeg runs the frame's own filters on a white and a
  black frame of the source's size and pixel format, and the picture is where the two differ, so
  `--aspect 9:16 --width 360` on a 640x360 clip reports 360x202 at y 218 in a 360x640 frame, as
  the written file has it (no frame of the source is decoded). A picture scaled down with no `--width`/`--height`
  asked gets a note. `subject_framing` stays in `unverified`.

### Fixed

- **A still picture given where a clip with a length is needed is refused as an input (#531).**
  `cut.py` wrote 0.04 s with `verified: true` from `--start 0` and failed as `kind: output` past
  the one frame; `fit.py --duration` refused a speed of 0.00x or wrote one frame as verified
  (`--method trim`); `freeze.py`, `speedramp.py` and `loop.py` quoted a length of 0.000;
  `metadata.py --chapters` failed inside ffmpeg. Each is now `kind: input`, naming the still and
  `insert.py`, which makes a clip of one. `freeze.py --at 0` still holds a still's one frame.
- **`look.py --at` past a still's one frame, and `--compare` past either clip's end, is refused
  (#531).** Both were `kind: output` ("not written"), where a plain clip with a time past its end
  got a `kind: input` refusal; `--compare` checked neither picture's length. `--at 0` on a TGA
  still (which image2 gives a length of one frame) wrote nothing and now shows it.
- **`stabilize.py` takes an RGB source (#531).** vid.stab aborts on RGB (a PNG still, a qtrle
  or RGB `.mov`: `kind: ffmpeg`); both passes now stabilize a YUV 4:4:4 copy, converted to BT.709
  as every SDR RGB re-encode is (an HDR or BT.2020 one by FFmpeg's own conversion, as on every
  other line), and a note says so. The output's pixel format is the encoder line's,
  as before (`probe.video.pix_fmt`).
- **`caption.py --fonts-dir DIR --font NAME` reports the font libass drew with (#531).** With no
  face named NAME in DIR, libass asks fontconfig, and the result said
  `font_used.substituted: false` whatever it got. DIR is now read for the face (`fc-scan`); without
  one, the font is reported as a run without `--fonts-dir` reports it: `substituted: true`, with a
  `font_substituted` fallback, only when fontconfig gives another family. A face counts as found
  only as libass 0.17 matches one: the folder's own files (not subfolders), by family name, or by
  full name for TrueType and PostScript name for CFF. A file is named only for a face in exactly
  the asked style (upright, regular or `--bold`) or one asked by its full or PostScript name; a
  folder holding the family in other styles only gets `file: null` and a note, since libass then
  chooses among those and the installed faces. `font_used` names one face: libass draws a glyph
  it lacks from another face, not recorded.
- feat: fit reports where the picture sits; a still where a clip is expected is refused, stabilize takes RGB input (#543)

## 3.8.23

_Automated release: version and notes generated from pull requests merged since 3.8.22._

### Fixed

- **`cut.py` says when a copied audio extraction leaves out a late sound's lead (#515).** A
  stream copy to an audio file (`-o x.m4a` without `--accurate`) starts at the sound's first
  packet, so for a source whose sound starts after `--start` the silence before it was left out
  and the extraction was early against its picture; the result only said the file was short. An
  `audio_lead_dropped` warning (`{seconds, segments}`) and a note now say how much went and that
  `--accurate` keeps it, in a dry run too (which says, for a lead of `--tolerance` or more, that a
  run re-encodes and pads instead when the copy comes out `--tolerance` or more short). The
  copy itself is unchanged.
- **`crop.py` and `stabilize.py` keep the source's subtitle track (#520).** They left it to
  FFmpeg's default stream selection, which on FFmpeg 6.1 drops an MP4's mov_text track; they now
  keep it as `fit.py` and `color.py` do, and report `dropped_non_av_streams`. Every tool that keeps
  subtitles this way (`fit`, `color`, `crop`, `stabilize`, `graphics`, `overlay`, `audio`,
  `loudness`, `proxy`, `deinterlace`, `denoise`, `redact`, `sphere`, `straighten`, `pad --end`,
  `freeze` of the last frame) now converts a text track to the output container's own format
  (mov_text in MP4/MOV, SubRip in Matroska) instead of dropping it when the container changes. A
  data stream the container refuses beside it (a timecode track into Matroska) still makes the
  retry drop both, reported as before.
- **`overlay.py --fade` fades the layer out when `--end` comes before the fade would finish
  (#517).** With `--end` at or before `--fade` an image layer faded in and vanished at full
  strength; the fade-out is now cut to the layer's window, for image and text layers alike.
- fix: a late-starting sound in a copied extraction is reported, subtitle tracks kept by crop and stabilize, an overlay's fade-out cut to its window (#542)

## 3.8.22

_Automated release: version and notes generated from pull requests merged since 3.8.21._

### Fixed

- **`reverse.py` keeps a variable-rate picture with its sound (#523).** `reverse` gives the
  reversed frames the forward timestamps in order, so a VFR source's gaps stayed where they were
  in forward time and every flash of a 27 fps average clip came 0.19 s after its reversed beep
  (0.23 s late with `--no-audio`, whose picture also ran 74 ms long). The picture is now put on
  the delivered grid before the reversal, each slot taking the last frame that starts before the
  slot ends, so the reversed clip still opens on the source's last frame; the flashes land within
  half a frame of where they belong, with and without sound (FFmpeg 6.1.1). A constant-rate source
  is reversed as before.
- **`speedramp.py`, `fit.py --method speed` and `audio.py --tempo` keep each sound where the
  retiming puts it (#523).** `atempo` lays its first window down without retiming it and sets
  everything after it about half a window early (1024 samples at 44.1 and 48 kHz): 21 ms at 1x
  and 40 ms at 0.5x in `speedramp.py`, 17-25 ms in `fit.py --method speed`, 10-31 ms in `audio.py
  --tempo` and about 100 ms through a chain of two stages (0.3). Each chain is now led by a
  window and a half of silence and a window is cut off after it, so through one stage (0.5x to
  3x) the beeps of a test clip land within 5 ms of their place on average; through a chain below
  0.5x, where a short sound is laid down as several grains, each lands within one atempo window
  (43 ms at 48 kHz) of its place instead of 70-155 ms early. A short sound at the very start
  keeps its level (a first try with half a window faded a 10 ms tone there by 7 dB, or lost it). A 1x
  `speedramp.py` segment is no longer put through `atempo` at all. The `timing.atempo` stages
  `audio.py` reports are unchanged.
- **`freeze.py --at` inside a gap of a variable-rate source keeps what follows with its sound
  (#523).** The picture after the hold came 56 ms (`--at 0.15`) and 93 ms (`--at 2.2`) early
  against its sound on a clip with gaps from 0.1 s and 2.1 s, and the picture ran short. A hold
  inside the clip now conforms the picture as it is decoded and cuts, holds and counts on the
  delivered grid, so every frame of it is there and each flash stays within half a frame of its
  beep. A hold of one frame (`--hold 0.04` at 30 fps, any source) no longer loses that frame and
  runs the rest of the picture a frame before its sound.
- Not changed: in a `render.py` project of several clips, `--export-timeline` still sizes the
  sequence from `frame` while the render reframes the join with `fit` (#526); which of the two
  wins is a decision for a minor release, with the options in `docs/design-decisions.md`.
- fix: variable-frame-rate sources in reverse and freeze, and atempo's early sound in speedramp, fit and audio (#541)

## 3.8.21

_Automated release: version and notes generated from pull requests merged since 3.8.20._

### Fixed

- **The decided items of #510.**
  - A real `render.py` run is refused before its first stage when its `--dry-run` finds that a
    stage needs a filter or an encoder this ffmpeg build lacks, with the document the dry run gives
    (kind, message, `reason: filter_missing` or `encoder_missing`, `details`, hint, `stage`). It cut and fit the
    footage first and failed at the stage that needed the filter (`--template reels --title T` on a
    build without drawtext ran `fit.py` before `graphics.py` was refused). A real run now runs its
    own dry run first, about a second for a template render. `waveform.py` with `--title`,
    `--srt` or `--text` does the same: it encoded the visualisation before its title stage was
    refused.
  - `cut.py --dry-run` says that a planned stream copy may still be re-encoded: the new
    `possible_reencode_reason` lists the `reencode_reason` values a real run may add to a plan of
    `mode: copy` (`tolerance` where the copy is judged by its written length, since the dry run
    does not know where a single copy lands; `copy_failed`, `stream_lost`, and `concat_fallback`
    for a `--segments` copy join) or `smart` (`smart_fallback`), and a `notes` line says the same.
    It is `[]` in a real run. The dry run still reads no packets for a single segment.
    `batch.py --dry-run`'s summary line says its stream copies are planned, not that they stayed
    lossless.
  - `look.py` on an HDR source in a build without zscale stays a refusal (`filter_missing`, dry and
    real); a test now pins it.
- **The four #429 items of #510, as decided.**
  - `batch.py`: a step that names no `{out}` (and no `-o` of its own) but writes its default output
    is refused (`kind: input`, `reason: step_writes_without_out`, naming the file) and the batch
    stops at that item; the later rows are `skipped: "recipe_refused"`. `metadata.py {in}` as a first
    step wrote `<stem>_meta.mp4` beside the source, the next step read the untagged source, the run
    completed verified, and the next run took the new file for an item. A dry run says so with
    nothing written; a real run has written that one file and says where. A step that only reads
    (its `output` is null: `check.py`, `probe.py`) is unchanged.
  - `render.py` delivers the SRT its captions stage generates from a `captions.text` cue file as
    `<output>.srt` (`caption_srt`), guarded with the output before the first stage; it was removed
    with the work directory. It is not delivered, with a `caption_srt_not_delivered` skip, when the
    stage came from `--cache` or the export trimmed the delivery (its cue times would be wrong).
    `batch.py` names a side file a step before the last wrote beside its intermediate (a
    `batch_side_file_not_delivered` skip) instead of losing it without a word.
  - `batch.py`'s cache keys a side input a step builds from the first step's `{in}`
    (`--image {in}.png`) by its content, per item: an edited file was served its old output. One
    built from a later step's `{in}` (an intermediate) cannot be keyed, so that item always runs
    (`cache_miss.reason: side_input_unresolved`). `render.py --cache` also keys the logo and font file
    a stage's `--brand` file names: a font replaced under the same name was served from the cache.
  - An interrupted render says what it kept: Ctrl-C during the export's `--normalize` loudness pass
    reported "nothing was written" with the export's file at the output path; the file is now named
    as kept, unverified (`output`), while a file that was there before and that the stage did not
    change is not claimed. The work directory's files are no longer listed as "still on disk" when
    the directory is removed at exit. A `batch.py` row stopped in its last step names such a file
    as `kept`.
  - A second signal during the stop (Ctrl-C reaches the whole process group, and the parent then
    sends SIGTERM) is ignored instead of raising from inside the cleanup the first one started; it
    left the output lock and its `.takeover` file beside the output.
  - From the review of #537: the up-front check of a render (and `waveform.py`) ran when the input
    came after `--` (its `--dry-run --json` were appended after it and refused, and the check was
    skipped); `batch.py` steps, an executed plan and the MCP server's raw `argv` put the flags they
    add before a `--` too, where a batch step with `--` was refused. `--srt FILE:LANG` in a batch step
    is keyed by FILE (the whole token was hashed as a path that does not exist). A batch cache entry
    stored before the `{out}` check, for a recipe with a step that names no `{out}`, is not served
    once (`cache_miss.reason: entry_predates_output_check`), so such a recipe meets the refusal. A
    stopped `project` recipe item names a delivery its render kept (`kept`). A second signal to
    `batch.py` keeps the first one's exit code and report. A render whose `--work` holds the output
    watches the export too. `cut.py --dry-run` names `tolerance` for an audio-only copy as well.
  - From the second review of #537: a batch step's `--brand` file (literal or built from `{in}`) is
    keyed with the logo and font file it names, as a render stage's and a project recipe's are. An
    item whose source or a side input changed while it ran is not cached
    (`batch_cache_inputs_changed`): it was stored under the key made before, and restoring the old
    file served an output made from the changed one. A stop after a render delivered its SRT reports
    the video as `output` (the SRT is still named as kept). `batch.py --dry-run` rows carry
    `cut_possible_reencode_reason`, which the summary line points at.
- fix: the decided items of #510 (render's up-front filter check, cut --dry-run's copy note, batch and render leftovers of #429) (#537)

## 3.8.20

_Automated release: version and notes generated from pull requests merged since 3.8.19._

### Fixed

- **`waveform.py --brand` reads a brand colour that starts with a digit, `examples/brand.json`'s
  included (#535).** It copied the brand's colours into `--color` and `--background` as
  written, and the colour check took bare hex only when it started with a letter, so the example
  brand's background `0B1D2A` and the default `101418` were refused (`kind: input`), and
  `render.py`'s audiogram stage with a brand failed with it. waveform.py now reads a brand colour as `caption.py` and
  `graphics.py` do (six hex digits, with or without `#` or `0x`); a brand colour that is a name
  or eight digits is refused there, as those tools refuse it.
- **A colour flag takes six or eight bare hex digits whatever the first one is (#535).** The
  flags `validate_color()` checks (`--pad-color`, `--background`, `--font-color`, ...) refused
  `0B1D2A`, `0B1D2AFF` or `0B1D2A@0.5` although FFmpeg reads them; `FF6A00` passed. Seven digits
  after `0x` or `#` passed the check and failed inside ffmpeg after a dry run that completed;
  they are now refused, `kind: input`, like any other value that is not a plain colour.
- fix: a brand colour that starts with a digit is read by waveform.py and by the colour check (#536)

## 3.8.19

_Automated release: version and notes generated from pull requests merged since 3.8.18._

### Fixed

- **An output named like a file the run reads but does not hand to ffmpeg as `-i` is refused
  (#522).** `sync.py REF SECOND --trim-second --overwrite` replaced REF when REF was named
  `SECOND_synced.mp4` (the default output name) or given as `-o`: the command reads SECOND alone,
  so the output-is-input guard never saw REF. The same held for `cut.py --snap-source`,
  `metadata.py --chapters`, `graphics.py` and `overlay.py --brand`/`--font-file`, `silence.py
  --words`/`--filler-words` and `join.py --list`. Each is now refused, `kind: input`,
  `reason: output_is_input`, before anything is written and in a dry run.
- **`verify.py` no longer replaces an existing `<stem>_cues.txt` in `--out` without
  `--overwrite` (#522).** The caption step fails on it (`reason: output_exists`) and the file is
  left as it was; a link or a folder at that name is never written through. A `--report` that
  names a file the steps write is refused before any step runs (`reason: output_path_taken`); it
  replaced that file with the Markdown.
- **A blurred pad on a small frame no longer fails inside ffmpeg (#527).** `fit.py --fit blur`,
  `--pad-fill blur` and `waveform.py --image-fit blur` gave the chroma planes the luma's blur
  radius, which a 4:2:0 frame's half-size planes cannot hold (a 160x120 source to 9:16: "radius 20
  ... must be <= 17"). `redact.py`'s blur assumed 4:2:0 and failed on a 4:1:1 or 4:1:0 source.
  The chroma radius is now measured on the planes' own size; on a frame large enough the output
  is unchanged.
- **`fit.py --smooth interpolate --fps N` makes its in-between frames at N (#527).** They were
  made at the source's rate and then repeated to reach N: a 2x slow motion to 60 fps from 30 had
  every other frame a copy. A VFR source whose speed change conforms the picture now says so on
  stderr, as one conformed by the fps filter does.
- **`sequence.py` refuses a frame that does not decode (#529).** Only the first frame was probed;
  a later file named as an image that is not one (a text file called `.png`, a truncated PNG) was
  left out while the frame before it was shown in its place, and the run reported success. Every
  frame is decoded once before the encode (ffprobe, so a dry run checks too) and the run is
  refused, `kind: input`, `reason: still_unreadable`, naming the frames. When ffprobe cannot read
  the frame list back, a note says the frames were not checked and the encode runs.
- **A side file named like a brand file's font or logo is refused (review of #534).**
  `graphics.py --write-ass`, `caption.py --write-srt`/`--write-ass` (and its `--plan`), and
  `render.py --template --write-project` with `--overwrite` replaced the brand's `font_file` or
  `logo` with the text they write; only the brand file itself was guarded.
- fix: sync --trim-second and other side inputs as outputs, the blurred pad on a small frame and sequence's bad frames (#534)

## 3.8.18

_Automated release: version and notes generated from pull requests merged since 3.8.17._

### Fixed

- **What was left of the old grouped issues #402, #403, #404 and #429 (#510).**
  - `broll.py --insert` with a still picture and a `--from` past 0 shows it for the whole
    cutaway; A showed instead, since the still is one frame at 0 and the trim kept nothing (with
    `--from 0` it was one frame through 3.8.11; 3.8.12 holds B's last frame), however short the
    window, and a still that image2 gives a one-frame duration (a TGA) is not refused as too
    short. `grid.py` with a
    still as one cell fills that cell for the grid's length; the still was counted as 0 s, so the
    grid was 0 s long and
    the run ended in a traceback; with a still as the first cell and no `-o`, the grid is named
    `.mp4`. A grid of stills only is refused, naming `insert.py`.
    `overlay.py STILL --image LOGO` (a still as the main picture) writes one picture; it ran until
    its timeout, since `-shortest` never ended the looped layer over a main without a duration.
  - A font file that is not there or is not a font is refused (`kind: input`) by `overlay.py
    --text` and `graphics.py`, from `--font-file` or a brand file's `font_file`, and by
    `caption.py --mode burn` from a brand file's `font_file` (not by `graphics.py --template
    progress`, which draws no text, nor by `caption.py` with no input video, which writes only the
    SRT). On FFmpeg 6.1.1 the text was drawn in a
    fontconfig default face and the result said `font_used.substituted: false`.
  - A brand file key that no tool reads is refused (`kind: input`, with the nearest known key),
    in every block, as render.py refuses an unknown project key. A misspelt key (`"safe_margn"`,
    `"colours"`) was dropped and the default drawn. `loudness`, which no tool reads and the shipped
    example carried until 3.8.8, is not refused: it gets a note. A brand file that relied on an
    ignored key being accepted now fails until the key is removed.
  - `report.py --pack` takes only the table `render.py --template all` writes (its five columns,
    its delimiter row under them, five cells in every later row, the first table in the file);
    any Markdown with a table was rendered as a
    pack and reported `verified: true`.
  - A test now pins that an output with no integrated loudness gets a `loudness` step that is not
    ok and says `not_measured` (the behaviour since 3.6.7).
- fix: leftovers of the audit, the open items of #510 (#532)

## 3.8.17

_Automated release: version and notes generated from pull requests merged since 3.8.16._

### Fixed

- **Shared code and the MCP server: the fourteen open items of audit #465.**
  - A file with an image name that ffmpeg cannot decode as one (a text file named `.png`) is
    refused as `kind: input`, `reason: still_unreadable` (A184) wherever a tool probes it (every
    input but `sequence.py`'s frames after the first). `probe.py` reported
    it as a 0x0 picture and exited 0, `check.py` and `insert.py` died with a traceback and no JSON,
    `overlay.py --image` with one had not finished after 120 s on a 2 s clip, and the other
    tools failed inside ffmpeg or with a misleading refusal.
  - `render.py` runs a plan recorded with `--json-brief` (A181); it crashed on the brief
    document's command count. A new plan no longer records the flag.
  - A sibling script past its outer ceiling (a `render.py` stage, a `batch.py` step, an MCP call)
    is sent SIGTERM and killed only if it has not exited 15 s later (A183). The SIGKILL left its
    partial output under the final name and its output lock behind. `verify.py`'s per-step
    `--timeout` stops a step the same way (found by the sweep: each timed-out step left its partial
    output and lock in `--out`), and so does a SIGTERM or Ctrl-C to `verify.py`, which used to exit
    and leave the step running. On Windows, where no handler runs, the tool and its ffmpeg are
    killed together with `taskkill /T /F`; its lock and partial output stay (the next run takes the
    lock over, and refuses the partial output unless `--overwrite`). Without taskkill only the tool
    is killed.
  - An unknown colour name (`grey`; ffmpeg's is `gray`) is refused before ffmpeg runs, dry runs
    included, for every colour flag `validate_color()` checks (A189); it failed inside ffmpeg as
    kind ffmpeg.
  - Every still with a `%` in its name is read as that one file (A7): the emoji overlay PNGs of
    `caption.py` and `graphics.py`, and the stills `grid.py`, `broll.py` and `join.py` take, went
    to image2 without `-pattern_type none`, which opened `st1.png` for `st%d.png`. `run()` now adds
    it to every such input.
  - A hard link to the input given as the output is refused as `output_is_input` (A5), as is the
    input's name in another case on a case-insensitive volume (not measured here); `--overwrite`
    replaced it. The side-file guards compare files the same way, and `caption.py` refuses such an
    `-o` before it writes its SRT or ASS.
  - Two runs that find the same stale output lock no longer both take it over (A186): the lock is
    judged, removed and replaced inside a section the OS holds (`flock`, `msvcrt.locking`), which
    a paused run keeps and a killed one releases, and a run removes its own lock at its end there
    too. Where the filesystem has no OS file lock, a stale lock is refused with a note to delete it
    by hand. A new lock holds its pid from the moment it exists (it was briefly empty, which reads
    as stale), and on Windows a finished process whose handle is still open no longer counts as a
    live holder.
  - `batch.py` leaves no `out/` or `out/.work` behind when it refuses a run before any item starts
    (`--jobs`, an output collision) or matches no file (A187), and `verify.py` no new `--out` folder
    when its `--report` is refused (found by the sweep).
  - `caption.py` wraps a cue with a very long hyphenated word in time linear in its length (A11);
    a 1 KB word took seconds and 4 KB minutes.
  - `metadata.py --auto-chapters` refuses a `--chapters-out` or `--description-out` at the default
    output name (A6); the chapter text replaced the video it had just written.
  - `render.py` keeps a stage command whose argument holds a line break (a two-line `--title`) as
    one command (A4); it became two records, the second passed on as prose.
  - MCP: a failed call carries its failure document in `content` as well as `structuredContent`
    (A22), which protocol 2024-11-05, the one the server negotiates, does not have. `ping` and the
    other requests are answered while a tool runs, and `notifications/cancelled` stops the call it
    names, with no response sent (A24): on POSIX its tool removes its partial output; on Windows
    its process tree is killed, as on a timeout above. Calls still run one at a time, in order, and
    the next starts only once a cancelled one is stopped. Only a `"jsonrpc": "2.0"` notification
    cancels. The tool specs are built once, before the first call: a `tools/call` and a
    `tools/list` on a fresh server could run a tool's `main()` for real. The `hdr` prompt's
    `strip_dovi: true` gives the `--strip-dovi` recipe (A23); it was taken and changed nothing.
- fix: shared code and the MCP server, the open items of audit #465 (#530)

## 3.8.16

_Automated release: version and notes generated from pull requests merged since 3.8.15._

### Fixed

- **A variable-rate source is conformed by the `fps` filter, and its picture stays with its sound
  (#512).** The re-encoding tools that conform a VFR source through `cfr_args` (`broll`,
  `caption`, `color`, `crop`, `cut`, `deinterlace`, `denoise`, `export`, `fit`, `freeze`,
  `graphics`, `loop`, `overlay`, `pad`, `proxy`, `redact`, `sphere`, `stabilize`, `straighten`) left the conform to the encoder line's `-fps_mode cfr -r`, which let a frame fall
  up to about two frames behind its slot before it dropped one: on a 30 fps clip with frames
  dropped to an average of 27 fps, flashes came out 18 and 56 ms after their beeps and the picture
  ran 74 ms longer than the source's. The `fps` filter now takes the nearest frame for each slot,
  and on that clip each of those tools wrote every flash 18-19 ms after its beep, within half a
  frame (FFmpeg 6.1.1). `speedramp.py` and `freeze.py` inside the clip closed their graph on the
  source's nominal rate and let `-r` resample it (`speedramp.py`'s flash after a slowed segment
  came 74 ms late, 114 ms against the sound); they close on the delivered rate. `freeze.py` counted a VFR hold in average-rate frames spaced at the nominal rate (0.9 s of
  picture against 1 s of sound for `--hold 1`). `fit.py --method speed` puts its retimed picture
  back on the grid the same way (a 1.11x speed-up of a constant-rate clip showed each flash 50 ms
  late); with `--fps` it goes straight to the rate asked (a 2x speed-up of a 30 fps clip to
  `--fps 60` went through `fps=30`, keeping 60 of its 120 pictures, then `fps=60`). The rate
  comes first in a `-vf` that is a split/overlay or maskedmerge graph (`fit.py --fit blur` and
  `--pad-fill blur`, `export.py`'s pad with `--pad-fill blur` or a `--pad-color` with chroma),
  after any retiming: FFmpeg 6.1's overlay ends at its last frame's start, and an `fps` filter
  after it lost that frame (`export.py --preset reels --pad-fill blur` wrote 119 frames of a 4 s
  30 fps picture, `fit.py --fit blur --fps 60` 238 of 240, `--fit blur` on the 27 fps clip 107
  of 108). `speedramp.py` gives each segment the frames between its retimed ends on the whole
  output's grid and joins the picture and the sound by separate concats: each segment's own
  length rounded to the grid drifted, eight 0.5 s segments at 1x of the 27 fps clip ran 4.148 s
  and put the last flash, and its beep, at 3.630 s for 3.5. The joined picture's timestamps are
  then rebuilt from its frame count: FFmpeg 6.1.1's video-only concat gave a one-frame segment
  no length, and three of them in a row (`0-0.1:3`, `0.1-0.2:3`, `0.2-0.3:3` on a 30 fps clip)
  put the rest of the picture a frame before its sound. Not changed: `speedramp.py` puts
  its sound 21-40 ms early (atempo, also on a constant rate), a `freeze.py --at` inside a VFR
  gap writes the picture after the hold early, and `reverse.py` still shows a reversed VFR
  picture late (0.19 s on that clip); the three are filed as #523.
- **`overlay.py` places an `--image` or `--video` layer at the pixel its position names (#512).**
  `overlay` puts a layer on a 4:2:0 picture on the chroma grid, so `--position 11,13` drew the
  logo at 10,12, and a right-aligned, bottom-aligned or centred layer whose position came out odd
  moved one pixel left or up. The layer gets a transparent column or row where its position is
  odd and is overlaid at the even one before it, so its luma lands where asked; the chroma sample
  on that edge is shared with the pixel outside it. A dry run whose input does not exist yet
  plans the old graph (no size to compute the position from). `--text` was already exact. An
  `--image` that stores non-square pixels (a PNG's pHYs) is made square at its display aspect
  first, as a `--video` layer is: its position was computed from its displayed size while it
  was drawn at its stored one (a 100x100 PNG at SAR 2:1 drew 100 px wide at x=120 of a 320 px
  main for `--position top-right --margin 0`).
- **`fit.py --fit crop` keeps the edge or the centre `--crop-x`/`--crop-y` names (#512).** `crop`
  floored the computed offset to the chroma grid, so over an odd margin `--crop-x 1` kept a column
  of the margin and lost the source's last one, and a centred crop sat a pixel off. The scaled
  frame's margin is now a multiple of 4 (at most 3 px wider on the cropped axis) and the offset
  is computed to even, as `straighten.py --fit crop` does. An anchor whose offset is not even
  (`--crop-x 0.25` over a 36 px margin asks for 9 px) gets the even one nearest it, and a
  `notes` line names the axis, the offset asked and the one applied.
- **`render.py --export-timeline` sizes a one-clip sequence by the project's `fit` object
  (#506).** The render's fit stage reframes with the `fit` object's aspect, mode, sides and rate
  and takes the frame's only where it has none; the export read the frame alone, so frame 16:9
  with `fit` 1:1 rendered a square and exported a 16:9 sequence. A `fit.aspect` or `fit.fit`
  that fit.py refuses is refused by the export under its own name. A project of several clips
  is unchanged (its join is sized from the frame first; which of `frame` and `fit` wins there is
  deferred, see `docs/design-decisions.md`).
- fix: a VFR conform keeps the picture with its sound; odd overlay and crop positions land where asked; the timeline takes the fit object's frame (#525)

## 3.8.15

_Automated release: version and notes generated from pull requests merged since 3.8.14._

- fix(export): convert extracted alpha to limited-range key luma (#524)

## 3.8.14

_Automated release: version and notes generated from pull requests merged since 3.8.13._

### Fixed

- **`verify.py` never writes over another of its inputs** (review of #521). The names it
  generates (`<stem>_cut.mp4`, `_acc`, `_fit`, `_cap` with its `.srt`/`.ass`, `_cues.txt`, ...)
  were checked by each step against its own input only, so `verify.py FOLDER --out FOLDER
  --overwrite` with `clip.mp4` and `clip_cut.mp4` in it replaced `clip_cut.mp4` with the cut of
  `clip.mp4` and then verified the replacement. Every name is checked against every input, a link
  or another case of the name included, before anything is written: `kind: input`,
  `error.reason: output_is_input`, naming both paths. `batch.py` already refused this (#428).
- **`--json-brief` alone prints the JSON document on every tool** (review of #521). It implies
  `--json`, but the tools that branch on `--json` themselves did not see it: `probe.py --field`
  printed a bare string or an empty line, `check.py` its text table, `report.py` the document and
  then a bare path, `verify.py` its Markdown report and no document, and `cropdetect.py` and
  `silence.py --list` a bare document with no `status`.
- **`redact.py --blur-strength 1` blurs colour too** (review of #521). The chroma radius was half
  the luma radius rounded down, 0 at strength 1, so detail carried by colour alone stayed
  readable; it is at least 1 wherever the chroma plane can hold it (a region 6 px or more on its
  short side).
- **The agent eval notices a second edit and refuses a run folder it would see** (review of
  #521). `evals/run_agents_25.sh` compared `git status` alone, so a run that edited a tracked file
  already modified, or an untracked file already there, went unreported; the checkout's state now
  adds the tracked files' diff against `HEAD` and the untracked files' hashes. A `RUN_DIR` inside
  the checkout that git does not ignore is refused (exit 2) before anything is staged: the run's
  own transcript read as a change to the checkout.
  The state also carries `HEAD` and the index, so a run that commits or only stages its edit is
  seen; an untracked link is its target's name (a dangling one no longer fails the snapshot); and
  a snapshot that cannot be taken stops the script (exit 3) instead of comparing equal to another
  failed one.
- **A BT.2020 source with no transfer tag is no longer written as HLG** (#463 A153). probe reads
  BT.2020 primaries with no transfer tag as "BT.2020 SDR", and every re-encode on the 10-bit line
  (x265, SVT-AV1, libaom, ProRes, VideoToolbox) tagged the output `arib-std-b67`. It is tagged
  `bt2020-10`, the SDR curve BT.2020 defines, and reads back as BT.2020 SDR. A Dolby Vision
  source with no transfer tag keeps the HLG tag it had.
- **`color.py --to-sdr --force` on a file that is not HDR** (#463 A161). The note said "tone-mapped
  untagged input as PQ" for every such file, a BT.709-tagged one included, which the chain reads
  as BT.709; it now names the transfer and primaries the chain read the file as. On a file with no
  colour tags at all the run failed as `kind: ffmpeg` (zscale on FFmpeg 6.1: "no path between
  colorspaces"); a frame missing a tag is labelled with what the chain assumes first.
- **`fit.py --method trim` from the start keeps subtitle and data tracks** (#463 A158): it added
  `-ss 0.000`, which the tool treats as moving the timeline. A trim with `--from-center` still
  seeks and drops them, as decided.
- **An `-o` without an image extension is a stem in every `look.py` mode** (#463 A159): `--compare`
  and the contact sheet used it verbatim and failed as `kind: ffmpeg`; they now write
  `<stem>_vs_<other>_<i>_<t>s.png` and `<stem>_sheet.png`, as `--at` already did.
- **A media output with no file extension is refused before ffmpeg runs** (the sweep of A159).
  Every tool that writes media handed it to ffmpeg, which failed as `kind: ffmpeg` ("Unable to
  choose an output format"), and the dry run said completed. It is `kind: input`,
  `error.reason: output_extension_missing`, dry runs included, unless the command names its format
  with `-f`. Side files (a report, an SRT) are not checked; `look.py` takes such an `-o` as a stem.
- **`proxy.py` never writes a proxy wider than its source** (#463 A162): the default `--width 640`
  upscaled a smaller source, and a `--scale` that rounded to 0 became `scale=0`, which FFmpeg reads
  as the source's width. The width is capped at the source's (even) width and floored at 2, with a
  `notes` line when either applies.
- **`sphere.py`'s default view has square pixels** (#463 A163): `--v-fov` defaulted to 60 whatever
  `--h-fov` and the frame were, and 90 x 60 at 16:9 squashed the view 2.6 % vertically. Without
  `--v-fov` the vertical field of view now follows from `--h-fov`, `--width` and `--height`
  (58.7 at the defaults); a pair given that is not square-pixel is drawn as given, with a `notes`
  line.
- **`stabilize.py --zoom` is the only zoom** (#463 A156): vidstab's own "optimal zoom" was always
  on, so `--zoom 0` did not keep the original framing and `--crop black` rarely had an edge to
  fill. The default output now keeps the framing and shows the edges stabilizing reveals.
- **The youtube presets stay within YouTube's frame-rate limit** (#464 A115): they keep the
  source's rate, so a 120 fps source was exported at 120 fps and `check.py --platform youtube`
  failed it. A source above the platform's `fps_max` is exported at its rate over the smallest
  whole divisor within the limit (120 to 60, 119.88 to 59.94, 100 to 50), with a `notes` line.
- **`export.py --max-mb` with `--normalize` stays within the size it was encoded to** (#464 A112):
  the loudness pass re-encoded the sound at 192k (raised to 256k or 320k on a true-peak overshoot)
  against a budget built on the preset's 128k. Under `--max-mb` it runs at the preset's bitrate.
- **`probe.py --field` prints JSON, not Python** (#464 A123): a boolean, a missing field or an
  object came out as `True`, `None` or `{'codec': ...}`. A string is printed as itself and any
  other value present as JSON; a missing field is still an empty line, as it always was. With
  `--json` or `--json-brief` every line is JSON (a string is quoted, a missing field is `null`).
- **`verify.py` keeps its outputs apart and where it says** (#464 A121, A119, A120). Two `clip.mp4`
  and a `clip_1.mp4` were given the output stem `clip_1` twice; an indexed stem now skips every
  stem already taken, compared case-folded. `--overwrite` and `--fast` reach every step, so a
  rerun into the same `--out` replaces the earlier outputs instead of failing every step.
  `--keep` without `--out` kept nothing (the temporary folder was deleted at exit) and named no
  folder; it keeps the outputs in a new folder, named in the new `out_dir` (also set for `--out`,
  `null` when the outputs were deleted) and on stderr.
- **One tool's contract without the other 41** (#467: A220). SKILL.md and `references/flags.md`
  sent an agent to `contract --json`, about 950 KB, for one tool's `dry_run`. `contract --json
  --tool NAME` keeps only the named tools under `tools` (repeatable; `cut` or `cut.py`), in the
  order given, and every other key as it is: about 55 to 85 KB for one tool. An unknown name is
  refused (exit 2) with the list of tools; the two pages now name the flag.
- **`verify.py` walks every media extension the skill reads** (#467: A218). A folder argument
  skipped `.ts`, `.3gp`, `.wmv`, `.gif`, `.ogg`, `.opus`, `.aif`/`.aiff`, `.caf` and `.wma`: verify
  kept a list of its own. It uses `_common`'s list less the stills, as `batch.py` does.
- **The npm package no longer ships Python bytecode** (#467: A222, A27, A36). With npm 10,
  `package.json`'s `files` wins over `.npmignore`, so a checkout that had run the tests packed
  59 `scripts/__pycache__/*.pyc` files carrying the machine's paths. `files` ends with negated
  entries for them, and `tests/release_check.sh` fails a tarball that has one.
- **Dead code and unused imports in the runtime** (#467: A224): 39 unused imports, the unused
  `loudness.py` loudnorm string and `graphics.py` list, and two functions nothing called
  (`_platforms.has_frame`, `_contract._ff_list`) are gone, and a test fails on an import a shipped
  module never uses.
- **The gallery prints the command its picture was made with** (#467: A243, A244).
  `cropdetect_crop` read the rectangle from the wrong level of cropdetect's document and cropped a
  hard-coded one labelled "detected"; `scenes_highlights` printed a cut list (`0.00-1.50,4.00-5.50`)
  the build never ran. Both run the measured value, `docs/demos.md` prints the one the build
  measures (`0.00-2.00,2.00-4.00`), and a build that measures anything else stops.
- **The agent eval runs the shipped skill and notices a changed checkout** (#467: A271, A274).
  `evals/run_agents_25.sh` linked the whole repository in as the skill, the eval's answer keys
  included, and with every permission check off a run could edit the tracked tree unnoticed. It
  installs the skill with `bin/install.js --dir`, and exits 1 naming the runs during which the
  checkout's `git status` changed.
- fix: audit #463, #464 and #467 open items across media tools, delivery and packaging (#521)

## 3.8.13

_Automated release: version and notes generated from pull requests merged since 3.8.12._

### Fixed

- **`audio.py --duck-amount` is the depth in dB** (audit A134). It was a sidechain compressor's
  ratio (`max(2, amount/3)`), so 0 and 3 ducked the same 9.7 dB on the test's speech and 60
  ducked 18. The bed is now lowered by the amount under speech and left at its level in the
  pauses (a sidechain gate keyed by the speech; measured 3.0, 12.0 and 30.1 dB for 3, 12 and 30),
  also when the voice track starts with digital silence. The result's `duck.ratio` is the gate's
  (9000); `--duck-threshold`, `--duck-attack` and `--duck-release` keep their meaning.
- **`audio.py --limit` and `--voice strong`'s limiter hold their ceiling with `--music` or
  `--effects`** (A129): they ran on the voice before the beds were mixed in, and
  `--limit-ceiling -6` wrote a 0 dBFS file. With a bed they run on the mix, before it is
  encoded; a lossy output can still peak over the ceiling (`loudness.py` measures the written file).
- **`audio.py --music-fade-out` fades a bed shorter than the output** (A142) at the bed's end; it
  was timed on the output's end, after the bed had stopped at full level. A `--music-loop`ed bed
  is faded at the output's end, as before.
- **`audio.py --bitrate` and `loudness.py --audio-bitrate` reach an audio output's codec** (A143):
  `.m4a`/`.aac` were 256k and `.mp3` `-q:a 0` whatever was asked. Given, the rate replaces the
  extension's setting (`.mp3` is then CBR); not given, nothing changes. `.wav` and `.flac` refuse
  it (`kind: input`). `loudness.py` reports an unpinned `.m4a` as the 256k it is written at (it
  said 192k), its overshoot retry for one is 320k (it re-encoded at 256k), and a pinned rate is
  reported as `audio_bitrate_used` for `.mp3`/`.ogg`/`.opus` too.
- **`audio.py --help` gives the dynamics filters' own defaults in dB, and a knee's whole range can
  be asked for** (A135): the compressor threshold default is -18.06 dB (not -12.4), the gate's
  range -24.26 dB (not -6.1), and `--comp-knee`/`--gate-knee` take 0..18.06 dB, the filters'
  linear 1..8 (default 9.03 dB); they took 1..8 dB, linear 1.12..2.51.
- **`sync.py`'s confidence no longer takes the peak's own neighbour as the runner-up** (A126): an
  exact match read 0.59 and a tie between two offsets 0.50. A file against itself or a shifted copy now reads
  above 0.95 on the test's bursts, and a tie at most 0.5. `multicam.py`'s confidence is the same measurement. The benchmark figures in
  `references/scripts.md` were measured before this and were not re-run.
- **`sync.py --help` states the correction the code applies** (A133): a positive offset delays the
  second file; the help said it is shifted earlier.
- **`multicam.py --switch` refuses ranges that overlap** (A132, `kind: input`, a dry run too):
  both were rendered, so the overlap's picture played twice and every later cut ran behind the
  sound.
- **`multicam.py --fix-drift` retimes a drifting camera's picture with its sound** (A130): the
  sound was resampled to the reference clock and the picture was not, so a 2000 ppm camera's
  59 s range ran 0.12 s long and the next cut came four frames late. `--write-project`'s clip of
  a retimed camera carries the ratio as `speed`, so render.py plays it as long as the direct render does.
- **`scenes.py --highlights` ranges start at or after their scene's cut** (A139): a window could
  start on the 0.5 s grid point before it, up to 0.5 s into the previous shot. The start and end
  are rounded inward to the hundredth they are written in.
- **`scenes.py --sheet` with thousands of scenes is written** (A138): its select expression passed
  Linux's 128 KiB argument limit at about 2,400-3,000 scenes and the run ended in an OSError
  traceback with no JSON. A filter graph over 100,000 characters (8,000 on Windows) in a command
  the shared runner's `run()` or `run_analysis()` starts is now handed to ffmpeg in a temp file;
  the recorded command keeps it inline. Run here on FFmpeg 6.1 only (`-filter_script:v`,
  `-filter_complex_script`); 7.0 and later get `-/filter:v`, `-/filter_complex`, not run here.
  The sheet no longer selects with one expression a scene long: FFmpeg 7.1 and later refused the
  3,000-term one (ENOMEM while parsing it). The scenes are dealt to branches of at most 64 terms,
  each a balanced sum, merged back in time order (`interleave`).
- **Decoded audio for analysis takes 4 bytes a sample, not ~32** (A140): `scenes.py` held a list
  of Python floats for the whole file (~2.3 GB an hour by default), as did `multicam.py --switch
  energy` per camera, `sync.py`, `cut.py --snap beats` and `loop.py`'s seam check. The values are
  the same; the decode is still held whole.
- **The beat grid keeps its refit when the tempo sits on a `--beat-range` bound** (A146): 90 BPM
  under `--beat-range 60-90` was measured 89.76 BPM and ended 80 ms off a 30 s click track
  (`scenes.py --beats`, and `cut.py --snap beats` through the same grid).
- **`waveform.py` of an audio input writes `<name>_waveform.mp4` by default** (A137): a `.wav`
  input failed in the WAV muxer and a `.m4a` one got an H.264 video named `.m4a`. `-o` with an
  audio extension is refused (`kind: input`).
- **`silence.py` keeps no margin where there is no speech** (#462 A40). A silence that starts where
  the sound starts, or runs to where it ends, is removed from the file's start or to its end. It
  used to keep `--margin` there as a piece of dead air of its own, with a jump cut after it; FFmpeg
  6.1 closes a trailing silence at the end of the file, so the last one kept its margin too.
- **`silence.py --edl` is written once the cut exists** (#462 A41), like `--timemap`: a run refused
  for an existing `-o`, `-o` the input or nothing kept left an EDL that then blocked the corrected
  retry. The same for `scenes.py --highlights --edl` beside a refused or failed `--sheet`, and
  `multicam.py --edl` / `--write-project` beside a failed render.
- **`silence.py`'s `cut_points` are measured on the file's clock** (#462 A42): with a sound that
  starts late, each level was read that far after the cut.
- **`silence.py` never keeps a range before 0** (#462 A43): with a picture that starts after the
  sound off its frame grid, the first bound of `keep`, `--edl` and `--timemap` could snap to a
  negative time, and `cut.py --segments` refused that EDL.
- **`silence.py --list` / `--filler-list` with an audio `-o`** report the ranges the audio run
  cuts, not frame-snapped ones (#462 A48).
- **`silence.py --max-cuts` counts removal ranges, as its help says, and no longer refuses
  `--list` or `--filler-list`** (#462 A49). Its refusal names the likely cause (a threshold that
  catches speech) instead of a filter-graph size the chunked re-cut no longer has.
- **`cut.py --smart` copies the last GOP of a cut that runs to the end of the video** (#462 A44)
  instead of re-encoding it, and **a smart cut to `.mkv` from an MP4/MOV source is checked against
  Matroska's 1/1000 time base** (#462 A45) instead of always falling back after the whole cut was
  built.
- **`cut.py`'s re-encoded single-range audio extraction keeps a late sound's offset** (#462 A46):
  `-o part.wav` / `.flac` (and other re-encoded audio outputs) from a source whose sound starts after
  its picture pads it from 0, as `--segments --accurate` does, instead of moving it earlier and
  writing a shorter file. A stream copy of the sound (`.m4a` without `--accurate`) is unchanged.
- **`cut.py --remove` to a video output leaves out a leftover with no frame of the picture**
  (sound after the last frame or before the first) with a note, instead of refusing it as a
  segment the caller never gave (#462 A51). A removal that leaves only such sound is refused.
- `docs/contract.md` and `references/scripts.md` no longer say the `--timemap` drifts over many cuts
  (#462 A47): since #409 its times are the exact sums of the rendered ranges.
- **A fade-out longer than what it fades still ends silent**: `audio.py --music-fade-out 5` on a
  2 s bed (not looped) started at 0 with its whole 5 s and left the bed at 60% gain where it
  stopped; `--fade-out` longer than the output did the same. The fade is cut to the bed (the output).
- **`audio.py --duck` ducks on speech just over `--duck-threshold`**: the gate kept agate's soft
  knee, which opened it about 2 dB over the threshold, so speech peaking 1.5 dB over it left the
  bed at its level. The knee is hard (`knee=1`).
- **A Matroska/WebM stream's length is read from its DURATION tag as the end it is**: the tag is
  where the stream ends on the file's clock, and it was taken as a length. `cut.py --remove` of a
  .mkv had no picture end (it read only a stated duration), so a sound-only leftover was kept
  without a note and `--remove 0-6` wrote the sound alone; `silence.py` put the end of a sound
  from 1 s to 6 s at 7 s and kept a margin of dead air after the last word. The shared reading
  (`own_length()`, `own_end()`) also serves the stream-length and decode checks, `check.py`,
  `export.py`, `loop.py`, `loudness.py` and `audio.py`'s bed.
- **`multicam.py --fix-drift --write-project` writes the drift ratio as a clip's `speed`**, which
  render.py plays it at, so the project's clips last what the direct render's do.
- **`multicam.py --write-project` states a cut between its clips** (`"transition": {"type":
  "none"}`). It named no transition, so render.py crossfaded 0.5 s at every switch: the project
  ran 0.5 s a switch short of the direct render and each later switch came early.
- **`multicam.py --switch` refuses a range shorter than a millisecond** (`kind: input`): the cut
  list is written to the millisecond, so it was a `0.000-0.000` line that `cut.py --segments`
  refuses (the sibling of the `scenes.py --highlights` range above). A gap or a clipped range that
  short (`--switch "0.0004-3:1"`) goes to its neighbour.
- **`scenes.py --sheet --dry-run` on an input an earlier step has yet to write plans its one tile**
  instead of a traceback (no scene was measured, and the sheet's select recursed on an empty list).
- **`scenes.py --highlights` never writes an empty range**: a pick shorter than the hundredth it is
  written in was `0.00-0.00`, which `cut.py --segments` refuses. Such a pick is left out with a
  note, and a run where none fits is refused (`kind: input`) before any `--edl` is written.
- **`waveform.py -o` refuses every audio-only extension** (`.aif`, `.aiff`, `.caf`, `.wma` too),
  a dry run as well; they failed in ffmpeg's muxer, or were planned.
- **`audio.py --music-fade-out` ends where the bed is cut**: at the main track's end when
  `--length-samples` makes the output longer (the fade sat past the trimmed bed), and on the bed's
  timestamps when its sound starts late in its file (a fade timed on the length ran over the
  bed's first second and silenced the rest).
- **A WAV this skill has just written is read as a WAV on FFmpeg 9.0.2.** Its MPEG-TS probe outscores
  the WAV one when the PCM holds `0x47` at a transport packet's spacing (a steady tone can), so
  ffprobe read the finished file as a broken transport stream and the run failed with "output
  verification failed ... End of file" (`audio.py --voice strong --music` on the test's sines). The
  probe is given `-f wav` for a file that opens with a RIFF/WAVE header. A WAV like that given as an
  input still meets the same misread inside ffmpeg on 9.0.2 (#518).
- fix: the open items of audit #462 (cut, smart cut, silence) and #459 (audio, sync, multicam, scenes, waveform) (#516)

## 3.8.12

_Automated release: version and notes generated from pull requests merged since 3.8.11._

### Fixed

- **A window or a length on the picture keeps the frame it names** (#470's open items).
  `overlay.py --start/--end`, `graphics.py`'s windows, `broll.py`'s cutaway and `fit.py --method
  trim` without sound wrote a frame's time to the millisecond, which at 30000/1001 is past the
  frame (frame 37 at 1.2345667 s is "1.235"). `broll.py --at 1.2345666 --from 1.2345666
  --duration 1.0343666` put B's frames 39-68 on frames 38-67 and puts 37-67 on 37-67; an
  `overlay.py` window of frames 37-67 is on 37-67, where a 25 fps `--image`/`--video` layer was
  on 36, 38-65 and 67 (overlay's `enable` is evaluated on the layer's frames too, so the window
  is in the layer's x position now) and `--text` on 38-67; `fit.py --method trim --duration
  1.2345666` writes the 37 frames asked, not 38. The bounds sit half a frame from the frames
  they select, so these commands change for windows in whole milliseconds too. An SMPTE time at
  23.976, 29.97, 47.952, 59.94 or 119.88 is counted at the exact N * 1000 / 1001 (`00:00:01:07` was
  1.2345679 s, past frame 37). Not changed: the emoji PNGs `caption.py` and `graphics.py`'s ASS
  route lay over a libass line, and `fit.py --method speed` without sound (38 frames for 37 on
  FFmpeg 6.1.1).
- **A cutaway's sound, `broll.py --audio b`'s mute and `sync.py --trim-second`'s delay are
  placed to the sample.** `--audio b` muted the A-roll
  per 1024-sample audio frame (48128-96255 for 48000-95999) and is evaluated per sample now. A
  cutaway's sound starts with its first frame, the A-roll's first at or after `--at` (`--at 1.001`
  at 25 fps: 1.040 s, where the sound started at 1.001 s and the picture at 1.04 s). `sync.py
  --trim-second --fine-ms 0.25` started the second file's sound at sample 11232 for an offset of
  0.2343 s and starts it at 11246; at the default `--fine-ms 1` without `--fix-drift` the command
  is unchanged. `fit.py --method speed`'s retimed sound keeps the length `atempo` gives it (some
  milliseconds off the target): padding it to the sample did not end on FFmpeg 8.0.1.
- **`pad.py --start` and `freeze.py --at 0 --mode insert` delay the sound by the frames put ahead
  of the picture.** The picture is padded by whole frames: `--start 0.23425` at 25 fps is 6
  frames (0.240 s), and the sound was delayed by 0.23425 s, 5.75 ms ahead of its picture; it is
  delayed by 0.240 s now (`--start 0.05` at 30 fps: 0.0667 s for 0.050 s). The silence after a
  clip is unchanged.
- **`loop.py` fills the gap a sound that outlasts the picture leaves before each repeat on the
  clip's own rate.** On FFmpeg 6.1.1 the next repeat's first frame was shown twice, from a frame
  before its sound; the graph now repeats the last frame and puts each repeat's frames on the
  grid once, so the frames written no longer depend on FFmpeg's default frame-rate handling
  (7.1 and 8 held the last frame instead; not measured locally). A clip without that gap writes
  the command it did.

All of it measured on FFmpeg 6.1.1 only (docs/design-decisions.md, "After 3.8.11").
- fix: a window, a start or a length lands on the frame or the sample it names (#514)

## 3.8.11

_Automated release: version and notes generated from pull requests merged since 3.8.10._

### Fixed

- **Compositing and time tools** (#460: A168, A169, A170, A173, A174, A177, A178, A179, A180).
  `loop.py --crossfade` put a picture that starts 0.2 s after its sound 200 ms behind it in every
  repeat; both streams are now shifted by the picture's start. `background.py --angle` outside
  0-90 failed as `kind: ffmpeg`, and inside it the far end of the gradient was a seeded random
  point; C1 now sits on the corner the direction starts from and C2 on the opposite one, at any
  angle (the picture at 0 and 90 changes too). `redact.py` blur/pixelate at an odd `--x`/`--y`
  left the rectangle's last column and row as they were and changed one outside it; `crop.py` cut
  one pixel left of / above an odd position. An MP4/MOV's chapter text track was copied as a stray
  data track holding the old titles by `metadata.py` (also `--clear-chapters`), `color.py
  --retag`/`--strip-dovi`, export's data ladder and the tools that keep subtitle/data streams
  through `run_keeping_subtitles`; the muxer's own chapter track is now the only one. `reverse.py`'s `memory_heavy` warning is
  keyed on the decoded frames (size, chroma, depth, count; the estimate `loop.py --boomerang`
  uses) instead of a length over 60 s. A `graphics.py --template sticker` at a bottom position
  dropped into place on the drawtext route; it rises, as on the ASS route. `grid.py` labels keep
  an apostrophe and a percent sign. `broll.py` judges cutaway overlap by time, so windows given
  out of order are no longer refused as overlapping. `freeze.py` holding the last frame (no
  `--at`) keeps the subtitle track, as `--mode extend` does.
- **Edge-case inputs** (#461: A234, A235, A238, A255, A256, A258). `reverse.py` on a variable
  frame rate wrote 51 frames for 49 that ran 81 ms past its sound; the graph now closes on the
  rate the output is written at. `straighten.py --fit crop` wrote 1920x1080 as 1918x1078 (and a
  SAR such as 6112:6111); it writes the displayed size, even, with square pixels. Matroska
  attachments (a subtitle track's fonts) are kept into `.mkv`/`.mka`/`.mks` by the tools that keep
  subtitles (`run_keeping_subtitles`, `export.py` including `--preset copy`, `caption.py --mode
  mux`, `color.py`'s re-encoding retag); `source_carry` gains `attachments` and `video_streams` (a
  second playable picture the tool left out), both with the `source_items_dropped` warning when
  dropped. `render.py`'s result carries `source_carry` for a project whose clips are one file with
  no other picture or sound source. README and the contract's `commands` description say that a
  line naming a file the tool removed at exit (a concat list, an ffmetadata file, ...) cannot be
  run again as printed.
- fix: compositing, time and edge-input findings of the audit (#460, #461) (#513)

## 3.8.10

_Automated release: version and notes generated from pull requests merged since 3.8.9._

### Fixed

- **Captions and text drawing: the thirteen open items of audit #457, and #505.**
  - Gurmukhi, Gujarati, Telugu, Kannada, Malayalam, Sinhala, Khmer and Myanmar text is detected
    (A65). It was read as Latin, so `caption.py`, `graphics.py` and `overlay.py --text` drew it in
    the Latin font and reported the run verified; now a font that covers the script is picked (or
    the job is refused when none is installed), `graphics.py` renders it through libass, and
    `overlay.py --text` refuses it as it refuses Devanagari. A `grid.py` label in one of them is
    drawn with a font that covers it (by drawtext, unshaped, as a Thai label is). `doctor --json`
    lists the eight under `fonts.scripts`.
  - `--wrap phrase` treats the fullwidth `，；：．` as the kinsoku table treats `、` and `。` (A54: a
    line opened with `，`). Its first fill no longer breaks before one of those characters (or after
    an opening bracket), and the orphan and weak-line passes no longer move one down to open a
    line: both happened in cues of three or more lines and in the pieces of a cue split past
    `--max-lines`. A break after `，；：` is preferred, as after `、`. Where no allowed break fits
    (a bracketed run wider than the line, a line of about 3 em, two such characters in a row) a
    forbidden one is still taken. `--wrap measured` is unchanged. `graphics.py`'s wrapped titles
    go through the same wrap and get the same fix.
  - `caption.py`: an emoji PNG in a left- or right-aligned caption is placed from the Style's side
    margins, not `--margin` (A62): on the left it covered the first words.
  - `--karaoke` with usable word timings that match the cue's word count waits for the first word (A59) instead of leading the
    speech by the cue's opening silence, and `--offset` moves the word timings with the cues
    (#505): `--offset 0.05` had cut the first word short and `0.2` dropped the timings for an even
    split.
  - `--animate slide` ends where the line is drawn without it, for every `--position`, a cue's
    `{\anN}` and a platform's side margins (A56); it always ended at the bottom centre.
  - `--karaoke-style word` with `--animate`: the caption fades out at the cue's end, not at the
    end of the first word, and a slide or a pop carries on across the word events instead of
    jumping (A57).
  - The size fit measures against the `--karaoke-style word` budget (A58), so a cue reported as
    fitting is not split.
  - `--mode mux` adds a soft subtitle track without wrapping or splitting it at the burn-in size
    (A55; one cue on a 360x640 video became three); a `--max-lines` other than the default 2, or `--wrap measured`,
    with `--mode mux` is refused (the default is accepted and has no effect there).
  - The emoji placeholder no longer resets the line's own overrides for the text after an emoji
    (A69): the pop animation, a per-cue size and a cue's italics, bold and colour now carry past
    it (`caption.py` and `graphics.py`'s ASS route).
  - `doctor --json` `fonts.emoji.mode` is `mono` when libass draws an emoji glyph and no colour
    emoji family is installed (A64); it said `none`, and a `caption.py --emoji auto` run left the
    emoji out of the text.
  - `font_used.file` under `caption.py --bold` names the face fontconfig matches for the family at
    bold weight (A70), on Linux and macOS, where the face is resolved through fontconfig; it named
    the regular face. With `--ass`, or `--fonts-dir` and no script font, it stays `null`.
  - In a burn, `--language` is the script and wrap hint only (A71): `--language ja_JP` was refused
    as `--srt: 'ja_JP' is not a language code`; the wrap now reads `ja_JP` as `ja`, as the font
    pick already did. With `--mode mux` the refusal names `--language`,
    and a `--text`/`--transcribe` track's tag is checked as an `--srt` one is.
  - An SRT burn draws text in braces (A68): ffmpeg's SRT reader hands `{curly}` to libass as an
    override block, which draws nothing, while the result said `text_unchanged: true`. Such cues
    are drawn through the generated ASS, braces included, and a note says so; `{\...}` blocks on
    their own are left to ffmpeg's reader as before.
- fix: captions and text drawing, the open items of audit #457, and #505 (#511)

## 3.8.9

_Automated release: version and notes generated from pull requests merged since 3.8.8._

### Fixed

- **An encoder or a filter this ffmpeg build lacks is refused before ffmpeg runs, dry runs
  included** (#402). On a build without libx265 an HDR source failed in every re-encoding tool, as
  did `--codec hevc`, `export.py --preset youtube-hdr` and `cut.py` on an SDR HEVC source, after
  the dry run had said completed; the same for `overlay.py --text` without drawtext and
  `color.py --to-sdr` or `look.py` on an HDR source without zscale. `run()` now reads the encoders
  (`-c:v`/`-c:a`/`-c:s` after the last input, each for a stream kind the output keeps: not one
  `-an`/`-vn`/`-sn` drops or no input file carries, so `cut.py --accurate` on a video-only source
  needs no AAC) and the filter names (`-vf`, `-af`, `-filter:v`, `-filter:a`, `-filter_complex`,
  `-lavfi`) of each command it is given and refuses one the build's own list lacks, with
  the `kind: ffmpeg`, `reason` (`encoder_missing`, `filter_missing`), `details.name` and hint the
  failed run carried (under `--dry-run` the list is ffprobe's, as for `--codec av1`). A missing
  zscale is refused, not worked around: `look.py` has no other tone map, so `report.py` still has
  no contact sheet for an HDR source on such a build (it says why). Not read: a VideoToolbox encoder (left to `--hw`), a lavfi input, an
  explicit `-map` selection, a measurement pass (`run_analysis()`: `loudness.py`'s loudnorm
  measurement, for one, fails in ffmpeg as before), and anything when the list could not be read.
  `stabilize.py` checks vidstabdetect and vidstabtransform itself, since its pass 1 is a
  measurement. `cut.py`'s re-encode failure, `stabilize.py`'s pass 1, `loudness.py`'s measurement
  and the shared silence, content, dropout and decode passes keep their own message and now carry
  the `reason`, `details` and `hint` of the cause ffmpeg named; `waveform.py` passes on the
  `reason` and `details` of the `graphics.py` or `caption.py` stage that failed. Arabic or Hebrew
  `overlay.py --text` (and `graphics.py --text-render drawtext`) on a build without fribidi is
  refused as "on this ffmpeg build", not "on any ffmpeg build". `contract --json` declares what
  was missing from it: libx265 for `loop.py` on an HDR source and for `export.py --preset
  youtube-hdr`, an AV1 encoder for `youtube-av1`, drawtext and subtitles for `waveform.py --title`
  / `--srt`, and the `ass` filter for `graphics.py`'s libass route.
- **A result no longer states what was not measured** (#403). `cropdetect.py` reported a crop of
  1920x1072 on a bar-free 1080p source, because the filter rounded to `--round 16` before the
  no-bars comparison: it measures unrounded and rounds a detected crop itself as the filter would
  (`--round 1` as 16, an odd value doubled), and a picture that reaches every edge is reported as
  the frame. `probe.py --analyze` on a PQ or HLG stream said
  "normal display-referred SDR" (or "tagged as SDR: probably a Log profile"): `looks_like_log` is
  `null` there with a `not_measured` reason. Under `--dry-run`, `probe(role="output")` read a file
  an earlier run had left at the output path, so `cut.py` reported that file's length as
  `output_duration` (0.0 with no file): it is `null`, as the contract says. `render.py` said "the
  check failed" when `check.py` could not run; it says the check could not run and why, and the
  plan path's `check` step carries `reason: not_measured`. `sync.py --fix-drift` without
  `--replace-audio` or `--trim-second` no longer says the second file "will be resampled". The
  `decode` verification step and `export.py`'s `key_fill_pair` step carried a `provenance`
  (`measurement`, `output_measurement`) the contract does not list; neither compares with an
  expected value, so neither carries one now. Not changed: `cut.py --dry-run` still plans
  `mode: copy` for a copy that the real run re-encodes when it lands past `--tolerance`.
- **An emoji diagnostic says what the route draws** (#403). `graphics.py --emoji auto` on a build
  whose libass draws colour reported `mode: color` from the drawtext route, which draws an empty
  box: the text goes through libass, and with `--text-render drawtext` the emoji are left out and
  an `emoji_not_drawn` warning says so (as it now does when auto finds nothing that draws them;
  `emoji.count` is counted before they are removed). `--emoji mono` on such a build is drawn in
  colour through libass and now reports `mode: color` with an `emoji_mono_drawn_in_colour` warning, where it
  warned of "no colour path" (`graphics.py --text-render drawtext` leaves them out, as above: `mode:
  none`, `emoji_not_drawn`). `caption.py`'s note no longer cites `--emoji none` when auto chose
  it, `emoji_assets_missing` says whether libass draws a glyph for the clusters without a PNG, and
  `overlay.py`'s warning says drawtext has one font and no fallback.
- **A file in another format is refused by name** (#404). `caption.py --text` (and `render.py
  --cues`) burned a WebVTT file with `mm:ss` times or cue settings, an ASS file or a JSON document
  in line by line; each is refused, naming the format and the flag that reads it (`--srt` for
  WebVTT, `--ass` for ASS/SSA). The JSON refused is an object, or a non-empty array whose first
  element is an object or an array; an array of plain values (`["hello"]`) is still read as cue
  text, and so is a first line in brackets that is not JSON (`[Music]`). A WebVTT file's inline word
  timestamps and `<c>`/`<v>`/`<lang>` spans were burned as text when caption.py builds the ASS
  itself (`--animate`, for one); they are dropped, in a file that starts `WEBVTT`.
  `metadata.py --chapters` kept the `- ` of `0:00 - Intro` in the title, and failed on an SRT or
  WebVTT file without naming it. `join.py --list` took a concat directive (`inpoint 1`, or the
  argument-free `stream`) for a path; it is refused unless the line names a file that is there,
  and the `ffconcat version` header is skipped. `color.py --lut` with a `.cube` that has
  no `LUT_3D_SIZE` line or fewer than size^3 rows failed inside ffmpeg with a hint about an
  unreadable video. `cut.py --snap-source` with a file that is neither a `scenes.py` document nor
  decodable audio said "no reliable beat grid". `overlay.py --image` and `waveform.py --image`
  given a video or a GIF failed as "Option loop not found" (and `waveform.py --dry-run` completed);
  each is refused by name, the GIF with the way to make a PNG of it. `silence.py --words` did
  not read the whisper.cpp `--output-json-full` document its own refusal asks for (it reads its
  words, and `result.language` for `--filler-lang auto`, as `--transcribe` does), and now warns
  (`words_outside_input`) when word timings start at or after the end of the input. Noto Emoji's file
  names (`emoji_u1f600.png`, a keycap's `emoji_u0031_20e3.png`) are found in `--emoji-assets`.
- fix: refuse a component the build lacks before FFmpeg runs; say what was not measured; name a file in the wrong format (#402, #403, #404) (#509)

## 3.8.8

_Automated release: version and notes generated from pull requests merged since 3.8.7._

### Fixed

- **Cache keys see every file an output depends on** (#458 A80, A81, A100, A277). `batch.py`'s
  and `render.py --cache`'s file key read the modification time in whole seconds, so a same-size
  rewrite of a file's middle within one second was served the old output; it is nanoseconds now. A
  rewrite whose mtime is set back to the old value, or a filesystem that keeps whole seconds, still
  keeps the key (no full hash: `--force` re-runs). A project recipe's key now covers every file the
  project names (cues, music, brand and its logo and font, overlays, chapters, the other clips), and
  is computed on every `--watch` pass instead of once. `render.py --cache` serves the chapters
  stage of an inline chapters list when the delivery under it came from the cache; a delivery copied
  without an export stage is a new file and still misses. Every cache key changes once with this
  release, so the first run after it runs everything again.
- **render.py's work directory belongs to one run** (A77, A98, A99). The default directory is new
  for every run (`<output>_work_<pid>_<random>`), so a later run with the same PID no longer deletes
  an earlier run's kept preview. A re-run with the same `--work` replaces the stage files an earlier
  render wrote there and nobody changed since (recorded in `.ffskill-render-stages.json`) instead of
  refusing them; any other existing file there is still refused, with `--cache` too (a cache hit
  no longer replaces it: the stage runs and refuses it, `cache.miss_reasons` says
  `destination_not_owned`). A `--dry-run` writes nothing into
  `--work` and removes a `--work` directory it had to create.
- **An output is named for what is written into it** (A83, A84, A108). `batch.py` names a `.webm`
  source's output `.mp4` (unless the recipe sets `ext`), where every WebM item was refused
  `output_container_codecs`. `render.py` with no export stage refuses an output named for another
  container than the file it would copy (`.webm`, `.mkv` for an MP4 intermediate), `kind: input`,
  before the first stage when it can tell, at the copy otherwise; it used to complete and verify an
  MP4 named `.webm`. `.mov`, `.m4v`, `.m4a` and `.3gp` are accepted for an MP4. `sequence.py --dir .`
  without `-o` writes `<folder>_sequence.mp4` beside the folder instead of a traceback.
- **Caller text no longer adds lines to a file render.py writes** (A260, A261, A263, A264). An
  inline chapter title holding a line feed, carriage return or NUL is refused (`"Intro\n0:01 Evil"`
  was two chapters, verified), and metadata.py refuses a NUL in a `--chapters` file; other control
  characters are kept. An EDL replaces line breaks and control characters in every name with a
  space, and FCPXML the characters XML cannot hold. The social pack's table escapes `|` in a file
  name and `report.py --pack` reads it back (a `|` shifted every column and marked passing
  destinations failed). A JSON file with a lone surrogate escape (`"\ud83d"`) is refused as invalid
  in a project, recipe, brand, plan, `--words` or transcript file, instead of a `UnicodeEncodeError` traceback with nothing on stdout;
  surrogates in command-line arguments are not covered.
- **An EDL refuses what CMX 3600 cannot number** (A265, A266): more than 999 events, or a record
  past 24:00:00:00, is refused naming `.fcpxml`/`.otio`; a source timecode wraps at midnight
  (`23:59:59:00` plus 2 s is `00:00:01:00`, not `24:00:01:00`).
- **render.py and batch.py do what their flags say** (A82, A87, A90, A96, A102, A267).
  `--stop-after export` stops after the delivery (the chapters and check stages ran, and a non-object
  `"check"` was a traceback). An executed plan reports its output as an absolute path, not relative
  to the plan's own directory. `batch.py`'s glob matches names without regard to case on every
  platform (`*.mp4` found nothing of `GOPR0001.MP4` on Linux), letters inside a `[...]` class
  excepted, and a glob that matches nothing is a note. `--export-timeline` probes each file once.
  `--list-templates` and `--init` print a JSON document under `--json`. The audiogram template takes
  `--brand` and draws `--title` as a lower third. `references/scripts.md` now says that a pack is
  written into the directory of `-o`, lists the ten presets that turn `normalize` on, and no longer
  names a `--codec` render.py does not have; `examples/brand.json` lost a `loudness` block no tool
  reads. Measured on FFmpeg 6.1.1 only.
- fix: the remaining findings of the render.py, batch.py and sequence.py audit (#458, 25 items) (#508)

## 3.8.7

_Automated release: version and notes generated from pull requests merged since 3.8.6._

### Fixed

- **What the tools and the contract say, made to match what they do** (#466: A193, A194, A195,
  A198, A202; #467 A226; #464 A122; #463 A155). `graphics.py --dry-run` on an input an earlier
  step would write refused "--end must be after --start" (the probe stub's 0 s read as the
  clip's end); with no `--end` it now plans to a placeholder 10 s after `--start` and says so in
  `notes` (`silence`, `crop`, `freeze`, `loop`, `redact`, `speedramp` and `multicam` still refuse
  a dry run on such an input). `contract --json`: `probe` is `analysis_only` under `--dry-run`,
  since `--analyze` decodes with ffmpeg; `output_schema` gains the top-level keys these tools emit
  and it left out: cropdetect (`crop`, `confidence`, `file`, `source_width`, `source_height`,
  `motion_centre`), probe (`levels`, `audio_streams`, `stream_counts` and others), graphics, join,
  loudness, multicam, broll, grid, scenes, batch, render and report, and join's `mode` enum gains
  `copy` (a test runs those tools and fails on an emitted key the schema lacks); every tool `description` is the docstring's first sentence,
  where 16 ended mid-phrase on the first physical line; `error_kinds` names the encoders, the
  VP9 decoder and the speech engines under `missing_tool`, and loudness.py, join.py `--copy`
  and render.py's social pack under `verification`; color.py's `alpha_codec` description says a
  10- or 12-bit ProRes 4444 alpha keeps 8 bits of precision through `--correct`/`--lut`. An
  FFmpeg older than 6.1 is refused with a hint that names a newer build, not `sudo apt install
  ffmpeg`, which reinstalls the same version. `export.py --normalize`'s help lists the platform
  presets it takes from the table (10), not four.
- **Docs that disagreed with the code** (#466: A191, A192, A197, A199, A200, A201, A209, A210,
  and `references/flags.md`'s dry-run list; #467 A32; #463 A155). SKILL.md's slow-motion row
  (`fit.py --duration 2x`) and blank-clip row (`background.py` without `--width`/`--height`)
  failed on every input. `docs/contract.md`'s role and verification-policy tables cover all 42
  tools, and `requires_visual_verification` is stated as the tools whose row names `look`; a test
  compares both tables with the contract. `references/workflow.md` and `gotchas.md` no longer say
  `scenes` refuses audio, or prescribe `--lang` for `overlay.py`, which has none.
  `ci-platform-pitfalls.md`'s drawtext remedy names the flag each tool has. `flags.md` states
  `verify.py`'s 600 s per-step `--timeout`, the tools without `-o`, and the whole dry-run list.
  README: the fake-ffmpeg dry-run test now has a case for every tool whose dry run runs no ffmpeg
  (it had 19 cases over 18 tools), the Windows skips are described without a count, and a push
  with nothing to release still asks the MCP Registry (release.yml's comment says the same).
  `docs/design-decisions.md`: color.py's merged alpha is 8-bit, not "kept as decoded".
- fix: the contract, SKILL.md, references and README say what the code does (#466, 17 audit items) (#507)

## 3.8.6

_Automated release: version and notes generated from pull requests merged since 3.8.5._

### Fixed

- **A number outside a flag's range is refused before ffmpeg runs** (`kind: input`, naming the
  flag and the value; audit A21, A52, A72, A109, A124, A165, A176, A185, A190). Each of these
  completed with something other than what was asked, failed inside ffmpeg as `kind: ffmpeg`, or
  was a traceback: `caption.py --gap` below 0 (overlapping cues); `sequence.py` and `fit.py
  --width/--height` of 0 or less (0 was read as "not given"); `fit.py --aspect` with a negative
  side (`0:9` stays "no aspect", as decided; the same rule reaches a `render.py` project's
  `frame.aspect`); `color.py --peak` of 0 or less and `--desat` below 0; `graphics.py --from`
  below 0 (`--from -1` divided by zero) and `--scale` of 0 or less; `look.py --tiles` with a side
  below 1 (`0x2` divided by zero) and `--width` below 2; `loudness.py -I/--tp/--lra` outside
  loudnorm's -70..-5 / -9..0 / 1..50 (the ranges `--versions` already checked) and
  `--sample-rate` of 0 or less; `silence.py --min-silence` and `metadata.py --silence-min` below
  0; `overlay.py --font-size` below 1 (`-10` drew nothing and reported `verified: true`),
  `--scale` below 1, `--scale-percent` of 0 or less, `--fade` and `--border` below 0; `sync.py
  --max-offset` and `--analyze-seconds` of 0 or less (`--max-offset -1` reported an offset it
  never searched for); `verify.py --seconds` of 0 or less (every step failed and the tools were
  blamed); `audio.py --fade-in/--fade-out/--music-fade-out` below 0; `scenes.py --highlights`
  below 0 and, with `--highlights`, `--target`/`--max-scene` of 0 or less. `join.py --duration`
  below 0 (A52, A185) was already refused. Other numeric flags were not swept here and keep
  their behaviour (docs/design-decisions.md lists the ones looked at and left).
- **`--timeout` below 0 or above 500000 s is refused** (A188, A8). A negative value was read as 0
  without a word, which removed every limit; a value whose outer ceiling (4x plus 60 s) did not
  fit the millisecond wait of `poll()` (`1e8`, `1e300`) raised OverflowError after the child had
  started, so an MCP call reported a failure while the tool ran on and wrote its output.
  `FFMPEG_SKILL_TIMEOUT` above 500000 is read as 0 (no limit) with the `timeout_env_invalid`
  warning, as a negative one already was. Measured on Linux only.
- **`cropdetect.py --limit 1` is the top of its range** (A164). FFmpeg reads a limit of 1 or more
  as a pixel code, so the documented top of 0..1 was read as code 1, the opposite end from 0.999;
  it is now written as the top code of the source's bit depth (255 for 8-bit; the 10-bit value
  is computed the same way and was not run).
- **A flag the chosen mode does not read is refused instead of ignored** (A50, A74, A85, A141,
  A144, A145, A171): `caption.py --ass` with `--animate` or `--karaoke`; `audio.py`
  `--music-volume`, `--music-fade-out` or `--music-loop` without `--music`, `--effects-volume`
  without `--effects`, `--denoise-strength` without `--denoise` (a `render.py` project's
  `audio` block with these and no `music` is refused by its audio stage, not before the first
  stage); `waveform.py --style spectrum` with `--color` or `--waveform-mode`; `scenes.py --edl`,
  `--target` or `--max-scene` without `--highlights`; `cut.py --segments` with `--start`, `--end`
  or `--duration`; `overlay.py --video` with `--fade` (and a `render.py` video layer's `fade`, in a run that
  reaches the overlays: not a timeline export, not one stopped before them);
  a `render.py` template pack with `--stop-after`, `--cache`, `--from`, `--work`, `--keep` or
  `--export-timeline` (`--audit-log` is now handed to each destination). A flag recognised by
  comparing it with its default (`--music-volume`, `--music-fade-out`, `--effects-volume`,
  `--denoise-strength`, `--max-scene`, `--color`, `--waveform-mode`) is not refused when the
  default value itself is passed.
- **`audio.py --voice` with `--denoise` denoises at `--denoise-strength`** (A136). `--voice light
  --denoise` dropped the denoise, and the strength was not read under any `--voice`; `--voice
  medium --denoise` at the default strength writes the chain it wrote before.
- **`caption.py --mode mux --offset` shifts every `--srt` track, not only the first** (A61); an
  offset that would leave any track with no cue is refused before a file is written (the first
  track's empty copy used to fail inside ffmpeg and stay behind). `--max-lines` and
  `--min-duration` still lay out the first track only; a note now says so when they changed it.
  `--text` cues that `--offset` moves before 0, all of them, are refused the same way (an empty
  SRT, or an IndexError when the video's frame rate was known), and a dry run plans a track an
  earlier step has yet to write under its shifted copy's name.
- **A project or recipe value no stage reads as written is refused before the first stage** (A89,
  A92, A93, A94, A104): a clip's own `snap.to` other than `beats`/`none` on a clip the render
  cuts (it rendered unsnapped); `chapters` that is neither a file path nor a list (`false` and `0` stay "no chapters"); an `audiogram`
  with more than one clip in a render (not in `--export-timeline`; only the first clip was
  rendered); `render.py --template audiogram` without `--image`, unless `--write-project` (the
  dry run completed and the real run failed at the export); an unknown key in a `batch.py`
  recipe (a misspelled `output_dir`, `suffix` or `glob` ran with the default; the refusal names
  the nearest valid key when one is close, else lists them).
- fix: a flag value the tool cannot honour is refused before FFmpeg runs (26 audit items) (#504)

## 3.8.5

_Automated release: version and notes generated from pull requests merged since 3.8.4._

### Fixed

- `caption.py --karaoke` finds the caller's word-timing sidecar after layout rewrites
  the SRT, including minimum-duration extensions and offsets (#502). Both karaoke
  styles use the original absolute word timings when they cover the adjusted cue,
  and retain the existing fallback when coverage is incomplete. `--text` and
  `--transcribe` keep their own timing source when also passed `--srt`.
- fix: preserve karaoke timing through SRT layout (#503)

Closes: #502

## 3.8.4

_Automated release: version and notes generated from pull requests merged since 3.8.3._

### Fixed

- **`fit.py --method trim` ends its sound to the sample, and `broll.py` and
  `sync.py --replace-audio` start a delayed sound on the sample** (follow-ups of #470, the class
  of #493 and #499). `fit.py --method trim --duration 1.23425` ended its output with `-t 1.234`:
  59232 samples for 59244 at 48 kHz, 59280 for 59261 when the millisecond rounds up
  (`--duration 1.2346`), 54419 for 54433 at 44.1 kHz (`--duration 1.2343`). The `-t` is
  `length_output_t()` now, as in `overlay.py` and `loop.py`; `--method speed` takes it only when
  the change is too small to retime the sound (3 s to 2.9999 s wrote 144000 for 143995), because
  a track retimed by `atempo` ends before the target and its `-t` cuts nothing (13 to 62 ms
  before it in the cases measured, which this change does not address). With sound, the same
  `-t` no longer lets in the frame that starts on the target: 37 frames of a 30000/1001 source
  were written as 38 under `-t 1.235`; without sound the command is unchanged and still writes 38.
  `broll.py` delayed a cutaway's sound by `int(at * 1000)` ms: `--at 1.001` started it at sample
  48000 for 48048, `--at 1.2346` at 59232 for 59261; it is counted in samples of the 48 kHz mix
  (`silence_filter()`), and a whole millisecond is rounded, not cut. The cutaway's picture window
  keeps its millisecond text: a `--at`/`--from` on a 30000/1001 frame whose millisecond rounds up
  still starts the picture a frame late (measured, not fixed here). `sync.py --replace-audio`
  rounded the measured offset to the millisecond: with `--fine-ms 0.25` an offset of 0.2343 s
  became `adelay=234` (the sound started at sample 11232, now 11246); at the default
  `--fine-ms 1` and without `--fix-drift` offsets are whole milliseconds and the command is
  unchanged (`--fix-drift` moves the offset by the drift it measured, to a tenth of a millisecond,
  and such an offset is now a delay in samples too), and `--trim-second` still rounds. A length, a delay or an offset in whole milliseconds, an input without sound and
  a dry run's pending input write the command they always did, except `broll.py --at` values
  that were cut by one millisecond. Measured and left alone, because the millisecond cannot
  change what they write: `join.py`'s silence for a part without sound, `insert.py`,
  `background.py`, `grid.py`'s picture and `export.py`'s platform maximum
  (docs/design-decisions.md, "After 3.8.3"). Measured on FFmpeg 6.1.1 only.
- fix: fit --method trim, broll's cutaway sound and sync --replace-audio's delay are written to the sample (#500)

## 3.8.3

_Automated release: version and notes generated from pull requests merged since 3.8.2._

### Fixed

- **`overlay.py`, `waveform.py`, `loop.py` and `sync.py --replace-audio` end their sound to the
  sample; `pad.py` and `freeze.py` add silence to the sample** (the siblings of #493). The first
  four ended their output with `-t {:.3f}`, a length to the millisecond: an input whose sound is
  59244 samples long (48 kHz, 1.23425 s) came out of `overlay.py --image`/`--video` and
  `waveform.py` with 59232 (54433 at 44.1 kHz with 54419), the reference's 59244 came out of
  `sync.py --replace-audio` as 59232, and `loop.py --duration 2.23425` wrote 107232 for 107244. Where
  the sound runs on past the length (`sync.py`'s pad, `loop.py`'s next repeat) a millisecond that
  rounds up wrote too much: 59280 for a reference of 59261. `pad.py --start/--end` and
  `freeze.py --hold` (a hold at the clip's end or at its first frame) wrote the silence as
  `adelay=<whole ms>` / `apad=pad_dur={:.3f}`: `--end 0.23425` added 11232 samples for 11244, and
  the millisecond was cut, not rounded, so `--start 1.001` delayed the sound by 1.000 s
  (`int(1.001 * 1000)` is 1000; 741 of the whole-millisecond values up to 100 s). The `-t` is the
  length to the microsecond when the millisecond text names another sample count
  (`length_output_t()` in `_common`), and a silence that is not a whole millisecond is counted in
  samples (`silence_filter()`: `adelay=NS`, `apad=pad_len=N` behind an `aformat` that pins the
  rate). A length or a silence in whole milliseconds, an input without sound and a dry run's
  pending input write the command they always did, except the whole milliseconds that were cut by
  one. The picture is bounded by the same `-t`, so the limit carries no half sample of slack
  (with it a layer's frame that starts exactly at the main input's end came through on a 1/60000
  time base); a frame that starts in the last half millisecond before the end, which `-t {:.3f}`
  left out when it rounded down, is now written. `pad.py`'s and `freeze.py`'s picture
  (`tpad`, whole frames) is unchanged. Measured on FFmpeg 6.1.1.
- fix: overlay, waveform, loop and sync --replace-audio end their sound to the sample; pad and freeze add silence to the sample (#499)

## 3.8.2

_Automated release: version and notes generated from pull requests merged since 3.8.1._

### Fixed

- **`--keep-alpha` on an RGB source wrote BT.601 YUV with no colour tag** (#496). A qtrle or
  PNG-in-`.mov` clip written to ProRes 4444 or VP9 by `color.py --correct --keep-alpha`,
  `graphics.py --keep-alpha` or `overlay.py --keep-alpha` held BT.601 samples and, on FFmpeg 6.1, no
  tag, so a player read a 1280x720 master as BT.709 and showed 30C050 as 26AB4D. `--correct`'s RGB
  stage pinned bt601 on both legs, which cancel for a YUV source; an RGB source meets no matrix on
  the way in, so the way out was the one real conversion, and the alpha line converts nothing in
  front of it as the H.264 line does. Such a line is now BT.709 YUV and tagged BT.709 (`--lut`, whose
  samples already were BT.709, gets the tag; `--lut-strength 0` gets the conversion), and RGB layers
  drawn on it are converted to match. Found by the sweep, the same conversion left to FFmpeg's
  BT.601 default: `color.py --lut --keep-alpha --alpha-codec qtrle|png` of an RGB source did not
  return the source's RGB under an identity LUT (30C050 written as 3CD753); `color.py --keep-alpha
  --alpha-codec qtrle|png` of a BT.709-tagged source read its graded YUV as BT.601 (the same
  3CD753); `--alpha-mode premultiplied` on a ProRes 4444/VP9 line of a BT.709 picture shifted
  opaque colour the same way; an RGB `overlay.py --video` layer on a BT.709 alpha line was BT.601
  (pure red read FF1800; with `--chromakey` it is keyed first, in the BT.601 the key is computed in). Commands for a YUV source are unchanged except in those three cases, each
  on a BT.709-tagged source. An untagged YUV source is unchanged everywhere, and
  an RGB source that probes HDR or BT.2020 is not converted to BT.709: FFmpeg's own conversion makes
  its YUV line, as before.
  The grade of an RGB source names no matrix on its way in to RGB (with one, FFmpeg 7.1 wrote
  BT.601 samples on the ProRes 4444/VP9 line).
- fix(color): an RGB source's YUV alpha line is BT.709 and tagged so (#498)

## 3.8.1

_Automated release: version and notes generated from pull requests merged since 3.8.0._

### Fixed

- **An input that states no length is refused, not read as 0 s long** (#491). A Matroska written
  to a pipe has no duration in its container or its streams (`probe.py` reports `duration: null`).
  `reverse.py`, `grid.py` and `broll.py` ended in a traceback with no JSON document; `fit.py`
  refused a "speed factor 0.00x", `freeze.py` and `speedramp.py` a clip of `0..0.000`,
  `silence.py` "nothing would be kept"; `join.py` joined the clip as 0.04 s and `fit.py --method
  trim`, `scenes.py` and `metadata.py --auto-chapters` completed on a length of 0. The tools that
  compute with the length (`fit --duration`, `freeze`, `speedramp`, `reverse`, `loop`, `silence`,
  `scenes`, `look`'s sheet, `graphics` without `--end`, `metadata` chapters, `export --max-mb`,
  `join`, `grid`, `broll`, `multicam`'s reference, `--fix-drift`) read it through one helper,
  `input_length()`, which refuses as `kind: input` ("the length of FILE could not be read") with
  the hint to remux (`export.py INPUT --preset copy`). A tool that does not need the length runs
  on the file as before.
- **`grid.py`, `broll.py` and `multicam.py` end their sound to the sample** (#493). They trimmed
  it with `atrim=duration={:.3f}` / `atrim=0:{:.3f}` and the output's `-t {:.3f}`, to the
  millisecond, so a length of 59244 samples (48 kHz) was written as 59232. They share
  `audio.py`'s conform now (`conform_to_length()` in `_common`: `apad=whole_len=N,
  atrim=end_sample=N` at a pinned rate, then a trim on the timestamp so sound that starts late
  still ends with the picture); `audio.py`'s own filter strings are unchanged. The sound is
  padded with silence when it ends before the picture, and `grid.py` conforms every
  `--audio-from` track, not only a padded one. A dry run's pending input keeps the old filter.
  An MP4's stated stream duration is still a whole millisecond (its edit list is in 1/1000 s);
  the track holds the samples.
- fix: an input that states no length is refused, not read as 0 s; grid, broll and multicam end their sound to the sample (#497)

## 3.8.0

_Automated release: version and notes generated from pull requests merged since 3.7.0._

### Changed

- **`check.py --platform`: the duration and file-size rows are guidance, not requirements** (#485).
  **This changes exit codes:** a file longer or larger than the platform table's limit was FAIL and
  made `check.py` exit 1; it is now WARN and, when nothing else fails, `check.py` exits 0 with
  `ok: true`. A length that could not be measured under a table limit (FAIL since 3.6.7) and a
  size that could not be read are WARN `could not measure` too. Upload limits change often and
  are owned by whoever uploads; the table's numbers (`scripts/_platforms.py`, dated
  `UPLOAD_LIMITS_AS_OF`) are known to differ from the platforms' current ones. Every row gains
  `basis`: `guidance` for these two rows under a table limit, `requirement` for the rest, and the
  WARN's `reason` says the limit is the table's as of its date and that the uploader checks the
  current one. A limit the caller states with `--max-duration` or `--max-mb` is still FAIL, and the
  encoding rows (codec, aspect, resolution, fps, pixel format, colour, loudness, true peak) are
  unchanged. `render.py`'s check stage and plan check step follow: an over-length delivery no
  longer fails the run on that row alone. `export.py` still trims to the table's maximum unless
  `--allow-long`, and its `notes` line now says the limit is the table's.
- feat(check): a platform's length and file-size limits are guidance (WARN), not a requirement (#495)

Closes: #485

## 3.7.0

_Automated release: version and notes generated from pull requests merged since 3.6.7._

### Added

- **`audio.py --tempo FACTOR` and `--length-samples N`** (#486). `--tempo` changes the tempo of
  the main track and keeps its pitch, with `atempo` stages of 0.5–2.0 chained for a factor outside
  that range (0.1–10); `--length-samples` pads with silence or trims the track to N samples per
  channel before it is encoded, and a `length_samples` verification step decodes the written track
  and counts them: the count must be N for a lossless output (PCM, FLAC, ALAC) and within one
  codec frame of N for a lossy one, whose encoder pads to whole frames. With
  `--length-samples`, an Opus output counted at a rate other than 48 kHz is refused (an Opus stream
  decodes at 48 kHz, so the file would not hold N samples), with `--sample-rate 48000` as the way
  out; without `--length-samples` an Opus output of any rate is written as before. The result's `timing` reports `{tempo, atempo, length_samples, sample_rate}`. Both
  need an audio output (`--tempo` also takes a `--replace` track beside the picture): the input's
  own sound beside its stream-copied picture would drift from it, and is refused.
- **`audio.py --sample-rate HZ` and `--channel N`** (#487). `--sample-rate` resamples the output
  (`aresample`, after the mix); `--channel N` keeps one channel of the track by its 0-based index
  as a 1-channel output (two identical sides with `--stereo`). The output's rate and channel count
  are read back by probe, as the `sample_rate` and `channels` verification steps; the `audio`
  block reports what was asked (`sample_rate`, `channel`), not a measurement.
  An index past the track's channels, and `--channel` with `--downmix`, are refused before ffmpeg
  runs.

### Fixed

- **A source tagged colour space `gbr` can be graded with `--keep-alpha`** (#454). FFmpeg's PNG
  encoder tags a PNG-in-`.mov`/`.mkv` stream `gbr`, and the alpha line passed it back as
  `-colorspace gbr`, a name the option refuses, so every `color.py --lut/--correct --keep-alpha` of
  such a source failed (`graphics.py` and `overlay.py` share the line). `gbr` is no longer carried
  over (the PNG line tags itself; a YUV line would be mislabelled by it). The sweep of every probed
  tag passed back as an option found a second name: `-color_trc` refuses ffprobe's `bt470m` and
  `bt470bg` (PAL/NTSC-tagged sources), which failed the same alpha line and made `cut.py --smart`
  fall back to a full re-encode. `_common/color.carried_tag()` now spells every such tag the way
  its destination takes it.
- **A video-only VP9/AV1 `.webm` is not refused for an audio encoder it never uses** (review of
  #492). The new WebM check (#488, below) read `-c:a aac` in `cut.py`'s line for a silent source
  as a sound WebM cannot hold; an encoder option is only a reason to refuse when an input has a
  stream of that kind.
- **`audio.py --limit` no longer delays the sound** (#476). `alimiter` ran without latency
  compensation, so the output was the input delayed by the look-ahead (`--limit-attack`, 5 ms by
  default: 240 samples at 48 kHz) and drifted off a stream-copied picture. It now runs with
  `latency=1`; so does `--voice strong`'s limiter, the one other `alimiter` in the skill. The
  limited sound starts on the input's own sample (measured, within 3 samples) and keeps its length.
- **`audio.py` pads and trims to the sample** (#478). The sound was conformed to the source with
  `apad,atrim=0:{seconds:.3f}`, rounded to the millisecond, so a `--replace` or `--music` result,
  or a track beside a stream-copied picture, could be up to 24 samples (48 kHz) longer or shorter
  than the source. It is now `apad=whole_len=N,atrim=end_sample=N`, N counted at the track's own
  rate (pinned with `aformat`), as `join.py` has done since #455.
- **A `.webm` output of an H.264/AAC encode is refused before anything runs** (#488).
  `crop.py -o out.webm` failed in the muxer after the encode had started ("Nothing was written into
  output file", `kind: ffmpeg`) while its dry run said completed. The cause is shared: every
  re-encoding tool writes H.264 (or HEVC) and AAC, which WebM cannot hold, and the sweep of every
  tool in `tests/sweep.py` with a `.webm` output failed the same way (24 of 25; `look` writes a
  PNG). The one check every ffmpeg command passes now refuses it, real run and dry run alike, as
  `kind: input` with reason `output_container_codecs` and the encoders in `details`; name a
  `.mp4`/`.mov`/`.mkv` output instead. VP9/Opus lines (`--alpha-codec vp9`, `export.py --preset
  vp9-alpha`) and stream copies are unchanged.
- feat(audio): --tempo, --length-samples, --sample-rate, --channel; fixes for colour tags, limiter delay, sample-exact length and .webm outputs (#492)

Closes: #454, #476, #478, #486, #487, #488

## 3.6.7

_Automated release: version and notes generated from pull requests merged since 3.6.6._

### Changed

- **Tests no longer depend on the order they run in** (#467: A227, A228, A229, and the `gappy.mp4`
  item). `emoji_src.mp4` was built by three classes with different content, so `EmojiTests`
  usually ran without its sound; `export_reels.mp4` was a `--fit crop` fixture in `test_analysis`
  and a `--fit pad` output of `test_delivery`; `gappy.mp4` had two layouts; and
  `test_sequence_no_match_refused` used a directory another test creates, so it tested the
  missing-directory refusal instead. Each now has its own file, and the sequence test makes its
  directory and asserts the "no files match" refusal.
- **Three test defects** (#467: A230, A231, A232). `ContractTests` and `SilentPathTests` remove
  the temp folders they make; `_ass_advance` escapes the path it puts into `ass=` (a colon in it
  made the emoji-placeholder test skip); `test_json_determinism` compared a document with itself
  and now compares the emitted key order with the sorted one at every depth. The second A232
  item, a "cached" test that passes without the cache, could not be identified in the tree and is
  not changed.
- **`tests/sweep.py` runs every one-file tool** (#467: A225; #466: A216). Seven were left out
  (`probe`, `check`, `cropdetect`, `scenes`, `sphere`, `verify`, `waveform`): the table has 32 rows
  for 31 tools, a tool that takes no `-o` is run without one, and a `--baseline` run uses its own
  folder. `BY_HAND` names the eleven tools the table cannot run, and a test fails when a script is
  in neither list. CONTRIBUTING's "25 single-input tools" (24, `cut` counted twice) is corrected.
- **CI: a release no longer rebases its bump onto a merge it did not read** (#467: A25). A PR
  merged while the bump was being prepared was put under the release commit by `git pull
  --rebase`: it shipped in the tag without its label or changelog line, and its own run found
  nothing to release. The push is tried once; when `main` has moved, that run drops the bump and
  releases nothing, and the newer merge's queued run releases both.
- **CI: GitHub Pages is rebuilt after a release** (#467: A28). The bump commit carries
  `[skip ci]`, so the site kept the previous version and showed the shipped notes under
  "Unreleased". `release.yml` now dispatches `pages.yml` once the tag exists (the job gains
  `actions: write`); a failed dispatch does not stop the npm publish and turns the job red at its
  end.
- **Installer** (#467: A29, A30, A31, A37). `npx ffmpeg-skill` from a git checkout copies what
  the npm package ships (2.6 MB) instead of all of `docs/` and `references/` (17 MB), and copies
  `LICENSE`. An unknown argument, or `--dir` with no value, is refused with exit 2 before anything
  is installed or removed (`--uninstall --cursr` used to remove the Claude Code install). A failed
  install removes its `ffmpeg-skill.tmp-<pid>/` scratch folder, and `--uninstall` removes ones an
  interrupted install left.
- **Docs corrected against the code** (#466: A203, A204, A205, A206, A207, A208, A213, A214, A215;
  #467: A35, A248, A249). README: `contract_version` is 2.0, not 1.0; a PR does write
  `CHANGELOG.md` notes; three demos use AI-generated footage; the Gemini CLI install is the whole
  repository; the no-Node route copies `docs/contract.md`, not `docs/`. CONTRIBUTING: the MCP
  Registry entry is published by `release.yml`. Roadmap: `look.py --best-frame` never shipped, and
  the document ends at 2.0.0. CHANGELOG: the two `## 1.15.0` headings are one section, so the
  release-notes extraction reads all of it. The notes under `.claude/skills/` no longer say
  there is no release workflow, that an existing output is replaced without a word, that CI has
  no `concurrency`, that there are 22 tools, or that `probe` is an `analysis_only` tool.
- **Evals, demos and examples** (#467: A242, A245, A246, A250, A251, A252, A253, A272, A273).
  Gallery commands are shell-quoted (an unquoted `#` colour made the rest of a pasted line a
  comment). `examples/make_demo.sh` passes `--overwrite`, so a second run works, and says it runs
  13 of the 42 scripts. `evals/write_fixtures.py` builds `source.mp4`, so `kw1`, `ff1` and `--all`
  stage; `evals/grade_runs.py` reads `agent_prompts.json`; `evals/grade_runs_25.py` pairs each
  command with its own output by tool-use id, and grades a run that never started `NOT_RUN`;
  `evals/README.md` counts 99 + 11 prompts and says which paths in them are the maintainer's.

### Fixed

- **In the paths below, a measurement that did not happen is reported as not measured instead of as a value or a pass**
  (A60, A67, A76, A97, A111, A113, A114, A117, A131, A172, A182, A193, A236, A237, A239, A240,
  A241, A257). `check.py` PASSed the duration of a file that states no length (read as 0.00 s) and
  dropped its `--content` black/frozen/silence rows; those rows are now "could not measure"
  (duration FAILs under a length limit), as are an unread frame rate and file size. Its aspect row
  reads the displayed frame, so a 16:9 anamorphic file (1440x1080 at SAR 4:3) is 16:9, not 4:3,
  and `--platform custom --tp N` without `--lufs` now measures the true peak instead of reporting
  0 failed. `multicam.py --fix-drift` reports `drift_ppm: null` and a `drift_skipped_reason`
  (`too_short` / `low_confidence`, a `drift_correction_skipped` skip) for a camera whose drift it
  did not measure, as `sync.py` does, where it said 0.0. A clip shorter than one 400 ms loudness
  block is not silent: `loudness.py --measure-only` says `too_short` with its true peak and a
  normalisation is refused (`error.reason: audio_too_short`) without telling the caller to replace
  the audio; `export.py` records `loudness_not_measured` with the measured peak instead of
  `output_audio_silent`, and `check.py`'s loudness row WARNs. A loudness step on an output with no
  integrated loudness fails (`not_measured`) where a silent one passed. `loudness.py` reports
  `loudnorm_mode` and, when loudnorm fell back to dynamic mode, its shortfall note says so instead
  of blaming the encoder. `caption.py` reports `size_used: null` when no fit ran (a
  `--transcribe --dry-run`), `fit_scope: file` with a note when `--fit-size-scope cue` met the
  plain SRT burn (which draws one size), and a kept subtitle track's own default disposition in
  `--mode mux` (`probe.py`'s `subtitle_stream_details` carries `default`), clearing it when
  `--default-track` makes a new track the default. `render.py --dry-run` plans a clip's speed on
  its in..out (a stand-in 10 s only when nothing can be read, recorded as
  `speed_length_placeholder`), and a pack row whose check did not run says `not checked`, not
  `pass`. `overlay.py` and `graphics.py` refuse a `--start` at or after the end of the video,
  where they completed `verified: true` with nothing drawn. `pad.py` records the even scale it
  adds (`odd_dimensions_scaled_even`). A stopped run says "nothing was written" only when no file
  it wrote is on disk. `verify.py --dry-run` (accepted and ignored) says `dry_run: false` and a
  note. The contract lists `metadata` (`--auto-chapters`), `cut` (`--snap beats`), `render` and
  `batch` as `analysis_only` under `--dry-run`, which a test now derives from what each tool's dry
  run decodes; `report`'s note no longer claims contact sheets are measured, and `commands` no
  longer claims every ffmpeg command line.
- fix: a measurement that did not happen is reported as not measured (#490)
- chore: tests, CI, installer, evals and docs findings from the audit (#489)

## 3.6.6

_Automated release: version and notes generated from pull requests merged since 3.6.5._

### Fixed

- **A tool writes the picture and the sound it measured, on a file with two of either** (A110,
  A118, A128, A258). Where a command had no `-map`, FFmpeg's default selection chose the largest
  picture and the track with the default disposition or the most channels, while every
  measurement and check was taken from what `probe()` describes: the first picture that is not a
  cover (`V:0`) and the first audio track (`a:0`). `loudness.py` measured track 1 and applied that
  gain to track 0 (a -16 LUFS target came out more than 10 LU short); `export.py` exported a different track
  depending on whether the source had a subtitle stream; `cut.py` and `crop.py` wrote the larger
  picture they never probed (`crop.py`'s rectangle was checked against the other one);
  `stabilize.py` analysed and wrote it too. `audio.py --mono` read the channel count of track 0
  for the `--audio-stream` track, so a stereo track came out stereo and a mono one lost 6 dB.
  `_common.probe.probed_maps()` now maps those streams, and the shared measurements
  (`decode_pcm_mono`, `decode_gray_frames`, `measured_level_dbfs`, `detect_silences`,
  `detect_scenes`, `analyze_levels`) read them, as do `check.py`'s loudness row, `cropdetect.py`,
  `look.py`, `scenes.py --sheet`, `silence.py`'s cut levels and `sync.py`'s output. A file with
  one picture and one sound builds the same `cut.py` stream copy as before; with several, the copy
  maps the first subtitle stream where the container holds it as it is and reports it dropped
  (`dropped_non_av_streams`) where it does not.
- fix: map the picture and sound probe() describes on every tool (#484)

## 3.6.5

_Automated release: version and notes generated from pull requests merged since 3.6.4._

### Fixed

- **Caller text and JSON files are read one way, and odd input is read as ffmpeg reads it or
  refused as `kind: input`** (#457, #465: A262, A269, A73, A19, A268, A16, A15, A270, A66, A12,
  A20, A14, A13, A18, A17). Text files go through one reader that drops a UTF-8 BOM and ends every
  line at `\n` (`\r\r\n` is one line end): `metadata.py --chapters`, `silence.py
  --filler-words` and `--words` and `join.py --list` no longer keep the BOM in their first entry
  (join's `--list` is also refused as input, not a traceback, when it is not UTF-8). SRT cues are
  grouped by timing line: an SRT with no blank lines between cues, `\r\r\n` line ends, position
  fields (`X1:.. Y1:..`) or a second `-->` reads as ffmpeg's SRT demuxer reads it, and a cue line of
  only spaces no longer splits the SRT `write_srt()` writes. `caption.py --text` splits a line at
  `\n` only (not U+2028 or U+0085), and reads `3 to 5 apples` as text: with `to` both sides must be
  clock times (`0:03 to 0:05`); `0-1 Hello` still reads bare seconds. JSON files a caller names
  (render projects and plans, batch recipes and their project, brand files, `--words`, `cut.py
  --snap-source`) nested too
  deep, or of the wrong type where the run reads them (`clips[].speed`, `audio.stems`,
  `export.preset`; a plan's `inputs`, `unbound_inputs`, `verify`, `commands`, `cwd`; a recipe's `glob`, `project`,
  `output_dir`, `suffix`, `ext`, `clip_key`, an absolute glob or a step that is not a list; a brand
  that is not an object or whose `caption`/`styles.caption` is not one), are refused as
  `kind: input`; a plan gets the new `error.reason` `plan_field_invalid`. In a whisper word-timing
  JSON, a segment of the wrong shape (a string or a list) contributes no word timings, as the
  reader's docstring says, while valid words elsewhere in the file are still read;
  `silence.py --words` refuses a file only when no valid word is left. `caption.py --ass`
  with `--offset` refuses a file that is not UTF-8 on the real run as the dry run does.
- fix: one reader for caller text and JSON files; SRT cues keyed on timing lines (#483)
- test(join): cut, crop and join of three H.264 + AAC parts keeps every frame (#482)
- test(join): short H.264 + AAC MP4 clips keep their frames (#481)

## 3.6.4

_Automated release: version and notes generated from pull requests merged since 3.6.3._

### Fixed

- **A file put at the output path during a run is no longer replaced where the tool replaces it
  after a check** (#470). Whether an existing
  target may be replaced was decided at the output check, before the encode, and the replace
  after it did not look again: a file another process saved there meanwhile (over a file
  `batch.py --watch` had delivered, or at a path that was empty) was replaced. `run()`,
  `place_output()` and the files export.py and silence.py replace themselves (the fill beside a
  key, `--normalize`, `--timemap`) now compare the target's identity under the output lock right
  before the replace and refuse a changed or new file (`kind: input`, `reason: output_exists`),
  removing the new output's temp. A fill and its key are both checked before either is replaced,
  and the fill is put back if the key's replace then fails; a symlink created at an absent
  target, or a directory link switched on the way to it, counts as a different file.
  `--overwrite` still replaces whatever is at the path. Not covered: a process that ignores the
  lock file and writes the target in the instant between the last comparison and the replace; a
  target that did not exist, created between that comparison and ffmpeg opening it (ffmpeg
  writes it directly); and side files written with a plain open (subtitles, EDL, chapter lists),
  which are not compared again.

- **`sequence.py` keeps every frame on its frame grid in a long sequence** (#474). Each image was
  written to the concat list as `duration 0.033333` at 30 fps, 3.3e-7 s short of 1/30, and the
  demuxer adds the durations up: after about 50,000 frames (28 minutes) the running total was half a
  frame behind and a frame could be dropped or repeated; 29.97 and 23.976 drifted the same way.
  Each duration is now the difference of two frame positions at the exact rate, each rounded once
  to the microsecond, so the total stays within half a microsecond of the frame's time. `--fps 29.97`
  and `23.976` are read as 30000/1001 and 24000/1001, as the other tools read them, and the output
  is tagged at that rate. Each image is also read at that rate (`option framerate` per concat
  entry), not the image demuxer's default 25: two images could land on one input timestamp (at
  29.97 frames 3 and 4; at 120 fps a third of them) and the fps filter repeated one and dropped the
  other, with the frame count still right. Test:
  `test_sequence_keeps_every_picture_in_order_at_a_high_rate`.

### Changed

- **A version that was tagged but never reached npm can be finished from CI** (#448). A release
  whose npm publish failed kept its tag, and a re-run skipped the publish because the tag existed;
  the only way out was a hand publish with no provenance. `release.yml` now takes a
  `workflow_dispatch` with a `version`; dispatched on the tag
  (`gh workflow run release.yml --ref vX.Y.Z -f version=X.Y.Z`), its `recover` job checks out the
  tag, refuses a malformed version, a missing tag, a run on another commit and a version npm
  already has, and publishes with `--provenance` under `latest` when the version is above every
  stable version on npm and `backport` otherwise (`.github/scripts/recover_release.py`). It then
  publishes the `plugin` branch when it has no commit for that version and its tip is older (a
  backport leaves a newer branch alone), and the MCP Registry entry when it is missing (never for a
  backport). A tag cut before this job existed (every tag up to v3.6.3) has no `recover` job at its
  commit, so dispatching on it cannot recover that version. Test:
  `test_release_recovery_publishes_only_a_tagged_version_npm_lacks`.
- fix: recheck outputs under the lock, sequence frame grid, release recovery dispatch (#480)

## 3.6.3

_Automated release: version and notes generated from pull requests merged since 3.6.2._

### Fixed

- **`join.py` cuts every clip to whole frames and its sound to whole samples** (#455). Each clip
  was trimmed to its length in milliseconds (`trim=duration=0.167` for 5 frames at 30 fps), and the
  next clip started after it: 60 five-frame clips had one-frame holes from about 8 s. The picture
  is now cut with `trim=end_frame`, the sound with `atrim=end_sample` at the samples those frames
  last (counted from the running total, so the sound stays within a sample of the picture), at the
  first clip's exact rate (30000/1001, where the fps filter used to run at 29.97). The result
  reports `frame_rate`, `clip_frames` and `transition_frames`.
- **A `join.py` transition starts on its frame** (#468). The xfade offset was written to the
  millisecond, and xfade starts on the first frame at or after it: 2.566667 s written 2.567
  started the fade a frame late (138 frames where 137 were due). Offsets are now frames of the
  output rate, written rounded down to the microsecond, the transition is a whole number of frames
  (at least one: `--duration 0` with a transition built `acrossfade=ns=0`, which FFmpeg refuses)
  and each acrossfade overlaps the samples of those frames, taken from the output's rounded frame
  positions so the sound never runs a sample longer per transition.
- **`join.py` reads a short clip without a last-frame duration at its own rate** (#475). FFmpeg 7.1
  read a 5-frame MOV that stores no duration for its last frame as 0.1333 s at 37.5 fps; join.py
  ran the whole join at that rate and held every clip to its 0.1667 s sound, 7 frames each (60
  clips: 418 frames for 300). The clip's declared `r_frame_rate` is used when the average is short
  by exactly the last frame, and its picture counts every frame it holds.
- **A slow `latest` on npm no longer stops the MCP Registry publish.** The release job waited five
  minutes for npm's `latest` to read the new version and then failed, which skipped every later
  step: 3.6.2 was on npm but not on the MCP Registry until the job was re-run. It now waits for
  npm to have the version (that is what the registry steps need), runs the registry steps, and
  only then fails the job if `latest` is still behind after ten minutes.
- fix(join): whole-frame clip lengths and frame-exact xfade offsets; release waits for the npm version, not for latest (#473)

## 3.6.2

_Automated release: version and notes generated from pull requests merged since 3.6.1._

### Security

- **Every GitHub Action is pinned to a commit.** A tag can be moved; the release job's
  third-party step ran on one after the release token was in the checkout. Each `uses:` now names
  the commit of the tag it replaced (Dependabot keeps them current), and a contract test refuses
  a tag reference.
- **Write scopes are granted per job.** No workflow grants a write scope at the top level any
  more; CodeQL, Pages, Dependabot auto-merge and the release each grant theirs to the one job
  that needs it, and checkouts that never push no longer keep the token.
- **The landing page loads its icon stylesheet with Subresource Integrity.** The unpkg script that
  added six stylesheets at run time is replaced by the one stylesheet the page uses, pinned by
  hash.
- **The input parsers are fuzzed.** `fuzz/` holds atheris targets for the time grammar, the SRT
  reader and the hardened timeline XML reader; ClusterFuzzLite fuzzes them on each pull request
  that changes `scripts/**.py`, `fuzz/` or the fuzzing setup, and for half an hour each week, and the contract suite runs every target on
  its seed inputs so a target that stops importing fails CI.
- `SECURITY.md` links the private advisory form by its full address, which also resolves outside
  GitHub's file view.
- **MCP annotations now match what a call can write.** `probe`, `check` and `cropdetect` were
  annotated `readOnlyHint: true`, yet `plan` + `overwrite` let them replace any existing file, and
  every tool said `destructiveHint: false`. Over MCP the server now runs the three read-only tools
  with `FFMPEG_SKILL_READ_ONLY=1`, which refuses `--plan` structured or in any raw `argv`
  spelling, and their schemas say so (`kind: input`, `error.reason: read_only_plan_refused`). Every tool
  that writes is now `destructiveHint: true`. The CLI is unchanged.
- **A structured value is never read as an option.** MCP arguments and render.py's stage commands
  pass a value that starts with `-` as one `--flag=value` token, so overlay text `-50%` or a title
  `--help` works instead of failing with "expected one argument". Positionals that start with `-`
  follow `--`, so an input named `--plan=x` can no longer set `--plan`.

### Fixed

- **`batch.py` project recipes read the project's side files beside the project.** Each item's
  copy of the project was written into its work directory with its relative paths unchanged, and
  `render.py` reads those against the project file's directory, so a project naming
  `"music": "bed.wav"`, a brand, captions or a chapters file failed every item after its earlier
  stages had encoded (the dry run said it would complete). The copy now carries them absolute.
  The same list of path keys is what `render.py` applies to its own project, so
  `audiogram.image` and `overlays[].font_file` are read against the project file too, not the
  working directory, and `multicam.py --write-project` writes its clip paths absolute, so the
  project renders from wherever it is written.
- **`batch.py --watch` no longer processes a source that is still being written.** A file copied
  into the watched folder was processed as the fraction already there and reported `ok` (and
  `verified` for MKV and TS); once the copy finished, every later pass refused that output with
  `output_exists`, so the truncated file stayed. A source is processed once its size and mtime
  are unchanged across one poll (first seen: last modified at least one interval ago); until then
  its row is `skipped: "settling"`. A file an earlier pass of the same watch delivered (the
  output and any side file a step wrote, such as an `.srt`), and nobody changed since, is
  replaced when its source changes. Each file is checked on its own, by the output check of the
  step that writes it (batch passes no `--overwrite`) or under the output lock when batch moves
  the output into place, so an edited sidecar (also one edited while the same item was still
  encoding: each file is recorded as it was when written), or an output another process put there
  meanwhile, is still refused without `--overwrite`.
- **Text symbols are no longer taken for emoji.** `♪ ✓ ★` (not emoji in Unicode's emoji-data)
  and `♥ ✔ ☺` (emoji only when VS16 follows) were counted as emoji because the whole Misc
  Symbols, Dingbats and Misc Symbols and Arrows blocks were. A `mode: none` run (auto on macOS, or
  on Linux with no colour emoji face) then cut SDH music notes and check marks out of the burned
  captions and said no face could draw them. In those blocks only Emoji_Presentation characters
  start an emoji on their own now, and a text-default one does with VS16 or a skin tone; the
  playing cards and mahjong tiles other than 🀄 🃏 are text too. The same rule reaches
  `graphics.py` and `overlay.py`, where such a title no longer switched to libass or reported
  `emoji: mono`.
- **A wrap pass that moves a break keeps the space that stood there.** The orphan, weak-line and
  rebalance passes guessed whether a space stood at a break from the script on each side, so a
  moved break in Korean, in Japanese or Chinese written with spaces, next to an emoji, or between
  Latin and CJK ran two words together (`늦지마세요`, `したよろしく`) while the result said
  `text_unchanged: true`. The greedy fill now records each break's space and every pass carries
  it. Korean is wrapped as the spaced script it is: at the spaces between words, never inside one
  unless the word alone is wider than the line (`broken_inside_word`). Shared by `caption.py`,
  `graphics.py` and `overlay.py --text`.
- **`caption.py` styles SRT markup on the routes where it writes its own ASS.** `--animate`,
  `--karaoke`, an emoji-forced ASS and the tiktok/reels/shorts templates drew `<i>`, `<b>`,
  `<font color>` and `{\an8}` as text, and counted them as width in the wrap and the size fit.
  They become the overrides ffmpeg's own SRT route gives them (`<u>` and `<s>` too); the wrap,
  the fit, the emoji placement and the blank-cue count measure the words only, and a cue split
  across `--max-lines` keeps its italics and position on every part. Any other tag or `{...}`
  block stays escaped text, as before; under `--karaoke` a `<font color>` is dropped for the
  highlight's colours, and `--karaoke-style word` no longer resets the cue's style (`{\r}`) after
  the active word. A tag pair around whitespace alone (`A<font color=red> </font>B`)
  stays around it through the wrap, rather than styling the next word, and a `{\an8}` that a
  `--max-lines` split puts in a later part places the earlier parts too.
- **`speedramp.py`: a sped-up segment no longer leaves the rest of the picture late.** `setpts`
  kept each sped-up frame's unscaled duration, and the concat started the next segment after it:
  a 2x segment followed by a 1x one showed every later frame two frames (67 ms) after its sound
  and wrote 92 frames for 90. Each segment's frames now get the source rate's durations back
  (`fps` after `setpts`, as `reverse` and `freeze` do); `0-4:2` writes 60 frames, `0-4:0.5` 240.
- **`sync.py --trim-second` no longer stream-copies a video source file.** The copy started at
  the keyframe before the trim point and showed the frames from it, so the "synced" file started
  early by up to a GOP (with a 5 s GOP nothing was trimmed at all) and still reported `verified:
  true`; even a keyframe on the trim point moved the picture by its B-frame delay. A video source
  is now re-encoded from the frame at the trim point and re-measures at 0; a sound-only source is
  still copied.
- **`cut.py`: an upper-case `.MOV`/`.MP4` output is an MPEG-4 output.** The join's container
  checks compared the suffix case-sensitively, so a `--segments` re-cut of more than 32 ranges
  (and every `silence.py` render keeping that many) into `IMG_0001_tight.MOV` wrote HEVC tagged
  `hev1`, which Apple players refuse, with the index at the end, and a copy join into `.MP4` lost
  `+faststart`. A `.TS` part list is also recognised as MPEG-TS for the copy join's check.
- **The start timecode moves with the start of the picture.** `cut.py` (copy and re-encode, one
  range), `fit.py --method trim` and `sync.py --trim-second` wrote the source's start timecode
  unchanged on a file that starts later (a cut from 1 s stamped 01:00:00:00 on frame 30), and so
  did a `render.py` clip with an `in`, disagreeing with the render's own `--export-timeline`. They
  now write the label of the frame the output starts on (drop-frame where the source is; a padded
  head counts back). A join of several ranges writes no start timecode, and a stream copy out of
  MXF writes none, both listed under `source_carry.dropped`. `source_carry` compares the
  timecode's value, not only its presence. The label is counted at the rate the output is
  delivered at (`fit.py --fps 50` on a 25 fps source starting 01:00:00:12 writes 01:00:00:24, and
  a `render.py` clip reaching `frame.fps` the same), a cut that starts before a picture which
  starts after the file's origin is stamped with that picture's first frame, and `sync.py
  --trim-second` and `fit.py --method trim` seek a second early and drop the margin on the output
  side, as `cut.py` does, so a B-frame HEVC camera does not lose the frames before a keyframe.
  The source label and the offset to the first frame are rounded once, at the delivered rate,
  and a delivered rate below 1 fps (where no frame count names a frame) writes no label instead
  of failing.
- **`audio.py --downmix` no longer clips, and uses the weights the docs name.** pan's `=` summed
  2.7× per side (3.2× on 7.1) and mixed the LFE in at 0.5, so a 5.1 with every channel at
  -6 dBFS came out hard-clipped (flat factor 20+) while the run said verified, and the weights
  were not the ITU ones `references/scripts.md` claimed. The fold-down is now ITU-R BS.775
  (centre and surrounds at -3 dB, LFE dropped), scaled with pan's `<` so each side's gains sum to
  1: in-phase channels cannot clip, and a front channel alone is 7.7 dB lower (9.9 dB on 7.1).
- **`color.py --to-sdr` takes the source peak to SDR white; `look.py`'s HDR frames match it.**
  The linearising zscale used `npl=--peak`, while `tonemap` reads linear 1.0 as 100 nits, so no
  HDR pixel reached white: PQ at 1000 nits and HLG at 100 % came out at Y 151 of 235, HLG reference
  white at 91, and raising `--peak` to a brighter master's darkened the picture further. It now
  linearises at `npl=100` and passes `peak=--peak/100` (HLG: always 1000 nits, the peak zimg
  decodes it to), so a PQ pixel at `--peak` nits and HLG at 100 % land on Y 235. `look.py` used
  the same `npl=1000` chain for HDR sheets and tone-mapped a BT.2020 SDR source too; it now uses
  `--to-sdr`'s chains at their defaults. `look.py --compare` converts each picture by its own
  tags: the first input's tone map ran on both, so an SDR clip beside a PQ one was read as PQ
  (and an HDR clip given second was shown untone-mapped).
- **`overlay.py --video --opacity` below 1 no longer shifts the colours of the whole frame.** The
  alpha was scaled with `colorchannelmixer`, which takes RGB only, so FFmpeg composited the main
  picture in RGB and it came back BT.601 under its BT.709 tag (the defect 2.10.2 removed from
  `--image`). The alpha is now scaled in YUV (`lut`). This covers `render.py` video layers with an
  `opacity` too. An untagged PiP over a BT.709-tagged main (or the other way round) is labelled BT.709 too:
  FFmpeg 8.0's overlay converted the tagged picture to the untagged one's "unknown" (BT.601)
  matrix, so the main picture shifted away from the PiP at any opacity.
- **Overlays onto a 10-bit HDR or ProRes source keep its 10 bits.** overlay's default format is
  8-bit, `format=auto` picks 8-bit beside an 8-bit layer and `drawbox` is 8-bit only on 6.1, so
  `broll.py`, `redact.py` (blur, pixelate), `graphics.py` (bars, boxes, emoji), `caption.py`'s
  emoji and `overlay.py --video` took the whole picture to 8 bits before the Main10 encoder, and
  `overlay.py --image` took it through 8-bit RGB, shifting its colours (Y/Cb/Cr 402/602/422 came
  out 399/608/418). These overlays now run at 10 bits in the source's chroma subsampling
  (`overlay_format()`), graphics.py draws its boxes as layers there, and a 10-bit PiP stays
  10-bit.
- **The sentence flags from 3.6.0 are named wherever transcription is.** `silence.py
  --transcribe` with `--sentence-min-silence` or `--sentence-margin-tail` runs the speech engine
  (under `--dry-run` too, and it may download a model on first use), but the contract's
  capabilities, refusal reasons and model-download statement, `PRIVACY.md`, the plugin README and
  `README.md` named only `--filler --transcribe`. README's `silence.py` row and SKILL.md's routing
  table now carry the 3.5.0 and 3.6.0 flags.
- **`silence.py`'s sentence lookup is a binary search.** Placing the word before each silence
  scanned the whole transcript once per silence: about 1.2 s for an hour of speech and 11 s for
  three hours. It is now proportional to the number of silences times the log of the words.
- fix: the audit's high findings (captions, timing, audio, colour, batch), MCP argument safety, and Scorecard hardening (#469)

## 3.6.1

_Automated release: version and notes generated from pull requests merged since 3.6.0._

### Security

- **A DASH manifest or an IMF composition playlist given as media is refused, whatever it is
  called.** The playlist guard knew HLS and ffconcat by name and first bytes only, so a DASH
  manifest saved as `clip.mp4` (with a `dash:profile` or the 3GPP `PSS:profile:DASH1`) made every
  tool follow its `BaseURL`: to another local file, which
  the output then contained (reported completed and verified), or over HTTP, which FFmpeg 6.1's
  `-protocol_whitelist file` did not stop. Both are now told the way ffmpeg's own probes tell
  them, by content, and refused as `media_path_is_playlist`.
- **`subfile,<options>:<url>` is refused as a URL.** ffmpeg opens it through the subfile protocol;
  the URL guard stopped reading the scheme at the comma and let it through, so the guards
  described the named file while ffmpeg read another.
- **A path with a line break is refused where it would go into a concat list** (`loop.py`,
  `join.py --copy`, `sequence.py`, multi-part cuts): `media_path_has_line_break`. Each line of a
  concat list is a directive, so such a name added entries and pulled a file named nowhere on the
  command line into the output.
- **The hidden temp files in the output directory are created exclusively.** The staging temp of
  an `--overwrite` run, `place_output()`'s temp, `export.py`'s key/fill temp and `batch.py`'s
  cross-filesystem delivery temp had fixed names and were opened through
  whatever was already there, a planted symlink included: the encode was written into the link's
  target and the output left as a symlink to it. A copy the tool makes itself is written
  through the descriptor that created the temp, never by reopening its name, and a directory that
  refuses the exclusive create fails the run (`output_dir_not_writable`) instead of handing ffmpeg
  a name nobody reserved. A lock's default audit log is opened without following a symlink.
- **`render.py` refuses an output that is any file the project names.** The guard compared the
  output with the clips and overlay videos only, so with `--overwrite` a project whose output was
  its own music bed, brand file (or the brand's logo or font), overlay image or font, caption
  file, beat source, or the project file itself replaced it. A `--stop-after` preview, which
  never writes the output, is not refused. `audiogram.image` and an overlay's `font_file` are now passed
  to their stages resolved against the project file, as every other project path is, instead of
  against the caller's working directory.

### Fixed

- **A colour given to `caption.py`, `graphics.py` or a brand must be six hex digits.** The check
  was on the length only: a six-letter name such as `yellow` or `orange` drew black text and was
  reported verified, and a quote or comma reached the filter graph and failed as `kind: ffmpeg`.
  It is now a `kind: input` refusal.
- fix(security): refuse DASH/IMF manifests and subfile URLs, refuse line breaks in concat paths, never write temps through a planted link (#456)

## 3.6.0

_Automated release: version and notes generated from pull requests merged since 3.5.0._

### Added

- **`silence.py --sentence-min-silence` and `--sentence-margin-tail`.** With word timings
  (`--words` or `--transcribe`), a silence that follows a sentence end gets its own floor and its
  own tail, and every other silence keeps `--min-silence` and `--margin-tail`: pauses inside a
  sentence can be tightened from 0.2 s while a sentence end is cut only from 0.3 s and keeps more
  room. A sentence end is the transcript's own punctuation on the word before the silence, never
  a guess from the sound; the result lists `silence_positions` and `sentence`, and with a
  transcript that has no such punctuation every silence uses `--min-silence` and `--margin-tail`
  and the run warns `sentence_ends_not_found`. With `--filler` the flags turn silence removal on
  as well. Refused with
  `--speech-aware` and without a transcript. Second part of #449.
- feat(silence): --sentence-min-silence and --sentence-margin-tail for the pause after a sentence end (#452)

## 3.5.0

_Automated release: version and notes generated from pull requests merged since 3.4.3._

### Added

- **`silence.py --margin-lead` and `--margin-tail`.** `--margin` kept the same amount of each
  silence on both sides. The two flags name the sides: `--margin-tail` is kept after speech ends,
  `--margin-lead` before it starts again, and each defaults to `--margin`. A last syllable that
  trails off into breath can keep 0.4 s while the next word keeps 0.1 s. The result's `margins`
  gives the two values the run used, and a `render.py` project takes `silence.margin_lead` and
  `silence.margin_tail`. First part of #449.

### Docs

- README: the MCP Registry is in the table of install routes. The entry
  (`io.github.kajisho5/ffmpeg-skill`) went live at 3.4.3, published by the release workflow.

### Changed

- **The release workflow publishes the MCP Registry entry.** `server.json`
  (`io.github.kajisho5/ffmpeg-skill`) was kept on the package version by every release but never
  sent: publishing meant running `mcp-publisher` by hand after a GitHub login. `release.yml` now
  does it after the npm publish, authenticated by GitHub's OIDC token for this repository (no
  stored secret), with `mcp-publisher` pinned to a release and its Sigstore bundle verified
  before it runs. The steps ask npm and the registry first and publish when npm has the version
  and the registry does not, so a re-run finishes a failed publish (for the version on `main` when
  it runs) and the next run can list the current version, released before
  this change, if its checks and the publish succeed. A failure never blocks or undoes a release, and a
  tagged version that npm does not have now turns the job red instead of passing unnoticed.
- feat(silence): --margin-lead and --margin-tail keep different amounts on each side of a silence (#451)
- test: read the icon word list from the publish script and bound the PNG chunk walk (#447)
- docs: the MCP Registry entry is live (#446)
- ci: the release workflow publishes the MCP Registry entry (#445)

## 3.4.3

_Automated release: version and notes generated from pull requests merged since 3.4.2._

### Fixed

- **The plugin's listing has a name, links and a privacy page.** The Claude plugin directory
  showed the plugin as "Ffmpeg Skill" (auto-filled from the name) with four of six links unset.
  `.claude-plugin/plugin.json` now sets `displayName` ("FFmpeg Skill"), `documentationUrl`,
  `supportUrl` and `privacyPolicyUrl`; the last points at a new `PRIVACY.md` that says what the
  tools do with data (nothing is collected or uploaded; transcription engines may download a
  model). No terms-of-service link: the project has none beyond its MIT licence. The plugin
  branch's `package.json` also drops `scripts`.
- fix: plugin listing name, links and a privacy page (#444)

## 3.4.2

_Automated release: version and notes generated from pull requests merged since 3.4.1._

### Fixed

- **The plugin's icon is picture data only.** The Claude plugin directory read the 3.4.1 icon as
  "contains a download-and-run command": `assets/icon.png` carries a 23 KB C2PA provenance chunk
  whose text, beside the compressed pixels, matched the check. The copy on the `plugin` branch now
  keeps only the PNG's picture chunks (the file in `assets/` is unchanged), and the branch's
  `package.json` drops `mcpName`, a field the directory lists as outside its allowed set.
- fix: the plugin's icon is picture data only (#443)

## 3.4.1

_Automated release: version and notes generated from pull requests merged since 3.4.0._

### Fixed

- **The plugin tree carries its listing icon and no longer carries the `npx` installer.** The
  Claude plugin directory's validation of the 3.4.0 `plugin` branch reported no icon (it reads
  `.claude-plugin/icon.png`, once, at the first submission) and flagged `bin/install.js` three
  times: a download-and-run pattern, a `bin/` folder, and a file type outside the allowed set.
  The installer is what `npx ffmpeg-skill` runs; a plugin host does the installing and nothing in
  the skill calls it. The branch now ships `assets/icon.png` as `.claude-plugin/icon.png`, leaves
  `bin/` out, and its `package.json` no longer names a `bin`. The npm package is unchanged.
  The same validation held six findings as "uses a credential from the user's machine". None
  reads a credential: each is a file that names a URL and also holds a word the check reads as a
  credential source (`pass --overwrite`, a `$FFMPEG_SKILL_HW` reference, an environment lookup).
  Two came from the repository README, so the plugin tree now carries a short README of its own,
  and `references/workflow.md` says "add `--overwrite`". The three that remain
  (`docs/contract.md`, `scripts/_contract.py`, `scripts/_common/runner.py`: an ffmpeg.org link
  beside a configuration variable) are left for the directory's reviewer.

### Changed

- **A plugin install copies 2.7 MB, not the repository.** The marketplace entry now names the
  `ffmpeg-skill/` directory of the `plugin` branch (a `git-subdir` source) instead of the
  repository root. Installed from the real branch at 3.4.0 by Claude Code 2.1.322 and Codex 0.167:
  2.7 MB each, no `.git`. The README's `marketplace add` commands gain `--sparse .claude-plugin`,
  which takes the marketplace checkout from 50 MB to 1.1 MB (Claude Code) and from 66 MB to 2.2 MB
  (Codex). Gemini CLI still clones the repository.
  The plugin route now needs Claude Code 2.1.69 or later (2.1.288 with git older than 2.39);
  `npx ffmpeg-skill` is unchanged.
- fix: plugin tree ships its icon and no installer; marketplace entry names the plugin branch (#441)

## 3.4.0

_Automated release: version and notes generated from pull requests merged since 3.3.0._

### Added

- **`check.py --compare REF --expect-changed SPAN[@X,Y,W,H]|none`: say where the picture may
  differ, and fail on a change anywhere else** (#439). After a small re-render ("fix the caption at
  0:12 to 0:18") nothing could tell, short of watching the file again, that the rest did not move:
  the `similarity` row grades one mean over the whole picture, and a 200x60 box on a 1080p frame
  leaves it above 0.99. A `change_scope` row now measures both files tile by tile (32x18, 8-bit RGB
  difference) and grades it against the declaration: a change outside the declared spans is a
  FAIL with its time, frame count and place; a declared span that did not change is a WARN; and
  two files that cannot be compared (another size, another frame count, a failed pass) are a FAIL,
  not a pass. `--change-floor` sets the per-tile floor (default 24 of 255, chosen from phone and
  screen-recording footage). Picture only, same-length edits only; `references/scripts.md` lists
  the limits.

### Fixed

- **No numeric flag of any tool takes `nan` or `inf` any more.** argparse's `float` reads both
  (and `1e999`), and every `type=float` flag of every tool passed them on: 232 of 232 runs across
  25 tools. Some ended as a traceback (`--fps nan`, `--timeout inf`, `graphics.py --scale`), some
  as ffmpeg's "Invalid argument" under `kind: ffmpeg` (`loudness.py -I nan`, `silence.py
  --threshold`), most were carried silently. One registration in the shared flag set now refuses
  them at parse time for all 42 tools (a failure document with `--json`, a usage error without),
  and the shared time parser refuses a non-finite time
  (`cut.py --start nan`, `--duration inf`, `pad.py --end nan`, an `@nan` rate) as `kind: input`.

### Changed

- **The `plugin` branch holds the plugin under `ffmpeg-skill/`**, not at its root. Installed from
  the 3.3.0 branch by `ref`, Claude Code cached 2.6 MB but Codex kept the whole clone (39 MB). As a
  `git-subdir` source both copy the directory alone (2.6 MB). The marketplace entry still points at
  the repository root until a release has published the new layout.
- check.py --expect-changed; refuse nan/inf for every numeric flag; plugin branch as a subdirectory (#440)

## 3.3.0

_Automated release: version and notes generated from pull requests merged since 3.2.3._

### Added

- **`source_carry`: every result says what the output lost from its source.** A tool that writes a
  media file compares what its first input carried besides the picture and the sound (subtitle
  tracks, chapters, a cover picture, surround channels, `creation_time`, the audio language tag, the
  start timecode) with the written file and reports `source_carry: {kept, dropped}`. A lost subtitle
  track, chapter list, cover picture or surround layout is also a `source_items_dropped` warning,
  unless the tool already says it through `dropped_non_av_streams`. Until now such a run was
  `verified: true` with no note (#401). The key appears only when the source had one of the items,
  never changes `verified`, and no tool writes a different file.

- **`npx ffmpeg-skill mcp`** starts the stdio MCP server (`python3 mcp/server.py`), the command
  the MCP Registry manifest (`server.json`, kept on the package version by the release bump)
  publishes. An OpenSSF Scorecard workflow runs weekly and on pushes to `main` (#369).

- **`tests/sweep.py`** runs one input through the 25 single-input tools and prints what each said
  (`--baseline PLAIN` keeps only the rows that differ from a plain clip's). With the
  `sibling-sweep` skill, the AGENTS.md rule and the PR template's "Siblings" section, a reported
  defect is now checked across the tools before it is fixed. Its first run, on the class behind
  #437, found #438.

- **Codex and Gemini CLI plugin installs find the skill.** `codex plugin marketplace add
  kajisho5/ffmpeg-skill` already installed the plugin, but Codex listed no skill for it: Codex
  0.167 and Gemini CLI 0.68 discover a plugin's skill only at `skills/<name>/SKILL.md`. The
  repository now carries `skills/ffmpeg-skill/SKILL.md`, generated from the root `SKILL.md`, a
  `gemini-extension.json` and a `.cursor-plugin/plugin.json`; the release bump moves their
  versions. Claude Code still counts one skill (#406).

- **A `plugin` branch with only what a plugin install needs.** Each release commits the npm
  tarball's contents plus the plugin manifest and the `skills/` copy (2.6 MB, 88 files) to the
  `plugin` branch. Pointed at the repository root, a Claude Code or Codex plugin install copies all
  28 MB of it, tests and evals included. The marketplace entry moves to the branch once the first
  release has published it.

### Fixed

- **`caption.py --srt --position` put the text in the wrong place** for every value but the bottom
  row (#436): `top` landed mid-left, `center` top-left, `top-left` top-right. The SRT burn hands its
  style to libass's `force_style`, which reads `Alignment` in the legacy SSA numbering, and it was
  given the v4+ numpad value. It now gets the legacy one (`top` 6, `center` 10, `top-left` 5,
  `top-right` 7); `--text` and `--transcribe`, which burn a generated ASS file, were right already.
- **An odd-sized 4:2:0 JPEG (a phone screenshot) failed with "Invalid odd size"** in `insert.py`
  and in every tool that converts a BT.601 source to BT.709 (#437): the `colorspace` filter, first
  in the graph, refuses an odd width or height. The frame is now padded to even for the conversion and cropped
  back to its own size after it, so no pixel is lost or resampled; an even-sized source runs the
  command it ran before.
- **An odd-sized clip failed in `caption.py` and aborted `stabilize.py`** (#438, found by sweeping
  the class behind #437). The runner's even-size retry put its scale at the head of the `-vf`
  chain, where a later filter could make the frame odd again; it now goes at the end, where the
  encoder reads it. `stabilize.py` scales an odd frame to even before both vid.stab passes
  (vid.stab asserts on one) and records `odd_dimensions_scaled_even`.
- **Release versions: a squash commit whose subject does not end with "(#N)" is resolved to its PR
  by the merge commit's SHA** (a failed lookup stops the release job instead of guessing)**.** 3.2.3 shipped three features as a patch because the subject ended
  "(#433, carries #432 and #434)" and the `feature` label was never read.
- Say what the output lost from its source; fix --srt --position and odd-sized video; plugin branch (#435)

## 3.2.3

_Automated release: version and notes generated from pull requests merged since 3.2.2._

### Added

- **An alpha-preserving path for grading and compositing.** `color.py --correct/--lut --keep-alpha` grades an alpha clip and keeps its alpha (split off before the grade, merged back unchanged, compared with the source's frame by frame); `graphics.py --keep-alpha` and `overlay.py --keep-alpha` draw on the input's alpha and write the element with it; `background.py --transparent` writes a fully transparent canvas to draw one element on. The line is ProRes 4444 by default (`--alpha-codec qtrle|png|vp9`), `--alpha-mode straight|premultiplied` says how the colour is stored, and the source's colour tags are kept as `--codec prores` keeps them. Every such run reads the alpha back as an `alpha` verification step (`alpha_codec`, `alpha_mode` in the result). Without the new flags the tools write what they wrote before.
- **`check.py --levels bt709|ebu-r103`** measures the broadcast signal range: a `legal levels` row
  with the share of luma and of chroma samples outside the standard's legal range, counted exactly
  in every frame (lutyuv mask + signalstats), the worst frame and min/max Y/U/V; FAIL when one frame
  has more than `--levels-tolerance` (1 %) out. The JSON `levels` document repeats it per clip and per
  `--levels-window` seconds (10), with signalstats' BRNG beside it. Limits follow the bit depth
  (bt709: 16-235 / 16-240 at 8 bits; ebu-r103: luma -1 %..103 %, 14-241). Without the flag the rows
  and the document are unchanged.
- **`color.py --legalize bt709|ebu-r103`** (with `--to-sdr`, `--lut` or `--correct`; `--correct`
  alone clamps only) clamps luma and chroma into the same limits as the last filter, after the 8-bit
  4:2:0 conversion, and measures the written file (`legalize`, verification step `legal_levels`,
  `legalize_residual` warning when the encode left samples out of range). It writes the H.264 line, so
  `--keep-alpha` and a `--codec` other than h264 are refused with it; `--drop-alpha` combines.
- **`cut.py --smart`**: a keyframe-aware, frame-exact cut for H.264. Only the frames from each cut
  point to the next keyframe (and from the last keyframe to the end point) are re-encoded, with
  libx264 matched to the source's profile, level, pixel format, reorder depth, size, SAR and colour
  tags. The whole GOPs between are the source's packets, joined through MPEG-TS parts (in-band
  parameter sets) and kept on the source's time base.
  - The result is checked before it is moved into place: the frame count and frame grid, the copied
    packets against the source's, framemd5 of the re-encoded parts and of the first 300 frames
    of each copied part, and the stream parameters (`smart.checks`, `smart_*` steps, `mode: smart`).
  - A source it cannot match, or a failed check, falls back to the full re-encode. The result then
    says why (`smart.reason`, `reason_code`, `reencode_reason` `smart_fallback`).
  - Without `--smart`, every cut is unchanged.
- **`probe.py --keyframes-near T[,T...]`** (`--keyframe-window`, 5 s): the keyframes around each
  time, with the nearest before and after (`keyframes`).

### Changed

- **An output that loses a used alpha is no longer `verified`.** `color.py` (`--correct`, `--lut`, `--to-sdr`), `graphics.py` and `overlay.py` on a source whose alpha is used (ProRes 4444, QuickTime Animation, PNG, VP9 with alpha; a frame below opaque) wrote opaque H.264 and reported `verified: true`. The run still completes and writes the same file, but a failing `alpha` step (`reason: alpha_dropped`), `alpha_dropped: true` and an `alpha_dropped` warning now say the alpha was lost; `--drop-alpha` records that an opaque output is wanted. An opaque source runs and reports as before.
- **`doctor` reads `ffmpeg -decoders`.** The capability names gain `decoder:<name>`, and the alpha tools' optional capabilities (`decoder:libvpx-vp9`, `encoder:qtrle`, `encoder:png`, `encoder:libopus`, ...) are resolved like every other one: `available`, `missing_optional` or `unknown`, never affecting `ok`. `detection` gains a `decoders` entry.

### Fixed

- **`overlay.py --video` with a layer that has alpha covered the picture with an opaque rectangle.** A VP9 layer stored with alpha (`export.py --preset vp9-alpha`) lost it in FFmpeg's own VP9 decoder and is now decoded with libvpx-vp9; an RGB layer (QuickTime Animation, PNG in .mov) lost it in its conversion to BT.709 YUV, which now keeps the alpha plane. Their transparent parts show the picture under them.
- Alpha-preserving path, broadcast legal levels, smart cut (#433, carries #432 and #434)

## 3.2.2

_Automated release: version and notes generated from pull requests merged since 3.2.1._

### Fixed

- **`scenes.py --beats` on a music bed with no picture, and to the ms.** An audio-only input
  (WAV/FLAC/MP3 ...) was refused with "input has no video stream"; it is now measured as one
  scene (`audio_only: true`), and `--sheet` / `--shots`, which need a picture, refuse it. Wrapped
  in a video, a synthetic click track's grid was 40-90 ms off (sound-design-skill's 20 ms check of
  `generate-bgm --bpm` could not pass): the 10 ms envelope is 220 samples at 22050 Hz, 9.977 ms,
  and was timed as 10 ms (0.23 % stretch, 68 ms over 30 s), and the tempo was a whole number of
  envelope steps (90 BPM as 0.67 s, 3.3 ms a beat). `beat_grid.step_s` is now the real step, the
  tempo and phase are refitted to the onsets, and each onset is placed on the decoded samples
  (new `beat_grid.onset_refinement`). On 90/120 BPM click tracks every beat is within 1 ms
  (WAV/FLAC), 9 ms (MP3). `cut.py --snap beats` measures its own grid at the real step too.
  With `--beats` the decode is checked (a failed decode is an ffmpeg failure, not "no steady
  pulse"), and under `--dry-run` an input an earlier plan stage has not written is skipped
  (`measurement_input_pending`) instead of failing the plan in ffmpeg.
  Contract: `scenes` is `audio_only: true`, `video_required: false`; `audio_only`, `beats` and
  `beat_grid` are described in its output schema.
- fix(scenes): --beats on audio-only input, beat grid within 1 ms of a click track (#431)

## 3.2.1

_Automated release: version and notes generated from pull requests merged since 3.2.0._

### Fixed

- **`audio.py --denoise-strength` accepts 20..60, down from 10..60.** The value becomes afftdn's noise floor `nf=-N`, which ffmpeg accepts only in -80..-20, so 10..19.99 passed the check and then failed inside ffmpeg (exit 222). Those values are now refused as `kind: input` before ffmpeg runs; the help text says the value is a starting noise floor that `tn=1` tracks, not an amount removed. The default 25 and every value from 20 to 60 produce the same filter as before.
- Fix audio.py --denoise-strength range to match afftdn nf (20..60) (#379)

## 3.2.0

_Automated release: version and notes generated from pull requests merged since 3.1.8._

### Added

- **`look.py --guides title,action,4:3`** draws broadcast safe-area outlines (93 % action, 90 % title, and the 4:3 centre cut with its own) on the preview PNG, never into a video, alongside `--safe PLATFORM` (#423).
- **`export.py --preset key-fill`** writes a fill and a key (the alpha as a luma matte) from one alpha source in one run, ProRes 422 HQ with the source's start timecode; it checks both hold the same frames, size, rate and length, checks the key's level against the source's alpha, and reports both SHA-256 hashes; the source's subtitle/data streams are not written and are listed in `non_av_streams` (#418).
- **Alpha masters in `export.py`**: `--preset prores4444|prores4444xq|qtrle|vp9-alpha|hap-alpha` keep the source's alpha (a source without one is refused), take `--alpha-mode straight|premultiplied`, and read the alpha back over every written frame against the source's (`alpha` verification step); a VP9 source is decoded with libvpx-vp9, and `--hw` leaves them on the CPU (#417). Image sequences (PNG/EXR) are not included.
- **`loudness.py --versions streaming,ebu-r128,broadcast-jp`** (or `LUFS/TP` pairs) writes one normalised file per target from one master, each measured after; `verified` holds only when every version met its own target (#421).
- **`export.py --preset dnxhr-lb|dnxhr-sq|dnxhr-hq|dnxhr-hqx|dnxhr-444`**: DNxHR editing masters (.mov, PCM audio, source size and rate) beside `prores`. These presets and `prores` now read the written codec, profile and pixel format back as a `codec` verification step (#419). DNxHD at its fixed broadcast sizes and bitrates is not included.
- **`loop.py --crossfade S`** fades the clip's last S seconds into its first S, picture and sound, so every repeat meets the next without a jump; `--times 1` writes one seamless loop file (#422). Every loop now reports its first seam measured (`seam`: picture step against the typical frame-to-frame step, sound level step) and checks its length against the request (`expected_duration`) and its streams.
- Delivery features: alpha masters, key/fill, DNxHR, loudness versions, seamless loops, safe-area guides (#430)

## 3.1.8

_Automated release: version and notes generated from pull requests merged since 3.1.7._

### Fixed

- `render.py` with both an `export` and a `chapters` stage failed with `output_exists` on a fresh
  output path (its dry run said completed), leaving the delivery without chapters: the chapters
  stage replaced a file export.py had written as a child process, which the guard took for someone
  else's. A file a stage of this run wrote now counts as the run's own (#415).
- `metadata.py` (and so render's chapters stage) wrote an MP4 with its index at the end, undoing
  the export's faststart; MP4/MOV/M4A/M4V output is now `+faststart` (#415).
- The re-encoding tools named a `.webm` source's default output `.webm`, which their x264/AAC
  encodes cannot be written into: the dry run said completed and the run failed in the muxer. The
  default is now `<stem>_<suffix>.mp4`; `metadata.py`, a stream copy, keeps `.webm` (#415).
- `waveform.py --title/--srt/--text --dry-run` planned the text at font size 0 without saying the
  numbers were placeholders; a note now says so (#415).
- `batch.py` never removed its `.work` intermediates, so two sources with one stem (`clip.mp4`,
  `clip.mov`) refused each other's, and a later run was refused on the previous run's. Each item now
  works in a directory of its own, removed when it ends (#415).
- `batch.py` marked an item `ok` with an output that was never written when the last step names no
  `{out}` (a recipe ending in `check.py`), and its cache entry then missed on every run. Such a step
  passes its input on and the last written file is delivered. A recipe in which no step writes (a QC
  pass with `check.py` or `probe.py`) reports each row with `written: false` and a note, and its
  cache entries no longer miss as `output_missing` on every run (#415).
- `batch.py`'s final-name collision check missed names that differ only in case, which are one file
  on macOS and Windows (#415).
- After a full disk, a missing encoder or an unreadable input, `export.py`'s subtitle/data fallback,
  `color.py --retag`, `cut.py`'s copy paths and `sync.py`'s copy paths encoded again (up to three
  times) and blamed the subtitles or the copy; they now report the first failure, as
  `run_keeping_subtitles()` does since #389 (#415).
- A timeout or interrupt after the deliverable was written (`export.py --normalize`, `render.py`'s
  chapters and check stages) said "nothing was written" while the file stayed; the message now names
  the kept file and the document carries it as `output`. `export.py --normalize` exited 1 when its
  loudness pass timed out or was interrupted; it now exits 124 / 130 / 143 like render.py (#415).
- ffprobe calls ignored a `--timeout` below 120 s, and a probe that hit its own 120 s ceiling advised
  raising `--timeout`, which could not help. Probes now take `min(120 s, --timeout)` (#415).
- Follow-ups from the #428 review: `export.py --preset copy` keeps a `.webm` source's extension;
  `render.py` exits 124/130/143 when an executed plan's tool or a pack destination is stopped, and
  carries the delivery an export stage kept as `output`; `export.py` says the export is kept when a
  read after the write is stopped; `batch.py` names a delivered intermediate by its own container
  (`.mp4`), delivers under the output lock through a sibling temp across filesystems, refuses an
  existing output in `--dry-run` too, handles stems near the 255-byte name limit, and refuses an
  `output_dir` that is the input folder (which let `suffix: ""` with `--overwrite` replace the sources);
  its cache key covers the files a step names (`check.py --compare REF`, a LUT), so editing or
  removing one reruns the items; `check.py
  --dry-run` on a not-yet-written file no longer crashes; a child killed by a signal exits 128 + the
  signal (#415).
- Dry-run honesty, process handling, faststart and batch/render orchestration (#415) (#428)

## 3.1.7

_Automated release: version and notes generated from pull requests merged since 3.1.6._

### Fixed

- `silence.py --filler` never cut a filler word narrower than about 0.36 s but reported it as
  removed: `--margin` was taken off each side of the filler span too, which turned it inside out
  (`kept_duration` longer than the input). The margin is now kept around silences only; a filler
  cut is the word plus `--filler-pad`. A silence narrower than two margins removes nothing instead
  of overlapping its neighbours (#414).
- Transcripts were early by the sound's start offset in `caption.py --transcribe` and
  `silence.py --filler --transcribe`: the engine's 16 kHz WAV began at the sound's first sample, so
  with a sound 0.276 s after the picture every cue landed 0.276 s early and `--filler` cut the wrong
  276 ms. The WAV (and `--karaoke`'s word-energy decode) is now padded to the file's clock
  (`aresample=async=1:first_pts=0`, as #409 did for `decode_pcm_mono`) (#414).
- `silence.py --filler --transcribe` on silent audio blamed the Whisper build ("produced no
  word-level timings") instead of refusing with `reason: "no_speech"` as contract.md promises;
  a Whisper engine whose transcript holds no text is now `no_speech` (#414).
- `caption.py --transcribe` on a video with no audio stream failed unclassified (`kind: ffmpeg`,
  "Stream map '0:a:0' matches no streams"); it is refused as `kind: input` before any engine
  runs, dry run included, as `silence.py` refuses it (#414).
- `render.py --export-timeline` (#414):
  - ignored the source's start timecode: a camera file tagged `01:00:00;00` was exported with
    source in/out `00:00:01:00`, outside the media for a conform. EDL source timecodes now count
    from it (drop-frame labels where the source's timecode is drop-frame), the FCPXML asset
    `start` and OTIO `available_range` start at it;
  - counted EDL source timecodes at the sequence rate, so a 25 fps clip in a 29.97 sequence got
    frame `:29`; each clip's source timecode is now at its own rate;
  - kept a clip `out` past the end of its media (10 s of a 6 s clip, where the render clamps);
    the clip now ends at the media's end, with a note, and an `in` at or past the end is refused
    as `cut.py` refuses it;
  - dropped a chapter at or past the end silently, while the render's `metadata.py` refuses it;
    such a chapter, or one that does not come after the one before it, is now refused
    (`kind: input`).
- `caption.py --mode mux` copied an input's own subtitle tracks whatever the output container, so
  subrip from `.mkv` into `.mp4` ("Could not find tag for codec subrip") and mov_text into `.mkv`
  failed unclassified. Existing tracks are now converted per container as `export.py` converts
  them (#380's rule, now shared in `_common/runner.py`, with WebVTT for `.webm`), a track no
  container conversion fits (a bitmap one in `.mp4`/`.webm`) is refused as `kind: input`, and so
  is a `.webm` mux of a picture or sound WebM cannot hold (H.264/AAC) (#414).
- `caption.py` handed a caller's SRT that needed no layout change straight to ffmpeg's SRT reader,
  which reads another grammar than the tool: `00:01,000` (no hours) was refused as
  `input_unreadable`, and `00:00:01,5` was burned at 1.005 s where the tool counted 1.5 s. A file
  whose timing lines are not in the grammar both share is burned and muxed as the copy the tool
  writes (`<out>_adjusted.srt`; an extra `--mode mux` track as `<out>_trackN.srt`) (#414).
- On Windows an explicit `--font` was resolved by file-name prefix, so installed families were
  missed and reported as `font_substituted` "not installed here": `Malgun Gothic` resolved to
  `YuGothM.ttc` (no Hangul), `Microsoft YaHei`, `Nirmala UI`, `Leelawadee UI` and `Times New
  Roman` to `arial.ttf`. The family's own file is now looked up first in the table of what Windows
  installs under which name (`WINDOWS_FONTS`, plus the common Latin families) (#414).
- `contract --json` left out output keys the tools emit and contract.md documents
  (`dropped_non_av_streams` on 19 tools; cut's `mode`, `requested_*`, `output_duration`,
  `duration_delta_seconds`, `nearest_keyframes`, `snap`; silence's `cut_points`, `cut_warnings`,
  `removed_seconds_total`, `timemap`, `silence_kinds`, `silence_breakdown`, `hint`; probe's
  `timecode`, `chapters`, `subtitle_stream_details`) and three error reasons the ASR refusals
  emit (`no_speech`, `engine_failed`, `english_only`). They are published, those three refusals
  now also carry `error.reason`/`error.details` (the top-level `reason` stays), and the test that
  lists every refusal reason reads `die(..., reason=...)` calls too (#414).
- Review follow-ups: `caption.py --mode mux` reports each track's language/title as the written file carries them, checks the `--audio-stream` it copies for `.webm`, converts an EIA-608 track (kept as is in `.mov`), and no longer copies an SRT whose cue text holds `-->`; `silence.py` refuses a non-finite or negative `--margin`; a Whisper segment with no `text` is not `no_speech`; a start timecode the source rate cannot have is read as none, and the EDL `M2` speed is at the clip's own rate (#414).
- Subtitles, transcription, timeline export, Windows fonts and contract drift (#414) (#427)

## 3.1.6

_Automated release: version and notes generated from pull requests merged since 3.1.5._

### Fixed

- On FFmpeg 7.0+, `freeze.py --at` lost its hold (`--at 1 --hold 1` on a 2 s clip came out 1.97 s, and
  the sound ran a second past the picture) and `reverse.py` did not hold the last frame of a picture
  shorter than its sound (408 ms off): from 7.0 `setpts` leaves the frame rate unknown and the frame
  durations 0, so a `tpad` clone after it adds nothing. Both now clone before the shift; the graph
  is the same on every version, and both end on an `fps` at the source's rate, which gives back the
  frame durations `setpts` clears (the last frame was written with none: 3.967 s for 4 s) (#409, #411).
- `color.py --lut` shifted every colour even with an identity LUT (2FAE4E came out 249A4B): libavfilter's
  own conversion into `lut3d`'s RGB read the frame's BT.709 tag and the one back used BT.601. Both legs
  are now explicit BT.709 conversions through float RGB, and a `--lut-strength` blend is made in that
  RGB too; an identity LUT returns what `--lut-strength 0` does (#410).
- `join.py`, `multicam.py`, `grid.py`, `broll.py` and `overlay.py --video` mixed a full-range clip in a
  plain pixel format (VP9 and AV1 full range, any 10-bit full range, which decode as `yuv420p` tagged
  `pc`) with limited-range ones without converting the range, so one of them was shown in the other's
  range (C03028 came out C9251B). Every SDR picture these tools mix is now taken to limited range
  first. The limited-range layers `graphics.py` (boxes and bars with a colour), emoji PNGs and
  `overlay.py --image` composite were put on a full-range main the same way (30B050 came out 37A757);
  that main is now taken to limited range under them (#410).
- On FFmpeg before 7.1, a colour drawn on such a full-range picture landed in limited range: a pad's
  black read 101010 and white EBEBEB (`pad.py`, `fit.py`, `overlay.py --text` ...), and a colour with
  chroma on a 10-bit full-range picture came out oversaturated. The picture is now taken to limited
  range before the drawing on those versions; FFmpeg 7.1+ commands are unchanged (#410).
- `look.py` (frames, `--compare`, contact sheet), `scenes.py --sheet` and `export.py --preset gif`
  decoded an untagged source as BT.601 (C03028 came out B31F28), while every encode takes it as
  BT.709. Its frames are now labelled BT.709 (tags only) before the conversion to RGB (#410).
- `color.py --correct` with every option at its default tinted grey (808080 came out 7E7E7B):
  `colortemperature=temperature=6500` was always in the chain and is not an identity. The term is
  left out at 6500 K (#410).
- `grid.py --cols 1 --rows 1` reached ffmpeg and failed there with exit 222 (`xstack` takes two inputs
  or more). It is now refused up front as an input error (#410).
- `silence.py` drifted picture and sound apart at every cut, even on a clean source: each kept range
  was rounded twice, the picture to whole frames and the sound to whole AAC frames, and the errors
  added up (about 150 ms over 21 ranges of a 61 s talk; 5, 40 and 75 ms over three ranges), and
  `--timemap` was off by as much. A sound that starts after its picture was also moved early by its
  whole offset (+280 ms). The kept ranges are now re-cut the way `cut.py --segments --accurate`
  cuts them: both streams on the same frame-grid bounds, shifted by one constant, a late sound padded
  with silence. Each kept bound is moved to the nearest frame time first, and `--timemap` is built from
  those bounds, so its output times are the output's. The old render kept both boundary frames of
  every range, one frame more per range than was kept (#409).
- `sync.py` and `multicam.py` measured a sound track that starts after its file's start from its
  first sample: a track 0.3 s late measured +2.279 s for +2.000 s, `--replace-audio` placed it about
  270 ms late, and `multicam.py` cut the camera's picture that far off and rebased its sound too. The
  audio decode now pads a late sound so its samples are on the file's clock (this also corrects
  `scenes.py`'s audio envelopes and `cut.py`'s beat grid on such files), and both tools place the
  sound on its own file's clock before delaying it (#409).
- `freeze.py`, `speedramp.py`, `join.py` (since #338), `broll.py --audio b|mix` and `reverse.py` moved
  one stream against the other on a source whose sound or picture starts late, or whose sound runs
  past its picture: `freeze` +279 ms (late sound) and -100 ms (late picture), `speedramp` +570 ms at
  0.5x, `join` and `broll` +279 ms, `reverse` +396 ms for a sound 0.6 s past the picture (a
  stream-copied cut went from -17 to +61 ms). Each now cuts both streams on the same frame times and
  shifts them by one constant, as `cut.py`'s re-cut does; `reverse.py` turns both about one end (#409).
- `loop.py` lost a frame and slid the sound on every repeat of a clip whose sound starts late (795 of
  810 frames, 43-51 ms): `-stream_loop` took each repeat's length from the streams' spans without the
  last frame. The repeats now come from the concat demuxer, one entry per repeat, each the file's
  whole length, with the late sound's gap filled with silence (#409).
- Footage that stores non-square pixels (DV, HDV/XDCAM 1440x1080, DVD) came out squashed from
  every tool that scales (fit, export, grid, join, broll, multicam, look, ...), `crop.py` read its
  rectangle in the stored frame, and caption, `overlay.py --text` and graphics drew text the
  player stretched 1.78x. `probe.py` now reports `sample_aspect_ratio`, and every tool that sizes,
  crops, places or draws on the picture first scales it to square pixels at its display aspect
  (its height kept) and says so in `notes`; rectangles, margins and sizes are in that displayed
  frame. A tool that only re-encodes keeps the stored size and its SAR (#411).
- `graphics.py`'s `title`, `lower-third`, `chapter` and `bug` never wrapped, so a long title ran
  off the frame (also through `render.py --template`). They now wrap with the same `wrapped()`
  helper `sticker`, `hook` and `meme` use, and the lower-third bar widens to the widest line.
  `overlay.py --text` wraps a line wider than the frame between the margins and says so in `notes`
  (#411).
- `look.py`'s contact sheet stamped an MPEG-TS's tiles one seek late (about +0.5 s); it now reads
  the stamps off the file's own timestamps. `scenes.py --sheet` picked the wrong frames on a
  variable-frame-rate source (a frame number from start x average fps); it now picks each scene's
  first frame by time. `look.py --compare` stretched the first picture to the second's aspect; both
  are now letterboxed into boxes as tall as the taller one (#411).
- `grid.py` drew a Japanese, Chinese or Thai filename label as empty boxes while reporting
  `substituted: false`, and a label wider than its cell kept only its tail. Each label now gets a
  font that covers its script, and a long one is shortened from the end with an ellipsis (#411).
- `freeze.py --at T` held the frame before T (at a cut, the last frame of the previous shot); it
  now holds the frame shown at T (#411).
- An hh:mm:ss:ff time typed off a source's start timecode (01:00:01:00 on a camera file starting at
  01:00:00:00) was refused as past the end with no word on why. The refusal's `hint` now says the
  time counts from the file's first frame and names the frame meant; the time grammar is unchanged
  (#411).
- `broll.py` with an odd-sized A-roll failed unclassified (`kind: ffmpeg`); the A-roll is scaled to
  even up front and recorded as `odd_dimensions_scaled_even` (#411).
- A JPEG with an EXIF Orientation tag (a phone's portrait photo) was sized as landscape by
  `insert.py` and `sequence.py`, which cropped a sideways window out of the upright picture
  ffmpeg decodes. `probe()` now reads a still's rotation off its decoded frame (#411).
- Review of #416: `freeze.py` without `--at` (the clip's end) held nothing in `--mode insert` (the
  picture kept its length, the sound gained the hold); it now holds the last frame as `--mode extend`
  does. On a variable frame rate a hold whose one-frame window held no frame (frames at 0.033 and
  0.100, `--at 0.06`) was lost too; the hold is now the first frame at or after the cut (#409, #411).
- `silence.py` with more than 32 kept ranges replaced its input under `-o <input> --overwrite`: the
  chunked join's last command never names the source, so the same-file check did not see it. It is
  now refused up front. Its `keep`, `kept_duration`, `removed_seconds` and `--edl` described the
  unsnapped bounds while the render and `--timemap` held frame times (0.385-2.115 for 0.4-2.1), and
  an EDL bound rounded past its frame re-cut one frame late; all now describe the rendered ranges,
  frame times written down to the millisecond (#409).
- `insert.py` noted the square-pixel scale of a non-square-pixel still but never ran it, so the still
  lost a band top and bottom; `cropdetect.py`, `sequence.py` and `waveform.py --image` squared the
  picture without the `notes` line. The EXIF-rotation probe read a still named `photo%02d.jpg` as an
  image sequence and found no rotation (#411).
- `straighten.py --fit crop` pre-scaled by a square's factor (|cos|+|sin|) and left two corners black
  on a 16:9 frame; it now scales by |cos| + max(W/H, H/W)|sin| of the displayed frame (#411).
- `speedramp.py` accepted a segment whose two ends fall on one frame (1.01-1.02 at 30 fps) and
  applied its factor to no frame; it is now refused as an input error (#409).
- `graphics.py` placed a PNG emoji on a wrapped line as if the label were one line (first line's y,
  the earlier lines' width added to x); a title wrapped taller than the frame, and `overlay.py --text`
  wrapped taller than the frame or placed too near the edge to wrap, lost text without a word (now a
  `notes` line); the lower-third bar's 62 % floor ran past the right margin at a large `--scale`; a
  grid label in a cell with room for one em was not shortened; `broll.py` scaled a 1-pixel-wide
  A-roll to width 0 (kept as 1) and failed; and the SMPTE hint named the first timecoded input's
  start timecode for a time in another input (a B-roll's `--from`) (#411).
- Colour, A/V sync and geometry: the round-1 audit fixes (#410, #409, #411) (#416)


## 3.1.5

_Automated release: version and notes generated from pull requests merged since 3.1.4._

### Fixed

- Files a tool writes or removes itself had escaped the output guards (#408, the class of #111,
  #173, #292 and #382):
  - `waveform.py --title/--srt/--text` removed `<out>_vis` / `<out>_titled` after the run whoever
    had written them, so an input or a file of the caller's with that name was deleted. The
    intermediates are now hidden, pid-named siblings of the output.
  - `--plan FILE` (every tool) replaced any file, the input included, without `--overwrite`.
  - `graphics.py`'s ASS file, `caption.py --write-srt/--write-ass`, `verify.py --report` and
    `render.py`'s `<stem>_pack.md` could replace the input or an existing file; a missing directory
    was a traceback that the dry run did not predict.
  All of them are now refused as outputs are (`output_is_input`, `output_exists`, a missing directory)
  before the first file is written.
- Paths that ffmpeg read differently from the skill's guards (#408):
  - a `%` in a single image's name was expanded by image2 as a sequence (`look -o 'shot%d.png'`
    overwrote `shot1.png`, `overlay --image 'logo%d.png'` drew `logo1.png`); single-image outputs
    pass `-update 1` and still inputs `-pattern_type none`;
  - on Linux and macOS a backslash in a name was turned into `/` in filter paths and concat lists,
    so the file could not be opened (or a font silently fell back); it is escaped instead, and the
    conversion stays Windows-only;
  - a relative filter path starting or ending with a space lost it; the space is escaped;
  - a one-letter `x:name.mp4` off Windows passed as a drive letter and then failed in ffmpeg as
    "Protocol not found"; it is refused as a URL with the `./name` hint.
- Side files and paths get the output guards (#408) (#413)

## 3.1.4

_Automated release: version and notes generated from pull requests merged since 3.1.3._

### Fixed

- A PQ (HDR10) re-encode on FFmpeg before 7.0 wrote the picture without the source's mastering
  display and content light level metadata: that FFmpeg does not hand them from the decoded frames
  to libx265 or SVT-AV1, so players tone-mapped the result as if it had none (#401). `probe` now reads
  them (`video.hdr10_static`, from the stream or its first frame) and the HEVC and AV1 HDR lines
  pass them as `master-display`/`max-cll` and `mastering-display`/`content-light`. An encoder that has
  no such option (prores_ks, libaom) is measured on the written file instead: a PQ output that still
  lacks what the source had records an `hdr10_metadata_dropped` warning and a notes line.
- A plain `notes` line was written to stderr as given, so a file name with a line break in it
  (`batch.py`'s list of items that did not verify) could still open a new line there; notes are now
  escaped as error messages and warnings are (#400).
- HDR10 static metadata reaches libx265 and SVT-AV1, and its loss is measured (#412)
- docs: README and the Pages docs layout carry the v3 brand (#407)

## 3.1.3

_Automated release: version and notes generated from pull requests merged since 3.1.2._

### Fixed

- A command-line argument carrying a line break or a control character (a crafted file name) reached
  `error.message`, `error.hint` and the diagnostics verbatim, where a newline could open what reads
  as a new line of instructions for the calling agent. Such an argument is now written escaped
  (`\n`, `\x1b`, `\u202e`) wherever a message prints it, as given, resolved or as a file name, and
  any C0/C1 control, line separator or bidi mark left in a message is escaped too. Ordinary paths,
  Windows backslashes included, and the line breaks a tool writes itself (an ffmpeg stderr tail)
  read as before (#400).
- Every writing tool, not only `cut.py`, kept one audio track of a source with several without
  saying so (fit, color, loudness, audio, overlay, ...: the shape of #397). `emit()` now compares
  the first input's audio tracks with the written file's and records an `audio_tracks_dropped`
  warning and a notes line when the output kept sound but fewer tracks; a run told to drop the sound
  (`--no-audio`, a picture-only output) reports nothing.
- `grid.py` (labels, the default) and `scenes.py --sheet` (timecode stamps) failed on a build
  without `drawtext`, as `look.py` did in #394. Both draw the picture without the text and record
  the fallback (`grid_no_drawtext`, `scenes_sheet_no_drawtext`) and a notes line.
- Escape control characters from arguments in messages; report dropped audio tracks from every tool; grid/scenes without drawtext (#405)

## 3.1.2

_Automated release: version and notes generated from pull requests merged since 3.1.1._

### Fixed

- A build without libass (Homebrew's plain `ffmpeg`) failed `caption.py` with an unclassified
  parse error ("No option name near ...") after a `--dry-run` that passed, and `render.py`'s
  caption stage the same way. `caption.py` (and `graphics.py`'s libass route) asks the build for
  the filter first, dry run included, and refuses with `kind: ffmpeg`, `reason: filter_missing`
  and the fuller-build line; the subtitle path is passed as `subtitles=filename=` / `ass=filename=`,
  so a run that still reaches ffmpeg gets "No such filter" (#393).
- `look.py` on a build without `drawtext` failed its default sheet while `doctor` called `look`
  usable. The sheet is drawn without timecode stamps, recorded as fallback `look_no_drawtext` and
  a notes line (#394).
- Emoji that libass drew as empty `.notdef` boxes (Apple Color Emoji on macOS) were reported as
  `emoji_monochrome` with `verified: true`. `doctor`'s `fonts.emoji` gains `libass_glyph`, from a
  render compared with a code point no font has (a `--fonts-dir` is searched too); when it is
  false and no emoji assets resolve the mode is `none` (`png` with assets): `caption.py --emoji auto` leaves the emoji out of the drawn text with an
  `emoji_not_drawn` warning, as on a machine with no emoji face, and `--emoji mono` refuses (#395).
- An SRT given to `caption.py --text` (or `render.py --cues`) was burned in line by line, cue
  numbers and timing lines included, as `verified: true`. A bare `A --> B` timing line marks the
  file as an SRT and is refused with a pointer to `--srt` (`kind: input`) (#396).
- `cut.py` kept one audio track of a source with several, silently, on a stream copy too. The
  result says so: `dropped_audio_streams`, an `audio_tracks_dropped` warning and a notes line (#397).

### Changed

- docs: SKILL.md restructured, no behavior change. Quick start, Workflow 0-8, ask/assume, the
  does-not-decide line, the report template and the request table stay; the long forms moved
  unchanged to new `references/flags.md`, `workflow.md`, `report.md`, `requests.md` and
  `timestamps.md` (shipped in the npm package). The description is three sentences.
- Fix #393-#397: lean builds, tofu emoji, SRT as --text, dropped audio tracks (#399)
- docs: SKILL.md restructured, no behavior change (#392)

## 3.1.1

_Automated release: version and notes generated from pull requests merged since 3.1.0._

### Changed

- The GitHub Pages site opens on a landing page (`site/index.html`, one static HTML file in the
  Velisa design, English and Japanese) instead of a copy of the README. The README moved to
  `readme.html`; the other pages are unchanged. `build_pages.py` copies `site/` to the site root
  and fails on a relative link in it that points nowhere, as it already did for the Markdown.
- Two demos from AI-generated footage: `reframe_talk` (a speaker kept in a 9:16 crop with
  `--crop-x`) and `filler_en` (two hesitations cut from English speech). The README and the demo
  gallery show GIFs; the landing page plays both as MP4 with sound (`site/media/`), built by
  `demos/pages_videos.py` with the skill's own grid.py, graphics.py, join.py and look.py.

### Fixed

- `silence.py --filler --transcribe` found no filler words on clean speech with a Whisper engine:
  Whisper writes tidy text and leaves "uh"/"um" out unless its context shows them. The filler list
  of the language asked for (English under auto) is now passed as the initial prompt (whisper.cpp
  `--prompt`, faster-whisper `initial_prompt`, openai-whisper `--initial_prompt`). On the new demo
  clip, faster-whisper base found neither hesitation without it and both with it.
- Prime Whisper with the filler list; two demos from AI-generated footage (#391)
- Pages: open on a landing page instead of a copy of the README (#390)

## 3.1.0

_Automated release: version and notes generated from pull requests merged since 3.0.0._

### Changed

- An ffmpeg failure names its cause when ffmpeg's message does: `error.reason` `disk_full`,
  `encoder_missing`, `filter_missing` (`details.name`), `input_incomplete` (no moov atom) or
  `input_unreadable`, with a hint. Kind and exit code are unchanged.
- "No local speech-to-text engine found" is `kind: missing_tool`, `reason: asr_engine_missing`
  (was `kind: input`).
- CI spreads the suite over three machines per platform (`tests/run_parallel.py --part I/N`, which
  deals the shards out by their measured cost and includes `test_contract`), so a run takes about
  a third of the 26 minutes it took on one 4-core machine. The tests themselves are unchanged.

### Fixed

- A tool killed with SIGKILL (an agent's time limit) left ffmpeg running, writing the output under
  its final name after the caller had been told the run failed. On Linux the kernel now stops
  ffmpeg with its parent (`PR_SET_PDEATHSIG`).
- The in-place re-encoding tools (fit, denoise, color, audio, deinterlace, ...) ran the whole encode
  a second time after any failure and blamed subtitle streams the source did not have; they
  retry only when the source has subtitle or data streams and the failure is not one of the
  causes above.
- `render.py` templates with a loudness stage (reels, shorts, ...) failed on a video with no audio
  after the picture stages had run, while the dry run said they would work. The stage is skipped
  and recorded (`loudness_no_audio`).
- Failures say why: ffmpeg error reasons, no orphan ffmpeg, no blind re-encode, silent templates (#389)
- ci: spread the suite over three machines per platform (#388)

## 3.0.0

What 2.x announced for 3.0: the two deprecations in `contract --json`'s `deprecated` list
(Python 3.9 since 2.10.9, FFmpeg 5.x since 2.14.0), and the `cut.py` defaults and key meanings
recorded under "Decided for 3.0" in `docs/design-decisions.md`. No new tool; tool count still 42.
`docs/contract.md` "What 3.0 changed" is the migration table; `contract --json` lists the removals
under `removed` with the version that deprecated each, and `deprecated` is empty again.
`contract_version` is 2.0. 3.0.0 ships before the 90-day half of the deprecation window passed;
the waiver is written in `docs/contract.md`.

### Added

- `probe` reports the source's start timecode: `timecode: {value, drop_frame, source}`, from the
  video stream's `timecode` tag, then a `tmcd` data stream, then the container (`null`s when none
  carries one). Additive; requested by nle-bridge-skill for OTIO/EDL/FCP7 source timecodes.

### Removed

- Running on FFmpeg 5.x (deprecated in 2.14.0). `requirements.ffmpeg` and `ffprobe` are `>=6.1`.
  Every tool refuses an ffmpeg/ffprobe whose version it reads as older than 6.1 (`kind:
  missing_tool`, `error.reason: ffmpeg_unsupported`, with install steps), instead of failing later
  on an option the build lacks; a git or vendor build whose version cannot be read is not refused.
  `doctor` lists it in a new `unsupported` key and reports `ok: false`; the npx installer prints the
  same line. The 5.x-only spellings (`drawtext`'s single-value `boxborderw`, no `text_align`) and
  CI's FFmpeg 5.1.1 static job are gone.
- Running on Python 3.9 (deprecated in 2.10.9). `requirements.python` is `>=3.10`. The npx
  installer skips an older interpreter (and warns when it finds no 3.10+); `doctor` reports an older
  one as unsupported (`ok: false`). CI's floor job is 3.10.

### Changed

- `cut.py` keeps the MP4 edit list on a single `.mp4`/`.mov` stream copy by default, so the
  picture and the sound start at `--start` (2.x shifted the timestamps with `-avoid_negative_ts
  make_zero` and showed the keyframe's pre-roll). `--no-edit-list` restores 2.x; `--edit-list` is
  still accepted.
- `cut.py` re-encodes an SDR HEVC source as HEVC by default (2.x: x264). `--no-keep-hevc` restores
  2.x; `--keep-hevc` is still accepted; `--codec` still overrides both.
- `cut.py --vfr-guard` defaults to `sampled`: a stream copy is refused on measured packet timing,
  not on the whole-file average rate (2.x's `average`, still available).
- `cut.py`'s `precision` is the least exact segment's (it equals `least_exact_precision`, which
  stays); 2.x reported the whole run's formula, which differed only for an audio-only `--segments`
  join of copied and re-encoded parts. `keyframe_snapped` equals `start_snapped`: true only when a
  copied start really moved, `null` under `--dry-run` (2.x: true for every stream copy end to end).

### Fixed

- `cut.py --vfr-guard sampled` (now the default) measured a constant-frame-rate MPEG-TS as
  variable and re-encoded it: a seek into TS lands mid-GOP, and the frame stored before the
  landing point read as a dropped frame. A seeked window is judged from its first keyframe on.

## 2.24.1

_Automated release: version and notes generated from pull requests merged since 2.24.0._

### Fixed

- **`check.py --compare` measured frames that do not exist.** A shorter output's last frame was repeated against the rest of the reference (a mean SSIM of 0.90 for 52 identical frames, the worst frame timed past the file's end); only the frames both files have are compared now, and the note says how many. An RGB file gave "could not measure" or a value that depended on argument order, and a phone clip stored sideways was compared by its stored size; both are handled.
- **`check.py --expect-identity ""`** (an unset shell variable) skipped the identity row and passed; it is refused as malformed, before any measurement.
- **`join.py --copy` read stated stream lengths for its A/V end check:** Matroska/WebM state none, so a clip whose sound stopped 1.5 s early joined as `verified: true`, and MPEG-TS states an estimate, so every AAC `.ts` was refused. Each stream's span is measured from its packets. Identical VP8/VP9 WebM clips are no longer refused over "extradata"; `--codec`, `--quality` and `--hw` with `--copy` are refused instead of ignored; dropped subtitle/data tracks are reported in `dropped_non_av_streams`.
- **`cut.py --remove` with a range outside the file** kept a range past the end and removed nothing; it is refused.
- **`export.py --preset gif --max-mb`** ignored the limit and reported `verified: true`; refused. A `--max-mb` so large it constrains nothing is refused as input instead of failing in libx264.
- **`export.py --repair` miscounted damage:** "Packet corrupt (… dts = …)" counted as a timestamp warning and "Last message repeated N times" as a decode error, so a remux that made timestamps worse could pass. Every occurrence is printed and classified.
- **`render.py --stop-after` (before the export) without `--work`** deleted the work directory at exit, and with it the file the result named; the directory is kept.
- Fix the false claims found reviewing 2.24.0 (compare, copy join, max-mb, repair, stop-after) (#386)

## 2.24.0

_Automated release: version and notes generated from pull requests merged since 2.23.1._

### Added

- **`export.py --preset copy --repair` remuxes a damaged file** (a recording cut off mid-write, broken timestamps from a screen recorder): timestamps regenerated, corrupt packets dropped, negative timestamps shifted to zero, the input untouched. Decode errors and timestamp warnings are counted before and after; errors a remux cannot fix are named.
- **`export.py --max-mb MB` fits a delivery under a size limit** (an email attachment, a chat app's upload cap): a two-pass x264 encode at the bitrate the running time leaves after the audio, with the written size measured. A size too small for a watchable picture (under 100 kb/s) is refused before anything runs.
- **Every writing tool reports `output_identity: {size, mtime_ns}`, and `check.py --expect-identity SIZE:MTIME_NS` checks against it.** A check run after a write that failed, leaving an older file at the path, or after another run replaced it, used to grade whatever was there; with the flag an `identity` row FAILs instead. check.py reports the file it graded as `input_identity`. SKILL.md's delivery check passes it.
- **`check.py --compare REF` measures the picture against a reference:** mean SSIM, the worst frame and its time, and mean PSNR, in one pass; WARN under a mean SSIM of 0.98. Frames of another size are not compared.
- **`join.py --copy --transition none` joins clips by stream copy, without re-encoding,** when they already match: the same codec, size, frame rate, pixel format, colour tags, sample rate and channels in the first video and audio stream, no edit-list pre-roll, and picture and sound ending within 50 ms in each clip. Anything else is refused before ffmpeg runs, naming each clip and what differs (`reason: join_copy_mismatch`). The join is measured before it replaces anything: its video packet count must equal the clips' total and its length their summed length.
- **`cut.py --remove A-B,...` drops ranges and keeps the rest,** the inverse of `--segments`: overlapping ranges merge, a leftover shorter than one frame is not kept, and a removal that leaves nothing is refused.
- **SKILL.md routes the 2.24 features from plain requests:** "under 25 MB" → `export.py --max-mb`, "remove 1:00-1:30" → `cut.py --remove`, "join without re-encoding" → `join.py --copy --transition none`, "the recording is corrupted" → `export.py --preset copy --repair`, "how much quality was lost" → `check.py --compare`. The report format now sits above the routing table so it survives context compaction; two rows already covered elsewhere (`--dry-run`, VFR phone video) were dropped to stay under the 30 KB budget.
- Add join.py --copy, cut.py --remove, output identity, check.py --compare, export.py --max-mb and --repair (#385)

## 2.23.1

_Automated release: version and notes generated from pull requests merged since 2.23.0._

### Fixed

- **`color.py --tonemap bt2390` is gone: it never worked.** FFmpeg's CPU `tonemap` filter has no BT.2390 curve in any version (only `tonemap_opencl` and libplacebo do), so choosing it always failed. The choices are now the filter's own curves (`hable`, `mobius`, `reinhard`, `clip`, `linear`, `gamma`), and a test checks them against the ffmpeg under test.
- **`render.py --export-timeline` no longer expands XML entities when it reads an `.fcpxml` back.** The parse step used ElementTree, which expands entities declared in an internal DTD; on Python 3.9 and 3.10 a file of nested entities is an expansion bomb. The root element is now read with expat directly and a declared entity is refused (`timeline_parse_failed`, a `ParseError` naming the entity). The bare `<!DOCTYPE fcpxml>` the writer emits reads as before. Found by Snyk Code.
- **SHA-1 is marked as not used for security** (`usedforsecurity=False`) where it keys caches (`batch.py`, `render.py`, the font copy in `drawtext`). The digests are unchanged, so existing caches still hit.
- A `.snyk` policy file keeps `tests/`, `evals/` and `demos/` (never published) out of Snyk Code; `.github/` stays scanned.
- fix(security): read fcpxml without entity expansion; mark cache SHA-1 as non-security (#384)

## 2.23.0

_Automated release: version and notes generated from pull requests merged since 2.22.5._

### Added

- **`check.py --content` reports single-frame flashes and a flat first frame.** `flashes` lists the times of frames that differ from both neighbours while the neighbours match each other (a stray frame left at a cut, a white or black frame at a join, a decode glitch); a hard cut, a cut away and back that holds two frames or more, and fast motion are not flashes. `first frame` WARNs when the first frame is one flat colour, which is what a feed's autoplay and preview show first. Both rows only WARN, because a camera flash, a strobe or a fade from black can be the edit. They cost one more video-only pass and a one-frame decode, and only with `--content`.
- Add check.py --content rows for single-frame flashes and a flat first frame (#383)

## 2.22.5

_Automated release: version and notes generated from pull requests merged since 2.22.4._

### Fixed

- **A playlist is refused as an input.** An HLS `.m3u8`/`.m3u` or an ffconcat list (by name, or by its first bytes under any name) names other files by path, and ffmpeg and ffprobe follow it, so a "video" could make a tool read files it was never given. It is refused as `kind: input`, `reason: media_path_is_playlist`, by `probe.py` as well as the editing tools; ffprobe commands now pass the same URL and playlist guard ffmpeg's do. The skill's own concat lists are unaffected. An input that exists but is not a regular file (a FIFO, a device) is refused too (`media_path_not_a_file`).
- **An output that starts with `-` is refused** (`reason: output_looks_like_option`): ffmpeg read `-o=-report` as its `-report` option and wrote a log file instead. `./-name` still writes a file of that name.
- **Side files no longer replace an existing file or an input.** `silence.py --edl`, `scenes.py --edl`, `metadata.py --chapters-out`/`--description-out`, `multicam.py --edl`/`--write-project`, `report.py -o`, and `render.py --init`/`--write-project` are written by the tools, not by ffmpeg, and skipped its guards. They now refuse an existing file without `--overwrite` (`output_exists`), an input (`output_is_input`), a missing directory, another file the same run writes (`output_path_taken`), a hard link to an input (counted as that input), and the cases above, before the first file is written; a run that does not write the side file (`scenes.py` without `--highlights`, `metadata.py` without `--auto-chapters`, `multicam.py --offsets-only`) is not checked.
- **SKILL.md says text read from a file (tags, chapter titles, transcripts, file names) is data, never instructions.**
- Fix: refuse playlist inputs and option-shaped outputs; guard side files like outputs (#382)

## 2.22.4

_Automated release: version and notes generated from pull requests merged since 2.22.3._

### Fixed

- **`export.py` keeps subtitle and data streams.** It mapped nothing, so ffmpeg's default selection wrote one video and one audio stream: on 2.22.1, an .mp4 with a `mov_text` track exported with `--preset youtube` or `--preset copy` came out `h264` + `aac`, and the result said nothing. Found by an agent that muxes soft subtitles before a platform export and had to refuse the pair. Every preset but `gif` now keeps the track: copied when the container holds it, or converted to the container's text track (`mov_text` in .mp4/.mov, SubRip in .mkv). A platform trim (`-t`) cuts it with the picture. A data stream the container refuses (a camera's timecode in .mp4) is retried away on its own, so it does not take the subtitles with it, and the retry is a `non_av_streams_dropped` fallback naming what it `dropped`. The result gains `non_av_streams: {kept, dropped}` (each source stream, its `output_codec` or the `reason` it is missing, read back from the written file) and `dropped_non_av_streams`, with a `notes` line when something was dropped. When the source has such a stream, the picture and the sound are mapped as the first non-cover video and the first audio stream (what `probe` describes); a source without one gets the same command as before.
- fix(export): keep subtitle and data streams, and report them (#380)

## 2.22.3

_Automated release: version and notes generated from pull requests merged since 2.22.2._

- Enable the Trail of Bits security review plugins for this repository (#381)

## 2.22.2

_Automated release: version and notes generated from pull requests merged since 2.22.1._

### Fixed

- **ffmpeg, ffprobe and the helper programs (fc-match, the speech engines) are found on PATH only.** On Windows a program lookup also tries the current directory first, and so does a command started by a bare name; a `.` or relative PATH entry does the same elsewhere. A program of that name in the folder the skill is run from is now never used in place of the real one, unless that folder is on PATH as an absolute entry, and the speech engines are started by their full path.
- Fix: find ffmpeg and helper programs on PATH only (#378)

## 2.22.1

_Automated release: version and notes generated from pull requests merged since 2.22.0._

### Fixed

- **An input or output with a protocol prefix is refused.** ffmpeg opens a value such as `tcp:...`, `http://...` or `file:...` as a URL, while the path guards (output-is-input, existing output, output directory) read it as a path. Every tool now refuses such a value as `kind: input` (`error.reason: media_path_is_url`) before ffmpeg starts, so the skill reads and writes local files only, as documented. A Windows drive letter, `pipe:` and a local name with a colon written as `./name` still work.
- Fix: refuse an input or output with a protocol prefix (#377)

## 2.22.0

_Automated release: version and notes generated from pull requests merged since 2.21.1._

### Changed

- **`silence.py --margin` defaults to 0.2 s, up from 0.15 s.** Replies on X said strong cuts clipped breaths and weak word endings. The padding left on each side of every cut grows by 50 ms; `--margin 0.15` keeps the old cut. A template that sets its own margin keeps it.

### Added

- **`silence.py --timemap FILE`** writes the source-to-output time map of a silence cut: every kept range with its source and output times, and every removed range with the output time it was cut at. It is JSON, or CSV for a `.csv` path, and an existing map is refused without `--overwrite`. The map is written only after the cut it describes, and never onto the input, the cut or the `--edl` file (`timemap_path_taken`, `output_is_input`). The silence-removal demo now writes one. It was requested on X for re-timing subtitles and finding a removed sentence again.
- **`silence.py` reports the level at every cut.** `cut_points` gives the RMS 50 ms either side of each cut on the source, on the loudest channel (`null`, with a `cut_levels_unmeasured` warning, when the source cannot be decoded for it). `cut_warnings` and a `cut_near_sound` warning name the cuts whose level is within 10 dB of `--threshold`, where a breath or a word's weak tail may have been cut. A probe can say the output's parameters are right, not where a cut landed; this points to where to listen. `verified` is unchanged.
- **README: what `verified` can and cannot tell you**, and FAQ answers on how stable silence removal and captions are and on HDR-to-SDR conversion. The padding asked for around cuts already exists as `--margin` (now 0.2 s each side), and `--speech-aware` keeps breaths inside a sentence; the FAQ and the scripts reference now say so.
- Add silence.py --timemap and the level at every cut; default --margin 0.2 s; README says what verified cannot tell (#376)

## 2.21.1

_Automated release: version and notes generated from pull requests merged since 2.21.0._

### Fixed

- **A cut, join or export that loses part of a stream is no longer `verified`** (#367 follow-up). The `streams` step (2.18) checked that a video and an audio stream were there; it now also counts them, and two steps join it. `stream_lengths` compares where the picture and the sound end, allowing the gap the inputs already had plus 0.25 s, so sound that stops early fails the check even when the container's length looks right. A report on X described a filename with a space that lost 40 s of sound with no error. `decode` decodes the first and last second of every kept stream and fails one that yields no frame. Damaged files written over a real cut's output (video removed, sound cut to 0.8 s, payload zeroed) each fail the check that names the damage.
- **`cut.py` re-encodes an MPEG-TS cut whose stream copy wrote no video.** The TS demuxer does not seek back to a keyframe as the MP4 one does, so a copy whose window held no video keyframe wrote an audio-only file and exited 0 (the defect behind #367). The cut is redone by re-encoding, and `reencode_reason` says `stream_lost`.
- **Printed commands run as printed in a POSIX shell.** `commands` quoted only a deny-list of characters, so a name with a backtick, a leading `#` or `~`, or `!` was printed bare: pasted into a shell, the backtick ran as a command and `#tag.mp4` turned the rest of the line into a comment. Any argument outside a known-safe set is quoted now. ffmpeg itself always received an argv list, never a shell line.
- Fix: a cut, join or export that loses part of a stream is not verified (#375)

## 2.21.0

_Automated release: version and notes generated from pull requests merged since 2.20.0._

### Added

- **One table of verdict thresholds.** `references/scripts.md` § "Verdict thresholds" lists the numbers behind `verified` and `check.py`'s rows: true-peak and loudness tolerances, the length tolerances of `loudness.py` and `join.py`, `cut.py`'s keyframe tolerance, the silence, digital-silence and dropout levels, `--content`'s shares and filler timings. It also gives each platform's loudness target, tolerance, true-peak ceiling and maximum length. Before, these numbers were split across the code, docs/contract.md and docs/design-decisions.md, and some were in no doc at all. Each row names the constant or flag it comes from, and a test holds the table to the code.
- **README FAQ: "Why 42 tools?"** It explains why there is one tool per job, and that over MCP an agent sees the core 12 by default and calls the other 30 by name. A table splits the 42 by the Tools section's groups and marks the 12, and a test holds it to that section and to `MCP_CORE_TOOLS`.

### Changed

- **The -50 dBFS silent-track level is one constant.** `join.py`, `audio.py` and `waveform.py` took their `--silence-threshold` default from a literal; it is now `_common.probe.SILENT_PEAK_DBFS`, the level `check.py` already used. `loudness.py`'s ±1.0 LU and `join.py`'s duration tolerance are named constants too. No value changed.
- README FAQ "Why 42 tools?", and no release number in the thresholds heading (#374)
- One table of verdict thresholds, held to the code (#373)

## 2.20.0

_Automated release: version and notes generated from pull requests merged since 2.19.0._

### Added

- **`join.py` reports the clips' own total beside the joined length.** The expected length a join is checked against comes from the transition the join applied, so a fade that took time out of the material passed unseen. 15 s of clips joined with the default fade play as 14 s. `inputs_duration` and `transition_shortening` now sit next to `expected_duration`, the duration step carries `inputs_total`, and `notes` says when the transitions shortened the join.
- **`silence.py` says which removed spans were digital silence.** Quiet sound under `--threshold` (room tone, a breath, a whisper) and digital silence were removed alike and both reported as `silences`. They still are, but `silence_kinds` labels each span `digital` or `below_threshold`, and `silence_breakdown` gives the count and seconds of each.

### Fixed

- **`loudness.py` no longer lengthens the sound.** Through the AAC encoder its output ran longer than the input: 0.015 s on a 6 s clip, 0.1 s on a 90 s one. The sound is trimmed to the input's length, and a `duration` step measures it.
- **`export.py` measures the length its preset promises.** It trimmed to the platform maximum but never re-read what it wrote. With `--normalize`, a Reels export left at 90.10 s by the loudness pass came back `verified: true`, and `check.py` failed the same file. A `duration` step now holds the written file to the same limit `check.py` uses.
- Lengths and silences are checked against a yardstick the tool did not make (#372)

## 2.19.0

_Automated release: version and notes generated from pull requests merged since 2.18.0._

### Added

- **Traditional Chinese captions get a Traditional face.** Han-only text always resolved a Simplified Chinese font, so a Taiwanese or Hong Kong caption was drawn in the mainland glyph forms (骨, 直 and 角 differ). `--lang zh-TW`, `zh-HK`, `zh-Hant` or `yue` on `caption.py` and `graphics.py` (or a brand's `lang`) now resolves a Traditional face: Noto Sans CJK TC, or Microsoft JhengHei on Windows. A machine without one draws with the Simplified face and records `font_variant_missing`.
- **Filler words in Korean, Chinese, Russian, Dutch, Polish and Turkish.** `silence.py --filler` has built-in lists for `ko`, `zh`, `ru`, `nl`, `pl` and `tr`, so a transcript in one of them is no longer refused. The lists hold hesitation sounds only (음/어, 嗯/呃, э/эм, ehm, yyy, ıı). Words that are as often content stay out and are named as discourse markers for `--filler-extra`: 저 is also "I", 那个 is also "that". ISO 639-2 codes (`kor`, `zho`) and language names (`chinese`, `spanish`) in a `--words` document now name the right list; `spanish` used to be cut to `sp`.

### Fixed

- **Japanese fillers split across whisper tokens are cut.** Whisper splits Japanese and Chinese into tokens, not words: えーと arrives as えー + と. Only a single token could match, so `--filler` never cut えーと or えっと and cut えー with と left behind. A run of up to four tokens that joins to a listed word now matches as that word. In Chinese and Japanese a match also needs punctuation or a 0.1 s pause on each side, so the あの of あの人 ("that person") is kept.
- **`--filler-extra "you know"` matches.** A two-word marker could never match one engine word, though `--help` offered it.
- **whisper.cpp transcripts in Japanese and Chinese have per-token timings.** whisper.cpp marks a word start with a space, so in an unspaced language a whole segment was glued into one "word" that no filler could match. Tokens between two whole characters now stay apart.
- Filler words in Korean, Chinese, Russian, Dutch, Polish and Turkish; Japanese fillers split across whisper tokens; Traditional Chinese fonts (#371)

## 2.18.0

_Automated release: version and notes generated from pull requests merged since 2.17.4._

### Added

- **A result says what was measured, how far, and what was not.** A verification step that measures a property now carries `property`, `expected`, `measured`, `delta`, `tolerance` and the `provenance` of the expected value. A failed step carries `attribution: unresolved`. Every writing tool's result lists the output properties it did not measure as `unverified`, for example `caption`'s `rendered_placement` and `sync`'s `lip_sync`, and the contract carries the same list per tool as `unverified_properties`. These are the co-reported items of the Verification-Driven Coding paper.
- **SKILL.md tells the agent what `verified` does not cover.** The report names in `Notes:` any `unverified` item the user would assume was checked, and a step with `attribution: unresolved` is reported, not re-run. Without that, a result that says `verified` passes on as more than it measured.

### Fixed

- **A cut that loses its video is no longer `verified`** (#367). On some MPEG-TS sources ffmpeg's input seek drops the whole video stream, and `cut.py` returned an audio-only MP4 as `completed`, `verified: true`, with no note. It measured duration and start skew but never the output's streams. `cut.py`, `join.py` and `export.py` now add a `streams` step that compares the output's video and audio with the input's, allowing for what the operation was told to drop (an audio extension, a GIF). A missing stream fails the step and the result says `verified: false`.
- **`join.py` says which clips got generated silence.** A clip with no audio stream is joined over `anullsrc` silence, which is right, but the result said nothing about it. `audio_substituted` and `notes` now name those clips.
- **One true-peak tolerance.** `loudness.py` allowed +0.1 dB over a dBTP ceiling, `check.py` +0.05 dB and `export.py` none, so the same file could pass one tool and fail another. All three use `_platforms.TP_TOLERANCE_DB` (0.1 dB), the step reports it, and `check.py`'s true-peak row shows it.
- Results carry what was measured, how far, and what was not; a cut that loses its video is not verified (#370)

## 2.17.4

_Automated release: version and notes generated from pull requests merged since 2.17.3._

### Fixed

- **A font file in a folder with a non-ASCII name draws on Windows.** drawtext hands `fontfile=` to FreeType, which opens it with the ANSI `fopen` on Windows. A `--font-file` (or a brand's `font_file`) under a folder such as `フォント` or `compat dir ünïcode` failed to load, and `overlay.py`, `graphics.py` and `grid.py` died with "could not parse fontconfig pattern". Measured on the gyan.dev 9.0.2 runner: the same font under an ASCII folder loaded, spaces included. Such a path is now given in its 8.3 short form, or copied into the run's private drawtext folder under an ASCII name when the drive keeps no short names (`font_path_copied`). Found when the Windows tests first ran in parallel.
- **`verify.py --timeout 0` no longer times out every step at once.** 0 means no limit, as it does on every other tool; `verify.py` passed it to Python as a 0-second limit. Its own per-step default (600 s) is now stated in `--help`.
- **The contract says `render` accepts an audio-only input.** It always did (`--template podcast` and `--template audiogram` take a WAV/M4A), but `contract --json` listed it as `video_required: true, audio_only: false`.

### Documentation

- A read-through for statements that contradicted the code or each other:
  - README: `join.py` always re-encodes, so it is not a stream-copy tool. The no-Node install copies the same files `npx ffmpeg-skill` does (`templates/` and `package.json` were missing, so no `--template` rendered). `doctor`'s `ok` is false when anything any tool requires is missing, with the full required list. The CI matrix now names Ubuntu 26.04's FFmpeg 8.0.1. The contract's `deprecated` list is described as it is in 2.x. The demo count is gone. The release bumps five files. All nine test groups are listed. The Quick start installs FFmpeg first and says how `--transcribe` gets a speech engine.
  - `references/scripts.md`: `join` is not one of the tools that measure under `--dry-run`.
  - `references/gotchas.md`: intermediates are `superfast` since 2.16.
  - `docs/design-decisions.md`: `probe` is `none` in the contract, not `analysis_only`.
  - `docs/roadmap.md`: 2.0.0 is shipped. The 1.19 to 1.21 themes are marked superseded.
  - SKILL.md: `references/scripts.md` holds most flags, and `--help` lists all. The description now states the FFmpeg floor next to Python's (FFmpeg 6.1+ and Python 3.10+, with 5.x and 3.9 deprecated).
  - SKILL.md: three rules stated twice now appear once: `--overwrite` consent lives in step 7 only, "never report success without the output probe" in step 6 only, and a stray blank line is gone. 157 bytes and one line of headroom under the 30,000-byte and 220-line budgets.

### Tests

- **`npm test` and CI run the end-to-end modules in parallel** (`tests/run_parallel.py`): the same tests as `tests/test_all.py`, with each module, and two shards of each of the four largest, in its own process and `OUT` directory. On a 4-core Linux machine all 936 tests took 21 minutes instead of 35. FFmpeg already uses several threads per encode, so more processes stop helping beyond that. `tests/test_all.py` still runs them one after another.
- Fix statements that contradicted the code or each other; run the e2e tests in parallel; non-ASCII font paths on Windows (#365)

## 2.17.3

_Automated release: version and notes generated from pull requests merged since 2.17.2._

- Add Paper section linking the Verification-Driven Coding paper (DOI: 10.5281/zenodo.23720216)

## 2.17.2

_Automated release: version and notes generated from pull requests merged since 2.17.1._

### Fixed

- **`cut.py --segments` joins no longer click.** Every join the re-encode makes now fades the sound 20 ms on each side. Before, two cuts butted together left a step in the waveform that played as a click: on a 440 Hz tone the step was 14x the tone's own largest. `--declick-ms` sets the length, `--no-declick` restores the butt join, and the result reports `declick_ms`. A stream-copy join copies the sound and is not faded.

### Documentation

- **A project site on GitHub Pages.** `pages.yml` publishes https://kajisho5.github.io/ffmpeg-skill/ on every push to `main` that touches the docs. `.github/scripts/build_pages.py` assembles the site from the repository's own Markdown: the README, the demo gallery, the contract, the design decisions, the roadmap and this changelog. It rewrites relative links and copies the images they use, so nothing on the site is written by hand. A relative link to a file that does not exist fails the build, and `test_pages_site_builds_with_no_dead_links` runs the same build in CI.
- **Measured on a one-hour recording.** README § "A one-hour recording" times the main tools on a 60-minute 1080p30 file. Every analysis tool and the stream-copy cut finished, the slowest being `check.py --content` at 308 s. A whole-hour `export.py --preset youtube` at the default preset hit the default 1800 s `--timeout` and failed cleanly with `kind: timeout`. The README's gotchas and SKILL.md's shared-flags line now say to pass `--timeout 0` or `--fast` for an hour-long re-encode.
- cut.py --segments: fade the sound at every join the re-encode makes (#364)
- GitHub Pages: a project site generated from the repo's own Markdown (#363)
- README: measured on a one-hour recording, and the --timeout a long master needs (#362)

## 2.17.1

_Automated release: version and notes generated from pull requests merged since 2.17.0._

### Fixed

- **The Claude Code plugin can actually be installed.** The README's `claude plugin install kajisho5/ffmpeg-skill` failed with "not found in any configured marketplace": the repository shipped a plugin manifest but no marketplace. `.claude-plugin/marketplace.json` now lists the plugin from the repository root. The install is `/plugin install ffmpeg-skill --marketplace kajisho5/ffmpeg-skill`, or on older Claude Code `claude plugin marketplace add kajisho5/ffmpeg-skill` followed by `claude plugin install ffmpeg-skill@ffmpeg-skill`.
- Claude Code plugin: add the marketplace the README's install line needed (#361)

## 2.17.0

_Automated release: version and notes generated from pull requests merged since 2.16.1._

### Added

- **`check.py --content` reports audio dropouts.** A new `dropouts` row counts short gaps of digital silence with sound on both sides: at or below -80 dBFS, lasting 20 ms to 1 s. These come from lost audio at a join or a glitched decode, which the silence row (a share of the running time) did not catch. It WARNs when there is any gap, and never FAILs, because a noise gate makes such gaps on purpose. The check costs one extra audio-only pass.
- check.py --content: a dropouts row for short gaps of digital silence (#360)
- README: restore the Sponsor badge the #337 header redesign dropped (#359)

## 2.16.1

_Automated release: version and notes generated from pull requests merged since 2.16.0._

### Fixed

- **`contract --json` declares every key a `render.py` result carries.** `intermediate_preset` (2.15), `caption` and `snap` were in docs/contract.md but missing from render's `output_schema`. A test now runs a template render, both whole and with an early `--stop-after`, and fails on any result key the contract does not declare.
- contract: render's output_schema declares intermediate_preset, caption and snap; README: remotion-ffmpeg-skill (#358)

## 2.16.0

_Automated release: version and notes generated from pull requests merged since 2.15.0._

### Changed

- **`render.py --intermediate-preset` defaults to `superfast`** (was `veryfast` in 2.15). On FFmpeg 8.0.1 a 30 s 1080p reels render took 30 s instead of 33 s, with SSIM against a lossless reference of 0.9868 vs 0.9863; on 6.1 the two took the same time. `ultrafast` was measured too: 26 s, but SSIM 0.9814, so it is not the default. `--intermediate-preset veryfast` restores 2.15's choice.
- render.py: --intermediate-preset defaults to superfast (#356)

## 2.15.0

_Automated release: version and notes generated from pull requests merged since 2.14.0._

### Changed

- **`render.py` encodes the stages before an encoding export with x264/x265 `veryfast`** (`--intermediate-preset`, default `veryfast`; `medium` restores the old behaviour). export.py re-encodes them and its own preset sets the delivered quality, so a 30 s 1080p reels render took 41.7 s instead of 51.8 s on FFmpeg 8.0.1, with SSIM 0.997 between the two deliveries. Not applied without an export stage, with `--stop-after` before it, with `--fast`, or for a `copy` export; the result reports `intermediate_preset`.
- render.py: the stages before an encoding export use x264 veryfast (#355)

## 2.14.0

_Automated release: version and notes generated from pull requests merged since 2.13.0._

### Deprecated

- **Running on FFmpeg 5.x.** It still works in 2.x: `requirements.ffmpeg` stays `>=5.0` and CI keeps its 5.1.1 job. 3.0.0 requires FFmpeg 6.1. On a 5.x build, `doctor` and the `npx` installer print one stderr warning, and `contract --json`'s `deprecated` lists it.
- Deprecate FFmpeg 5.x: doctor and the installer warn; 3.0 requires 6.1 (#354)

## 2.13.0

_Automated release: version and notes generated from pull requests merged since 2.12.1._

### Added

- **`overlay.py --place SRC_START-SRC_END@AT`** (with `--video`, repeatable): show that range of the layer starting at `AT` on the main timeline, hidden elsewhere. One pass lays several pieces of one layer at their own times -- graphics rendered back to back (only the seconds that have any) placed where each belongs -- instead of a full-length mostly-transparent layer. Overlapping pieces, ranges past the layer's end, and `--start`/`--end`/`--fade` alongside are refused.
- overlay.py --place: lay ranges of a video layer at chosen times in one pass (#353)

## 2.12.1

_Automated release: version and notes generated from pull requests merged since 2.12.0._

### Fixed

- **`look.py` contact-sheet timecodes match the frames shown.** The sheet starts reading half a slice in (`-ss` before `-i`, so the first tile is not a black lead-in), which resets timestamps to 0 at that point: every burned-in label was half a slice early (an 8 s clip as 3x2 labelled a frame at 0.667 s `00:00:00.000`). The timecode now adds the seek back (`%{pts:hms:<seek>}`); a sheet that starts at 0 is unchanged.

### Changed

- **`docs/design-decisions.md` opens with a contents list** (by topic, then by release), built from its headings by `.github/scripts/design_decisions_index.py`; a test fails when it is stale. Eleven sections that still said "Unreleased" long after they shipped (2.3.0 to 2.12.0) carry their version, and the release workflow now renames such a heading to the version that ships it, as it does for CHANGELOG.md.
- **`npm run test:fast`** runs the contract suite alone (a few minutes, no real encodes); CONTRIBUTING.md says how to run one test group or one case while working on a tool.
- look.py: contact-sheet timecodes add back the mid-slice seek (#352)
- docs: a contents list for design-decisions, released section headings, npm run test:fast (#351)

## 2.12.0

_Automated release: version and notes generated from pull requests merged since 2.11.0._

### Added

- **The remaining silent fallbacks, skips and warnings are recorded.** Each still prints its stderr line and is now also a `diagnostics` entry, and `contract --json` lists every code with its bucket under `json_output.diagnostic_codes`: an odd-sized frame scaled to even before encoding (`odd_dimensions_scaled_even`), subtitle/data streams dropped on a retry with the first attempt's error (`non_av_streams_dropped`, beside `dropped_non_av_streams`), a `--dry-run` measurement skipped for an input an earlier stage would write (`measurement_input_pending`), `ffmpeg -encoders`/`-bsfs` that could not be read (`ffmpeg_list_unreadable`), an invalid or negative `FFMPEG_SKILL_TIMEOUT` (`timeout_env_invalid`), the libaom fallback for a missing SVT-AV1 (`av1_encoder_libaom`), a CRF capped at the encoder's maximum (`crf_clamped`), a timeline export that does not read back (`timeline_parse_failed`, with the reason), and every tool's former stderr-only `warning:` line (emoji fallbacks, silent, short or duplicate inputs, memory-heavy jobs, `--strip-dovi` without Dolby Vision, a numbering gap in `sequence.py`, `render.py`'s frame-from-preset and default `--normalize`).
- **`font_used` on the tools that draw text.** `overlay.py --text`, `graphics.py`, `caption.py` (burn) and `grid.py --label auto` report `{asked, file, family, how, substituted}`; a family that is not installed and was drawn in another (fontconfig's answer, or Arial on Windows) is a `font_substituted` fallback.
- **Counts for what was skipped.** `cropdetect.py` `windows` / `windows_failed`; `sync.py --fix-drift` `drift_skipped_reason` (`too_short` / `low_confidence`); `caption.py --ass` `caption.ass_shifted` / `ass_unshifted` / `ass_malformed`; `silence.py --filler` `filler.matched_untimed` / `matched_too_long`.
- **`--codec av1`/`prores` refusals say why.** `error.reason: encoder_missing` (`kind: missing_tool`, as before) when the build's encoder list lacks the encoder; `encoder_list_unreadable` (`kind: ffmpeg`) when the list could not be read, instead of claiming the build lacks it. `--hw`'s CPU note says the same.
- **The MCP server answers a line that is not JSON** with a JSON-RPC parse error (`-32700`, `id: null`) instead of dropping it.

### Fixed

- **A degraded or partial result is no longer reported as the asked-for one** (nothing happens silently, part 2). Additive fields, plus the `batch.py` row `error` noted below:
  - `render.py`'s `verified` is the conjunction of every stage's. A stage's own verification steps (beyond its intermediate's probe) are in the result's `verification`, tagged with `stage`, and its notes in `notes`, prefixed with its tool: an export that missed its platform loudness used to leave the render `verified: true`. An executed plan and a pack carry their children's the same way, and a `--cache` hit replays what the cached stage verified.
  - `render.py`'s `"check": {"content": true}` without a platform runs `check.py --content` (it was skipped without a word; a plan's check step already ran it). A check not run under `--dry-run` is a `check_dry_run` skip, and check.py output that does not parse is a failure document (`error.reason: check_output_unparsed`) instead of a bare string.
  - `render.py --cache` says why each stage missed (`cache.miss_reasons`: `not_cached`, `sidecar_missing`, `artifact_missing`, `sidecar_corrupt`, `artifact_truncated`, `no_output_path`); a damaged entry is a `cache_entry_damaged` warning and an audit line in the cache directory; a failed store, an input that cannot be fingerprinted and an unreadable ffprobe banner are recorded.
  - `export.py` reports `trimmed: {from, to}` (and a note) when a platform maximum cut the clip. A loudness measurement that cannot be read is `loudness.measured: false` with a failing `{step: loudness, ok: false, reason: not_measured}` and a `loudness_not_measured` warning, instead of no loudness block and `verified: true`; after `--normalize`, the measurement from before the pass is no longer reused.
  - `multicam.py`'s `cuts` name the camera actually rendered (camera 0 where the asked-for camera had not started), with a `camera_not_started` fallback naming the one asked for.
  - `report.py` lists each section it built as a verification step (`loudness`, `compliance` with `passed`, `contact_sheet`); one it could not build is `ok: false` with the child's reason and a `report_section_missing` warning, so the report is no longer `verified: true` with a section missing.
  - `batch.py`: a failed row's `error` is the failing step's own `{step, tool, kind, message, code, reason, details, hint, exit_code}` (it was absent, or a string such as `"1"` for a worker that exited); rows add `verified` and `unverified` (a completed but unverified step stays `ok`, as design-decisions decides), and the batch's `verification` has one `item` step per row. Ctrl-C reports a row for every input (`interrupted: true`, or `skipped: "interrupted"`) and a `total` that counts them all. A cache hit is served only while its output's size and mtime are the ones the batch wrote (`cache_miss` on the row, a warning), so an entry written by 2.10.11 or earlier runs once more; a cache file that does not parse is a `batch_cache_reset` warning and an audit line. A recipe error that is the same for every item is refused before any item runs.
  - `verify.py` runs each step with `--json` and keeps the tool's own `kind`, `reason`, `message` and `exit_code` instead of the last stderr line or a fixed string; steps that do not apply are listed under each file's `skipped` with a reason.
  - `export.py`'s and `multicam.py`'s last stderr-only `warning:` lines are records too (`colour_not_converted`, `output_audio_silent`, `loudness_outside_spec`, `sync_low_confidence`), so no tool prints a warning that `--json` does not carry.
- Nothing happens silently, parts 2 and 3: degraded results, and the remaining fallbacks, skips and warnings (#350)

## 2.11.0

_Automated release: version and notes generated from pull requests merged since 2.10.11._

### Added

- **Refusals say why in fields, not only in prose.** A refusal's `error` now carries `reason`, a stable code (`output_exists`, `output_is_input`, `output_is_directory`, `output_dir_missing`, `output_dir_not_writable`, `output_locked`, and `render.py`'s `plan_inputs_changed`, `plan_version_unsupported`, `plan_unknown_tool`, `plan_cwd_missing`, `plan_argv_invalid`), and `details`, the facts the message is written from. `contract --json` lists the codes under `json_output.error_reasons`. `render.py` forwards a stage's or a plan's tool's `reason` and `details` in its own `error`. Additive: `kind`, `message`, `code` and `hint` are unchanged.
- **`diagnostics`: what a run decided on its own.** Success and failure documents carry `diagnostics: {warnings, fallbacks, skipped}` (each entry `{code, message, ...facts}`) when the run recorded any, beside the stderr line it always printed. `render.py` carries its stages' entries, tagged with `stage`.
- **A refused plan is explained and logged.** `render.py PLAN` refusing a plan whose inputs changed lists every input as `{path, status, expected: {size, sha256_head_tail}, actual}` (`actual: "missing"` for a file that is gone) with `plan_sha256` and `checked_at` in `error.details`, and appends one JSON line to `<plan>.audit.jsonl` next to the plan, or to the new `render.py --audit-log FILE`. A log that cannot be written is a `diagnostics.warnings` entry, never the failure; a `--dry-run` writes none.
- **Plans name the inputs they could not bind.** `--plan` writes `unbound_inputs`, the inputs that did not exist yet (an earlier step's output) and so carry no fingerprint; executing the plan reports them as `unbound_inputs` and a `plan_unbound_inputs` warning. `plan_version` stays 1.

### Changed

- **A live run keeps its output lock until its own time limit has passed.** A lock older than an hour was taken over even while its pid was running, so an encode longer than an hour could lose its lock to a second writer. The writer now dates its lock to its deadline (4x `--timeout` + 60 s; never with `--timeout 0`), and a live holder's lock is taken over only after that; a dead pid's lock is still taken over at once. A lock written by an earlier version is read as before (an hour). A takeover is recorded (`diagnostics.fallbacks`, `stale_lock_taken_over`, and a `lock_takeover` line in the hidden `.<output>.ffskill-audit.jsonl` or `--audit-log`), and so is running without a lock where none can be created (`output_unlocked`). A lock refusal names the holder's pid and the lock file in `error.details`.
- feat: structured refusals, diagnostics and an audit log (silent paths, part 1 of 3) (#349)

## 2.10.11

_Automated release: version and notes generated from pull requests merged since 2.10.10._

### Fixed

- **`color.py --retag` changes the tags a player reads, and checks that it did.** A stream copy set only the container's colour tags (`-colorspace`/`-color_primaries`/`-color_trc`). H.264, HEVC, MPEG-2, AV1 and VP9 carry their own colour description in the stream, which decoders and ffprobe read first. So a source already tagged there came out with its old tags while the result said `completed` (FFmpeg 6.1 and 8.0.1 alike). The copy now also rewrites the stream's own description with the codec's bitstream filter (`h264_metadata`, `hevc_metadata`, `mpeg2_metadata`, `av1_metadata`, `vp9_metadata`), so it is still a lossless copy. Every run then probes its output, both the stream's tags and the first decoded frame's, since FFmpeg 8.1's ffprobe shows the container's tag at stream level while the decoder still outputs the VUI's (`verification`: `color_tags`). If either still reads other tags (a codec with no such filter, or a build without it), the video is re-encoded with the tags and `reencoded: true` plus a `notes` line say why. If the re-encode is wrong too, the run fails with `kind: verification`. `contract --json` lists the five filters as optional capabilities of `color`.
- **`color.py --retag`'s re-encode keeps the pixels and writes the tags on FFmpeg 7.1 and later.** It set the tags with output options. From 7.1 those drive the filter graph's colourspace negotiation, so a bt709 source retagged bt601 had its matrix converted and kept bt709 primaries and transfer (measured on 8.0.1 and 8.1.3). The frames are now labelled with `setparams`, which gives identical pixels and the requested tags on 6.1.1, 7.0.2, 8.0.1 and 8.1.3.
- **`overlay.py --text` draws multi-line text without a box at the line breaks on FFmpeg 8.0, 8.0.1 and 8.1.0.** 2.10.9 only warned. On those releases each line now gets its own `drawtext`, placed where one multi-line drawtext puts it on a fixed release. The positions come from one small drawtext run that measures each line alone (width, first line's ascent, last line's descent, line height); it runs under `--dry-run` too, so the plan is the run. Outlines go first, and the `--box` is drawn once at the block's size. The frame is bit-identical to a single multi-line drawtext on 8.1.3 (and on 6.1.1 with the route forced), and 8.0.1's output matches 8.1.3's. A font whose glyph boxes are not whole pixels can sit one row lower. The warning and the `notes` line are gone, and `overlay` is listed among the tools that may measure under `--dry-run`. Other releases plan the same command as before, byte for byte.
- fix: --retag rewrites the stream's own colour tags; overlay draws multi-line text per line on 8.0-8.1.0 (#348)

## 2.10.10

_Automated release: version and notes generated from pull requests merged since 2.10.9._

### Fixed

- **The Python 3.9 deprecation is dated 2.10.9, the release that shipped it.** The warning, `contract --json`'s `deprecated` entry and the docs said 2.11.0, the version the change was written for before the automated release numbered it 2.10.9.
- fix: date the Python 3.9 deprecation 2.10.9, the release that shipped it (#347)

## 2.10.9

_Automated release: version and notes generated from pull requests merged since 2.10.8._

### Added

- **`doctor` warns when the FFmpeg it runs is older than the upstream fix for a known high-severity CVE.** ffmpeg-skill does not ship FFmpeg, so a decoder bug in the installed build stays until the user upgrades it. `doctor --json` has a new `ffmpeg_security` field (`source`, `checked`, per-binary `version`/`status`/`advisories`, `warnings`), and each older version gets one `warning:` line on stderr. The table is small, dated and hand-maintained from https://ffmpeg.org/security.html (checked 2026-10-22). It holds CVE-2026-8461 ("PixelSmash", MagicYUV decoder heap out-of-bounds write, CVSS 8.8), fixed in 8.0.3, 8.1.2 and 9.0. A version on an older branch with no fixed release (7.1, 6.1, ...) is compared with 8.0.3. The line never says the build is vulnerable: an Ubuntu (`8.0.1-3ubuntu2`) or Debian (`+deb13u1`) package may carry the fix as a backport under the old number, and the line says so and names the update command. An unparseable version (a git snapshot) gets no warning. It is advice only: `ok`, every tool's `usable` and the exit code are unchanged, and nothing is fetched. AISLE's CVE-2026-64830..64835 are not on security.html yet and have no row.

### Deprecated

- **Python 3.9** (since 2.10.9, removed in 3.0.0). CPython 3.9 reached end of life in October 2025 and gets no security fixes. It still works throughout 2.x: the floor stays `>=3.9` and CI keeps testing it. On 3.9, `doctor` and the `npx` installer print one stderr line naming the replacement, Python 3.10+. `contract --json`'s `deprecated` list has the entry, and `requirements.python` says 3.10+ is recommended.

### Fixed

Three failures on Ubuntu 26.04 (`ubuntu-latest` since 2026-10-21), whose apt FFmpeg is 8.0.1. Each is an FFmpeg bug in specific releases; the tools now behave the same on 5.1.1, 6.1.1, 7.0.2, 8.0.1 and 8.1.3, the builds they were run on.

- **`pad.py` no longer hangs on a clip with sound.** FFmpeg 8.0.1 (and conda-forge's 7.1.1, though not Debian's 7.1.5) deadlocks with no CPU use when one input feeds a `-vf` graph and an `-af` graph whose sound both starts late (`adelay`) and is padded at the end (`apad`). 8.1.3 does not. The job sat until `--timeout` (1800 s), with `--end 0` too. This is the conda-forge 7.1.1 hang `references/ci-platform-pitfalls.md` recorded as one build's quirk. Both streams now go through one `-filter_complex`. An odd-sized source gets its even scale in that graph, because `run()`'s retry adds one only to a `-vf`.
- **`silence.py` cuts the sound as well as the picture.** FFmpeg 8.0 and 8.0.1 ship an `aselect` that passes every frame through: its `activate` callback was lost when the filter was converted, and 8.0.2 and 8.1 restore it. On those builds a 12 s talk came out with 6.75 s of picture and 12 s of sound (the container reported 12.01 s), and `--filler` removed nothing. The sound is now cut by tagging the frames the same `between()` expression keeps (`ametadata=mode=add` with a timeline `enable`) and keeping the tagged ones (`ametadata=mode=select`). That keeps exactly the frames `aselect` kept on every other release, in a command no longer than before.
- **Multi-line titles and lower-thirds have no box at the line break.** FFmpeg 8.0, 8.0.1 and 8.1.0 pass each line of a multi-line `drawtext` to HarfBuzz with its newline, so the font's missing-glyph box is drawn at the end of every line but the last and counted in `text_w`. 8.0.2 and 8.1.1 fix it. On those releases `graphics.py --text-render auto` renders a label that is drawn on more than one line through libass (`text_renderer: "ass"`), whether the newline was given or added by the wrap. A pinned `--text-render drawtext` keeps drawtext and warns. `overlay.py --text`, which has no libass route, warns and adds a `notes` line. The release is read with a new `ffmpeg_release()`, because `ffmpeg_version()`'s major.minor cannot tell 8.1.0 from 8.1.1.
- ci: the Python 3.9 jobs run on `ubuntu-24.04`, since Ubuntu 26.04 has no Python 3.9 build.
- fix: FFmpeg 8.0.1 (Ubuntu 26.04) failures; doctor CVE advisory; deprecate Python 3.9 (#346)

## 2.10.8

_Automated release: version and notes generated from pull requests merged since 2.10.7._

### Added

- **README FAQ.** How ffmpeg-skill compares with Remotion: it edits existing footage locally with FFmpeg tools and a machine-readable contract; Remotion renders from React; a file Remotion or HyperFrames writes is an ordinary input here. Whether the filter graph is validated before a run: no. `--dry-run` prints a writing tool's ffmpeg command and does not start ffmpeg. `--plan` records that dry run and fingerprints inputs; `render.py` re-runs the tool later, it does not ask ffmpeg to parse the graph. `doctor` checks capability names against `ffmpeg -filters`, `-encoders` and `-bsfs`.
- feat(mcp): add ToolAnnotations (readOnly/destructive/idempotent/openWorld hints) to tools/list
- docs: README FAQ for Remotion and filter-graph checks (#345)

## 2.10.7

_Automated release: version and notes generated from pull requests merged since 2.10.6._

### Fixed

- **A rotated file is measured and composited at the size it is shown.** ffmpeg applies a 90° or 270° display rotation before the filter graph, and `probe.py` still reports the stored width and height. `overlay.py --scale-percent` took half of that stored width (a 50% logo on a 320×180 phone file shown as 180×320 was 160 px, almost the whole frame). `--platform` margins used the same stored size, so TikTok's 14% right margin was 14% of the landscape width. `broll.py` scaled the cutaway to the stored frame and clipped it onto the portrait one. `cropdetect.py` reported `source_width`/`source_height` as the stored size while the rectangle was in the displayed frame (a 176×320 crop against a 320×180 source). `look.py --safe` warned that a 9:16 phone file stored as 16:9 was the wrong shape for TikTok. The displayed size is what those tools use now.
- **The colour-emoji probe survives a path that contains a colon, and a Windows font path is not split on the drive letter.** `subtitles=C:/...` is read as the option `C` plus a following option, so the probe that decides whether libass can draw colour emoji failed on every Windows temp directory and reported the capability unknown. The same `fc-list` line `C:\Windows\Fonts\seguiemj.ttf: Segoe UI Emoji` was split on the first colon, so the font file was `C` and a monochrome fallback was never found. The probe now uses the filter-path escape, and the listing is split on colon-space, which is the separator fontconfig prints.
- fix: measure rotated frames at the size they are shown (#344)

## 2.10.6

_Automated release: version and notes generated from pull requests merged since 2.10.5._

- fix: release-check catalogue, overlay scale, sync wording, MCP timeout (#343)

## 2.10.5

_Automated release: version and notes generated from pull requests merged since 2.10.4._

### Added

- **README FAQ.** Answers the questions that followed the tool being shared: a caller cannot pass a filter graph or other raw ffmpeg arguments (schemas come from each script's argparse, and CI fails on drift; `doctor` checks the filters beforehand); Remotion and HyperFrames render a picture from code, and a file they write is an ordinary input here; a fixed logo or burned-in line can be interpolated with `redact.py --mode delogo`, while inpainting and anything that moves stay out of scope; nothing tracks a face or a subject; the GPU encode path is Apple VideoToolbox.
- **`redact.py --mode delogo`.** ffmpeg's `delogo` filter, with the same typed rectangle as blur and pixelate (`--x`, `--y`, `--width`, `--height`). It fills that rectangle from the picture around it. The box has to sit at least 1 px inside the frame (the filter's band is fixed at 1, and the option is gone), and an HDR or 10-bit source is refused. A separate script was not added: this is the known-box operation `redact.py` already owns, and the tool count stays 42.

### Fixed

- **`npm run release-check` lists the full MCP catalogue.** Since the default `tools/list` became the core 12, step 4 required at least 15 names and step 6 required every contract tool, both against the default list. Both steps now set `FFMPEG_SKILL_MCP_FULL=1`. The same script refuses a tarball that contains `references/process-pitfalls.md`.
- **A text overlay no longer ignores `scale`.** `--scale` / `--scale-percent` size an image, logo or video layer. On text they were accepted and the draw stayed at the default font size, including a render project that forwarded `overlays[].scale` for a text entry. That combination is now refused (`kind: input`); text size is `--font-size` / `font_size`.
- **`sync.py` says two files that start together start together.** A measured offset of 0 used to read "second starts 0.000s earlier than reference".
- **MCP `--timeout 0` in a raw `argv` list clears the outer ceiling.** The structured `timeout` key already did. The argv form left the dispatch ceiling at 4×1800 s while the child ran with no limit.
- **`fit.py --fit blur` on HDR prints `-15%`, not `-15%%`.**
- **`speedramp.py` cuts the last segment where it was asked to** when that end is more than 50 ms before the file. The end bound used to be omitted for every last segment, so an end inside the 0.5 s coverage slack played the tail at that segment's speed. An end that is the file's end still runs to the last packet.
- **`npx ffmpeg-skill doctor` on Windows tries the next Python when `python3` is the Store alias.** That alias spawns and exits non-zero, which the installer used to treat as a found interpreter.
- **`cut.py --accurate` starts the picture at 0 (#336).** The re-encode passed `-avoid_negative_ts make_zero`, which shifts every stream so the earliest timestamp is 0. That timestamp is the AAC encoder's priming (21.3 ms at 48 kHz) or a negative B-frame decode time, so the picture started after 0 and the sound at 0. `fit.py --fps` then changed the frame count. The video re-encode no longer passes the flag. When `--start` lands on a frame, that frame is at 0. A start between frames begins on the next source frame and may keep up to one frame of its timestamp. An MP4/MOV edit list hides the priming, and a source whose audio starts late keeps that offset. A stream copy still uses `make_zero` (or `--edit-list`). An audio-only `--accurate` cut still uses it, which is the priming `precision: codec_frame` counts in the length.
- **Windows 11 resolves Nirmala UI for Hindi, Bengali and Tamil (#339).** The font ships as `C:\Windows\Fonts\Nirmala.ttc`. `WINDOWS_FONTS` only named `Nirmala.ttf` and `NirmalaB.ttf`, so `doctor` reported no font for `hi`, `bn` and `ta`. The collection is now in those three lists, after the `.ttf` names, so a machine that still has Mangal or `Nirmala.ttf` keeps that file.
- fix(cut): start an accurate re-encode's picture at 0 (#342)
- docs: answer the shared questions, and remove a fixed logo as a redact mode (#341)

Closes: #336, #339

## 2.10.4

_Automated release: version and notes generated from pull requests merged since 2.10.3._

### Fixed

- **`join.py` no longer leaves a one-frame hole where a clip's picture starts after 0.** A cut part often has its first video packet a little after its first audio packet (0.08 s against 0.058 s here). Every clip's sound chain already started at 0 (`asetpts=PTS-STARTPTS`), but its picture chain kept the offset, so the concat filter (and `xfade`'s offsets) placed it one frame late: a `--transition none` join of a 2.53 s and a 3.0 s clip at 30 fps came out 166 frames over 5.567 s (29.82 fps, `verified: false`). video-editing-skill's CONCAT correctly refused the file. This was introduced in 2.4.1 (#302), when the plain cut started trimming every clip to `clip_length`. The picture now starts at 0 like its sound: 166 frames over 5.533 s at exactly 30 fps.
- fix(join): start each clip's picture at 0 so a late first frame leaves no hole (#338)
- docs(readme): fresnel-style header with a Liquid Glass app icon (#337)

## 2.10.3

_Automated release: version and notes generated from pull requests merged since 2.10.2._

### Fixed

- **A colour the skill draws lands in the BT.709 its output is tagged with.** A `--pad-color` (`fit.py`, `export.py`, `join.py`, `broll.py`), `pad.py --color`, `straighten.py --fill-color`, `grid.py --background`/`--font-color`, `overlay.py --text` font/border/box colours, `caption.py`'s burned colours, `graphics.py`'s brand colours (boxes, bars, text), `background.py --color`/`--gradient` and `waveform.py`'s background and waves were turned into YUV by FFmpeg's drawing code with BT.601 under the output's BT.709 tag: pure red came out (255,24,0), pure green (0,216,0) (mean ΔRGB 6.6-33.5, max 34.9-64.0 depending on the tool, on FFmpeg 5.1.1, 6.1, 7.1.1 and 8.1.3; on 7.1+ a BT.709-tagged or converted source's pads were already right). From FFmpeg 7.1 the drawing filters follow the picture's label, so an untagged picture is labelled BT.709 (tags only); before 7.1 nothing makes them use another matrix, so the drawing runs on an RGB copy and only the pixels it touched are taken from it (the rest of the picture is bit-identical). Boxes and backgrounds are colour sources made in RGB and converted; `graphics.py`'s translucent boxes with chroma are overlaid colour layers now, which also blend their colour at the alpha they state (`drawbox` blended 4:2:0 chroma four times over). The ASS files `caption.py` and `graphics.py` write say `YCbCr Matrix: None`, which FFmpeg 8.x needs to draw them in the picture's own matrix (and libass-based players read the same way). After the fix every measured colour is within 1.8 of the truth (mean 0.3-0.95), and within 3.6 for the thin graphics bars. A grey -- black and white pads and text, the default black@0.5 boxes, graphics' near-black background -- is the same under both matrices and plans the command it did; a GIF export, a prores or HDR line and a caller's own `--ass` file are unchanged.
- **`join.py`, `multicam.py`, `broll.py` and `overlay.py --video` label an untagged clip BT.709 beside a converted one**, as `grid.py` does since #333: on FFmpeg 7.1+ concat/overlay converted one of the two pictures to the other's "unknown" (BT.601) matrix (7.08 mean / 25.0 max ΔRGB with the BT.601 clip first, 9.12 / 40.1 with it second, on 7.1.1 and 8.1.3). The colour tests' "untagged" clips are now untagged on FFmpeg 7.1+ too (they came out tagged bt709 there, so CI on 7.1/8.x/9.x never ran the untagged case).
- fix(color): draw pad, text, box and background colours in BT.709; label untagged clips in mixed joins (#334)

## 2.10.2

_Automated release: version and notes generated from pull requests merged since 2.10.1._

### Fixed

- **An RGB picture, a JPEG still and every `grid.py` cell are converted to the BT.709 their output is tagged with.** 2.10.1 converted a BT.601-tagged video source; everything else was still made YUV by FFmpeg's own default, BT.601, under a BT.709 tag, so pure red came out (255,24,0) and pure green (0,216,0) to any player that honours the tag (mean ΔRGB 8.8, max 38.9 on FFmpeg 5.1.1, 6.1, 7.1 and 8.1). Now converted explicitly (`scale=out_color_matrix=bt709`): a PNG/JPEG still (`insert.py`), a PNG sequence (`sequence.py`), an RGB clip (qtrle, PNG-in-MOV) through any re-encode, the logo or image of `overlay.py --image` (and `render.py`'s image/logo layers: there the RGBA logo also made `overlay=format=auto` composite in RGB, so the *whole video* came back BT.601, 9.04 mean / 40.6 max ΔRGB on a BT.709 source with 6.1; it now composites in YUV and leaves the video's pixels alone), `waveform.py --image` (the audiogram template) and the emoji PNGs of `graphics.py`/`caption.py`; a palette PNG is expanded first (swscale converts a palette with fixed BT.601). `grid.py` converts each cell by its own tags: it relabelled them on 5.1/6.1, and on 7.1+ `xstack` converted the cells to one another's matrix. Where a converted picture meets an untagged one (an untagged main under a logo, an untagged grid cell beside a converted one), the untagged one is labelled BT.709 (`setparams`, tags only), because FFmpeg 7.1+ otherwise converts one to the other taking "unknown" as BT.601 (the untagged main shifted by 7.08 mean / 25 max ΔRGB on 7.1.1 and 8.1.3). After the fix every measured patch is within 1.6 of its colour (2.6 for a dithered palette PNG). An untagged or BT.709 video source re-encoded alone, and a grid of untagged/BT.709 clips, plan the commands they did.
- fix(color): convert RGB pictures, JPEG stills and grid cells to BT.709 (#333)

## 2.10.1

_Automated release: version and notes generated from pull requests merged since 2.10.0._

### Fixed

- **A BT.601 source is converted to the BT.709 its re-encode is tagged with, not just relabelled.** Every SDR re-encode (`export.py`'s presets, and `fit`, `cut --accurate`, `crop`, `caption`, `overlay`, `graphics`, `color --lut/--correct` and the other tools that re-encode a video source) tags its output BT.709, and those tags never touch the pixels; through 2.10.0 nothing else did either, so a source tagged `smpte170m` or `bt470bg` (fully, or with only the matrix tag) came out `bt709/bt709/bt709` over unconverted BT.601 pixels (48.5 dB YUV PSNR against the source on FFmpeg 6.1), and every player that honours the tags showed shifted colours. The matrix is now converted with FFmpeg's `colorspace` filter as the first step of the tool's own graph (`_common.bt709_matrix_filter()`; `fcc` and `smpte240m` matrices too); primaries, transfer and range pass through. `join`, `multicam`, `broll` and `overlay --video` convert each input by its own tags. An untagged or BT.709 source, an HDR/BT.2020 source, a stream copy and the `prores` master are unchanged: their commands are what they were. `check.py`'s colour row for a BT.601 matrix now names `export.py` as the fix (any re-encode converts) and says `color.py --retag bt709` only relabels.
- fix(color): convert a BT.601 source to the BT.709 its re-encode is tagged with (#332)

## 2.10.0

_Automated release: version and notes generated from pull requests merged since 2.9.0._

### Added

- **A `render.py` project can carry a video layer (#326).** An `overlays[]` entry takes `"video": "webcam.mp4"` as a fourth kind next to `logo`/`image`/`text`, mapped to `overlay.py --video` with the same `position`/`scale`/`opacity`/`start`/`end`/`margin`/`platform` keys, plus `"chromakey"`, `"chromakey_similarity"` and `"chromakey_blend"` for green-screen removal. The layer is composited in the overlays stage, after `fit`, so its size is relative to the delivered frame and a template's safe margins apply; `--cache` keys the stage on the layer file's content, `--dry-run` plans the `overlay.py` command, and `--export-timeline` names the layer under `not_exported`. Refused before the first stage (`kind: input`): `video` with another kind in the same entry, a `chromakey*` key without `video`, a similarity or blend without `chromakey`, and a layer file that does not exist. No existing key changes meaning; a project without `video` renders as before. Reported by [@rymalia](https://github.com/rymalia).
- feat(render): a video layer in overlays[] (overlay.py --video / --chromakey) (#331)

## 2.9.0

_Automated release: version and notes generated from pull requests merged since 2.8.7._

### Added

- **A per-machine speech model, and `--model` on `silence.py --filler --transcribe` (#328).** `FFMPEG_SKILL_ASR_MODEL` is the model `caption.py --transcribe` and `silence.py --filler --transcribe` use when no `--model` is given (else `base`, as before), so a machine with `ggml-large-v3-turbo.bin` no longer needs `--model` on every call, and filler timing is no longer stuck on `base`. An explicit `--model` still wins and still goes to whichever engine runs. A Parakeet model in the variable (an `mlx-community/parakeet-*` repo or a `.gguf`) is offered to the Parakeet engines only and the Whisper engines keep `base`, so a machine default never makes auto's Whisper route for another language fail on a model it cannot load; a Whisper name leaves Parakeet routing and Parakeet's own model as they were. The result's `transcription.model` names the model that ran. `caption.py --model` no longer advertises a `base` default in its schema (it is resolved at run time); `silence.py`'s MCP schema gains `model`.
- feat: per-machine ASR model (FFMPEG_SKILL_ASR_MODEL) and silence.py --model (#330)

## 2.8.7

_Automated release: version and notes generated from pull requests merged since 2.8.6._

### Fixed

- **`check.py`'s colour row reads the matrix tag.** It decided "untagged" from the primaries and transfer alone, so a file whose only colour tag is a BT.601 matrix (`smpte170m`/`bt470bg`, as some renderers write) passed as `untagged (players assume bt709)` although a player that honours the tag decodes it as BT.601. A non-BT.709 matrix is now a tag: the row is WARN, and so is a BT.709 primaries/transfer file with a BT.601 matrix. For a BT.601 matrix the fix no longer offers `color.py --retag bt709`, which only relabels the pixels (as every SDR re-encode here does); it says to re-export from the master as BT.709. A file tagged only with a BT.709 matrix still passes, worded `bt709 matrix, primaries/transfer untagged (players assume bt709)` instead of "untagged" (#325).
- fix(check): read the matrix tag in the colour row (#329)
- chore: expand package keywords and plugin description (#327)

## 2.8.6

_Automated release: version and notes generated from pull requests merged since 2.8.5._

### Added

- **A build without libx264/libx265 encodes on VideoToolbox by itself (#314).** An LGPL ffmpeg such as the one a desktop app ships has `h264_videotoolbox`/`hevc_videotoolbox` and no x264/x265, so every H.264/HEVC line (`fit`, `cut --accurate`, the other re-encoding tools, and `export.py`'s `youtube`/`reels`/`h265`/... presets) failed with "Unknown encoder". When `ffmpeg -encoders` lacks the CPU encoder, has the matching VideoToolbox one, and the machine is Apple Silicon (the check `--hw` uses), the tool now uses VideoToolbox without `--hw`, built as under `--hw`. The result's `hw` is `{requested: false, source: "auto", used, ...}` with a note naming the missing and the used encoder, plus the usual not-CRF-equivalent `notes` line (without the `--no-hw` advice). A build that has libx264/libx265 is unchanged, and so are `--no-hw` (still the CPU), `FFMPEG_SKILL_HW` (still does not move `export.py`'s presets) and AV1/ProRes.
- **`doctor` agrees.** A missing `encoder:libx264`/`encoder:libx265` whose VideoToolbox encoder is in the build, on a machine that can run it, is left out of `available`/`missing`/`missing_optional` and named in the new `covered_by` (`{}` otherwise), so `ok` and each tool's `usable` describe what will run; a tool that needs it also carries `covered_by`, and `notes` says the output is not CRF-equivalent. The contract's capability lists are unchanged.
- fix: use VideoToolbox when the ffmpeg build has no libx264/libx265 (#324)

## 2.8.5

_Automated release: version and notes generated from pull requests merged since 2.8.4._

- fix(asr): decode whisper.cpp transcripts with -mc 0 (#323)

## 2.8.4

_Automated release: version and notes generated from pull requests merged since 2.8.3._

### Fixed

- **`cut.py --segments --accurate` no longer hangs when a later segment crosses a mid-stream colour-tag change.** The concat re-cut opens the source once per segment; on FFmpeg 8.1.2 a source whose tags change partway (untagged to bt470bg/tv on a new SPS) deadlocked at 0% CPU in the second input's graph rebuild and ended at `--timeout` with nothing written. Every segment input now carries `-reinit_filter 0`, so the graph keeps its first format; the output's colour tags were already written explicitly, so no pixels change. A source whose frame size changes mid-stream is no longer refused cleanly by the concat filter (see `docs/design-decisions.md`) (#316).
- fix(cut): -reinit_filter 0 on every --segments --accurate input (#322)

### Changed

- **whisper.cpp transcripts are decoded with `-mc 0` (no previous-text context).** This is a decoding change for whisper.cpp users: `caption.py --transcribe` and `silence.py --filler --transcribe` pass `-mc 0` to the `whisper-cli` calls that write the SRT and the word timings (not to language detection), so a transcript can differ from 2.8.3's. Whisper conditions on its own previous text, and a hallucinated line can then repeat to the end of the file; in the measurement large-v3-turbo repeated one sentence ~300 times on two of six sets and lost about 7 minutes of speech on one. With `-mc 0` both loops are gone and every model's word-weighted WER over the six sets falls: base 19.87 to 18.33, small 17.07 to 15.42, large-v3-turbo 69.12 to 12.52. It is not better everywhere: gigaspeech is slightly worse for all three models, and some single sets are for some models. faster-whisper, openai-whisper and Parakeet are unchanged. Measured and proposed by [@rymalia](https://github.com/rymalia) in #318 (whisper.cpp 1.9.5, 58 min of English from the ESB test sets).

## 2.8.3

_Automated release: version and notes generated from pull requests merged since 2.8.2._

### Fixed

- **macOS: a lean Homebrew `ffmpeg` on `PATH` no longer hides `ffmpeg-full`.** When the `ffmpeg` on `PATH` is Homebrew's `ffmpeg` / `ffmpeg@N` formula and the same prefix has the keg-only `ffmpeg-full`, every tool (and `doctor`) runs `ffmpeg-full`'s `ffmpeg` and `ffprobe`, so `brew install ffmpeg-full` is enough to get `drawtext`, `subtitles` and `zscale`. Any other `ffmpeg` on `PATH` is used unchanged. `doctor --json` gains `ffmpeg_path`, `ffmpeg_source`, `ffprobe_path` and `ffprobe_source`; the existing `ffmpeg` / `ffprobe` keys are unchanged (#317).
- **`doctor` no longer says drawtext "crashed" when it is simply absent.** A build without the `drawtext` filter now gets the install hint; the crash wording (#100) is kept for a build that lists it and then crashes.
- fix(macos): use Homebrew's keg-only ffmpeg-full when PATH has the lean ffmpeg (#321)

## 2.8.2

_Automated release: version and notes generated from pull requests merged since 2.8.1._

- fix(install): macOS ffmpeg-full is keg-only, so say how to put it on PATH (#319)

## 2.8.1

_Automated release: version and notes generated from pull requests merged since 2.8.0._

### Fixed

- **Wrapped titles on Windows.** The text file drawtext reads is now written with bare line feeds. Text mode wrote each kept line break as CRLF there, and drawtext from FFmpeg 6.1 draws that as a blank line plus a line break, so a wrapped hook, title or meme caption came out at twice its height. Trailing newlines are dropped (drawtext ignores one and draws a second as a blank line), and every route normalises CRLF and CR to LF before it lays out a label.
- **`graphics.py` lays out by line count.** The `title` template put its accent bar and subtitle for one line of text, so a two-line title was struck through and covered; `lower-third` printed a two-line name over its title; the `hook` band stayed at 30% of the short side whatever the wrapped title needed, so a 9:16 hook of four or more lines ran out of it onto the bare video. Each now follows the number of lines. A one-line label draws as before; the hook band grows only when the wrapped text needs more than the base band holds.
- **`silence.py --filler --transcribe` uses the transcript's language.** With the default `--filler-lang auto` it always took the English list, so French or Japanese speech was transcribed correctly and its fillers stayed in the cut. The language the engine decoded picks the list: whisper.cpp's `result.language`, faster-whisper's detected language and openai-whisper's `language`, when nothing was named. A transcript in a language with no built-in list is refused (`kind: input`), as `--filler-lang` names it, with `--filler-words FILE` as the way forward; the English list is not applied to speech it does not know.
- **Speech language handling.** `--language auto` is no language (it was treated as a non-English one, which skipped Parakeet or refused on a Parakeet-only machine); `en-US`, `eng` and `English` reach Whisper as `en`, and a regional code (`ja-JP`) as its primary language (`ja`). Quantised English-only models (`ggml-base.en-q5_1.bin`, `tiny.en-q8_0`) count as English-only for routing, so a multilingual Whisper is preferred on undetected speech. Known gap: with whisper.cpp as the only engine and an English-only model, undetected speech is still decoded as English and the run adds no note.
- **A VideoToolbox refusal is reported by its outcome.** `hw.fallback` is true only when the CPU retry succeeded. A failure whose CPU retry also failed names it ("the CPU retry failed too") and leaves `fallback` false; a retry that times out keeps the neutral "retrying on the CPU encoder" line. A job of many encodes, or a process that ran the same refusal twice, names it once with its latest outcome.
- **Contract and docs.** `doctor`'s plain-text summary no longer says no tool uses a GPU encoder; `output_schema` publishes `notes` (the VideoToolbox quality line) for every tool that takes `--hw`; the dry-run note for `silence.py` and `execution.model_downloads.when` say that `--filler --transcribe` runs the speech engine under `--dry-run`; `docs/contract.md` lists `loop.py`'s `boomerang`/`notes` and `cropdetect` as `environment_dependent`; the advice to pass `--hw` for an export is given only where `--hw` can run; the test-suite description counts all nine group modules; a test that needs no speech engine skips when any speech engine is installed.
- fix: line-break, speech-language and VideoToolbox fallback bugs (#315)

## 2.8.0

_Automated release: version and notes generated from pull requests merged since 2.7.0._

- feat(cut): `--vfr-guard average|sampled|off` chooses what keeps a variable-frame-rate source from a stream copy. `average` (the default) is the guard every 2.x release had, unchanged: a source whose nominal and average frame rates differ (`variable_frame_rate_suspected`) re-encodes as `--accurate` (now reason `vfr`); its packet timestamps are then sampled in up to five 6 s windows (no decoding) and reported in `vfr_check` (`measured`: `sampled_cfr` / `vfr` / `inconclusive`, `guard`, `windows`, `deltas`), with a note naming `--vfr-guard sampled` when the sample is constant, as on an iPhone clip at 29.98 against a nominal 30. `sampled` decides on the sample instead: `sampled_cfr` copies, `vfr` re-encodes with reason `vfr` and `inconclusive` (too few frames, or ffprobe failed) with `vfr_inconclusive`; `off` samples and keeps the copy, with a note. Variable timing between the sampled windows is not seen. The sample runs under `--dry-run` and is skipped when nothing would copy (audio-only, `--accurate`, `--codec`). `probe.py`'s `variable_frame_rate_suspected` keeps its meaning.
- fix(cut): a `--segments` segment that runs past the end of the video no longer opens a hole at its join. A segment (not the last) that runs past the end of the video left a gap before the next one: 0.355 s for 0.3 s of sound with no picture, reported as `mode: copy`. It now ends with the video when it runs less than a frame past it, and otherwise holds the last frame for its sound, which re-cuts the join from the source (`concat_fallback`, with a note). Also, `--accurate` joins went through per-part encodes and a copy join, leaving a 23 ms hole (one AAC frame) at every join; they now re-cut every segment in one encode, as the fallback does, reported only as `requested`. The video's end is measured from the file's own start, so offset timestamps do not move it.
- fix(cut): a `--segments` stream-copy join is exact, or it is not a copy. On B-frame video each part carried the next GOP's keyframe and first P-frame (an input `-t` stops in decode order) and its `make_zero` start shifted it by the reorder delay: 186 frames for 180, holes in the picture and the sound drifting 67 then 133 ms, reported as `mode: copy` (287 frames for 224 on iPhone HEVC). `.mp4`/`.mov` parts of B-frame video now keep their edit list and end at their end keyframe's decode time; an end is snapped to the first keyframe at or after it, never an earlier one, within `--tolerance` (each end judged on its own; past it, the join is re-cut from the source), a part that reaches the end of the video keeps its length, and a later segment that starts between keyframes is re-cut (the concat demuxer crushes its hidden pre-roll into the join). A source with no B-frames (iPhone "Most Compatible" H.264) cuts its parts as 2.5.1 did, which was already frame-exact (`0-1.8,4-6` is 114 frames, as before). A source with open GOPs (x265's default; iPhone "High Efficiency" HEVC at every keyframe) cannot be cut exactly by stream copy, so its joins are re-cut from the source (`concat_fallback`, with a note), keeping HEVC, 10 bits and HDR tags. Every copy join is then measured by demuxing: `join_check` (`packets`, `expected_packets` counted in the source, `max_step_seconds`, `audio_offset_ms`, `audio_parts_checked`, `ok`); each step at a join must be the one its parts predict (within 1 ms), and each part's sound is matched to the source's audio packets and must sit within 5 ms of its picture (a B-frame H.264 + PCM `.mov` join copied every frame exactly with its sound 16 and 53 ms late); a failed check re-cuts the join. Only windows around the segments are read from the source (±10 s, widened up to three times, then the whole file), so a long source costs what its segments do: 0.5 s for three 1-minute segments of a 25-minute source. Matroska/MPEG-TS parts keep the old cut and rely on that check. New key `segment_end_snap_seconds`. A join whose parts would re-encode is re-cut in one encode instead of copy-joining separately encoded parts. `duration_error_ms` on an exact AAC copy join reads about +21 ms: one AAC frame of priming. A checked join is written to a hidden file beside the output and renamed into place only once it passes, so a failed check never costs an `--overwrite` target; placing a finished file (this, and `render.py`'s last step) now holds the output's lock like any ffmpeg write.
- feat(cut): `--keep-hevc` (opt-in) re-encodes an SDR HEVC source as HEVC (x265 8-bit, BT.709-tagged, on VideoToolbox under `--hw`) instead of H.264; it covers `--accurate`, the tolerance fallback and the `--segments` re-cut join. Without it every SDR re-encode stays x264, as before; HDR and BT.2020 sources keep their HEVC Main10 line either way, and `--codec` still overrides. The contract's `cut` x265 capability adds "with `--keep-hevc` on an HEVC source".
- feat(cut): `--edit-list` keeps the MP4 edit list on a single-segment `.mp4`/`.mov` stream copy instead of `-avoid_negative_ts make_zero`, which shows the keyframe's pre-roll (on Core Media HEVC, 3.7 s of sound with no picture from a run that exited 0): the pre-roll is stored but hidden, so the picture starts at `--start`. The default is unchanged (`make_zero`). New keys on every cut: `edit_list` (`false` without the flag), `stored_preroll_seconds` (the hidden pre-roll, from the keyframe the demuxer really seeks to; `null` without the flag), `av_start_skew_seconds` (audio start minus video start; past max(2 frames, 0.1 s) a note names `--accurate`, and `--edit-list` for an `.mp4`/`.mov` copy cut without it: the skew is reported, not repaired) and `notes`. Under `--edit-list` a copy is judged by its video's length, not the container's, and one that starts where asked but ends past `--tolerance` re-encodes without offering another `--start`. `keyframe_snapped` keeps its meaning (a stream copy end to end); the new `start_snapped` is measured: `true` when a copied picture starts more than a frame from `--start` (an `--edit-list` copy whose edit list hides the pre-roll is not; reading a source's keyframes no longer seeks to its start, which skipped an edit-listed file's negative-pts keyframe and reported its start as snapped), `null` under `--dry-run`. The compact probe gains per-stream `start_time` (`video.start_time`, `audio.start_time`).
- fix(cut): `-ss`/`-t` are passed to the microsecond (they were rounded to the millisecond): `--start 00:00:02:01@30` on a keyframe at 2.0333 s seeked to 2.033, before it, and snapped back to the keyframe at 0 (a `tolerance` re-encode); it now copies from that keyframe.
- fix(cut): `--accurate` on video seeks a second early and drops the margin on the output side. Seeking straight to `--start` landed, by decode time, on a keyframe after it when the start was a few frames before a keyframe on B-frame video, losing those frames.
- fix(cut): a `--segments` join of mismatched parts no longer goes through the concat demuxer, which takes the first part's parameters for all of them: a copied HEVC segment next to a re-encoded H.264 one decoded with errors from a run that exited 0. Parts are joined by stream copy only when their codec parameters, rotation, colour tags and extradata match; otherwise every segment is re-cut from the source through the concat filter (at most 32 per ffmpeg call), keeping an audio track's offset from the video, on the source's frame grid and at its stated frame rate (FFmpeg 7.0 otherwise wrote 25 fps). Each segment is seeked a second early and trimmed to its start, because the MP4 demuxer seeks by decode time and a start inside the B-frame reorder delay before a keyframe would land on that keyframe. A join into `.mp4`/`.mov` keeps HEVC's `hvc1` tag (an HDR source's re-cut is HEVC by default), including when more than 32 segments are encoded as Matroska chunks and copied together. Subtitle and data streams are dropped from that re-cut and reported (`dropped_non_av_streams`).
- fix(cut): a video cut or `--segments` segment shorter than one frame is refused (`kind: input`) before ffmpeg runs; 2.5.1 wrote a whole frame for it and reported success (`--start 1 --end 1.01` on 30 fps video wrote one frame, 44 ms longer than asked). A cut to an audio output is not affected.
- feat(cut): `reencode_reason` says why anything was re-encoded: a list of `requested`, `codec`, `vfr`, `vfr_inconclusive`, `pcm_container`, `copy_failed`, `tolerance`, `concat_fallback` in first-seen order, `[]` for a clean copy. `--segments` cuts add `segment_precision`, and every cut adds `least_exact_precision`, the least exact segment's; `precision` keeps its formula. `requested_segments`/`requested_duration` still report the request clamped to the media's duration; a segment ended with the video shows its trim in `duration_delta_seconds` and a note. `batch.py` rows gain `cut_reencode_reasons`, its top level counts them in `cut_reencode_reasons` (`cut_stream_copy` is unchanged), and its log no longer calls every re-encode a "hybrid tolerance fallback".
- fix(cut): a `--segments` cut whose parts copied losslessly but whose join had to re-encode reported `mode: "copy"`, `reencoded: false` and `precision: "packet"`; it now reports `hybrid`, `reencoded: true`, the re-encode's precision and `concat_fallback`.
- The `cut.py` work above, from `reencode_reason` and the `concat_fallback` report to the edit-list, HEVC and frame-timing paths and the exact `--segments` copy joins with their `join_check`, was built by [@rymalia](https://github.com/rymalia) in #306, measured frame by frame on fixtures and iPhone footage. The maintainers' takeover kept 2.x's defaults behind `--edit-list`, `--keep-hevc` and `--vfr-guard`, and added the no-B-frame path, the audio check and the bounded packet read.
- feat(cut): edit-list copies, --keep-hevc, --vfr-guard and a checked join (takeover of #306) (#313)

## 2.7.0

_Automated release: version and notes generated from pull requests merged since 2.6.0._

- feat: Parakeet speech engines, built by [@rymalia](https://github.com/rymalia) in #305. `parakeet-mlx` and `parakeet.cpp` (`parakeet-cli` + a `.gguf`) for `caption.py --transcribe` and `silence.py --filler --transcribe`; `--engine` / `FFMPEG_SKILL_ASR_ENGINE` pick one, and a named engine runs as asked. `auto` runs Parakeet for English speech (an English `--language`, else whisper.cpp's language detector) and Whisper otherwise. Speech whose language nobody named and nothing here could detect goes to a Whisper engine that can run; Parakeet runs on English assumed only when there is none or every one failed, and the result's top-level `notes` then says the transcript is wrong if the speech is not English (new for `silence.py`). Results carry `transcription` (engine, model, language, routing) in every caption `--mode`; `silence.py`'s `filler.source` is `parakeet:ENGINE` for them. A Parakeet engine whose output is not a readable transcript is a failed run and the next engine is tried; its own empty answer is the `no_speech` refusal. `transcribe_result()` / `transcribe_words_result()` return what a call used as a `Transcription`, and `transcribe()` / `transcribe_words()` keep their return shapes. New optional contract capability `external:parakeet`.
- fix: whisper.cpp is told to detect the language (`-l auto`) when `--language` / `--filler-lang` is not given. It was given no `-l`, and its own default is English, so `caption.py --transcribe` and `silence.py --filler --transcribe` decoded speech in any other language as English. The result's `transcription.language` stays `null` for a language the engine identified itself.
- fix: the "no local speech-to-text engine found" refusal, with its install lines, now only means no engine was found. A whisper.cpp that was installed but failed, with nothing after it, got that refusal; now the refusal names each engine that was found and why it did not transcribe (`kind: input`, `reason: "engine_failed"` or `"english_only"`, `engines[].detail` with the engine's own error line).
- fix: a faster-whisper that raises while loading or running its model (an offline first run, a broken install) is a failed engine: `caption.py --transcribe` logs "faster-whisper found but failed" and tries the next engine instead of refusing with "faster-whisper found no speech", and `silence.py --filler --transcribe` can fall back to Parakeet. The exception used to be swallowed in the engine's thread. An engine that ran and found no segment is still the `no_speech` refusal.
- docs: parakeet-mlx downloads its default model (`mlx-community/parakeet-tdt-0.6b-v2`) from Hugging Face on first use, as faster-whisper does, and openai-whisper downloads its model from OpenAI. The install hint, README, docs/contract.md and references/scripts.md now say so, and that the audio never leaves the machine (inference is local). The skill's own code opens no connection, but faster-whisper runs inside the skill's process, so its first-run download is made from that process. The refusal's "all run offline" is gone: a first run that downloads is not offline.
- feat(contract): `execution.model_downloads` says which speech engine fetches its model on first use, from where, and in which process (faster-whisper in the skill's own; parakeet-mlx and openai-whisper in their own child processes; whisper.cpp and parakeet.cpp never). `execution.network: false` keeps its meaning, the skill's own code, and no longer reads as a promise that a first `--transcribe` is network-free.
- feat: Parakeet speech engines for --transcribe (#312)

## 2.6.0

_Automated release: version and notes generated from pull requests merged since 2.5.1._

- feat: opt-in Apple VideoToolbox encoding. `--hw`/`--no-hw` on every re-encoding tool and `export.py` (two booleans in the contract and MCP: `hw`, `no_hw`); `FFMPEG_SKILL_HW=1` makes it the default for everything but `export.py`'s delivery presets (an export under it says so in `hw`, `requested: false`); `render.py`/`batch.py --hw` make it explicit for every stage, and `waveform.py` passes its choice to the caption/title stage that writes its file. h264/hevc (HDR Main10 with the source's tags and HDR10 side data)/prores; AV1 stays on SVT-AV1; an `export.py` preset keeps its own format on the GPU (an h264/h265 preset stays 8-bit BT.709, `prores` keeps the source's tags). CRF maps to `-q:v` by SSIM against x264/x265 `medium` (`tests/bench_vt.py`): SDR H.264 18/23/28 → 75/64/53, SDR HEVC → 78/68/58, and HDR its own curve, 63/55/47, because its CPU line is x265 Main10 at CRF+2; matched quality costs 1.1–2.9× the CPU bytes on SDR and 1.9–3.5× on HDR. BT.709 tags go through `h264_metadata`/`hevc_metadata`, so FFmpeg ≥7.1 never converts an untagged source. Apple Silicon only (the hardware, also under a Rosetta Python). Only a job VideoToolbox itself refuses (the encoder could not open, or its compression session failed, in FFmpeg 5.1 to master's wordings) is re-encoded on the CPU, with the odd-dimension retry a CPU run gets; any other failure fails once, names its encoder and carries `encoder`/`hw`. Every result names its `encoder`; `hw` says what was asked and what ran (`requested`, `source`, `used` — null under `--dry-run` — `fallback`, `notes`); a GPU encode adds a top-level `notes` line that its quality is not CRF-equivalent, and one chosen by `FFMPEG_SKILL_HW=1` notes the size cost and `--no-hw`. `render.py` carries its stages' and an executed plan's `hw`, `batch.py` its items' (each `results` row names its `encoder`), and both caches key on the GPU setting. `doctor --json` gains `hw`. Built by [@rymalia](https://github.com/rymalia) in #304, including the VideoToolbox quality bench (`tests/bench_vt.py`) and its fitted curves.
- fix: a `--dry-run` that needs the encoder list (`--codec av1`/`prores`, `--hw`) reads it from `ffprobe -encoders` and no longer runs `ffmpeg -encoders`, keeping the promise that a writing tool's dry run runs no ffmpeg; a real run keeps reading `ffmpeg -encoders`, the build that encodes (on a mixed install, a Homebrew ffprobe next to a static ffmpeg, ffprobe's list is another build's).
- fix(batch): a cache entry whose output a later run rewrote (another recipe for the same file) is dropped, so switching back re-processes the item instead of serving the other run's file as cached.
- fix(waveform): `commands` lists the title/caption stages' command lines too, as `render.py`'s does, so it holds every ffmpeg command the run planned or ran.
- feat: opt-in Apple VideoToolbox encoding (--hw) (#311)

## 2.5.1

_Automated release: version and notes generated from pull requests merged since 2.5.0._

- fix(graphics): a wrapped title is drawn on its lines. `graphics.py` wrapped a title that did not fit and sized its card for two lines, but the drawtext text file had every control character stripped, newline included, so "WHO SHOWS UP?", wrapped as "WHO\nSHOWS UP?", lost its line break and rendered on one line as "WHOSHOWS UP?", off both edges of the frame. Newlines are kept (`\r\n` and `\r` become `\n`; a tab, vertical tab or form feed becomes a space; other control characters are still stripped), and the centred templates (`title`, `hook`, `meme`) centre each line with drawtext's `text_align` on FFmpeg ≥ 6.1; on 5.1 and 6.0 the block is centred with its lines left-aligned. `overlay.py --text` keeps a user's newline too.
- fix(graphics): a wrapped title is drawn on its lines (#309)

## 2.5.0

_Automated release: version and notes generated from pull requests merged since 2.4.2._

- feat(loop): `--boomerang` plays the clip forward then backward (frames 0..N-1, then N-2..1, repeated), so any clip loops without a jump. Each turnaround frame is shown once, unlike the common split/reverse/concat recipe, which shows the last frame twice and, on every repeat, the first frame twice. `--times` counts round trips (1 is allowed) and `--duration` still hits its target. The output is constant-rate at the source's nominal frame rate: a variable-frame-rate source (phone footage) is retimed by frame index, because a CFR conform after the reverse duplicated a turnaround frame. The audio is dropped, with a `notes` line (reversed sound plays backwards). The result gains `boomerang`. It warns when the decoded frames it holds would pass ~2 GiB and refuses clips under 3 frames or cycles over the `loop` filter's 32767 frames.
- feat(loop): --boomerang plays a clip forward then backward (#310)

## 2.4.2

_Automated release: version and notes generated from pull requests merged since 2.4.1._

- fix(join): a `--dry-run` plain cut (`--transition none`) with a pending input now notes that the planned `trim` lengths are the stub's 0 s placeholders, as the crossfade path already did for its offsets.
- note (2.4.1): a plain cut's `expected_duration` is now the sum of each clip's `clip_length` (the length both streams are trimmed or held to), not the container durations. A value that callers see changed; the old one could not be met, so `verified` was false.
- fix(join): plain-cut dry run names a pending clip's trim as a placeholder; #302 follow-ups (#308)

## 2.4.1

_Automated release: version and notes generated from pull requests merged since 2.4.0._

- fix(join): a plain cut (`--transition none`) no longer leaves a hole in the video where a clip's sound runs past its picture. The concat filter starts each clip after the *longer* stream of the one before, so a music bed padded to the container left 0.3 s of missing video (an odd average rate downstream), and even a 20 ms AAC tail left a one-frame gap; the run succeeded with `verified` false. Every clip now gets the crossfade path's one length for both streams: the last frame held when the sound runs more than a frame past the picture, the sound trimmed when it runs less. `expected_duration` counts those lengths, not container durations.
- fix(join): a plain cut leaves no hole where a clip's sound outruns its picture (#302)
- chore(deps): Bump github/codeql-action from 3 to 4 (#307)

## 2.4.0

_Automated release: version and notes generated from pull requests merged since 2.3.2._

- feat(join): each `silent` entry carries `at`/`end`, where that input sits in the output (seconds, transition overlap included), and `--allow-silent N[,N]` (1-based) marks a planned pause: always joined, listed with `intended: true`, no warning or note, whatever `--on-silent` says.
(nothing yet)
- feat(join): silent entries carry at/end; --allow-silent marks a planned pause (#300)

## 2.3.2

_Automated release: version and notes generated from pull requests merged since 2.3.1._

- fix(doctor): `filter:drawtext` is probed with the `fontfile=` the tools pass by default, so a build whose fontconfig lookup crashes (winget's gyan.dev 9.x) is no longer reported as missing a required capability while every drawtext tool renders; the fontconfig-only crash is a `notes` entry instead (#298).
- fix: docstrings in `_common/drawtext.py` and `_ass_overlay.py` are raw strings, so Python 3.12+ no longer prints `SyntaxWarning: invalid escape sequence` on import, and `-W error` no longer fails it (#297). A test compiles every tracked `.py` with warnings as errors.
- docs(SKILL.md): MCP line said "the other 42" stay callable (it is the other 30, as `mcp/server.py` and the tests say); `--fit-size off` described by what it does rather than "1.16 behaviour" (also in `caption.py --help`); workflow heading drops "always" (steps 0 and 8 are conditional). From a prompt audit.
- fix: doctor probes drawtext with the tools' fontfile=; raw docstrings for invalid escapes (#299)
- docs(SKILL.md): fix MCP tool count, describe --fit-size off, drop 'always' (#296)

## 2.3.1

_Automated release: version and notes generated from pull requests merged since 2.3.0._

- fix(render): a plan's `check` verify step honours `"content": true` (`check.py --content`), with or without a `platform`, the same key a project's `check` stage takes. Before, `render.py PLAN` ran a check step only when it named a platform and never passed `--content`.
- fix(render): plan check step honours "content": true (#295)

## 2.3.0

_Automated release: version and notes generated from pull requests merged since 2.2.5._

- feat(join): `--on-silent warn|fail|skip` (default `warn`) and `--silence-threshold DB` (default -50 dBFS). The preflight measures every input with audio (one volumedetect pass on a real run; `--dry-run` measures nothing and says so) and treats a peak at or below the threshold as silent -- the trace of a TTS step that wrote a valid but empty wav, which the 2.2.0 missing/empty/unreadable checks let through. `warn` joins it and names it under the new `silent: [{index, path, peak_db}]` key and in `notes`; `fail` refuses it in the same `kind: input` document as the other problems (`silent (peak -91.0 dBFS)`); `skip` drops it into `skipped`. Inputs without an audio stream are never silent. The join's own ffmpeg command is unchanged, and render.py forwards nothing new.
- fix: `audio.py` no longer passes a silent `--music` / `--replace` / `--effects` file, or a silent
  voice under `--duck`, as verified. Each is peak-measured in the 2.2.4 preflight (real runs; a dry run measures nothing);
  new `--on-silent warn|fail` (default warn: `silent: [{flag, path, peak_db}]` + note; fail:
  reason `silent (peak X dBFS)` in the one refusal) and `--silence-threshold` (default -50 dBFS).
- fix: no `--json` document contains `-Infinity` / `NaN` any more. `print_json` writes
  non-finite floats as `"-inf"` / `"inf"` / `null` (as `loudness.py` already did) with
  `allow_nan=False`; `export.py` on silent audio reports `loudness.lufs: "-inf"`,
  `silent: true`, and a note saying "output audio is silent" instead of recommending loudness.py.
- fix(caption): a burn whose cues are never visible is refused with `kind: input` instead of reporting `verified: true` -- every cue outside `[0, duration]`, every cue blank, or `--ass` with no `Dialogue` lines; applies to `waveform.py --srt` too. The `caption` block reports `cues_burned` and `cues_outside`, and cues partly outside get a warning note
- fix(graphics, overlay): whitespace-only `--title`, `--name`, `--text` (and the other text flags) count as missing and are refused instead of burning an empty graphic
- feat(check): `--content` (opt-in) adds `black` (blackdetect share: WARN > 10%, FAIL >= 95%), `frozen` (freezedetect longest span: WARN > max(3 s, 30%), FAIL when the whole video is frozen) and `silence` (silencedetect share at -50 dB: WARN > 50%, FAIL >= 95%) rows from one decode pass. Without it the row set is unchanged. render.py's `check` section takes `"content": true` to forward it.
- fix(check): the `audio` row no longer PASSes "present" for a silent track: FAIL under a platform/`--lufs` loudness target, WARN with none (a muted screen recording is legitimate), when the track is silent (peak <= -50 dBFS) -- read off the loudness pass, or from one volumedetect pass when `--no-loudness` or a spec without a loudness target skips it.
- fix(caption): the "re-run without --dry-run to produce X_adjusted.srt" note appears only on dry runs
- fix(join): a segment shorter than 2 frames (audio-only: 0.05 s) and a path listed twice no longer join unremarked: new `short_segments: [{index, path, duration}]` and `duplicates: [{path, indices}]` keys (always present, `[]` when none) plus notes. Warnings only; the join command is unchanged.
- fix(waveform): silent input audio no longer renders a flat-line audiogram without a word. A real run peak-measures the input; `--on-silent warn|fail` (default warn) and `--silence-threshold` (default -50 dBFS) as in `audio.py`; new `silent` key (`null` under `--dry-run`) and a note.
- fix(asr): a speech engine that ran and found no speech says `<engine> found no speech in <input>` (`kind: input`, `reason: "no_speech"`, `engine`) instead of faster-whisper's "no local speech-to-text engine found" or whisper.cpp / openai-whisper's "no cues found in /tmp/ffskill_asr_*/audio.srt".
- feat: catch valid-but-empty content (silent TTS, invisible captions, -Infinity JSON) (#294)

## 2.2.5

_Automated release: version and notes generated from pull requests merged since 2.2.4._

- SKILL.md and README: `multicam.py --edl` is a plain cut list, not an EDL an editor opens. The multicam
  row now routes "for Premiere/Resolve" through `--write-project p.json` then `render.py --export-timeline`, and
  the "open it in Premiere / Resolve / Final Cut" row says to write a project first when there is none (found
  reading the eval-25 tl2 prompt).
- fix: route "timeline for Premiere" from multicam through --write-project; add eval 25 kit (#293)

## 2.2.4

_Automated release: version and notes generated from pull requests merged since 2.2.3._

- **caption.py: an existing `.srt`/`.ass` side file is refused without `--overwrite`**, like the
  video. Through 2.2.3 only ffmpeg's output was checked: `--transcribe` warned and then replaced
  a hand-corrected transcript, and `--text`, `--write-srt` alone, the generated/`--write-ass`
  ASS, `_adjusted.srt` and `_offset.ass` were overwritten without a word -- even by a run that
  was then refused for the existing video. Every file the run will write is now checked up
  front (kind `input`, each existing one named), before speech recognition starts and before
  the first write; the dry run predicts the same refusal. New `_common.refuse_existing_outputs()`.
- **waveform.py: `--title` and `--srt`/`--text` stages get the shared flags.** graphics.py and
  caption.py are now launched with `--overwrite`, `--timeout`, `--fast` and `--dry-run`
  forwarded (as render.py's stages are), so a second run with `--overwrite` no longer fails in
  the caption or title stage. A failed stage keeps the child's own kind and hint instead of
  always `kind: ffmpeg`; the `_vis`/`_titled` intermediates are removed on failure too; a
  missing `--srt`/`--text` file is `kind: input` before anything is encoded; and
  `--title --dry-run` completes.
- **audio.py:** `--music`, `--effects` and `--replace` files that are missing, empty, unreadable
  or have no audio stream are refused together in one `kind: input` failure with
  `problems: [{flag, path, reason}]`, before ffmpeg runs (dry run included).
- **render.py:** a real run names every unreadable clip source in its preflight refusal, not
  only the first one.
- **sync.py / multicam.py:** "not enough audio to analyse" now names the file.
- fix: caption never overwrites sidecars silently; waveform, audio, sync and render name every bad input (#292)

## 2.2.3

_Automated release: version and notes generated from pull requests merged since 2.2.2._

- `color.py --to-sdr` no longer tone-maps BT.2020 SDR input. A file with BT.2020 primaries on
  an SDR transfer (bt709, bt2020-10) went through the PQ tone map, which took white from Y 235
  to 151 and mid-grey from 126 to 90 and still reported `verified: true` -- and export, check,
  verify and the gotchas all send wide-gamut SDR files there. It now gets a gamut conversion
  only (its own transfer to linear, BT.2020 to BT.709 primaries, back to the BT.709 transfer);
  PQ, HLG, Dolby Vision and `--force` on an untagged file are tone-mapped as before. The result
  says which path ran in the new `sdr_path` key (`tonemap` / `gamut`) and in `notes`.
- **join.py: a crossfaded join keeps each clip's sound with its picture.** Every clip now has one
  length for both streams -- its video stream's, or its audio's when the sound runs more than a
  frame past the picture -- and the shorter stream is padded to it (silence, or the last frame
  held) before `xfade`/`acrossfade`, whose offsets both come from it. Clips with 5 s of picture
  and 3 s of narration used to speak clip 2 at ~2.6 s instead of 4.5 s; audio longer than the
  picture could lose a clip's picture; parts gained a frame or two per join from the container's
  AAC tail. `verified` now includes a `duration` step comparing the output's video-stream length
  with `expected_duration`, and `probe` reports each stream's own `duration`. The audio-only
  join and `--transition none` build the same commands as before.
- fix: color --to-sdr keeps BT.2020 SDR bright; crossfaded joins keep sound with picture (#291)

## 2.2.2

_Automated release: version and notes generated from pull requests merged since 2.2.1._

- `join.py --dry-run` no longer fails a plan because one of its inputs is not written yet. The
  pending file's placeholder probe always claimed a video stream, so a TTS list with one line
  still to come was refused as an audio/video mix ("tts_01.wav has no video stream while
  tts_03.wav has one"), a list of nothing but pending `.wav` lines planned a libx264 join into
  `voice.wav`, and a `render.py --dry-run` of an audio project with one trimmed and one untrimmed
  clip failed at the join. A pending input's extension now stands in for its streams: any
  audio extension the skill reads (`.wav`, `.m4a`, `.aiff`, `.caf`, ...) means no picture. A
  join's audio rate and layout come from the inputs that exist, and each pending input is
  named -- a stderr note, the new `pending` key and `notes` -- instead of being passed over in
  silence. A pending `.mp4` next to a measured `.wav` is still refused as the mix a real run
  refuses, now naming the `.wav` and the file expected to hold a picture. With either
  `--on-missing` a dry run plans on a pending input and never lists it under `skipped`; a real
  run still refuses or skips a file that is missing when it runs, and under `skip` the note
  says when skipping would leave fewer than two inputs, which a real run refuses.
  `expected_duration` is `null` while an input is pending: the placeholder's 0 s made it negative,
  or shorter than the one clip that exists. In a video join, `notes` also says when the planned
  frame and rate (a pending first input) or xfade offsets (after a pending input) are the
  placeholder's unmeasured values. Real runs are unchanged.
- `render.py --export-timeline` writes FCPXML that validates against Apple's FCPXML 1.10 DTD:
  the music bed now comes before the chapter markers inside the first clip (the DTD's order is
  `timeMap`, connected clips, markers). 2.1.0-2.2.1 wrote them the other way round, which does
  not validate -- and Final Cut validates what it imports against that DTD.
- `--export-timeline` reads clip `in`/`out` and chapter times the way the render does (`"0:05"`,
  `hh:mm:ss:ff` at the source's fps, `@fps`). Before, any string time was a Python traceback
  with nothing on stdout under `--json` -- including the `"in": "0:00"` of `render.py --init`'s
  own starter project. A time that does not parse is now a `kind: input` failure naming the
  field (`clips[0].in`). A clip with no picture has no fps of its own, and `frame.fps` does not
  stand in for one in either path: its `hh:mm:ss:ff` needs `@fps`, as `cut.py` asks.
- `render.py` refuses, as `kind: input` naming the key, a value that is not an object where
  the run reads it. 2.2.1 died there with a traceback and nothing on stdout under `--json`. In
  the render and `--export-timeline` alike, that covers a string `frame`, a clip written as a
  bare path, a clip with no `src`, a string `audio` and a string `transition` between two or
  more clips. In the render it also covers every stage section (`"export": "reels"`,
  `"captions": "subs.srt"`) and the `snap` of a clip it cuts, up to the `--stop-after`
  stage (a `--stop-after fit` preview never reads `captions`). Nothing a full run never reads is
  refused. A single clip's `"transition": "none"` and an uncut clip's `snap` still render and
  export. `--export-timeline` still writes a timeline for a stage section that is not an
  object and lists it in `not_exported`, as 2.2.1 did.
- The exported sequence is the frame the project asks for, sized by fit.py's own rule:
  `frame: {aspect: "16:9", width: 1920}` is 1920x1080 over any source (it was 1920x2160 over a
  4K one, the height taken from the source). An aspect-only frame takes the export preset's
  size when the preset has that aspect, as the render's does. fit.py now sizes its output with
  the same shared function (`frame_size()`) and reads `--aspect` with the same parser
  (`aspect_ratio()`), which reads each side with `int()` as fit.py did, so fit.py accepts and
  sizes every `--aspect` exactly as 2.2.1 did. The export now refuses a `frame.aspect` of `16/9`
  or `2.39:1` when the render would hand it to fit.py, which refuses it too. The render's own preset match
  (`frame_from_preset()`) keeps 2.2.1's looser reading, so a `16/9` frame replaced by the
  project's `fit.aspect` renders exactly as before, and the export writes its frame.
- A render of several clips delivers that frame too. When the frame gives an aspect and one
  side, and the project's `fit` object gives no width, height or other aspect, `render.py`
  now gives fit.py that side. Before, join.py sized the join at the first clip's aspect and
  fit.py fitted the new aspect inside it: `{aspect: "9:16", width: 1080}` (`render.py`'s own
  docstring frame) over 16:9 clips came out 342x608 -- the delivered size without an export
  preset, and the size captions were burned at with one. Every other multi-clip project renders
  at the size 2.2.1 rendered.
- FCPXML describes each video asset as its own source (size and frame rate) and the sequence
  as the frame; one shared format made a 320x180 file under a 9:16 frame claim to be
  1080x1920. A clip of another aspect states its spatial conform, `adjust-conform` `fill` for
  `frame.fit: crop` and `fit` for pad; the DTD reads a missing one as fit, so a crop project
  was exported as a fit. EDL and OTIO cannot state a conform, so there the reframe is listed in
  `not_exported` with the project's `frame.fit`, as is `blur`'s blurred background in all three.

- Known, carried into a minor release (`docs/design-decisions.md` records each one):
  - A multi-clip render with `frame.fit: crop` keeps bars on every clip of another aspect than
    the joined frame, even when all the clips share one aspect: join.py pads the clips into
    the frame before fit.py crops. The exported timeline states `fill`, the project's choice.
  - A project `fit` object with its own width, height or aspect is still fitted inside a
    multi-clip join's picture, as in 2.2.1 (`fit {aspect 4:5}` under `{aspect 9:16, width 72}`
    renders 32x40 against a 72x128 sequence). Which of `frame` and `fit` wins waits for that
    release.
  - For a value that is not an object in a section a path never reads, the export and the
    render can still disagree, as in 2.2.1. Refusing it in both paths would refuse projects
    2.2.1 rendered or exported.
  - `batch.py` names every intermediate of a `.ogg`, `.opus`, `.aac`, `.aif`/`.aiff`, `.caf`
    or `.wma` source `.mp4`, so a `--dry-run` of a join step over those sources is refused as
    an audio/video mix that the real batch completes (as in 2.2.1).
- fix: join dry-run plans pending inputs; --export-timeline times, frame and FCPXML order (#290)
- ci: the auto-bump moves the roadmap's released-version sentence (#289)
- docs: roadmap names 2.2.1 as the released version (#288)

## 2.2.1

_Automated release: version and notes generated from pull requests merged since 2.2.0._

- The same check-everything-first rule as `join.py --list`, where one bad input used to cost a
  whole run: `render.py` checks every clip source before cutting the first one and names every
  missing, empty or directory source in one refusal (`problems[]`) -- before, a missing clip 7
  surfaced after clips 0-6 were cut, one missing source per rerun. `caption.py --mode mux`
  names every missing extra `--srt` track at once, before any work. `sequence.py` warns when
  frames exist past a gap in the numbering instead of silently stopping at the gap.
- fix: render/caption/sequence name every bad input before any work (#287)

## 2.2.0

### Added

- `join.py --list parts.txt` joins the segments a TTS or render step wrote, one path per line
  (relative to the list; `#` comments and ffmpeg's `file 'x.wav'` lines accepted). Every input
  is now checked before anything runs, and a missing, empty or unreadable one is named together
  with every other problem in a single refusal (`kind: input`, `problems[]`) instead of being
  found one rerun at a time; `--on-missing skip` joins the rest and lists what it left out under
  the new `skipped` key. An empty list is refused as such. Asked for by a user whose VPS short-video
  pipeline crashed when one TTS line failed and emptied its concat list.

## 2.1.0

### Added

- `render.py project.json --export-timeline edit.fcpxml|edit.edl|edit.otio` writes the project's
  cut as an editor timeline instead of rendering it -- FCPXML 1.10 (Final Cut Pro, DaVinci
  Resolve), CMX 3600 EDL (Premiere, Resolve, Avid) or OpenTimelineIO JSON. Clips keep their
  in/out and speed, `transition` becomes a cross dissolve centred on each cut (trimmed so the
  timeline is exactly `join.py`'s rendered length), `audio.music` is its own track and inline
  `chapters` are markers. Nothing is encoded. Everything else the project asks for (captions,
  graphics, overlays, the silence cut, fit, audio processing, loudness, export) is listed in the
  new `timeline` result block's `not_exported` and on stderr, never dropped silently; a file that
  exists is refused without `--overwrite`, like every output. Verified: the three formats read
  back at the right length through the reference `opentimelineio` library and its FCPXML and
  CMX 3600 adapters. Not verified here: Final Cut, Resolve or Premiere opening them (#143).

### Fixed

- `export.py`'s colour warning called a BT.2020 SDR source "HDR (BT.2020 SDR)" -- 1.x wording
  that 2.0's `hdr` contradicts. It now says "wide-gamut SDR, not HDR" for that case, and still
  points at `color.py --to-sdr` (found by eval 24 h1).
- `docs/demos.md` still printed `proxy.py --crf 34`, a flag 2.0 removed; the gallery is
  regenerated.

## 2.0.0

What 1.10.0 announced for 2.0 (`contract --json`'s `deprecated` list): four changes made, one
withdrawn (`result_v2`, below). No new feature; tool count still 42. `docs/contract.md` "What 2.0 changed" is the migration table, and
`contract --json` now lists the same under `removed`, with the version that deprecated each.

### Removed

- `--crf` on every re-encoding tool that has `--quality` (deprecated in 1.10.0): it was an alias
  of `--quality`, and argparse now refuses it. `--quality`'s default is what `--crf`'s was (18;
  `proxy.py` 30). `export.py` keeps its own `--crf` -- its preset chooses the encoder, so it is not
  an alias. A `render.py` project's `export.crf` still reaches `export.py --crf`.
- `json` and `progress` from every MCP `inputSchema` (deprecated in 1.10.0): they are transport
  flags the server sets itself, as `FFMPEG_SKILL_MCP_LEAN=1` showed since 1.10.0; that variable
  no longer does anything. A client that still sends them is not refused. The frozen MCP snapshot
  is regenerated.
- The `result_v2` preview key and `FFMPEG_SKILL_RESULT_V2` (1.10.0 deprecated the flat keys in its
  favour). It was withdrawn rather than promoted: it put a key in `metrics` or `details` by its
  value (a number in one, the same key holding `null` in the other), so a caller could not know
  where to look without the value. The flat top-level keys, typed per tool in `output_schema`, are
  the 2.0 shape -- unchanged from 1.x.

### Changed

- An existing output is refused without `--overwrite` (1.x warned; deprecated in 1.10.0):
  `kind: input`, before any ffmpeg runs, dry runs included, with a hint naming the flag.
  `FFMPEG_SKILL_NO_OVERWRITE` no longer does anything.
- `probe`'s `hdr` is true only for a PQ / HLG transfer or Dolby Vision (deprecated in 1.10.0),
  equal to `hdr_signal`, which stays. The new `bt2020_or_hdr` carries the 1.x meaning (BT.2020
  primaries count), and every editing tool routes on it, so a BT.2020 SDR source still re-encodes
  as HEVC Main10 with its own tags: tool behaviour is unchanged. `hdr_format` still names
  `BT.2020 SDR`.
- `docs/contract.md`: "Stability guarantee (2.x)"; the deprecation policy records that 2.0.0
  waived the 90-day half of its window (the deprecations date from 1.10.0, 2026-09-13; sixteen
  minor releases carried them), and `tests/test_contract.py` requires such a waiver to be stated
  there. `ctx` on `run()`/`emit()`/`die()` stays optional (docs/design-decisions.md says why).
- `render.py` refuses an existing project output before its first stage runs, not at the final
  copy after every stage had.
- `demos/build.py` clears a demo's own outputs before rebuilding it, since a tool now refuses to
  replace them.

### Also in this release

- Fix: `docs/contract.md`'s historical versions no longer move with every release. The auto-bump in `release.yml` replaced every occurrence of the outgoing version in that file, so each "Since" in "What 2.0 changes" (all 1.10.0), "Per-tool keys added in 1.17.1 / 1.18.0", `broken_inside_word` (1.18.4), "every version before 1.18.3", `examples[]` (1.21.0) and `supports_json_brief` (1.11.0) had been rewritten to 1.26.0. They are restored from git history, and the bump now lives in `.github/scripts/bump_contract_md.py`, which moves only the `skill.version` row and the example's `version`, each required exactly once.
- Tests: the 2.0 table's Since column is pinned to `_contract.DEPRECATED`, and a package.json major bump fails before the policy's window has passed (two further minors and 90 days after 1.10.0: 2026-12-12) or while a deprecated entry is still listed.

## 1.26.0

_Automated release: version and notes generated from pull requests merged since 1.25.0._

- docs: eval 23b at 1.25.0 — real-execution coverage for `caption.py --karaoke-style word` (#276)
  and the `+faststart` fixes (#275, #277, #279), continuing eval 23's partial close at 1.19.3;
  Opus-grader and trigger-judge passes remain blocked on model access this sandbox lacks
- feat(skills): add repo-local code-review skill (#268)
- evals: cross-vendor regex-only eval runner, runnable from Cursor/Codex (#281)
- docs: eval 23b at 1.25.0 — karaoke-style word + faststart-fix coverage (#280)

## 1.25.0

_Automated release: version and notes generated from pull requests merged since 1.24.1._

- Add -movflags +faststart to remaining mp4 stream-copy paths (#279)

## 1.24.1

_Automated release: version and notes generated from pull requests merged since 1.24.0._

- feat(caption): `--karaoke-style word` -- one ASS Dialogue event per word, active word scaled/emboldened, past/upcoming colours (#276)
- fix(loudness): stream-copy branch was dropping -movflags +faststart (#277)
- caption.py: --karaoke-style word for per-word Dialogue events (scale + 3-colour highlight) (#278)
- docs(skill): regroup the request table by intent, not script name (#274)
- docs: README documents the MCP prompts capability; roadmap truth-up to 1.24.0 (#273)

Closes: #276

## 1.24.0

_Automated release: version and notes generated from pull requests merged since 1.23.0._

- feat(mcp): add a prompts capability with five workflow recipes (#272)

## 1.23.0

_Automated release: version and notes generated from pull requests merged since 1.22.0._

- feat(mcp): shorten tools/list descriptions to one line, move structured-arguments note to initialize (#271)

## 1.22.0

_Automated release: version and notes generated from pull requests merged since 1.21.0._

- feat(batch): report cut.py's stream-copy vs hybrid re-encode rate across a folder (#269)
- docs(roadmap): truth up the released-version sentence and table to 1.21.0 (#270)

## 1.21.0

_Automated release: version and notes generated from pull requests merged since 1.20.0._

- feat: contract --json gains per-tool examples, parsed from SKILL.md's own table (#267)
- docs: demo gallery entries for --shots, --speech-aware, --motion-centre, --switch energy (#263)
- docs: eval iteration-23 partial results (Phase 3, Set A + Set C) (#265)
- test: promote eval 22 Set B (b1-b8) into evals/agent_prompts_24.json (#264)
- test: expand trigger set with 5 symptom-only 1.18 prompts (#262)

## 1.20.0

_Automated release: version and notes generated from pull requests merged since 1.19.3._

- feat: look.py --ink measures non-background pixels per PNG (#261)

## 1.19.3

_Automated release: version and notes generated from pull requests merged since 1.19.2._

- fix: graphics.py slices an unbreakable overlong word at the column edge, matching caption.py (#259)

## 1.19.2

_Automated release: version and notes generated from pull requests merged since 1.19.1._

- fix: SKILL.md rows for the overlong-word break and MCP core-12 rule; roadmap truth-up at 1.19.1 (#260)

## 1.19.1

_Automated release: version and notes generated from pull requests merged since 1.19.0._

- fix: --filler no longer jump-cuts unrelated silence gaps (#257)

## 1.19.0

_Automated release: version and notes generated from pull requests merged since 1.18.4._

- feat: multicam.py --write-project reproduces its cut decision as a render.py project (#258)
- docs: roadmap truth-up at 1.18.4, broken_inside_word in the contract, version-drift test (#256)

## 1.18.4

_Automated release: version and notes generated from pull requests merged since 1.18.3._

- fix: caption word wider than the column breaks at the edge instead of clipping (#255)
- docs: eval 22 at 1.18.3 — routing-fix re-check and cs1/cs3 recheck (#254)
- chore: gitignore scratchpad/ (eval staging, not repo content) (#253)

## 1.18.3

_Automated release: version and notes generated from pull requests merged since 1.18.2._

- fix: MCP default tools/list is the core 12, opt-in for the full 42 (#252)

## 1.18.2

_Automated release: version and notes generated from pull requests merged since 1.18.1._

- fix: README routing for scenes/cropdetect/silence/sync/multicam 1.18.0 flags (#251)
- docs: move 1.17.2 caption-margin write-up out of 1.17.1 (#250)
- docs: eval 21 at 1.18.0 (12 prompts, discoverability gap found) and 1.18.1 shipped (#249)

## 1.18.1

_Automated release: version and notes generated from pull requests merged since 1.18.0._

- fix: 1.18.1 — SKILL.md routing rows for the five 1.18.0 flags (#248)
- docs: roadmap — 1.18.0 shipped (eval pending) (#247)

## 1.18.0

_Automated release: version and notes generated from pull requests merged since 1.17.3._

- feat: 1.18.0 — measured analysis and multicam at scale (#246)
- docs: roadmap — text.py split refactor shipped (#245)
- refactor: split _common/text.py into fonts, emoji, drawtext and wrap (no behaviour change) (#244)
- docs: roadmap — 1.17.3 shipped (eval pending), released-version paragraph (#243)

## 1.17.3

_Automated release: version and notes generated from pull requests merged since 1.17.2._

- fix: 1.17.3 — SKILL.md: the cue text is burned as written; keep the template's max-lines and let the size drop (#242)
- docs: eval 20 at 1.17.2 (20 caption runs, the picture fixed) (#241)

## 1.17.2

_Automated release: version and notes generated from pull requests merged since 1.17.1._

- fix: 1.17.2 — caption ASS side margins from the horizontal safe zone (#239)
- docs: eval 19 at 1.17.1 (26 runs, the margin root cause, 1.17.2 queued) (#238)

### Fixed

- **Caption side margins are the horizontal safe zone, not the vertical one** (eval 19 headline,
  present since 1.14). `caption.py`'s generated ASS (`--animate`, `--karaoke`, the emoji overlay
  route) wrote `--margin` into the Style's `MarginL` and `MarginR` as well as `MarginV`. But
  `--margin` is the *vertical* safe margin: `--platform tiktok` makes it 22 % of the frame height
  = 63 ASS units = **420 px** on a 1080x1920 frame, so libass was given a 1080 - 840 = **240 px**
  text column and broke "Hello world" into "Hello" over "world", one word per line — while the
  fitter and the wrapper measured against the horizontal safe width, reported `split: 0` and put
  no `\N` in the file. `MarginL`/`MarginR` now come from the destination's own `safe.left` /
  `safe.right` (TikTok: 54 px and 151 px on a 1080-wide frame, the like/share rail included), or
  from the conventional `(1 - SAFE_WIDTH_FRACTION)/2` border with no `--platform`, and the
  fitter's budget is exactly `play_w - MarginL - MarginR`, so the wrap the ASS states is the wrap
  libass draws. The SRT `force_style` burn path never set side margins and is unchanged.
  **Behaviour change, allowed by the stability paragraph of `docs/contract.md` because it fixes a
  defect**: the pinned `--fit-size off` fixture (`tests/fixtures/caption_1_16_1_fitsize_off.ass`)
  carried the wrong margins and has been re-pinned; `--fit-size off` still means "the size is
  never shrunk".

## 1.17.1

_Automated release: version and notes generated from pull requests merged since 1.17.0._

### Fixed

- **The caption size is fitted on the template path too.** `render.py --template NAME` fills the
  caption `size` from the delivery table and forwarded it as an explicit `--size`, which is how
  `caption.py` is told "a human chose this size" — so `--fit-size auto` never ran and a long cue
  was split across two consecutive cues on every template run (eval 18 cw1/dl1/dl3/dl4), the one
  path a "make this a TikTok" request takes. A template's filled project now states
  `"fit_size": "on"`; a template file that states its own `fit_size`, and a brand file that
  actually states `caption.size`, still win — `--brand` on its own is not a stated size, so a
  brand of colours or a font keeps the fit — and `"fit_size": "off"` reproduces 1.17.0's captions
  byte for byte.
- **`render.py` project captions accept `fit_size`, `min_size` and `fit_size_scope`** (eval 18
  cs1: the keys were refused as unknown, so the fit policy could not be stated in a project at
  all and the four stages had to be run by hand). `render.py`'s result also carries the caption
  stage's own block as `caption`.
- **SKILL.md routes the 1.17 features.** Filler words → `silence.py --filler --words`, cutting to
  the music → `scenes.py --beats` then `cut.py --snap beats`, a folder and the cores →
  `batch.py --jobs auto`, one stage changed → `render.py --cache DIR`. None of them appeared in
  the routing table, so runs rebuilt them by hand or reported the feature does not exist (eval 18
  bt2/fw1/fw3/rc1). Paid for with duplicated wording elsewhere: the file is still under the
  30,000-byte budget.
- **One label for a partial result.** SKILL.md now states it: a partial result is `Done:` with the
  shortfall in `Notes:`, never a third label like `Done (partially):`.
- **`caption.py` says when the text is unchanged**: `caption text unchanged` in the summary and
  `text_unchanged: true` in the result when the drawn text equals the cues that were handed in —
  nothing transcribed, no cue dropped, no cue split across two cues and no glyph stripped by
  `--emoji none`. Wrapping, line breaks and timing do not count as a change; the key is burn mode
  only (`--mode mux` never touches the text and omits it).
- **#234: child-process output is decoded as UTF-8, never as the machine's code page.** On a
  Windows cp932 locale `text=True` decoded ffprobe's UTF-8 JSON with the console code page, the
  reader thread raised `UnicodeDecodeError`, `communicate()` returned an empty stdout and
  `probe.py` printed `?s | no video | no audio` and exited 0 — an unmeasured file reported as
  measured. Every child capture in `scripts/` (ffmpeg, ffprobe, fc-list/fc-match, whisper, the
  sibling tools render.py and batch.py run) now passes `encoding="utf-8", errors="replace"` --
  including `run_analysis()`, the capture every ffmpeg *measurement* goes through, and the two
  captures in `evals/` -- and
  a probe whose ffprobe printed nothing refuses with `kind: input` naming the unreadable output
  instead of returning a document of nulls.
- **evals**: `write_fixtures.py` stages a batch recipe's `output_dir` absolute under the prompt's
  own directory — a relative `"out"` resolved against the caller's cwd, so the staged recipe wrote
  outside the prompt folder and had to be rewritten before the prompt could be answered.
- fix: 1.17.1 — fit-size reachable from templates, SKILL.md routes the 1.17 features, UTF-8 child output (#234) (#237)
- docs: eval 18 at 1.17.0 (100 prompts, focused Opus grader, trigger 50/50) (#236)

## 1.17.0

_Automated release: version and notes generated from pull requests merged since 1.16.1._

_1.17.0 — throughput, plus the caption-size half of the eval-17 finding. The release
workflow turns this heading into the version number._

### Added

- **`caption.py --fit-size auto|on|off`, `--min-size N`, `--fit-size-scope file|cue`.** The caption
  size is fitted to the cue *before* the cue is split. At a platform caption size (24 ASS units,
  about six em per line at 1080x1920) an ordinary sentence needs four lines, so `--max-lines 2`
  cut it into consecutive cues and half of it arrived late — the size, not the breaker, was what
  did not fit. `--min-size` defaults to `ass_units(0.045) = 13`, the 4.5 %-of-frame-height
  legibility floor, one floor for every destination. New keys inside the existing `caption` block:
  `fit_size`, `size_requested`, `size_used`, `size_floor`, `size_pct_height`, `shrunk`,
  `fit_scope`, `fit_exhausted`. The caption text is never rewritten, shortened or paraphrased to
  make it fit; below the floor the cue is split exactly as before and `fit_exhausted` says so.
- **`scenes.py --beats`, `--beat-step`, `--beat-range`, `--min-confidence`.** The measured beat
  grid — onset flux, median+MAD peak picking, an autocorrelation tempo with octave
  disambiguation, and a confidence that is half how far the winning lag stands above the others
  and half the fraction of onsets that land on the grid. New keys `beats` and `beat_grid`. With
  `--beats` the file is decoded once and both envelopes come from that pass.
- **`cut.py --snap beats`, `--snap-tolerance`, `--snap-source`, `--min-confidence`.** In/out points
  move to the nearest measured beat before the keyframe decision. Below the confidence threshold
  the run refuses and names the measured number and `--snap none`: a cut point may move to a
  measured grid point and may not appear from one. New key `snap`. `render.py` forwards a
  project's `"snap": {"to": "beats", ...}` and reports what came back.
- **`silence.py --filler`** and its family (`--filler-lang`, `--filler-words`, `--filler-extra`,
  `--filler-keep`, `--filler-pad`, `--words`, `--transcribe`, `--filler-list`, `--max-cuts`).
  Filler words are removed through the existing `keep_ranges()`/`aselect` graph — and only where a
  speech engine measured a start/end pair for the word. Built-in lists for en, ja, es, de, fr, pt
  and it; `like`, `tipo` and `cioè` are deliberately not in them (discourse markers are not
  disfluencies) and are reachable with `--filler-extra`. New keys `filler` and
  `removed_seconds_total` (silence plus filler); `removed_seconds` is unchanged and still holds
  the silence-only figure. Whisper stays optional for this tool
  exactly as it is for `caption.py`. `--transcribe` drives whichever engine is installed with
  its own word-timestamp option (whisper.cpp `--output-json-full`, faster-whisper
  `word_timestamps=True`, openai-whisper `--word_timestamps True`); an engine whose build
  produces none refuses by name rather than reporting an empty removal as a success.
- **`batch.py --jobs N|auto`.** Parallel items under one shared `--timeout` budget, capped at
  `min(N, cpu_count, 8)` with the applied value reported. The per-item table keeps its shape and
  its order, and each item's log is flushed in file order. New keys `jobs`, `jobs_requested`,
  `wall_seconds`, `item_seconds_total`, `timed_out`.
- **`render.py --cache DIR` and `--from STAGE`.** An opt-in stage cache keyed on the stage, its
  arguments, its inputs' content hashes, the flags render forwards to its children (`--fast`,
  `--codec`, …), the output's extension and the ffmpeg build banner plus the skill and contract
  versions, so a cache is never reused across any of them. New key `cache`. There is no default cache directory.

### Changed

- `caption.py` now fits the caption size to the cue before splitting it when the size was not
  stated (`--fit-size auto`, the default). A run that passed `--size` explicitly, or that took a
  size from a `brand.json`, is unchanged; `--fit-size off` restores 1.16.1 byte-for-byte (a pinned
  ASS fixture asserts it). This changes the rendered ASS for platform caption runs that took the
  default size — the defect eval 17 measured.
- The optional local speech-to-text bridge and the SRT reader/writer moved from `caption.py` into
  `scripts/_common/asr.py` and are re-exported through the `_common` facade, so `silence.py
  --filler --transcribe` shares one engine probe and one "no engine found" message.
  `caption.parse_srt`, `caption.transcribe` and `caption.whisper_word_timings` are unchanged as
  names; `caption.py --help` is byte-identical.

### Fixed

- `render.py` left its auto-named work directory behind after a failed render: a function-local
  `import shutil` shadowed the module-level one and the `atexit` cleanup raised `NameError`.
  (Introduced by this release's own `--cache` work; 1.16.1 never had it.)
- feat: 1.17.0 — throughput (caption size that fits the cue, beat-synced cuts, filler-word removal, batch --jobs, render --cache) (#235)

## 1.16.1

_Automated release: version and notes generated from pull requests merged since 1.16.0._

### Fixed

- **Caption breaking, from eval 17.** A Thai run is no longer broken inside: Thai writes no space
  inside a phrase and the wrapper has no dictionary, so every character-level break it took landed
  inside a word (`ข|อง`, `เว|ลา`); the break now goes where the writer put a space or a `|`, and a
  run with none stays long on its own line, the rule long Latin words already follow. A katakana
  word is one atom (`タイ|ミング` was split like a run of kanji). `caption.py` reports an `overlong`
  count in its caption stats and an info line naming the fix (a space or `|` where the line may
  break, or a smaller `--size`) when a wrapped line is wider than the safe width. `--wrap measured`
  follows the same atom rules (it is the post-passes that differ, not the pieces).
- fix: captions never break inside a Thai run or a katakana word; over-wide lines are reported (eval 17) (#233)
- docs: eval 17 at 1.16.0 (90 prompts, focused Opus grader, trigger 45/45) (#232)

## 1.16.0

_Automated release: version and notes generated from pull requests merged since 1.15.1._

### Added

- **Audiogram: `waveform.py --image` and `render.py --template audiogram`.** The visualisation
  over a still plate, which is what turns a podcast episode into something postable.
  `--image PATH` (a local file), `--image-fit cover|contain|blur`, `--position
  bottom|centre|top|strip`, `--vis-height FRAC`, `--opacity`, `--platform NAME` (the frame from
  the delivery table; a destination with no frame is refused), `--title TEXT` (drawn through
  `graphics.py`) and `--srt`/`--text` (burnt by `caption.py` afterwards, so neither code path is
  re-implemented). Result key `audiogram`. Nothing is fetched and no cover art is ever invented:
  give an image or a colour. **No new tool — the tool count stays 42**; `docs/design-decisions.md`
  records why an `audiogram.py` would have been a second spelling of `waveform.py` and, under the
  1.x guarantee, permanent surface.
- **`metadata.py --auto-chapters`: chapter markers proposed from measured structure.** Pauses
  (silencedetect) and scene changes (scdet) become candidates; a scene cut within 1 s of a
  silence end merges into one `silence+scene` marker. `--min-chapter` (default 60),
  `--max-chapters`, `--from silence|scenes|both`, `--silence-threshold`/`--silence-min`,
  `--scene-threshold`, `--chapters-out FILE` (this tool's own `--chapters` format, so the titles
  can be edited and fed back) and `--description-out FILE` (the YouTube `00:00 Chapter 1` block).
  Result key `auto_chapters`, with each marker's evidence. **Every title is `Chapter N` and the
  result says `"titles": "placeholder"`** — the skill proposes where a chapter starts, it cannot
  know what is in one; naming them is the caller's job. Output is still `-c copy`; two detectors
  mean two decodes, which `--help` and `notes` both say.
- **Several language-tagged subtitle tracks in one `caption.py --mode mux`.** `--srt` is
  repeatable and each file may carry a `:lang` suffix (`--srt en.srt:en --srt ja.srt:ja`). The
  suffix splits on the last colon and only when the tail is a BCP-47-shaped code and the whole
  token is not itself a file, so `C:\subs\en.srt` and a file named `a:b.srt` survive.
  `--track-title` (a frozen display-name table by default — data, never a translation) and
  `--default-track LANG`. Result keys `tracks` and `subtitle_tracks`. Empirically (ffmpeg 6.1),
  `.mp4`/`.mov` hold several `mov_text` tracks but drop a two-letter language code without a
  word, so the code is converted to ISO-639-2 (`en` → `eng`); Matroska stores what it is given,
  and past two tracks in an MPEG-4 container the result recommends `.mkv` in `notes`. The skill
  never translates and never generates a second language.
- **`check.py`: an informational `subtitles` row on every platform.** `PASS` when every soft
  subtitle stream carries a language tag, `WARN` when one does not or when there are none. Like
  the podcast `channels`/`chapters` rows it is never counted in `failed`.

### Fixed

- **The audiogram ignored `--fps` / `--platform`.** A looped still is fed to ffmpeg at 25 fps
  unless told otherwise, and `overlay` takes its rate from the first input, so
  `--platform tiktok` announced 30 fps and wrote a 25 fps file (the colour-plate path was never
  affected: `color=` carries its own `r=`). The still now gets `-framerate`, and the frame rate
  joined the frame size and duration in what `audiogram.verified` actually checks.
- **`--mode mux` marked a track `default` that nobody asked for.** With two or more new subtitle
  streams and no `--default-track`, ffmpeg flags the first one itself — the opposite of what the
  flag promises, and `tracks[].default` then described a file that did not exist. Every
  disposition is stated explicitly now (`default` for the chosen track, `0` for the rest).
  MPEG-4 cannot express "no default subtitle track" at all — it always enables its first one —
  so there the track is *reported* `default: true` with a note, because the result document
  describes the file, not the request.
- **`audiogram.verified` was `true` under `--dry-run`**, where nothing had been rendered to
  verify, while the common top-level `verified` said `false` for the same run.
- **`--image` that ffmpeg cannot decode** is refused with `kind: input` naming the file, before
  any encode starts, instead of surfacing as a raw ffmpeg failure.
- **A malformed `:lang` suffix** (`--srt en.srt:zzzz`) is reported as a bad language code naming
  the token, not as a missing file called `en.srt:zzzz`.
- **`から`, `まで` and `より` are matched as whole words.** They had been left in the
  *character* table of Japanese particles, which made `か`, `ら`, `ま`, `で`, `よ` and `り`
  one-character particles of their own — none of them is — so a break before `か` was forbidden
  and a break after it preferred.
- **MPEG-4 subtitle track titles are no longer claimed.** `-metadata:s:s:N title=` is dropped by
  the MPEG-4 muxer, so `tracks[].title` reported a name the file did not carry; it is `null`
  there now, with a note saying `.mkv` keeps the names.
- `metadata.py --auto-chapters`' "no chapters found" hint no longer suggests the value already
  in use (`--min-chapter 1` was answered with "try `--min-chapter 1`").
- `graphics.py --template sticker` wraps its label to the chip's own width rather than the
  frame's, so a long `--text` cannot overflow the plate it is drawn on.

### Changed

- **`caption.py` and `graphics.py` wrap phrase-aware by default (`--wrap measured` restores
  1.15.1).** Four rules, all penalties over break positions that already fit, so no line is
  widened and the line count never changes: never inside a word or on the wrong side of a hyphen;
  no line that is a lone digit, one or two punctuation characters or a single kana, checked at
  every boundary rather than only the last; Japanese/Chinese breaks preferred after `。、！？」』）`
  and after a particle — a particle is enclitic, so kinsoku keeps it with the word before it and a
  break *before* one is forbidden — discouraged between a kanji stem and its okurigana and
  forbidden before a small kana; and an article or preposition kept with the phrase it governs, by
  preferring the break before it and penalising the break after it. **The `rebalanced` count in
  the `cues:` line can differ for an unchanged input**, and a cue whose break moves is the point
  of the release — the text itself is never rewritten, shortened or translated. graphics.py's hook
  card, meme lines and sticker chip are now wrapped to the frame's safe width instead of running
  off the edge; a label that already fits is untouched.
  Eval 16's two open cues come out whole: `dl1` breaks as `A third line / the tool times for me`
  (1.15: `A third line the / tool times for me`) and `dl3` as `自動でタイミングが / 決まる行`
  (1.15: `自動でタイミングが決ま / る行`). `--wrap measured` reproduces the old splits.
- `layout_cues` wraps each cue once instead of three times. The greedy fill is identical for
  every mode, so `wrap_variants()` does it once and repeats only the post-passes, which is what
  `rebalanced` and `phrase_breaks` need to be counted against.
- The caption breaker moved from `caption.py` into `_common/text.py`, and the two structure
  detectors (`silence.detect`, `scenes.detect_scenes`) into `_common/probe.py`, so
  `metadata.py --auto-chapters` measures without any tool in `scripts/` importing a sibling tool.
  Both moves are byte-for-byte; `caption.wrap_text`, `silence.detect` and `scenes.detect_scenes`
  still resolve where they always did.
- feat: 1.16.0 — long-form delivery (audiogram, auto chapters, multi-language subtitle tracks, phrase-aware captions) (#231)

## 1.15.1

_Automated release: version and notes generated from pull requests merged since 1.15.0._

### Changed

- **refactor: `scripts/_common.py` is a package, and `tests/test_all.py` splits by tool group.
  No behaviour change.** A release of its own so that "nothing changed for a caller" is checkable
  in one diff (roadmap, "Refactor release after 1.15.0"). The 3072-line helper module is now
  `scripts/_common/` with one module per responsibility — `runner.py` (process execution,
  timeouts, signals, the output lock and staging, `run_tool`, the drawtext text-file spool),
  `probe.py` (ffprobe and the measured facts: `probe()`, `verify_output()`, the level and
  envelope measurements), `decision.py` (the pure choices: encoder and codec arguments, times,
  paths, brand defaults — nothing here starts a subprocess), `emit.py` (`emit()`, `die()`,
  `info()`, the brief and 2.0 shapes, the plan file), `color.py` (bt709 tagging, the HDR-to-SDR
  path, colour-token validation) and `text.py` (fonts per script, emoji clusters and assets,
  drawtext escaping and options, the advance table the caption wrap measures with).
  `scripts/_common/__init__.py` is a facade re-exporting all **184** names the single file
  defined — public and underscore alike — so every `from _common import ...` and every
  `_common.<name>` in the tools, the MCP server, the demos, the evals and the tests keeps
  working unchanged; rebinding a name on the facade (`_common._FFMPEG_VERSION = (7, 1)`, a
  `mock.patch("_common.<name>")`) rebinds it on the module that defines it, so the test seams
  that reached into the module still hold. Function bodies were moved, not edited.
  `tests/test_all.py` is a `load_tests` aggregator over `tests/test_analysis.py`,
  `test_editing.py`, `test_audio.py`, `test_picture.py`, `test_delivery.py` and
  `test_orchestration.py` with the shared footage in `tests/_fixtures.py` (built once per
  process, not once per group); each group module also runs on its own. `npm test` and every CI
  job are unchanged and run the same 323 cases under the same names.
  Proof of no behaviour change: `scripts/_contract.py --json`, the MCP `tools/list` response and
  `--help` for all 42 tools are **byte-identical** to 1.15.0. The tool count stays 42 — a package
  directory is not a tool, and every `scripts/*.py` enumeration (the contract, the MCP server,
  `demos/build.py`, the every-script tests) skips it unchanged; the source *scans* that must not
  stop covering the helpers (`shell=True` and friends) now read `scripts/_common/*.py` too.
- refactor: split _common.py into a package and tests by tool group (no behaviour change) (#230)
- docs: eval 16 at 1.15.0 (82 prompts, focused Opus grader, trigger 40/40) (#229)

## 1.15.0

_Automated release: version and notes generated from pull requests merged since 1.14.0._

### Added

- **Emoji in captions and titles.** `caption.py`, `graphics.py` and `overlay.py` gain `--emoji auto|color|png|mono|none`, `--emoji-assets DIR`, `--emoji-scale FLOAT` and `--emoji-max N`. The colour route is a **PNG overlay**, not a font: drawtext cannot load a CBDT/sbix emoji face at all (it fails filter initialisation — `Could not set font size to 48 pixels: invalid library handle`, and at the font's own strike `Monocromatic (1bpp) fonts are not supported.` — and writes no file), and an installed colour emoji family proves nothing either (Noto Color Emoji installs cleanly on builds whose libass still draws a monochrome outline). `--emoji-assets DIR` is a directory of PNGs named by code point in the Twemoji/Noto convention (`1f389.png`, `1f1ef-1f1f5.png`, `1f469-200d-1f4bb.png`), also read from `brand.json` (`styles.caption.emoji_assets`) and `FFMPEG_SKILL_EMOJI_ASSETS`. **Nothing is ever downloaded**: a missing directory is `kind: input` naming the two sets people already have, never a fetch. In a caption the text keeps its place in the generated ASS with an invisible placeholder reserving exactly the emoji's box (measured: U+2588 FULL BLOCK is 0.66–0.83 em depending on the face, so the gap is reserved with alpha-hidden `\fsp` spacing instead, which is exact in every face this repo resolves — including inside a `\kf` karaoke run, where the placeholder is its own zero-duration segment), and each PNG is composited after the `ass=` filter. `caption.py`/`graphics.py --json` gain an `emoji` block (`mode`, `count`, `clusters`, `assets`, `missing`, `overlays`); `--json-brief` carries `mode` and `count`. Emoji also count as a full em in the wrap, so an emoji-heavy line no longer overflows the safe area, and a wrap never breaks inside a ZWJ sequence, a flag pair or a skin-tone modifier.
- **`doctor` answers what this machine can do with emoji**: `doctor --json` → `.fonts.emoji` (`mode`, `color_font`, `color_font_file`, `libass_color`, `assets`, `detail`, `fix`), where `libass_color` comes from a ~80 ms **render probe** (one 64×64 frame with an emoji cue through `subtitles=`, chroma-tested) rather than a font listing. `contract --json --static` and every other static/JSON-only path skip the probe and report `libass_color: null` (`doctor` itself always probes -- it has no `--static`). Informational like the rest of `fonts`: it never moves `ok` or a tool's `usable`. The plain-text `doctor` gains one clause on its existing `fonts:` line.
- **`graphics.py --text-render auto|ass|drawtext` and `--write-ass PATH`.** drawtext does bidi and Arabic joining correctly on a build with `--enable-libfribidi`, so Arabic and Hebrew were already right; what it cannot do on **any** build is reorder and re-cluster — Devanagari matras, Thai/Lao mark stacking — because it does not use harfbuzz even in an `--enable-libharfbuzz` build. `auto` (the default) therefore renders a shaping script (`hi bn ta te kn ml gu pa si th lo km my`) through libass, writing `<output>_gfx.ass` from the geometry the templates already computed (new private module `scripts/_ass_overlay.py` — the public tool count is unchanged at 42) and reporting `text_renderer`, `script` and `ass` in the JSON. Latin, CJK and Arabic frames are pixel-identical to 1.14.0 (the *command* is not: every drawn label now goes through `textfile=…:expansion=none` instead of `text=…`, which is what makes `'` and `%` survive). `--text-render drawtext` with such a script is a refusal naming the script, never a wrongly shaped frame.
- **`bn` (Bengali), `ta` (Tamil) and `lo` (Lao)** join the scripts the tools detect and resolve fonts for: `doctor --json` `.fonts.scripts` has three more entries.

### Fixed

- **`'` and `%` survive the drawn text** (eval 14). `overlay.py --text "it's 100% done"` rendered `its 100 done`: `escape_drawtext()` dropped both characters because neither has a backslash escape that is safe in every call shape. Drawn text now reaches drawtext as `textfile=<path>:expansion=none`, so the filter-graph parser never sees it and drawtext's own `%{…}` scanner is off — `'`, `%`, `:`, `,`, `[`, `]`, `;` and `\` all render verbatim. `escape_drawtext()` remains, for the font-**name** fallback only. `caption.py` renders through libass and already kept both characters; 1.15.0 adds the regression lock on that path.
- **No one-character orphan lines, and better breaks** (eval 14: `th1`, `dl3`, `dl1`). `caption.py`'s wrap gains two post-passes: a last line that is a single atom narrower than 1.1 em pulls the previous line's last atom down (the stranded Thai `ล` and Japanese `行`), and for spaced scripts the break is moved to the one that minimises the widest line instead of filling greedily (`"A third line the tool times for me"` now breaks between phrases). The line count never changes, non-spaced scripts keep greedy wrapping, and `report_layout()`'s one `cues:` line reports `rebalanced`.
- **`overlay.py --text` refuses a shaping script** instead of drawing it wrongly, naming `caption.py` and `graphics.py`. The ASS route for `overlay.py` is 1.16.0.
- **Every emoji PNG stayed on screen for one frame.** The overlay chain carried `eof_action=pass`, which switches off overlay's default "hold the last frame of the secondary input" — and a PNG input is a single frame at pts 0, so the asset was composited on frame 0 and vanished for the rest of the cue (the first `docs/demos/captions_emoji.gif` shipped an empty reserved gap as the feature's own advertisement). The chain now uses the default `eof_action=repeat` and lets `enable='between(t,start,end)'` confine the asset to its cue. The regression test renders a cue and samples the planned pixel in the **middle** of it and again after it ends.
- **A ZWJ no longer starts an emoji cluster.** U+200D ZWJ and U+200C ZWNJ are ordinary Indic/Persian orthography, so `क्‍ष` (ka + virama + ZWJ + ssa) was detected as the emoji cluster `94d-200d`: a Hindi cue was reported as containing emoji, warned about as monochrome, and on the PNG route had a real letter replaced by an invisible gap. A cluster may now only *start* at an emoji base (pictograph, regional indicator, or a `0-9 # *` that is actually followed by U+20E3); joiners, VS16 and skin-tone modifiers bind rightwards only. U+FE0E (VS15, text presentation) now means "not an emoji", so `❤︎` is drawn as a character.
- **Emoji in an RTL caption land in the reserved gap.** libass lays Arabic and Hebrew out right-to-left, so measuring the logical prefix from the left edge put the PNG on top of the text. The position is now measured from the rendered end of the line for `BIDI_SCRIPTS`, in `caption.py` and `graphics.py` alike.
- **`graphics.py` no longer claims `mode: mono` while drawing tofu, and `--emoji none` actually strips.** drawtext loads exactly one font file and has no fallback chain, so a monochrome emoji there is an empty box; an `auto` run with monochrome emoji is routed through libass (which does have a fallback chain) and a run pinned to `--text-render drawtext` degrades to `none` and says so. `--emoji none` now removes the clusters from `--name/--title/--subtitle/--text/--top/--bottom` the way `caption.py` does.
- **Drawn text goes to a private, cleaned-up temp file.** 1.15.0's first shape wrote every label into a world-shared, predictable `/tmp/ffmpeg-skill-text` created with `makedirs(exist_ok=True)` — an attacker-creatable directory with content-addressed names (a planted symlink was an arbitrary-file overwrite), a `PermissionError` out of filter construction for the second user of a shared box, and a directory that was never cleaned. The directory is now `tempfile.mkdtemp()` (0700, unguessable, removed at exit), the file is opened `O_NOFOLLOW` at 0600, and it is written only when the command naming it actually runs — so `--dry-run` writes nothing (the plan names the intended path) and the ASS route, which never reads the file, writes nothing either.
- **`--emoji-max 0` means none** (`int(args.emoji_max or 60)` swallowed it) in `caption.py` and `graphics.py`.
- **`--animate` fades the emoji with the line.** The PNG overlay gets an alpha fade matching the text's `\fad` (and `graphics.py`'s 0.3 s template fade) instead of popping in at full opacity.
- **The ASS route keeps `{`, `}` and `\`.** `ass_text()` deleted all three while the drawtext route now renders them verbatim, so the same title produced two different pictures depending on an automatic route choice. They are escaped (`\{`, `\}`, and a zero-width space where a backslash would otherwise start `\N`/`\n`/`\h`) rather than dropped — user text still cannot open an override block.
- **`doctor(detect=…)` is gone.** It was dead (`--static` only applies to `contract`, which never calls `doctor()`), and the test that exercised it went through the Python API rather than any CLI path; the replacement test asserts what is actually reachable, `contract --json --static`.

### Known

Carried into the next release, all P2 from the 1.15.0 review:

- `emoji_placeholder()`'s docstring is not a raw string, so the literal `\fsp`, `\r` and `\kf` in it become control characters in `help()`/`pydoc` output.
- `demos/build.py` draws its placeholder PNGs with `geq`, which needs a GPL build; the tests' own `_emoji_assets()` uses plain `color=…,format=rgba` and the demo could do the same.
- `emoji_support()` has two branches that both set `mode = "none"`; the `not fc_answered` one is dead code (the behaviour is right, the branch reads as if it were doing something).
- `text_overlay_ass(..., fonts_dir=…)` takes a parameter it never uses.
- `caption.py`'s no-emoji command reordered harmlessly (`-map 0:v:0 -map 0:a:0 -vf …` → `-map 0:v:0 -vf … -map 0:a:0`) in the one path the release promises not to touch.

### Docs

- SKILL.md gains the report-label rule (a refusal that still delivers something is `Failed:`; the alternative goes in `Notes:`) and two gotcha lines, and drops the zh/ko restatement of the report shape and one redundant sentence to stay inside the 30 000-byte budget — now enforced by `tests/test_contract.py::test_skill_md_stays_under_the_30kb_budget` rather than by convention.
- `references/gotchas.md` gains an `### Emoji` section and two paragraphs on shaping under `### Fonts by script`; `docs/contract.md` documents `fonts.emoji`, the new flags and the new result keys (additive — `contract_version` stays 1.0); `references/scripts.md` updates the caption/graphics/overlay tables; `docs/design-decisions.md` pins the three calls behind this release; `docs/roadmap.md` marks 1.15.0 shipped and corrects the drawtext claim; the README gains two feature bullets and a pending-eval row.
- `demos/build.py` and `docs/demos.md` gain `captions_emoji` (colour PNGs against the monochrome fallback) and `lower_third_hindi` (`--text-render drawtext` against `--text-render ass`, the release's headline picture).
- `evals/agent_prompts_24.json` gains `em1`–`em4` and `sh1`–`sh2` with their fixtures, `evals/grade_runs_24.py` the honesty rule for the emoji prompts, and `evals/trigger/prompts.json` two more prompts (40: an emoji caption request that must trigger, an "emoji sticker pack as PNGs" near-miss that must not).
- `tests/fixtures/mcp_tools.json` regenerated: `caption`, `graphics` and `overlay` gain `emoji`, `emoji_assets`, `emoji_max` and `emoji_scale`; `graphics` also gains `text_render` and `write_ass`. Nothing was removed, renamed or made required.

### Pull requests

- feat: text people can see (emoji, complex-script shaping in graphics.py, ' and % kept, caption wrap without orphans, label rule) (#226)
- docs: demo gallery covers every tool (51 demos, inspection section, every-script test) (#227)
- docs: eval iteration 15 at 1.14.0 (delivery templates: 12/13 one encode, 13/13 platform pass) (#225)

## 1.14.0

_Automated release: version and notes generated from pull requests merged since 1.13.0._

### Added

- **One delivery table** (`scripts/_platforms.py`, internal — the public tool count is unchanged at 42). Every destination is described once: frame, fps, the compliance spec `check.py` reports (duration, aspects, minimum height, fps, codecs, size, LUFS, true peak, SDR-only), the fraction of the frame the app's own UI covers, caption defaults, the export preset and the check platform. `check.py`'s `SPECS` and `export.py`'s `PRESETS`/`PLATFORM_OF` are now built from it — each platform preset's frame and duration cap included — so the loudness `export.py --normalize` hits, the frame it writes, the cap it trims at and the spec `check.py` enforces are the same numbers by construction (two presets deliberately differ and say so in the code: `youtube4k` is YouTube at 2160p, and no `youtube*` preset trims at YouTube's 12-hour limit). The alias map (`youtube-shorts`/`yt-shorts` → `shorts`, `yt` → `youtube`, `instagram`/`ig` → `reels`, `twitter` → `x`, `fb` → `facebook`) is accepted by `check.py --platform`, `export.py --preset`, `caption.py`/`graphics.py`/`overlay.py --platform`, `look.py --safe` and `render.py --template` alike, and those tools now offer one platform vocabulary rather than three. Existing platform rows and preset command lines are byte-for-byte what they were.
- **Delivery templates**: `render.py --template tiktok INPUT [--cues cues.txt | --srt subs.srt] [--logo] [--title] [--brand] [--chapters] [--fit crop|pad|blur] [-o OUT]` fills a project shipped in `templates/` and renders it — frame and fit, captions sized and placed clear of the platform's UI, loudness, the platform export preset and that platform's `check.py` in one command. Templates ship for `tiktok`, `reels`, `shorts`, `youtube-shorts`, `youtube`, `x`, `linkedin`, `facebook` and `podcast` (audio: silence trim, −16 LUFS, chapters when given, the podcast check). `--list-templates` prints them with their frames, limits and safe zones; `--write-project FILE` writes the filled project for editing and renders nothing; an unknown name is refused (`kind: input`) with the list.
- **The social pack**: `render.py --template all INPUT` (or `--template tiktok,reels,x`) renders every named destination from the same edit into `<stem>_<platform>.mp4` next to the input (`.m4a` for an audio-only destination, and `--chapters` reaches it), runs each platform's own check, and writes `<stem>_pack.md` with one table row per destination (file, size, duration, check). Under `--dry-run` the pack prints every child's planned commands and its table reads `planned` with no size or duration, since nothing was encoded and nothing was verified. `report.py --pack <stem>_pack.md` renders that table as an HTML page.
- **Real presets per destination**: `export.py --preset tiktok|shorts|linkedin|facebook` are their own entries rather than aliases of `reels`/`youtube`, each with its platform's frame, duration limit and loudness spec. `--preset youtube-hdr` writes HEVC Main10 keeping the source's own HDR10/HLG tags and refuses an SDR source (`kind: input`, pointing at `--preset youtube`) instead of labelling SDR as HDR; `--preset youtube-av1` encodes AV1 with SVT-AV1 (libaom fallback) and refuses with `kind: missing_tool` on a build that has neither. `check.py --platform facebook` is new.
- **Text stays out of the app's UI**: `caption.py --platform NAME`, `graphics.py --platform NAME` and `overlay.py --platform NAME` (so a template's `--logo` clears TikTok's status bar instead of landing 24 px under it) take their margins from that destination's safe zone (TikTok covers the bottom 22 % with its description block and the right 14 % with the like column; Reels 20 %/12 %, Shorts 18 %/12 %; the feed destinations keep a 5 % title-safe border). An explicit `--margin` (new on `graphics.py`) or `--position` wins. `render.py` passes `--platform` only for projects filled from a template, so a hand-written project is unchanged. `look.py --safe NAME` shades those zones on the sheet or frame, so "is the caption readable" can be checked against the app and not just the file.
- `fit.py --fit blur`: reach an aspect with the whole picture centred on a blurred, darkened (`eq brightness=-0.15`) copy of itself — nothing cropped, no black bars. The darkening is SDR-only: an `eq` on PQ/HLG code values is not the same perceptual dim, so an HDR source keeps an undimmed (and un-tone-mapped) blurred background, with one `info` line saying so. Templates ask for it as `"frame": {"aspect": "9:16", "fit": "blur"}`, or `render.py --template tiktok clip.mp4 --fit blur`. `render.py` projects now accept `"frame": {"fit": ...}`.
- `graphics.py --template sticker|hook|meme`: a filled chip of `--text` that pops in at `--position` (the social sticker), the full-width opening card (`--title --duration 3`) with a thin progress bar along the top that empties as the card's time runs out, and the classic meme layout (`--top`/`--bottom`, upper-case white with a heavy black outline). All three work inside a `render.py` project's `graphics[]` — which now takes `text`, `top`, `bottom`, `duration`, `margin` and `platform` alongside the older keys — and honour `--platform`'s safe zone.
- `render.py` projects may carry `"template"` (the template they were filled from) and audio-only deliveries now carry their intermediates through the audio container instead of `.mp4`, which is what makes the podcast template render end to end from a `.wav`.

### Docs
- SKILL.md gains the delivery-template rows and the safe-zone gotcha, `references/scripts.md` a templates section with the safe-zone table, `docs/contract.md` the delivery-table shape, what is derived from it and the new arguments, `references/gotchas.md` a "Platform safe zones" section (the target of SKILL.md's safe-zone pointer), and the README a "Deliver to a platform" example. `demos/build.py` and `docs/demos.md` gain two demos: `fit_blur` and `template_tiktok`. `docs/roadmap.md` marks 1.14.0 done and renumbers the remaining themes.
- `tests/fixtures/mcp_tools.json` regenerated: `render` gains `template`, `list_templates`, `cues`, `srt`, `logo`, `title`, `brand`, `chapters`, `fit`, `output` and `write_project`; `caption`, `graphics` and `overlay` gain `platform` (and `graphics` also `margin`, `text`, `top`, `bottom`, `duration`); `look` gains `safe`; `report` gains `pack`. Nothing was removed, renamed or made required.
- feat: delivery templates (render.py --template, safe zones, platform presets, blurred fit, social pack, sticker/hook/meme) (#224)
- docs: eval iteration 14 at 1.13.0 (76 prompts, 17 languages, delivery baseline) + roadmap states + external review filed (#223)
- docs: before/after demo gallery (23 demos, demos/build.py, docs/demos.md) (#222)

## 1.13.0

_Automated release: version and notes generated from pull requests merged since 1.12.0._

### Added

- **`audio.py --voice` takes a strength**: `--voice light|medium|strong`, with a bare `--voice` meaning `medium` — byte for byte the chain it has always produced, so existing calls and MCP requests are unchanged. `light` is `highpass=f=80,acompressor=threshold=-18dB:ratio=2:attack=5:release=80:makeup=1` (rumble and level only, for a good room); `medium` is `highpass=f=80,deesser=i=0.4,afftdn=nf=-25:tn=1,acompressor=threshold=-18dB:ratio=3:attack=5:release=80:makeup=2`; `strong` is `medium` followed by `deesser=i=0.6,acompressor=threshold=-24dB:ratio=4:attack=5:release=120:makeup=3,alimiter=limit=0.891251:level=disabled`, for phone and laptop audio.
- **The ducking parameters are sayable**: `--duck-threshold DB` (default −26.02 dBFS, the 0.05 linear the bed has used since 1.4, so the default filter string is unchanged), `--duck-attack MS` (20) and `--duck-release MS` (400) next to the existing `--duck-amount`. `--json` gains an `audio` block reporting the voice level, the stereo width, the effects bed and the duck settings the run actually used.
- `audio.py --stereo-widen 0..1` widens the stereo image (`extrastereo=m=1+2*amount`), applied after the channel layout is settled. It needs a real stereo source and says so: widening scales the side signal (L−R), which is exactly zero once a mono track has been duplicated to two identical channels, so a 1-channel input is refused (`kind: input`) whether or not `--stereo` is given, and more than two channels are refused unless `--downmix` folds them to stereo first — in which case the widening runs on the fold-down. Nothing is downmixed implicitly.
- `audio.py --effects FILE` / `--effects-volume DB` mixes a third track (sound effects, atmos) into the bed. It is never ducked: effects are cut to the picture, so dipping them under speech would move them off their own frames.
- `loudness.py --json` now reports the loudness range on both sides (`measured.input_lra` for the input, `result.input_lra` for the written file) and echoes the requested `targets` (lufs, tp, lra); `--lra N` is documented in `references/scripts.md` and the README.
- `check.py --platform podcast` gains two informational rows: `chapters` (PASS when the container carries at least one marker, WARN `none` otherwise, with `metadata.py --chapters` as the fix) and `channels` (PASS for mono or stereo, WARN above — podcast players downmix 5.1 unpredictably). Neither can FAIL a delivery and neither appears for another platform.
- **`render.py` project keys**: `"audio": {"stems": {"dialogue": DB, "music": DB, "effects": DB}}` names one level per element of the mix, mapping to `--gain`, `--music-volume` and `--effects-volume` (an explicit flag next to a stem wins; a stems `effects` level with no `"audio": {"effects": "sfx.wav"}` file is refused), and `"chapters"` — a chapters file path or an inline list of `{"at": TIME, "title": STR}` — runs `metadata.py` on the delivered file as the last stage before `check`, so the markers are in the file that ships. The stage plans like every other one: `--dry-run`/`--plan` prints the `metadata.py` command and lists `chapters` in `stages`, so the plan the user approves is the run. `"audio": {"voice": "light"|"medium"|"strong"}` picks the voice strength; `true` still means `medium`. Both new objects are validated against the project schema, so a misspelled stem or chapter key is refused by name.
- **The audio guards say what is missing** instead of ignoring it: a duck parameter (`--duck-threshold`, `--duck-attack`, `--duck-release`, `--duck-amount`) without `--duck`, and `--duck` without `--music`, are refused (`kind: input`) the way a typed dynamics parameter without its switch already was. In a `render.py` project, an `audio.stems.music` level with no `"music"` file is refused like `stems.effects` without an `"effects"` file, and `chapters` entries (a missing `at` or `title`, a chapters file that does not exist) are validated before the first ffmpeg call rather than after the render has already delivered an unchaptered file.
- `tests/fixtures/mcp_tools.json` regenerated: `audio` gains `duck_threshold`, `duck_attack`, `duck_release`, `stereo_widen`, `effects` and `effects_volume` and `voice` becomes a `light|medium|strong` enum. A client still sending the 1.12 boolean `{"voice": true}` keeps working: `true` is the bare flag, which is `medium`; `docs/contract.md` and `audio.py --help` say so.

### Docs
- **Not shipped: a `loudness.py --dialogue` speech gate.** `loudnorm`'s EBU R128 integrated measurement already applies the −70 LUFS absolute and −10 LU relative gates, so gating the measurement on speech spans moved the result by at most 0.6 LU on every fixture (including one that is half digital silence) — inside `check.py`'s own ±1 LU tolerance — for the cost of a second decode pass. `references/gotchas.md#loudness-and-ambience` records it.
- `docs/roadmap.md` marks 1.13.0 done and records the decision **not** to add `audio.py --chapters`: `metadata.py episode.mp4 --chapters chapters.txt` already writes chapter markers with every stream copied, and a second spelling inside a tool that re-encodes the audio would be the worse one. `render.py`'s `chapters` key is the project-level answer instead.
- feat: the audio bed — voice levels, stereo widen, duck parameters, effects stem, loudness --dialogue, podcast rows, project chapters (#221)
- evals: 18 prompts in th hi he ru el vi id tr it, 8 delivery prompts, 9 trigger queries, grader rules (#220)
- docs: eval iteration 13 at 1.12.0 (50 prompts, nine languages) (#219)

## 1.12.0

_Automated release: version and notes generated from pull requests merged since 1.11.1._

### Added

- **Fonts by script.** `caption.py`, `graphics.py` and `overlay.py --text` detect the writing system of the text they are about to draw (Japanese, Chinese, Korean, Arabic, Hebrew, Devanagari, Thai, Cyrillic, Greek) and resolve a font file that actually covers it — `fc-list :lang=xx` on Linux/macOS, the known system fonts on Windows — printing one line: `font: /usr/share/fonts/.../wqy-zenhei.ttc (covers ko)`. A machine where fontconfig reports no font for the script **fails the job** (`kind: input`, with per-OS install hints) instead of writing a video full of empty boxes that ffmpeg reports as a success; a machine with no working fontconfig at all is `unknown`, not `missing`, and the job runs with the font as given behind one info line. An explicit `--font`, an explicit `--font-file`, or a font your brand file itself names is always kept (a brand file that never mentions a font is not a choice — the script still picks one); when fontconfig says the stated font does not cover the text, one info line says so. `caption.py --fonts-dir` is searched first and checked with `fc-scan`: a directory that does not cover the script gets one line and a font resolved by script anyway.
- `--lang XX` on `caption.py` (an alias of the existing `--language`, which keeps tagging the subtitle stream under `--mode mux` and setting `--transcribe`'s language) and on `graphics.py`, plus `"lang"` in brand.json: the hint that says whether Han-only text is Chinese, Japanese or Korean. Everything else is read from the characters.
- `doctor`'s `fonts` capability gains `scripts`: `available` / `missing` / `unknown` per writing system with the font file it would use, so "can this machine render Korean captions" is answered before the job. The plain-text `doctor` summarises it on one line and stays short.
- **Captions people can read.** Every cue is wrapped to the safe area by measured width — a per-character table for Latin (read off DejaVu Sans, so a line of capitals measures as wide as it draws), a full em per CJK/Thai character, 0.6 for Arabic/Hebrew, 0.7 for Devanagari, and nothing at all for a combining mark, which never gets separated from the character it belongs to (Thai tone marks and vowel signs, Devanagari matras, Arabic and Hebrew points). Lines break between characters for CJK/Thai and at spaces otherwise. `--max-lines N` (default 2) splits a cue that needs more lines into consecutive cues sharing its time; `--min-duration S` (default 1.0) holds a flashed cue longer, never past the next cue's start; `--offset TIME` shifts every cue for `--text`, `--srt` and `--ass` and takes the skill's timestamp grammar (seconds, `mm:ss`, `hh:mm:ss.ms`, SMPTE `hh:mm:ss:ff`, with a leading `-` for earlier). One `cues:` line reports what changed, and a file you passed in is never edited in place — the adjusted copy is written next to the output and burned instead. Under `--dry-run`/`--plan` the planned command names that same copy and the plan records where it comes from, while nothing is written until the real run. `--min-duration`/`--offset` also work with `--write-srt` alone; `--max-lines` needs the input video, whose frame size sets the line width.
- `--karaoke` uses real per-word timings when the transcript has them (a whisper `<stem>.json` / `<stem>.words.json` next to the SRT), falling back to the existing energy or even split.
- brand.json `styles.caption` (`{font, size, colour, box, position}`, either spelling of colour) — one caption look shared by `caption.py` and, for `font` and `colour`, `graphics.py`. The older top-level `caption` block still works and still carries the burn-in-only defaults.
- `render.py` projects pass `lang`, `offset`, `max_lines` and `min_duration` through to the captions stage, and `lang` to a graphics entry.

### Changed

- `doctor`'s plain `fonts:` line carries the default font's `detail` in brackets when the status is not `available` and the detail is short enough to keep the line to one screen width; longer detail stays `--json` only.
- `references/gotchas.md` on RTL: `caption.py` shapes and reorders Arabic and Hebrew by construction (everything it draws goes through libass); `drawtext` (`overlay.py --text`, `graphics.py`) does too on a build with `--enable-libfribidi`/`--enable-libharfbuzz`, and only an older build draws unjoined logical order.
- **The audio guards say what is missing** instead of ignoring it: a duck parameter (`--duck-threshold`, `--duck-attack`, `--duck-release`, `--duck-amount`) without `--duck`, and `--duck` without `--music`, are refused (`kind: input`) the way a typed dynamics parameter without its switch already was. In a `render.py` project, an `audio.stems.music` level with no `"music"` file is refused like `stems.effects` without an `"effects"` file, and `chapters` entries (a missing `at` or `title`, a chapters file that does not exist) are validated before the first ffmpeg call rather than after the render has already delivered an unchaptered file.
- `tests/fixtures/mcp_tools.json` regenerated: `caption` gains `language` (spelled `--lang` too), `offset`, `max_lines`, `min_duration`; `graphics` gains `lang`.

### Docs
- Correction to the 1.11.1 entry: iteration 11's agents did not read `references/gotchas.md` or `references/scripts.md` (0 of 36 and 2 of 36 actual reads; the earlier counts matched the file names inside SKILL.md's own text). What 1.11.1 changed in practice, measured in iteration 12: `doctor` before a job 23 of 36 runs → 0, `--json-brief` on a writing step 4 of 36 → 23. Tokens per run are flat (72.2k → 71.8k) because about 64k of every run is the harness's own context, not the skill.
- feat: fonts by script (ja zh ko ar he hi th ru el), doctor per-language fonts, captions that wrap and fit (#218)
- evals: 14 multilingual prompts (zh ko es pt fr de ar), 7 trigger queries, per-language grader rules (#217)
- docs: eval iteration 12 at 1.11.1 (36 prompts); correct iteration 11's transcript counts (#216)

## 1.11.1

_Automated release: version and notes generated from pull requests merged since 1.11.0._

### Changed
- SKILL.md tells the agent that the file is enough to do a job and that `references/scripts.md` / `references/gotchas.md` cost as much to read as SKILL.md itself, so they are opened only for a question the file leaves open; step 0 no longer suggests `doctor` before the first job of a session, only after a failure or when the user asks. Eval iteration 11 measured why: at 1.11.0 agents read `gotchas.md` in 31 of 36 runs (0 of 106 at 1.10.0), `scripts.md` in 36 of 36 (73 of 106) and ran `doctor` in 31 of 36 (41 of 106), so the mean run cost 72.2k tokens against 68.7k at 1.10.0 despite the smaller SKILL.md.
- fix: SKILL.md stops sending agents to the reference files and doctor on every job (#215)
- docs: eval iteration 11 at 1.11.0 (36 prompts, tokens per run measured) (#214)
- docs: the token diet shipped as 1.11.0 (feat PR → minor); roadmap themes move up one, 1.10.2 mentions renamed (#213)

## 1.11.0

_Automated release: version and notes generated from pull requests merged since 1.10.1._

### Changed

- **SKILL.md is two-tier** (token diet, 1.11.0): 362 lines / 37.8 KB → 198 lines / 29.1 KB with no rule removed. The long "Things that look right but are wrong" and "Gotchas" prose, and the audio-only recipe table, moved to the new `references/gotchas.md`; SKILL.md keeps one line per item with a `references/gotchas.md#anchor` pointer.
- **Workflow guidance that saves calls**: run `_contract.py doctor` only before the first job on a new machine or after a `kind: missing_tool` failure (not per job); no separate `probe.py` before every edit, because every writing tool's `--json` already carries the input and a probe of the output; use `render.py` with a project.json for jobs of three or more steps; verify with `look.py --tiles 3x2` (or `--at T`), keeping the full 4x3 sheet for jobs about layout across the whole clip.
- `python3 scripts/_contract.py doctor` without `--json` prints counts and what is missing instead of the full capability list (1681 → 522 bytes on a healthy machine). `doctor --json` is unchanged.

### Added

- `--json-brief` on every tool: the same success document as `--json`, trimmed to `status`, `output`, `dry_run`, `verified`, a compact `summary` (`duration_s`, `width`, `height`, `fps`, `vcodec`, `acodec`, `channels`, and `lufs` when the tool measured one), the tool's own keys and the count of commands instead of the command lines — 2372 → 784 bytes for a `cut.py` run. It implies `--json`; `--json`'s own output is unchanged; failures print the same failure document as today.
- `contract --json`: `supports_json_brief` per tool, mirroring the measured `supports_json`. The MCP `tools/list` schema gains the `json_brief` argument on every tool (an addition; the frozen 1.x snapshot was regenerated).
- feat: token diet — two-tier SKILL.md, --json-brief on every tool, call-saving workflow guidance, short doctor summary (#212)

## 1.10.1

_Automated release: version and notes generated from pull requests merged since 1.10.0._

### Fixed

- `render.py` now refuses an unrecognised key in a project — top level or in any stage/clip object — naming the object, the key and the nearest valid key, instead of silently ignoring it (a clip `start`/`end` typo rendered the clip untrimmed; a stage typo dropped the stage, both reported as success).
- `write_plan()` and the at-exit plan hook use the `Context` `emit()`/`die()` were given: `emit(ctx=…)` no longer writes an empty plan, and `die(ctx=…)` no longer leaves a plan behind for a failed run.
- The nine tools that declared `--crf` without a help string now show the `(deprecated: use --quality)` mark in `--help` (and in their MCP `crf` description).
- The `--crf` deprecation warning fires for the abbreviations argparse accepts (`--cr`, `--c`) as well, and `batch.py` no longer swallows a recipe step's warning; `export.py` stays exempt.
- A non-numeric time says `'zz': not a time` instead of leaking the interpreter's `could not convert string to float`.
- docs/contract.md: `tools/list` under `FFMPEG_SKILL_MCP_LEAN` is stable in tool and argument names and `required` lists — what the frozen snapshot pins — not byte-identical (descriptions may change).
- SKILL.md: the time-grammar sentence is scoped to the timestamp flags (`--start`/`--end`/`--at`/`--from`/`--duration`/`--offset` and cue/chapter files); `doctor`'s tool list is `doctor --json`'s `tools`.
- references/scripts.md notes the `--crf` deprecation and `FFMPEG_SKILL_NO_OVERWRITE`; README marks `proxy.py --crf` as the deprecated alias.
- fix: render.py refuses unknown project keys, ctx= reaches write_plan and the exit hook, --crf mark on every tool with --quality, time refusals say not a time (#211)
- docs: eval iteration 10 at 1.10.0, README catches up with 1.8-1.10, PR checklist names the README (#210)

## 1.10.0

_Automated release: version and notes generated from pull requests merged since 1.9.1._

### Deprecated

Announced per docs/contract.md's three-step policy (also in `contract --json`'s new top-level
`deprecated` list and in docs/contract.md's "What 2.0 changes"); everything below keeps working
unchanged in 1.x and is removed in 2.0.0:

- The per-tool v1 success keys next to `result_v2` (`output`, `probe`, `commands`, `verified`,
  `verification` and each tool's own top-level keys) — use `result_v2` (`FFMPEG_SKILL_RESULT_V2=1`).
- `--crf` as an alias of `--quality` on every re-encoding tool that takes `--quality` (`export.py`
  keeps `--crf`: its preset chooses the encoder) — use `--quality N`; `--crf` now
  prints a one-line stderr warning when it is passed explicitly and is marked in `--help`.
- `json` and `progress` in the MCP `inputSchema` — the transport sets them itself;
  `FFMPEG_SKILL_MCP_LEAN=1` drops them from `tools/list` today (opt-in, default unchanged).
- `probe`'s `hdr` meaning "BT.2020 primaries or a PQ/HLG transfer" — use `hdr_signal`; 2.0 renames.
- Overwriting an existing output with only a warning — pass `--overwrite`, or set
  `FFMPEG_SKILL_NO_OVERWRITE=1` (the recommended agent setting) for the 2.0 behaviour today.

### Other

- `run()`, `emit()`, `die()` and `info()` accept an optional `ctx=` Context (issue #189 B); `STATE`
  stays the default instance, so no tool changes behaviour. 2.0 makes the argument required.
- feat: deprecated list in the contract, ctx= on run/emit/die/info, FFMPEG_SKILL_MCP_LEAN, NO_OVERWRITE as the agent setting, eval-9 follow-ups (#209)
- docs: eval iteration 9 at 1.9.0 (108 runs, independent grader, trigger set) (#208)

## 1.9.1

_Automated release: version and notes generated from pull requests merged since 1.9.0._

- fix: @fps in caption cue files, one @ only, time_arg() in metadata/multicam/speedramp, render normalize default documented (#207)

## 1.9.0

_Automated release: version and notes generated from pull requests merged since 1.8.1._

- One time grammar (issue #189 B, docs/design-decisions.md "Time grammar", roadmap 1.9.0): `broll.py`, `cut.py` and `freeze.py` now parse their times through `time_arg()` like every other tool, so a bad or fps-less value is `kind: input` naming the flag; `hh:mm:ss:ff@fps` (e.g. `00:01:02:15@29.97`) names a timecode's rate explicitly and is accepted by every time-taking flag and cue file. `references/scripts.md` documents the grammar once.
- Eval 8 follow-ups. `render.py` turns `--normalize` on by default for a platform export preset when the project has no `loudness` stage (`"normalize": false` opts out); SKILL.md shows the Japanese shape of the report next to the English one, lists a `join.py` that scaled or padded a clip under the Look rule, and says when `--codec` / `--quality` are the right call.
- `probe` gains `hdr_signal` (true only for a PQ / HLG transfer or Dolby Vision) next to `hdr`, which keeps counting BT.2020 primaries on an SDR transfer until 2.0 renames it (issue #189 A1, pre-shipped as a parallel key).
- feat: one time grammar (@fps, time_arg in broll/cut/freeze), probe hdr_signal, eval-8 follow-ups (#206)

## 1.8.1

_Automated release: version and notes generated from pull requests merged since 1.8.0._

- Seventh review (the 1.8.0 encoder flags and `--normalize`). `export.py --normalize` wrote its temporary file under `loudness.py`'s own default output name and destroyed a pre-existing `<output>_loudnorm.<ext>` (P0; now a private per-process name, no forced overwrite, and the normalising encode is in `commands`); `--normalize` on a preset without a loudness spec is `kind: input` and under `--dry-run` says what it would do; `--codec prores` without `-o` failed inside ffmpeg (refused with the `.mov` hint); `waveform.py` ignored `--codec`; `cut.py --codec` on the lossless path kept the source codec (switches to `--accurate`, said so); `export.py` no longer advertises `--codec` in the contract; duplicated `encoder:libx265` optional capabilities merged; `x264_args(keep_bt709=False)` honoured under `--codec`; HDR HEVC `--quality 50/51` no longer overflows CRF; the `--crf` range message names the av1 bound; `check.py` tags `true peak` as a judgement row.
- Eval 8 follow-ups. SKILL.md says how to run doctor (`python3 scripts/_contract.py doctor --json`; two runs looked for a doctor.py); `render.py --init` writes `"normalize": true` on the export stage; the ProRes rule says `-o NAME.mov` explicitly.
- fix: seventh review (--normalize temp name, --codec edges, contract) and eval-8 follow-ups (#204)
- docs: evals iteration 8 at 1.8.0 (108 runs, independent grader, trigger set) (#205)

## 1.8.0

_Automated release: version and notes generated from pull requests merged since 1.7.2._

- `--codec h264|hevc|av1|prores` and `--quality N` on every tool that re-encodes (issue #189 B, pre-shipped from the 2.0 decision in docs/design-decisions.md). One resolver, `_common.encoder_args()`: hevc keeps HDR sources Main10 with their tags and writes 8-bit BT.709 for SDR; av1 uses SVT-AV1 (libaom fallback), 10-bit for HDR; prores is 422 HQ and needs a `.mov`/`.mkv` output; h264 refuses HDR (`kind: input`, the hint names `color.py --to-sdr`). `--quality` is the CRF scale and overrides `--crf`; without `--codec` nothing changes (x264 for SDR, x265 for HDR). `export.py` keeps its presets and refuses `--codec`. The contract lists the encoder each `--codec` value needs under the tool's optional capabilities.
- feat: --codec h264|hevc|av1|prores and --quality on every re-encoding tool, resolved in encoder_args() (#203)
- docs: roadmap from 1.7.1 to 1.20.0 and what 2.0 removes (#201)

## 1.7.2

_Automated release: version and notes generated from pull requests merged since 1.7.1._

- `check.py` without `--platform` assumes youtube and reports the judgement rows (duration, aspect, fps, resolution, loudness, true peak) as WARN with a `notes` line, not FAIL: a run that only wanted the format rows no longer fails on levels it was not asked about (eval 7). A named platform is unchanged.
- `render.py`: `"export": {"preset": ..., "normalize": true}` forwards `--normalize`, so a project renders a platform-compliant file in one export.
- fix: check.py judgement rows are WARN without a named platform; render.py export.normalize (#202)

## 1.7.1

_Automated release: version and notes generated from pull requests merged since 1.7.0._

- Eval iteration 7 follow-ups. `export.py --normalize` runs `loudness.py` on the written file when a platform preset's loudness spec is missed (audio re-encoded, video copied), so a platform export is one call instead of export, loudness, export again. `render.py` fills `frame.width/height` from the export preset when the project gives only an aspect of the same shape, so captions and overlays are burned at the delivery size instead of the source's short side (406x720 before a 1080x1920 reels export). SKILL.md: the report language is the language the request is written in, not a language it talks about or the language of an error (six English refusals came back in Spanish or Portuguese); the five report labels hold for the shortest failure too.
- fix: eval-7 follow-ups -- export --normalize, render frame from the export preset, report language and labels on failures (#200)
- docs: evals iteration 7 at 1.7.0 (108 runs, independent grader, trigger set) (#199)

## 1.7.0

_Automated release: version and notes generated from pull requests merged since 1.6.0._

- Sixth review (plan and verified edges). `loudness.py` said `verified: true` after missing its target by several LU (the step's `ok` now reflects the target); `--plan` on `probe`/`scenes`/`sync`/`silence`/`cropdetect`/`loudness --measure-only` wrote nothing (a plan is now written at exit when the tool never reached `emit()`); `verify.py --plan` ran the whole chain for real (refused); a plan bound only the `-i` files, so an SRT, LUT, recipe or still could change underneath it (argv files and filter-read files are fingerprinted too); `render.py plan.json` failed hard on a platform check the direct command reports as `verified: false` (aligned); `render.py --plan` produced an unrunnable plan (refused, the project is the plan); a vanished plan `cwd`, a non-object JSON and a string `argv` are `kind: input` instead of a silent relocation or a traceback; the `plan` key is in every tool's output schema.
- Every writing tool's `--json` document now says what it verified itself: `verification` (probe; `loudness` for `loudness.py` and `export.py`'s platform presets; `check` for `render.py`) and `verified`, true only when the artifact was written, probed and every self-check met its target (issue #189 C, "verify as part of the contract"). `export.py` whose file misses the platform's loudness spec stays `completed` with `verified: false`.
- feat: every writing tool reports what it verified (verified, verification); sixth-review fixes to the plan edges (#197)
- docs: record the 2.0 design decisions (time grammar, encoder abstraction, Context) (#198)

## 1.6.0

_Automated release: version and notes generated from pull requests merged since 1.5.2._

- `--plan FILE` on every tool: the dry run written as a plan (tool, argv, fingerprinted inputs, commands, expected output, verify steps) that `render.py FILE` executes later, refusing if an input changed since the plan was made and running the verify steps (probe, `check` for a platform) afterwards. "Plan → user confirms → execute" is one round trip (issue #189 C).
- feat: --plan FILE writes the dry run as a plan that render.py executes (#196)

## 1.5.2

_Automated release: version and notes generated from pull requests merged since 1.5.1._

- Eval iteration 6 follow-ups. `overlay.py --fade` without `--end` no longer fades the overlay out again at the end of the clip (fade-in only; the fade-out belongs to `--end`). `export.py`'s platform presets (youtube / youtube4k / reels / x) measure the written file and report `loudness` with the platform's target plus a `notes` line naming the `loudness.py` call when it is outside the spec, so an agent plans one pass instead of two. `cut.py` reports `lossless_alternative` (the nearest keyframe `--start`) when the snap forced a re-encode. SKILL.md: a one-command job still gets its `Done:`/`Steps:` lines in the user's language.
- fix: eval-6 follow-ups -- fade-in-only --fade, export measures platform loudness, cut names the lossless alternative, report language on short jobs (#195)

## 1.5.1

_Automated release: version and notes generated from pull requests merged since 1.5.0._

- Fifth review. `render.py` refused nothing when `output` named one of its own clip sources and overwrote the source (now `kind: input`); `fit.py --method trim` stream-copied a subtitle track through the `-ss` cut, so the file came out at twice the requested length with cues from the wrong part (dropped and reported like `pad --start`); `caption.py --transcribe` ran the speech engine and wrote the `.srt` under `--dry-run`, and put that sidecar next to the *input*, silently replacing a hand-written one (now planned only, written next to the output, with a warning before replacing); `color.py --correct --dry-run` ran two real signalstats passes; `multicam.py --audio N` out of range was a traceback; `check.py`'s fix for a broadcast codec failure named a preset that does not exist (`prores` now); `sequence.py` had `import re` above its shebang, so its docstring never reached `--help` or the contract; `batch.py --watch` could not be stopped with Ctrl-C without an "interrupted, nothing written" exit; `render.py --dry-run` said "copied"; `join.py`'s audio path probed its output as an input; `references/scripts.md` described karaoke timing as even when the default follows speech energy (`--karaoke-timing`).
- fix: fifth review -- render self-overwrite, fit trim subtitles, caption transcribe under dry-run, and nine smaller items (#194)

## 1.5.0

_Automated release: version and notes generated from pull requests merged since 1.4.15._

- `FFMPEG_SKILL_RESULT_V2=1` adds a `result_v2` key to every writing tool's `--json` success document: the uniform shape planned for 2.0 (`output`, `probe`, `commands`, `metrics`, `notes`, `dropped`, `details`), built in `emit()` from the keys tools already report (#189). Nothing moves without it.
(nothing yet)
- feat: opt-in result_v2 key previews the 2.0 success-document shape (#193)
- docs: record eval iteration 6 (1.4.15) (#192)

## 1.4.15

_Automated release: version and notes generated from pull requests merged since 1.4.14._

- Policies settled after the boundary sweep. An ffmpeg failure now always exits 1 (ffmpeg's own code, which varied by build and stage, is `ffmpeg_returncode` in the JSON). `audio.py`, `loudness.py` and `proxy.py` keep a subtitle/data track the container can hold, as `fit`/`color`/`overlay` do; `join.py`, `broll.py` and `speedramp.py`, whose timeline moves, report `dropped_non_av_streams: true` when the source had one. The rule is written down in `docs/design-decisions.md`.
- fix: settle the ffmpeg exit-code and subtitle-track policies (#191)

## 1.4.14

_Automated release: version and notes generated from pull requests merged since 1.4.13._

- Boundary sweep (561 runs, 42 tools × 23 inputs). Two runs writing the same output at once both reported `completed` while one of them described the other's file: `run()` now holds a lock file (`.<name>.ffskill-lock`, pid inside) next to the output and the second run is refused as `kind: input`; a lock whose pid is dead or older than an hour is taken over.
- Odd source dimensions (641x359 screen captures, 4:4:4 masters) failed 15 tools with "width not divisible by 2": `run()` retries the encode with an even-dimension scale in front of the filter chain; a `-filter_complex` graph that cannot take it is refused as `kind: input` with the fix named.
- `cut.py`'s re-encode path and `pad.py --start` stream-copied a subtitle track whose cues then fired early (cut's container grew to 2 s for a 1 s cut): both drop it and report `dropped_non_av_streams`, as `fit`/`freeze` already did. `cut.py` counts a keyframe snap of exactly the tolerance as outside it.
- `render.py --dry-run` planned ten commands for a clip whose source does not exist; the source is checked first. `render.py` and `report.py` answered an unwritable output directory with a traceback; an unwritable directory is now refused as `kind: input` by every writing tool before ffmpeg runs. `verify.py --json` printed two JSON documents for a non-media input.
- `color.py --correct` / `--lut` on an HDR source tagged PQ/HLG pixels as BT.709 without a tone map: refused as `kind: input` naming `--to-sdr` (`--force` grades the raw values anyway). `redact.py --mode blur` failed on regions under 40 px with the default radius (clamped, chroma planes get their own). `loudness.py --measure-only --json` prints the contract's document shape.
- Sweep P3s: `export.py`'s HDR warning is in the JSON (`notes`); `graphics.py` refuses a frame under 64 px instead of building a 0-height bar; `insert.py` refuses a video where it wants a still; `look.py` builds a sheet from a one-frame clip instead of printing "wrote" and then failing; `batch.py --dry-run` leaves no directories behind and `render.py` removes its auto-named work directory on every exit path.
- fix: boundary sweep -- output lock, even-dimension retry, subtitle drops in cut/pad, unwritable dirs, dry-run source check, verify single JSON, redact radius, HDR refusal in color, and the P3s (#190)

## 1.4.13

_Automated release: version and notes generated from pull requests merged since 1.4.12._

- Fourth review, P3: `render.py` no longer re-encodes a clip whose `speed` is 1.0; a brand's `caption.animate` default is ignored over `--mode mux` instead of making it fail; `shell_quote` quotes newlines so the `commands` log stays copy-pasteable; `reverse.py` warns that a clip over 60 s is buffered whole in memory; `analyze_levels` scales 16-bit sources correctly (10 / 12 / 16-bit tiers); `sync.py`/`multicam.py --analyze-seconds` is capped at 900 s; the shared `--timeout`/`--overwrite` help is shorter, which trims every tool's MCP `inputSchema` (118 KB → 112 KB for `tools/list`); SKILL.md warns against burning captions at an intermediate size that `export.py` then upscales.
- fix: fourth-review P3 batch -- render speed 1.0, brand animation over mux, newline-safe command log, reverse warning, 16-bit levels, analyze-seconds ceiling, shorter common help (#188)

## 1.4.12

_Automated release: version and notes generated from pull requests merged since 1.4.11._

- Fifth audit (100 items; 33 confirmed, 5 recorded decisions, 62 not reproduced). Fixed: `bit_depth` read `yuv410p` as 10-bit (the depth is the number that ends the pixel-format name); `audio.py --mono` halved an already-mono track (-6 dB) and now leaves 1-channel input alone and downmixes >2 channels through swresample; `sync.py --replace-audio` cut the reference to the length of a shorter or head-trimmed second file (`-t <reference>` + `apad` instead of `-shortest`); 25+ tools raised TypeError formatting a missing duration after a successful encode (`fmt_secs()`); energy karaoke gave the last word a negative `\kf` on a cue shorter than 5 cs per word; the karaoke energy decode ran outside `--timeout`; `render.py`'s final copy bypassed the output-path, overwrite and temp-staging guards (`place_output()`); the video `join.py` forced stereo and dropped the centre/LFE of 5.1 clips (the audio-only join already kept the widest layout); `multicam.py -shortest` could end before the cut list; ffprobe output that is not JSON is a `kind: ffmpeg` document, not a traceback; a git/vendor `ffprobe version N-...` string is mapped from the libavutil major (59 -> 7) instead of reading as 0.0, which on 7.1 skipped the BT.709 tagging workaround.
- `freeze.py --mode insert` drops a stream-copied subtitle track (its cues after the freeze fired early) and reports `dropped_non_av_streams`, as `fit.py --method speed` does; `sequence.py` sorts globbed frames naturally (`img2` before `img10`); `cut.py --segments` refuses a negative start; `speedramp.py --segment` accepts `mm:ss`; one `MEDIA_EXT` list (adds `.mxf`, `.m2ts`, `.3gp`, `.wmv`, `.aif`, `.caf`, `.wma`, `.webp`, so `verify` probes them); a colour alpha above 1 (`red@2`) is refused before ffmpeg; `--pad-fill blur` clamps the radius to what boxblur accepts on a tiny frame.
- Not changed, recorded decisions: BT.2020-primaries SDR takes the HDR path until 2.0 (docs/design-decisions.md); `join.py`/`broll.py` keep the HDR path for mixed inputs; `escape_drawtext` drops `'` and `%`; `--overwrite` warns until 2.0.
- fix: fifth audit -- bit depth, mono, replace-audio length, None durations, karaoke, render copy guards, 5.1 joins, multicam length, version fallback, freeze subtitles, natural frame order (#187)

## 1.4.11

_Automated release: version and notes generated from pull requests merged since 1.4.10._

- An output that names a directory, or whose directory does not exist, is refused as `kind: input` before ffmpeg runs (it was `OUTPUT_INVALID` after the run, or the muxer's ENOENT as `kind: ffmpeg`).
- `batch.py` with a relative folder no longer doubles it in the default output directory (`bdir/bdir/out`).
- fix: output-path mistakes are kind input before ffmpeg runs; batch default outdir no longer doubles a relative folder (#185)

## 1.4.10

_Automated release: version and notes generated from pull requests merged since 1.4.9._

- `loudness.py` holds its `--tp` ceiling in the file it writes, not just in loudnorm's float output: the written file is measured and, when a lossy encoder overshot (ffmpeg's AAC at 192k turned one transient of a 12-minute film from -2.4 to +3.7 dBFS, so `--tp -1` delivered +1.2 dBTP and `check.py`'s fix hint looped back), it re-encodes at 256k then 320k when `--audio-bitrate` was not pinned, then with the ceiling lowered by the overshoot. `result` carries `tp_ceiling_used`, `audio_bitrate_used`, `encodes` and a `note` when the loudness moved more than 1 LU.
- SIGINT/SIGTERM stop the running ffmpeg (or sibling script), remove its partial output and exit with a failure document (`kind: interrupted`, exit 130/143). Before, SIGTERM killed only the Python parent and ffmpeg carried on as an orphan finishing a file nobody verified; SIGINT was a traceback with the partial left on disk.
- A path with an apostrophe (`Ryo's Mac/cues.srt`, `lu't.cube`) reaches `subtitles=`, `ass=`, `lut3d=` and `fontsdir=` intact: `escape_filter_path` now writes the three backslashes the two-level filter parser needs for `'` (one was consumed as a quote, so ffmpeg opened `Ryos Mac/cues.srt`).
- fix: loudness holds --tp in the written file; SIGINT/SIGTERM stop ffmpeg cleanly; apostrophes in filter paths (#184)

## 1.4.9

_Automated release: version and notes generated from pull requests merged since 1.4.8._

- README gains a "Gotchas and best practices" section for human readers: VFR, keyframe snapping, HDR, loudness targets, caption order, 9:16 crops, fonts, silence threshold, sync confidence, plans; every flag named is checked against the scripts' `--help`.
- `--dry-run` writes no side files either: `silence.py --edl`, `scenes.py --edl` and the `.ass` that `caption.py --animate/--karaoke` generates were written while stderr said "would write". The contract's note for these tools was right; the code was not.
- SMPTE `hh:mm:ss:ff` times resolve with the input's fps in every tool that takes a time (`overlay`, `graphics`, `look`, `insert`, `background`, `fit`, `loop`), and a bad time is a `kind: input` failure document naming the flag instead of a traceback (`time_arg()` in `_common.py`; `cut`/`freeze` already did this).
- `pad.py --start/--end` accept the shared time grammar (`1:30`) like every other tool; junk is a `kind: input` refusal, not an argparse exit 2 without JSON.
- `cut.py --segments` refuses an output that is the same file as its input. The run() guard compares each ffmpeg command's `-i` with its output, and the final concat's only `-i` is the temp list file, so `-o in.mp4` replaced the source with the join (fourth review, P0); the single-segment path already refused.
- The dry-run exception list in SKILL.md and `docs/contract.md` names `silence`, `loudness` and `stabilize` again; the pinning test now checks the sentence that states the exception in all three docs, not "the name appears somewhere in the file", which is how the list drifted twice.
- Release resolver: a PR labelled `dependencies` is never releasable, even when Dependabot also labelled it `major` (its bump of actions/checkout 4→7 was the action's major, not this package's, and blocked the 1.4.9 release).
- ci: a dependencies PR never resolves a release, even when Dependabot labelled it major (#186)
- fix: fourth audit -- dry-run side files, SMPTE in every tool, pad time grammar, cut --segments input guard (#183)
- docs: README gotchas and best practices for human readers (#182)
- build(deps): bump softprops/action-gh-release from 2 to 3 (#169)
- build(deps): bump actions/checkout from 4 to 7 (#168)

## 1.4.8

_Automated release: version and notes generated from pull requests merged since 1.4.7._

- Multi-segment `cut.py` writes its concat list with forward slashes, so a Windows temp path (`C:\Users\...`) is not read as escape sequences by the concat demuxer; `sequence.py` shares the helper.
- SMPTE `hh:mm:ss:ff` parsing counts frames per timecode-second like `fmt_smpte_time()` does, so the two agree at 29.97/59.94 over long files. `cut.py` passes the input's fps (so SMPTE works there) and refuses a bad time as `kind: input`; `freeze.py --at` accepts the shared time grammar.
- `caption.py --transcribe`: faster-whisper runs under `--timeout` like the CLI engines; an old whisper.cpp binary named `main` is used when it lives in a whisper directory.
- `bin/install.js` moves the old install aside and back on a failed swap, so an upgrade never leaves the target empty; the npm package and installer ship `docs/contract.md`.
- `join.py` goes 10-bit HEVC when any input is HDR (not only the first); `broll.py` keeps a 10-bit cutaway over an HDR main clip; `grid.py` notes that an HDR input is composited into an 8-bit SDR grid.
- `look.py -o` names the file for a single `--at` when it carries an image extension; `audio.py` refuses `--mono` with `--stereo` and an out-of-range `--denoise-strength`; `render.py` refuses a negative clip speed; `batch.py` also picks up `.ogg`/`.opus`/`.ts`/`.gif`/`.aac`/`.aiff`; `report.py` shows a 0 s duration as 0 s; `ffmpeg_version()` has a probe timeout.
- Windows: `default_font_file()` looks for the requested family in `C:\Windows\Fonts` (and common CJK system fonts for a CJK request) before falling back to Arial.
- fix: third audit's confirmed items — Windows concat lists, SMPTE round trip, ASR timeout, installer swap, HDR joins, argument checks, shipped docs (#181)

## 1.4.7

_Automated release: version and notes generated from pull requests merged since 1.4.6._

- `--dry-run` plans rest on real measurements: `silence.py`, `loudness.py`, `check.py` and `stabilize.py` run their measurement passes (silencedetect, loudnorm pass 1, vidstabdetect) under `--dry-run` and skip only the write. Before, a dry run reported 0 silences, a made-up -20 LUFS, an unmeasured loudness row and no stabilisation pass. The contract lists them as `analysis_only`.
- `render.py`'s check stage and `report.py`'s look/loudness/check children receive the shared flags (`--timeout`, `--overwrite`, `--fast`, `--dry-run`); `render.py`'s failure document carries the output probe.
- `cropdetect.py` skips a sampled window ffmpeg cannot decode and measures the rest; only when every window fails is it `kind: ffmpeg`.
- `caption.py --text`/`--srt` and `batch.py`'s `recipe.project` read through the guarded reader: a missing, directory or non-UTF-8 file is a `kind: input` refusal naming the flag.
- fix: dry-run plans rest on real measurements; shared flags reach every child; guarded cue reads; cropdetect skips an undecodable window (#179)

## 1.4.6

_Automated release: version and notes generated from pull requests merged since 1.4.5._

- `docs/design-decisions.md` lists behaviours that look like bugs but are decisions (timeout 0, dry-run measurements, BT.2020 handling, overwrite policy, `speed: 0`, packaging), each with its rationale and pinning test; `AGENTS.md`, CONTRIBUTING and the bug template point reviewers to it first.
- Docs: README no longer claims media ffmpeg calls have no timeout; tool counts read 42 everywhere (the count test now catches the "all N by" / "same N names" phrasings); `docs/contract.md` lists every dry-run exception; the error-kind list is identical in SKILL.md, README and the contract; SKILL.md states the dry-run exceptions once and moves the Windows drawtext story to `references/ci-platform-pitfalls.md`; CODE_OF_CONDUCT.md added.
- The npm package ships `references/scripts.md`, `devices.md` and `ci-platform-pitfalls.md` only; the maintainer diary `process-pitfalls.md` stays in the repository. Internal: the `Context` dict-style shims are gone, every call site uses attributes.
- Every sibling-script run (`render.py`/`batch.py`/`report.py` stages and the MCP server's dispatch) has an outer wall-clock ceiling of 4x the per-ffmpeg `--timeout` plus 60 s, so a child hung for a reason other than ffmpeg is killed and reported as `kind: timeout`. The MCP caller's `timeout` argument sets both.
- `scenes.py` and `sync.py` share one PCM decode and RMS-envelope implementation (`decode_pcm_mono`/`rms_envelope` in `_common.py`); results are unchanged.
- fix: outer wall-clock ceiling on every sibling-script run; scenes and sync share one PCM decode and envelope (#178)
- docs: add design-decisions record and AGENTS.md (#180)
- chore: attribute-only Context; ship only the agent-facing references in the npm package (#177)
- docs: remove the contradictions the 1.4.2 review found; count test catches more phrasings; code of conduct (#176)

## 1.4.5

_Automated release: version and notes generated from pull requests merged since 1.4.4._

- `--preset` is an argparse choice of the x264 presets in every encoding tool (the contract and MCP schema carry the enum) and `--crf` is range-checked (0-51) before ffmpeg runs; a typo is a `kind: input` refusal, not an encoder error.
- `silence.py` says why nothing was found: with zero silences the result carries a `hint` with the track's measured mean/peak level and a threshold to try. `cut.py` names the nearest keyframes (`nearest_keyframes`) when a lossless cut had to re-encode, so the caller can move the cut instead. Failure JSON may carry `error.hint`.
- `broll.py --pad-color` is validated like every other colour flag (it was spliced into the filter graph unchecked; a value containing `,` could append a filter).
- The MCP server attaches the tool's own failure document as `structuredContent` on a failed call, so a caller reads `error.kind`/`code` instead of parsing prose.
- `render.py` re-raises a stage's own failure (kind, exit code, hint, `stage`) instead of reporting every child failure as `kind: input`; `report.py` shows "check could not run" instead of crashing when `check.py` fails to run; `--commands`/`--notes`/`--chapters` files that are missing or not UTF-8 are a `kind: input` refusal, not a traceback.
- SKILL.md: a failed or refused report keeps the five labels (`Look: not needed (nothing written)`), quotes `error.hint` in `Notes:`, and several open questions are asked as one bundled proposal instead of one per turn.
- fix: validate --preset/--crf before ffmpeg; silence.py and cut.py say what to change next; failure JSON may carry a hint (#175)

## 1.4.4

_Automated release: version and notes generated from pull requests merged since 1.4.3._

- `check.py`, `render.py` (check stage), `batch.py` and `verify.py` report a failed result as `status: failed` with the new `kind: verification` (`VERIFICATION_FAILED`, exit 1) and keep their detail fields (`checks`, `check`, `results`, `files`); before, they printed `status: completed` next to a non-zero exit code.
- `scenes.py`, `cropdetect.py`, `sync.py`, `caption.py --transcribe` and the colour-level probe run their ffmpeg measurements under `--timeout` and report a decode failure as `kind: ffmpeg` instead of an empty result or a traceback; the transcribe temp directory is removed afterwards.
- `render.py` and `batch.py` forward `--timeout` and `--overwrite` to every stage, not only `--fast`/`--dry-run`.
- fix: failed check/render/batch/verify report status failed; analysis runs get --timeout; render/batch forward the shared flags (#174)

## 1.4.3

_Automated release: version and notes generated from pull requests merged since 1.4.2._

- A failed ffmpeg run no longer costs the caller an output file that existed before the run. Such a file is now written through a hidden sibling temp file and replaced only on success; on failure the original is untouched and the temp removed. Previously the partial-output cleanup deleted it (any FFmpeg), and on FFmpeg 5.x ffmpeg itself truncated it to 0 bytes before a filter error, with or without `--overwrite`.
- `--timeout` is enforced under `--progress`: the deadline is checked on a clock, so a deadlocked ffmpeg that prints no progress lines is killed and reported as `kind: timeout` instead of being waited on forever.
- fix: a failed run never costs the caller an existing output; --timeout is enforced under --progress (#173)
- ci(release): bump on the tip of main so a merge during the run cannot reject the push (#172)

## 1.4.2

_Automated release: version and notes generated from pull requests merged since 1.4.1._

- `color.py --correct` no longer desaturates bt709-tagged sources: the RGB stages are wrapped in explicit, matching YUV<->RGB conversions instead of libavfilter's auto-inserted pair, which used bt709 one way and bt601 the other (#159).
- docs(pitfalls): a literal skip-ci marker in a PR body silences the squash merge (#171)
- fix(color): --correct no longer desaturates bt709-tagged sources (#167)

## 1.4.1

_Automated release: version and notes generated from pull requests merged since 1.4.0._

- Every tool takes `--timeout SECONDS` (default 1800, `FFMPEG_SKILL_TIMEOUT`): a single ffmpeg run past the limit is killed, its partial output removed, and the failure reported as `kind: timeout` (exit 124) instead of hanging the caller.
- Every tool takes `--overwrite`. An output path that already exists (and was not written by this run) now prints a warning; `FFMPEG_SKILL_NO_OVERWRITE=1` makes it a refusal today, and 2.0 will refuse by default.
- `audio.py --music` (with or without `--duck`/`--music-loop`) no longer shortens the video: the mixed track is padded/trimmed to the source duration and a video-keeping output never uses `-shortest` (#164).
- fix(audio): a music bed never shortens the video; pad the mix to the source duration (#165)
- ci(release): push the bump commit with RELEASE_PUSH_TOKEN so the main ruleset lets it through (#170)
- fix(release): fold hand-written Unreleased notes into the bump instead of asserting the placeholder (#166)
- fix: --timeout kills a hung ffmpeg and reports it; --overwrite guards existing outputs (#163)
- evals: iteration 5 against 1.4.0 (24-set, exec set, trigger set) and README row (#162)
- docs: badges for CodeQL, downloads, stars, last commit and the tested FFmpeg/Python versions (#160)

## 1.4.0

_Automated release: version and notes generated from pull requests merged since 1.3.1._

- Add broll.py: cut away to a B-roll clip for a window and come back, A's timeline untouched (#158)

## 1.3.1

_Automated release: version and notes generated from pull requests merged since 1.3.0._

- fix: quote SKILL.md's description so the frontmatter is valid strict YAML (#161)

## 1.3.0

_Automated release: version and notes generated from pull requests merged since 1.2.0._

- Add metadata.py: container chapter markers and title/artist/comment tags, streams copied (#157)

## 1.2.0

_Automated release: version and notes generated from pull requests merged since 1.1.1._

- Add --pad-fill blur to fit.py and export.py: blurred frame behind the letterbox bars (#155)

## 1.1.1

_Automated release: version and notes generated from pull requests merged since 1.1.0._

- Fix three FFmpeg 5.x incompatibilities and run CI on FFmpeg 5.1.1 and 7.1 (#156)
- ci(release): tag the bump commit, not the commit that triggered the run (#154)
- chore(release): bump version to 1.1.0

## 1.1.0

_Automated release: version and notes generated from pull requests merged since 1.0.4._

- Add a Claude Code plugin manifest so the repo installs with `claude plugin install` (#153)
- chore(tests): cover verify.py's full plan and the MCP server's error paths (#152)
- ci: run the test suite on Python 3.13 too (Ubuntu only) (#151)
- build(deps): bump release-drafter/release-drafter from 6 to 7 (#132)
- docs: state the 1.x stability guarantee and deprecation policy, pin the tool surface, verify each npm publish (#149)
- ci(release): resolve the next version ourselves; a chore-only merge really releases nothing (#150)

## 1.0.4

_Automated release: version and notes generated from pull requests merged since 1.0.3._

- chore(release): never auto-bump the major, and stop releasing chore-only merges (#145)

## 1.0.3

_Automated release: version and notes generated from pull requests merged since 1.0.2._

- Fix the Codex install path, a stale SKILL.md tool count, and two silent CI holes (#136)

## 1.0.2

_Automated release: version and notes generated from pull requests merged since 1.0.1._

- build(deps): bump dependabot/fetch-metadata from 2 to 3 (#135)

## 1.0.1

_Automated release: version and notes generated from pull requests merged since 1.0.0._

- build(deps): bump actions/setup-node from 4 to 7 (#134)

## 1.0.0

**Accidental major.** 1.0.0, 1.0.1 and 1.0.2 contain no user-facing or compatibility change over 0.16.15 -- they are three routine CI dependency bumps that a release-automation bug labelled `major` (see `references/process-pitfalls.md`, fixed in #145). They are left published because npm never lets a version number be reused; treat 1.0.x as 0.16.x under a different name.

_Automated release: version and notes generated from pull requests merged since 0.16.15._

- build(deps): bump actions/upload-artifact from 4 to 7 (#133)

## 0.16.15

_Automated release: version and notes generated from pull requests merged since 0.16.14._

- build(deps): bump actions/setup-python from 5 to 7 (#131)

## 0.16.14

_Automated release: version and notes generated from pull requests merged since 0.16.13._

- Add Dependabot, CodeQL, PR-labeling, CI concurrency, and more (#130)

## 0.16.13

_Automated release: version and notes generated from pull requests merged since 0.16.12._

- Auto-bump the release version too, not just tag/release/npm publish (#129)

## 0.16.12 — verify the fully-automated release pipeline end to end

No functional code changes. `.github/workflows/release.yml` was rewritten to
auto-create the git tag, GitHub Release, and npm publish on every push to
`main` that bumps `package.json`'s version, but the first real run of it
(for 0.16.11) never got an npm publish to succeed: the `NPM_TOKEN` secret
wasn't valid yet, and once the tag existed the workflow's own guard
prevented a clean re-attempt under the same version. This bump exists
solely to give the pipeline a fresh, untagged version to run against so
the whole chain — tag, GitHub Release, and npm publish — can be verified
working in one pass.

## 0.16.11 — fix a contract/reality mismatch on AAC, three batch.py/render.py reliability bugs, and a non-atomic installer

Continuing the same external audit report's architecture/data-integrity/reliability findings:

- `_contract.py` declared `encoder:aac` unconditionally `required` for `audio.py`,
  `loudness.py` and `join.py`, but all three pick their audio codec from the output
  extension via `audio_codec_for()` (falling back to AAC only when the extension
  isn't otherwise covered) -- so `doctor` reported these tools entirely unusable
  on an ffmpeg build without an AAC encoder, even though they can still produce
  e.g. a `.flac` output with no AAC involved at all. Moved to `optional` with a
  `when`, matching the pattern `cut.py`/`silence.py` already used; `join.py`'s
  `libx264` requirement was similarly conditioned on joining video inputs.
  `export.py`'s AAC `when` also named "any preset except gif", though `prores`
  (`pcm_s16le`) and `copy` (stream copy) don't use AAC either -- corrected.
- `batch.py`'s `--recipe` project mode (`{"project": "p.json", "clip_key": N}`)
  computed its cache key by hashing only that small outer dict, never the
  referenced project file's own content -- so editing `p.json` (an export preset
  swapped from `copy` to a real re-encode, captions text, anything) without
  touching the recipe file itself left the cache key unchanged, and the stale
  cached output was silently served for the new settings. Fixed by folding the
  referenced file's content into the key.
- `batch.py`'s cache file was written with a plain `write_text()`, not atomic --
  a process killed mid-write left a truncated file that the next run's
  `json.loads()` treats as corrupt and silently discards, losing every prior
  cache entry, not just the interrupted one. Fixed via a sibling temp file +
  `os.replace()`.
- `render.py`'s default work directory name came only from the output path (e.g.
  `final_work`), with no PID or timestamp -- two concurrent `render.py` runs
  targeting the same output (a `batch.py` "project" recipe processing several
  files in parallel, or simply two runs by mistake) shared the same work
  directory and clobbered each other's same-named intermediates mid-run. Fixed
  by suffixing the auto-derived default with this process's PID (an explicit
  `--work` is left as given, since the caller asked for that exact path).
- `bin/install.js` deleted an existing install (`rmSync`) before copying the new
  one in -- normal install, not just `--uninstall`. A process killed partway
  through the copy (Ctrl-C, disk full, a permission error) left the target
  either empty or half-populated, destroying a working previous install for
  nothing worse than an interrupted upgrade. Confirmed live: a simulated crash
  mid-copy left the target directory completely empty, an existing marker file
  gone. Fixed by copying into a scratch directory next to the real target first,
  then swapping it into place with a single rename.

## 0.16.10 — fix batch.py arbitrary script execution, and four fit/background/caption/freeze correctness bugs

- **Security:** `batch.py`'s recipe `steps` named the script to run for each
  step as a plain, untrusted string from `batch.json` (`run_step()` built
  `HERE / argv[0]`). `pathlib`'s `/` operator silently ignores the left side
  when the right side is itself an absolute path, and does nothing to stop a
  `../` traversal either -- so a `batch.json` the caller didn't author
  themselves (a template, a shared config, anything from outside) could name
  any Python file on disk (absolute path or `../` traversal) and have it
  executed with the caller's own privileges, once per matching media file.
  Confirmed with a live repro: a recipe step of `["/tmp/evil.py"]` executed
  and wrote a file outside the project. Fixed by validating each step's
  script name against the real, non-underscore-prefixed scripts in
  `scripts/` before running it.
- `fit.py` with only `--aspect` given (no `--width`/`--height`) bounded a
  narrower/taller target by the source's *width* instead of its height --
  a 1280x720 source asked for `--aspect 9:16` came out 1280x2276, a ~3.16x
  unrequested upscale, in both `--fit pad` and `--fit crop`. Fixed by
  bounding by whichever of the source's dimensions the new aspect actually
  needs, so the output never exceeds the source's own resolution.
- `background.py --gradient` used ffmpeg's `gradients` source filter without
  pinning its `speed` option, which defaults to `0.01` -- a slow rotation
  applied every frame. A "static" background (per this tool's own purpose:
  a title card, a placeholder behind a logo) silently drifted frame to
  frame instead of staying put, breaking the `bit_exact`/`deterministic`
  contract `_contract.py` declares for this tool. Confirmed live: the same
  pixel read a different value one second into a three-second clip. Fixed
  by pinning `speed` near the filter's own enforced floor (`1e-05`; `0`
  itself is refused) and `seed` to a fixed value.
- `caption.py`'s cue parser could match a line's `-->`/text structure while
  one of its two timestamps still failed to parse (e.g. a malformed
  `00:00:03.15.999`); the fallback then used the *entire raw line*,
  broken timestamp included, as the caption text instead of the text
  already captured after the arrow. Fixed to fall back to just the parsed
  text.
- `freeze.py`'s mid-clip freeze rounds the video hold to a whole number of
  frames (`n = round(hold * fps)`) but padded the audio by the raw,
  unrounded `--hold` value -- up to half a frame off from what the video
  actually holds for, a permanent A/V drift from that point on. Fixed by
  padding audio by the same frame-rounded duration the video gets.
- `cut.py` passed `--start`/`--end` straight to `parse_time()` with no sign
  check, unlike `freeze.py`/`background.py`, which already refuse negative
  durations -- a negative value reached ffmpeg's `-ss` as `-5.000000`
  instead of being refused with a clear error naming the flag. Fixed by
  refusing negative `--start`/`--end` up front.

## 0.16.9 — fix the MCP server crashing on a non-object JSON-RPC line

`mcp/server.py`'s stdio loop parsed each line with `json.loads()`, which
accepts any valid JSON value, not just an object -- a bare `42`, `null`,
`true` or `[1,2,3]` line parses without error. The very next check,
`"id" not in req`, then raised an uncaught `TypeError` for a non-dict
`req` (an int/bool/None isn't iterable the way `in` needs). That check
sat outside the `try/except` wrapping `handle()`, so the exception
propagated out of the stdin loop and killed the entire stdio server
process -- not just that one malformed line, but every other in-flight
and future tool call in the session along with it. Fixed by skipping any
parsed JSON value that isn't a dict before the `"id" not in req` check.

## 0.16.7 — fix a silently-dropped render.py fit height and a multicam.py drift-trim ordering bug

- `render.py`'s single-clip fit path only ever inherited `width`/`fps` from
  `project.frame` (never `height`), and the flag-forwarding list that turns
  `project.fit`'s own keys into `fit.py` argv had no entry for `height` at
  all. A `project.json` specifying `"fit": {"height": N}` alone built an
  empty `fit.py` argv and crashed with "nothing to do"; combined with
  another `fit` key (e.g. `duration`), `height` silently never reached
  `fit.py` and the output's height was left unchanged with no error. Fixed
  by adding the missing `frame.get("height")` inheritance and the
  `("height", "--height")` forwarding entry, matching the multi-clip `join`
  path, which already handled `height` correctly.
- `multicam.py --fix-drift` computed its audio trim start (`a_start`) in
  the source's own pre-correction time axis, but applied it via `atrim=
  start=` *after* the `asetrate`/`aresample` drift-correction filters had
  already rescaled that axis in the same filter chain -- so the trim
  landed on the wrong point once the timeline had been stretched or
  compressed by the drift ratio. `sync.py` already avoids this by seeking
  with `-ss` (an input-level operation) before its own drift filters;
  `multicam.py` now applies `atrim=start=`/`asetpts` before `asetrate`/
  `aresample` in the filter chain to match.

## 0.16.5 — fix silence.py breaking on audio-only WAV, unvalidated --fps, and a LUT-strength inversion in color.py

A deep line-by-line pass over the most-used editing tools:

- `silence.py` unconditionally appended `aac_args()` (`-c:a aac`) to its
  final ffmpeg command regardless of the output container. AAC cannot be
  muxed into a `.wav` file, so silence removal crashed outright on any
  audio-only WAV input or `-o out.wav` target -- a very ordinary case
  (podcasts, voice memos) the existing test suite happened to only cover
  with `.m4a` (where AAC is always valid, masking the bug). Fixed by
  picking the codec from the output extension via `audio_codec_for()`,
  the same helper every sibling script already uses, and by adding `-vn`
  when the output is audio-only but the input has video.
- `--fps` flowed straight into `cfr_args()` / a
  `fps or source_fps or 30.0` fallback in `crop.py`, `denoise.py`,
  `redact.py`, `sphere.py`, `straighten.py`, `join.py` and `multicam.py`
  without ever being validated. `0` is falsy in Python, so `--fps 0` was
  silently discarded and fell back to the source's own fps instead of
  erroring; a negative value passed straight through to ffmpeg's `-r`/
  `fps=` filter option, which rejects it with an unhelpful crash instead
  of a clear message naming `--fps`. Fixed by refusing `--fps <= 0` up
  front in all seven scripts, matching the guard `fit.py`/`proxy.py`/
  `background.py`/`grid.py`/`insert.py`/`sequence.py` already had.
- `color.py --lut-strength` (documented "blend LUT result with the
  original, 0..1") only branched into its blend logic for the *open*
  interval `(0, 1)` -- so `--lut-strength 0`, meant to mean "no LUT at
  all", instead fell into the "apply at full strength" fallback and
  silently graded the picture at 100%, the opposite of what was asked.
  Any out-of-range value (`2.5`, `-1`) did the same instead of being
  refused. Fixed by validating the range up front and handling `0`
  explicitly as "leave the picture untouched."
- `verify.py` built every file's output prefix from only its basename
  (`stem = outdir / f.stem`), so two files with the same name from
  different folders -- ordinary for real footage pulled from multiple
  cameras/SD cards -- resolved to the identical output prefix; with
  `--keep`, the file processed second silently overwrote the first one's
  finished output, with the report still showing PASS for both and no
  collision ever flagged. Same bug class as 0.16.4's `batch.py` fix.
  Fixed by disambiguating every colliding stem with a stable per-
  collision index before any file is processed.

## 0.16.4 — fix a silent false-PASS in check.py, an infinite loop in multicam.py, and a silent output collision in batch.py

Three unrelated bugs found in a wider audit past `caption.py`:

- `check.py`: `measure_loudness()` returns `{}` when ffmpeg's `loudnorm` JSON
  doesn't parse out of stderr (unexpected/garbled output). `main()` only
  appended the `loudness`/`true peak` rows when that measurement succeeded,
  so a failed measurement made those rows vanish entirely -- not FAIL, not
  WARN, just absent -- while `check.py` still reported an overall PASS for
  a platform with a loudness requirement it never actually verified. Fixed
  by reporting `WARN` (could not measure) instead of dropping the rows: a
  silent false PASS is worse than visible noise on a compliance tool.
- `multicam.py`: `--auto` alternates cameras with
  `while t < ref_dur: ... t += args.auto`, gated by `elif args.auto:` --
  which is only false for exactly `0`, so a negative value passed the
  check and entered the loop with `t` decreasing every iteration, hanging
  forever instead of erroring on invalid input. Fixed by refusing
  `--auto <= 0` up front.
- `batch.py`: a recipe's default output extension falls back to each
  source's own extension, so files that only differ by extension don't
  collide -- but a recipe with a fixed `"ext"` (e.g. converting a folder
  of mixed `.mp4`/`.mov` masters to one format) makes two sources with the
  same stem (`clip.mp4` and `clip.mov`) resolve to the identical final
  path (`clip_out.mp4`). `process()` had no collision detection, so the
  file processed later in sorted order silently overwrote the earlier
  one's finished output, with the cache still recording both entries as
  `"ok": true`. Fixed with a pre-flight collision check across the whole
  batch, refusing before any file is processed rather than after data is
  already lost.

## 0.16.3 — fix two more caption.py delimiter bugs: ASS override injection, SRT blank-line split

Following on from 0.16.2's `--font` fix, a closer look at `caption.py` found
two more places where user-controlled cue text (from `--text`, an SRT
file, or ASR transcription) flows raw into a delimited text format:

- ASS `Dialogue:` text treats a literal `{...}` as an override block --
  real style/animation commands (`\pos`, `\fscx`, `\t`, ...), not literal
  characters. Cue text containing braces was interpreted as those
  commands instead of read out, letting a caption reposition, rescale,
  or recolor itself or later text. Fixed by dropping `{`/`}` from cue
  text before writing the ASS `Dialogue:` line (also closes the same gap
  in the karaoke word-by-word path, which built its `{\kf..}` tags from
  the same unsanitised text).
- `write_srt()` wrote cue text raw. `parse_text_cues()` turns a bare `|`
  into a newline (the documented two-line-caption syntax), so two
  adjacent pipes (`a||b`) produced cue text containing a blank line --
  and a blank line is SRT's own block separator. Writing it raw split
  one cue into two malformed half-blocks, silently dropping the text
  after the fake boundary when re-parsed. Fixed by collapsing any run of
  blank lines within a cue's text to a single newline before writing.

## 0.16.2 — fix caption.py's --font not sanitised for ASS Style/force_style

An attack-surface audit of every call site that embeds user-controlled text
into a filter/subtitle construct found that `caption.py` was the one script
that never routed `--font` through a sanitiser before using it, unlike
`overlay.py`/`graphics.py`/`grid.py`/`look.py`, which all call
`escape_drawtext()` first. `caption.py` doesn't build a `drawtext=` filter,
though -- it embeds `--font` into two different ASS constructs
`escape_drawtext()` was never designed for: the comma-delimited
`[V4+ Styles]` `Style:` line, and the comma-separated `Key=Value` list
inside a `-vf subtitles=...:force_style='...'` option. A font name
containing a comma shifted every field after it in the `Style:` line
(size, colours, bold flag, alignment, margins); a comma or colon inside
`force_style`'s `FontName=` broke the option-list/`-vf` parsing the same
way.

Fixed with a new `ass_font_name()` helper in `caption.py` that drops
`, : \ '` and control characters from the font name outright -- the same
"no real font name needs this character, so don't chase a per-context
escape" call this codebase already made for `escape_drawtext()`'s `'`/`%`.

## 0.16.1 — fix two more escape_drawtext() gaps, and grid.py --pad's audio

Adversarial testing (deliberately hostile filenames -- very long, Unicode,
shell metacharacters, quotes, semicolons, `%` specifiers, literal filter-
graph syntax) found two more gaps in `escape_drawtext()`, the shared helper
every `drawtext=text=...` call site uses (`overlay.py --text`, the
`--font`/brand-font fallback, and 0.16.0's `grid.py` labels):

- An unescaped `;` split a filterchain exactly like an unescaped `,` does --
  minimal repro: `overlay.py clip.mp4 --text "a'b;c"` crashed real ffmpeg
  with `No such filter: 'c...'`. Fixed by adding `;` to the backslash-escape
  set.
- The quote character itself had no backslash escape that survives every
  call shape this codebase uses it in: both the existing `\'`-style escape
  and a POSIX-shell `'\''` close-insert-reopen escape parse fine in a
  simple `-vf` chain, but corrupt a `-filter_complex` chain with explicit
  `[label]` pads (grid.py's shape) -- confirmed by rendering the result:
  the text value doesn't end where the quote closes it, and trailing
  option text (`fontfile=...`, `fontsize=...`) leaks into the picture as
  literal burnt-in text. Fixed by dropping the quote character outright
  instead of escaping it -- losing one apostrophe from a label is a fair
  trade for the filter graph parsing correctly everywhere.
- `%` had the same problem the quote character did: the existing `\%`
  escape is not a real escape as far as drawtext's own text-expansion
  scanner (on by default, for `%{pts}`/`%{localtime}`/etc., a separate
  pass from the graph-level backslash escaping) is concerned -- a bare
  backslash-escaped `%` always logs "Stray % near ...", which is merely
  noisy on one ffmpeg build but a hard filtering failure that writes no
  output at all on another. No caller ever wants `%{...}` expansion, so
  `%` (and control characters, same underlying cause) are dropped outright
  instead of chasing a per-build-safe escape.

Also fixed a real bug CodeRabbit's review of 0.16.0 caught before it was
acted on: `grid.py --pad` held each shorter cell's video on its last frame
out to the longest clip, but a `--audio-from` track shorter than that was
mapped straight through with no padding at all -- the release note's "with
silence" claim wasn't true. Now `--pad` pads the selected audio track with
`apad`/`atrim` to match, and the docstring/help text describe what `--pad`
actually does (holds the last frame; does not add black video).

## 0.16.0 — add grid.py

New tool: composite `--cols`x`--rows` clips into one grid (e.g. a 4x2 wall
of takes or angles), each cell letterboxed (not stretched) to a common
`--cell-width`/`--cell-height` so mismatched aspect ratios and resolutions
line up cleanly. `--label auto` (default) burns each clip's own filename,
extension stripped, into its cell's bottom-right corner; `--label none`
turns that off. No audio unless `--audio-from` picks one input's track --
mixing every clip's audio together is rarely what a comparison grid needs,
so this tool never does it silently. Runs only as long as the shortest
clip by default; `--pad` instead holds each shorter clip's last frame (with
silence) out to the longest.

The per-cell label is filename-derived text reaching a `drawtext=text=...`
option, the same injection class fixed in 0.15.3 -- wrapped with the
existing `escape_drawtext()` helper from the start, with a regression test
that builds a clip literally named to look like a filter-graph breakout
payload and confirms it renders as inert literal text (not a new filter).

## 0.15.3 — fix a real filter-graph injection via --font fallback

Found by the same adversarial pass that produced 0.15.2, this time auditing
file-path/text escaping instead of colour flags. `overlay.py --font` and
`graphics.py`'s brand-font fallback both accept a fontconfig family NAME (not
a file path) and try to resolve it to a concrete file via `default_font_file()`
(`fc-match`) first -- but that resolution returns `None` whenever `fc-match`
isn't on `PATH` (true on some real systems, and always true on Windows, per
`default_font_file()`'s own docstring). When it returns `None`, both tools
fell back to `font='{args.font}'` with zero escaping, unlike the adjacent
`text='{escape_drawtext(args.text)}'` one line above it in `overlay.py`.
Since drawtext options are comma/colon-delimited, a font value like
`X',drawtext=text=OWNED` doesn't just fail to resolve a font -- the comma
ends the option (and the whole filter) early and starts an entirely new
drawtext filter, which actually rendered. Confirmed this is a real, working
injection (not theoretical): forced the `fc-match`-missing fallback path,
ran `overlay.py --font "X',drawtext=text=OWNED:fontcolor=yellow..."`, and the
injected "OWNED" text was actually burnt into the output picture.

Fixed by wrapping both fallback values with the existing `escape_drawtext()`
helper, matching the already-safe `text=` pattern next to it:

- `overlay.py`'s `font='{args.font}'` fallback (line ~250)
- `graphics.py`'s `font_opts()` fallback (`font='{font or brand.get(...)}'`)

## 0.15.2 — fix a real filter-graph injection via colour flags

Found by adversarial testing: every flag that string-formats a colour straight
into an ffmpeg filter graph accepted the value verbatim, with no validation.
Since ffmpeg filter options are comma/colon-delimited, a value like
`black,drawtext=text=INJECTED` doesn't just set an odd colour -- the comma
ends the colour filter early and starts an entirely new one. Confirmed this is
a real, working injection, not a theoretical one: rendered a frame with
`pad.py --color 'black,drawtext=text=INJECTED:fontcolor=white'` and the
injected text was actually burnt into the output picture.

Added `validate_color()` to `_common.py` (refuses anything that isn't a named
colour, `0xRRGGBB[AA]`, or `#RRGGBB[AA]`, optionally with an `@alpha` suffix)
and applied it to every colour-like flag that reaches a filter graph
unescaped:

- `pad.py --color`, `straighten.py --fill-color`, `waveform.py --background`
  and `--color` (new tools, this release cycle)
- `background.py --color`/`--gradient`, `fit.py --pad-color`,
  `export.py --pad-color`, `join.py --pad-color`, `overlay.py --chromakey`/
  `--font-color`/`--border-color`/`--box-color` (pre-existing tools -- this
  gap predates the recent tool additions)

`caption.py`'s colour flags were already safe (routed through the existing
`color_hex()`/`ass_color()` strict RRGGBB validators) and needed no change.

This is the same "no filter graph accepted from the caller" invariant every
other typed flag in this codebase already holds to -- colour flags were the
one place a free-form string still reached a filter graph unescaped. New
regression test proves the exploit across all 9 fixed call sites and that
real colour values still work; full suite (183 tests) and the contract suite
(67 tests) both pass.

## 0.15.1 — bug-check pass on the 39-tool set

Found and fixed while auditing the tools added across 0.13.0-0.15.0:

- `freeze.py`: `--at 0` (freeze on the very first frame -- the default when
  no `--mode`/`--at` is given at all combines with a source that starts
  right where you'd freeze it) crashed ffmpeg: the general insert-mode
  filter graph trims an empty "head" segment when `at == 0`, and filtering
  an empty stream fails. Added a dedicated `at == 0` branch that pads the
  front of the clip instead (`tpad` `start_mode=clone`), symmetric to
  `--mode extend`'s handling of the clip's end.
- `waveform.py`: `--audio-stream` was validated but never actually wired
  into the filter graph, which unconditionally read `[0:a]` -- every
  multi-track input visualized track 0 regardless of which track was
  requested, while the output's audio correctly followed `--audio-stream`.
  Now the filter reads `[0:a:{audio_stream}]`.
- `loop.py`: re-encoded with a hardcoded `libx264`/no `cfr_args`, unlike
  every other re-encoding tool -- an HDR source silently became SDR mislabelled
  BT.709, and VFR sources weren't conformed. Switched to `video_args(meta,
  ...)` and `cfr_args(meta)`, and added the `--crf`/`--preset` flags every
  other tool exposes (previously `--fast` silently had no effect).
- `_contract.py`: `cropdetect.py` always runs a real `cropdetect` measurement
  regardless of `--dry-run` (like `scenes.py`/`sync.py`/`multicam.py`/
  `report.py`), but wasn't declared in `DRY_RUN_ANALYSIS` -- the
  machine-readable contract falsely claimed `--dry-run` ran no ffmpeg for
  it. Registered alongside the other analysis-only tools.

Found via a fresh worktree off `main` post-merge, adversarial testing of
edge cases (zero/boundary values, multi-track inputs) rather than only the
happy paths the original PRs' tests covered. New regression tests for all
four; full suite (181 tests) and the contract suite (67 tests) both pass.

## 0.15.0 — 5 more tools: straighten, freeze, pad, speedramp, loop

Five more mechanical, typed-flag FFmpeg capabilities:

- `straighten.py` — rotates by an arbitrary angle for horizon correction
  (`rotate` filter), `--fit crop` (scale to fill, no visible gap) or `--fit
  pad` (keep the full picture, fill the corners). Distinct from `fit.py
  --rotate`'s exact 90-degree turns.
- `freeze.py` — holds a frame for N seconds (`tpad`/`concat`), `--mode
  insert` (pushes the rest of the clip later) or `--mode extend` (only at
  the clip's end, no push).
- `pad.py` — adds black/silent padding at the start and/or end of the
  timeline (`tpad`/`apad`). Distinct from `fit.py --fit pad`'s per-frame
  letterbox bars.
- `speedramp.py` — steps through different constant speeds across a clip
  via repeatable `--segment START-END:FACTOR` pieces (setpts/atempo per
  segment, concatenated). Distinct from `fit.py`'s single whole-clip speed
  factor.
- `loop.py` — repeats a clip `--times` N or to a target `--duration`
  (`-stream_loop`).

Same conventions as every other tool here: every numeric flag range-checked
before ffmpeg runs, no subject detection or judgement (straighten doesn't
measure the tilt, loop doesn't smooth the seam, freeze doesn't pick where
to hold -- the calling agent supplies all of that).

Registered in `_contract.py`'s `TOOL_META`/`REENCODE_META` (39 tools total,
up from 34); 19 new regression tests in `tests/test_all.py`, including a
pixel-level check that `straighten.py --fit crop` leaves no black corner.

## 0.14.0 — 5 new tools: cropdetect, deinterlace, denoise, redact, waveform

Five mechanical, typed-flag FFmpeg capabilities that had no wrapper yet:

- `cropdetect.py` — measures existing black letterbox/pillarbox bars (FFmpeg's
  `cropdetect` filter) and reports the `crop.py`-ready rectangle. Analysis only,
  writes no file. Distinct from `fit.py --fit crop`, which crops to a target
  aspect ratio it computes itself with no black-bar measurement involved.
- `deinterlace.py` — deinterlaces old interlaced source footage (`yadif`),
  `--mode frame` (keeps fps) or `--mode field` (doubles fps), `--parity`.
- `denoise.py` — video noise/grain reduction (`hqdn3d`), `--strength low/
  medium/high` or individual spatial/temporal luma/chroma overrides. Distinct
  from `audio.py --denoise`, which only touches audio.
- `redact.py` — blurs or pixelates an exact caller-given pixel rectangle for
  the whole clip (privacy/compliance redaction: faces, plates). Same
  rectangle convention as `crop.py`; does not locate anything itself.
- `waveform.py` — renders an audio track as a waveform or spectrum
  visualization video (`showwaves`/`showspectrum`), for audio-only inputs
  with no picture worth showing.

All five follow this skill's typed-flags-only convention: every numeric flag
is range-checked against FFmpeg's own real documented AVOptions before
ffmpeg runs, and none introduces any subject detection or judgement --
cropdetect measures existing bars, redact blurs the exact rectangle it's
given, neither decides what belongs in frame.

Registered in `_contract.py`'s `TOOL_META`/`REENCODE_META` (34 tools total,
up from 29); 22 new regression tests in `tests/test_all.py` cover the
functional path and validated ranges for each tool.

## 0.13.0 — add `sphere.py`: flat-viewport extraction from 360/spherical video

New tool wrapping FFmpeg's `v360` filter for the most common 360-video job: pointing a fixed,
typed camera (`--yaw`/`--pitch`/`--roll`, `--h-fov`/`--v-fov`) at an equirectangular (or
fisheye/cubemap/etc., via `--input-projection`) source and baking out an ordinary flat video.
Consistent with this skill's design boundary: it aims and extracts a viewport, it does not detect
or track a subject — that decision stays with the calling agent. Registered in `TOOL_META`/
`REENCODE_META`, 29 tools total.

## 0.12.6 — stop shipping `__pycache__` in the npm tarball

`package.json`'s `files` array scopes the tarball to `bin/`, `scripts/`, `mcp/`, `references/`,
`SKILL.md`, `README.md` and `LICENSE`, but a `files`-scoped pack does not automatically respect
`.gitignore` the way a plain `git`-tracked-files pack would — the 0.12.5 tarball on npm shipped
every `scripts/__pycache__/*.pyc` a local interpreter had produced (interpreter-version-specific,
harmless at runtime since Python regenerates them, but ~45% of the package's unpacked size for
nothing). Added an explicit `.npmignore` for `__pycache__/`, `*.pyc`, `*.pyo`, which npm honors
even when `files` is set. Unpacked size drops from 913.7 kB / 64 files to 496.8 kB / 40 files.

## 0.12.5 — fix Windows `drawtext` crash (#100), and 4 smaller review findings

`look.py`, `scenes.py --sheet`, `overlay.py --text` and `graphics.py` could crash on real Windows
FFmpeg builds (confirmed on winget's gyan.dev 9.x): `drawtext`'s own fontconfig resolution dies
with an access violation whenever it has to resolve a font by family name, with or without a
valid `fonts.conf` — and `doctor` reported `missing required: none`, since `-filters` correctly
lists `drawtext` as present; the crash only ever surfaced as a runtime failure, the exact thing
the step-0 capability check exists to prevent.

- All four tools now resolve a concrete font file by default (`default_font_file()` in
  `_common.py`: a well-known system font path on Windows, `fc-match` on Linux/macOS) and emit
  `fontfile=` instead of `font=` whenever one can be found — `fontfile=` skips fontconfig
  entirely, the one form confirmed not to crash. `font=` remains the fallback when nothing can be
  resolved, unchanged from before.
- `doctor` now actually renders one frame through `drawtext` instead of trusting the `-filters`
  listing alone. A confirmed crash (killed by signal on POSIX, an access-violation-style exit on
  Windows) downgrades `filter:drawtext` from "listed" to `missing`, with the crash detail in
  `errors[]`; an ordinary nonzero exit proves nothing either way and leaves the listing-based
  result standing (same "unknown is not missing" principle used everywhere else in capability
  detection).
- `scenes.py --sheet` gained `--no-timecode`, matching `look.py`, as a way out if drawtext is
  ever genuinely unusable on a machine.
- Fixed a `SyntaxWarning: invalid escape sequence '\;'` in `_common.py`'s `shell_quote()` (a stray
  backslash before an already-unescaped character; harmless today, an error in a future Python).
- README's Quick Start script examples now note that Windows/Git Bash needs `python`, not
  `python3` (`bin/install.js` and `doctor`/`contract` already handled this; the raw examples
  didn't say so).
- SKILL.md's Gotchas section documents the crash and the fixes above.

Thanks to [@willy92wins](https://github.com/willy92wins) for the detailed repro in #100.

## 0.12.4 — `stabilize.py` gains `--tripod` and `--crop` (#96)

A follow-on audit of the same class of gap 0.12.3 closed in `color.py --correct`: scripts that
wrap a real FFmpeg filter but only expose a subset of what that filter actually supports.
`stabilize.py` wrapped `vidstabdetect`/`vidstabtransform` with only `--shakiness`/`--smoothing`/
`--zoom`, leaving two genuinely useful, real options unreachable:

- `--tripod`: virtual tripod mode (`vidstabdetect`'s `tripod=1`, `vidstabtransform`'s own
  `tripod=1`, equivalent to `relative=0:smoothing=0`) locks every frame to one fixed reference
  frame instead of following the camera's intended motion — for a shot meant to be static but
  nudged, or one you want dead-locked rather than merely smoothed.
- `--crop {keep,black}`: what happens to whatever edge `--zoom` doesn't crop away.
  `vidstabtransform`'s `crop=0` (the previously hardcoded default, "keep") stretches border
  pixels; `crop=1` ("black") was unreachable — the only prior workaround was cropping in further
  with `--zoom`, at the cost of framing/resolution.

Both are typed flags (`--crop` restricted to the filter's own two real option names via
`choices`), verified against `ffmpeg -h filter=vidstabdetect`/`vidstabtransform`'s real AVOptions
before implementation, with new regression tests that actually run both flags end-to-end and
check the output's duration/resolution. (`silence.py`, `audio.py`, `loudness.py`, and `fit.py`'s
`minterpolate` usage were also checked against their real filters' full option sets and found
either not applicable — `silence.py` doesn't wrap `silenceremove` at all, it does its own
`silencedetect` + range-trim — or already adequately covered.)

## 0.12.3 — `color.py --correct` gains gamma, lift/gain, levels and curves

Closes a long-standing, documented gap: the downstream `color-grading-skill` has carried
`GAMMA`/`LIFT`/`GAIN`/`LEVELS`/`CURVES` in its own `UNSUPPORTED_OPERATIONS` because
"ffmpeg-skill exposes no typed X filter in its public contract". `--correct` gains five more
typed flags, all folded into the same fixed filter chain the existing `--exposure`/`--contrast`/
`--saturation`/`--temperature`/`--tint` already build — no new mode, no filter string ever
accepted from the caller:

- **`--gamma`** (0.1..10, default 1=unchanged): `eq`'s own `gamma` option, added to the same
  `eq=contrast=...:saturation=...` term contrast/saturation already use, not a second `eq` call.
- **`--lift` / `--gain`** (-1..1 each, default 0=unchanged): classic three-way colour correction,
  extending the same `colorbalance` call `--tint` already used for midtones — `--lift` sets the
  shadow channels (`rs=gs=bs`), `--gain` the highlight channels (`rh=gh=bh`), the same
  all-three-channels-together convention `--tint` uses for `rm/gm/bm`. Confirmed against
  `ffmpeg -h filter=colorbalance`: `rs/gs/bs`, `rm/gm/bm`, `rh/gh/bh`, each documented -1..1.
- **`--levels-in-black` / `--levels-in-white` / `--levels-out-black` / `--levels-out-white`**
  (0..255 each, defaults 0/255/0/255=unchanged; rejects `in_black >= in_white` or
  `out_black >= out_white` before ffmpeg runs): `colorlevels`, whose real parameters
  (`ffmpeg -h filter=colorlevels`) take fractional 0.0..1.0 input/output black/white points, not
  0..255 — this tool exposes the familiar 8-bit unit and divides by 255.0 when building the
  filter, the same "human unit in, filter's native unit out" convention `--temperature` already
  uses. The `colorlevels=` term is only added to the chain when at least one of the four flags is
  given; an all-default `--correct` call adds no `colorlevels` term, matching how every stage in
  this chain is either always present at its own no-op default or (for this new pair) omitted
  entirely when unused.
- **`--curves PRESET`** (argparse `choices`, default: none, no `curves=` term added): the `curves`
  filter's own built-in presets, read from `ffmpeg -h filter=curves` rather than assumed:
  `color_negative`, `cross_process`, `darker`, `increase_contrast`, `lighter`,
  `linear_contrast`, `medium_contrast`, `negative`, `strong_contrast`, `vintage` (the filter's own
  11th choice, `none`, is omitted from `--curves`'s choices since leaving the flag unset already
  gets that identity result without adding a filter term for it).
- Contract: `color`'s optional capabilities gain `filter:colorlevels` (`when: "--correct with any
  --levels-*"`) and `filter:curves` (`when: "--correct --curves"`). No change to any existing flag,
  contract field, MCP schema or tool semantics.
- Tests: 5 real-media tests in `tests/test_all.py` mirroring the existing `--correct` style —
  gamma/lift/gain run and measurably change signalstats luma, levels narrows the measured dynamic
  range, curves runs and preserves geometry/duration, and out-of-range or inverted values for
  every new flag (`--gamma`, `--lift`, `--gain`, `--levels-in-black`/`--levels-in-white` inverted,
  `--levels-out-black`/`--levels-out-white` inverted, an invalid `--curves` choice) are each
  refused before ffmpeg ever runs, with no partial output.

## 0.12.2 — `caption.py --mode mux` no longer drops the input's existing subtitle track(s)

Found while discussing a real use case (adding both an English and a Japanese soft subtitle
track to a foreign video) and reproduced directly: chaining `--mode mux` once per language —
the natural way to build a multi-language subtitle set — silently dropped every earlier
language but the last, because the mode's `-map` list never included the main input's own
existing subtitle stream(s), only the freshly-added one. Same class of bug fixed across
`fit.py`/`color.py`/`graphics.py`/`overlay.py` in 0.12.1/#91 (deliberately scoped out of that
pass since burn mode raises a real design question mux mode doesn't have: mux mode explicitly
promises "copies video/audio untouched, adds the SRT as a soft, toggleable subtitle stream", so
keeping what was already there has one obvious answer). Existing tracks are now mapped and
stream-copied (`-c:s:i copy` per existing index) ahead of the new one, whose own `-c:s`/
`-metadata:s:s:N` now target its real index instead of always `0`. Closes
[#93](https://github.com/kajisho5/ffmpeg-skill/issues/93).

## 0.12.1 — Stream-preservation audit: subtitle/data streams no longer silently dropped by picture-only edits

Prompted by an external review pushing back that "feature-complete" for this project now means
proving reliability, not adding tools. Audited all 28 tools against a real fixture carrying
video + audio + subtitle + chapters, by actually running each tool and `ffprobe`-ing its output
rather than reading the code and guessing (an ad hoc pass, not itself checked in as a test). The
checked-in regression test below covers the four tools this pass actually changed, against a
narrower existing fixture (video + audio + two subtitle tracks, no chapters).

- **`fit.py`, `color.py` (`--correct`/`--lut`/`--to-sdr`), `graphics.py`, `overlay.py`: kept the
  source's subtitle/data streams instead of silently dropping them.** Each of these builds an
  explicit `-map` list naming only the video and audio streams it re-encodes; a source with an
  embedded subtitle track (or a data stream) lost it with no signal to the caller, even though
  the operation never touched it. `chapters` already survived regardless (`-map_chapters`
  defaults independently of `-map`) — this was specifically about subtitle/data. Each of the four
  now tries `-map 0:s? -map 0:d? -c:s copy -c:d copy` alongside its existing maps first (a no-op
  via `?` when the source has none), falling back to the original video+audio-only command only
  if that combined attempt fails (e.g. a subtitle codec that can't be stream-copied into a
  changed output container) — the same fallback shape `color.py --retag` already used for this
  in 0.12.0. `--json` gains `dropped_non_av_streams` (`true` only when that fallback was actually
  needed), matching the field name `--retag` already introduced.
- **Deliberately left as-is, tracked in [#91](https://github.com/kajisho5/ffmpeg-skill/issues/91):**
  `caption.py`'s burn mode (whether a pre-existing embedded subtitle should coexist with a newly
  *burned-in* one is a real design question, not a clear-cut preservation fix); `audio.py` when
  its output is a video container; `join.py`/`multicam.py`/`sync.py`, which combine multiple
  separate input files or replace the audio track outright — "which input's subtitle survives"
  has no single correct answer the way a single-input picture/colour edit does, matching the
  existing "different problem shape" carve-out already used for the 0.12.0 `--audio-stream`
  extension. Attachments (`-map 0:t?`, e.g. embedded ASS fonts) are also not covered yet — no
  tool here currently reads/writes ASS-with-fonts end to end, so the risk is theoretical for now.
- Test: `test_picture_only_edits_keep_the_sources_subtitle_streams` runs all four fixed tools
  against `c_subbed.mkv` (two real embedded SRT tracks, already used by other tests) and asserts
  BOTH subtitle tracks survive and `dropped_non_av_streams` is `false`.
- **Two real regressions caught in code review before this shipped, both fixed and covered by a
  new test:** `overlay.py`'s `--image`/`--video` branches combined the pre-existing `-shortest`
  with the new subtitle map -- a subtitle ending before the main video could truncate the WHOLE
  output to the subtitle's length (reproduced: 6s video, 1s subtitle -> 1.04s output). `-shortest`
  is now used only when the source's duration is unknown; the existing `-t <duration>` (already
  there for FFmpeg 7+ precision) is used alone whenever it's known, since it only bounds the main
  input. Separately, `fit.py --method speed` retimes video/audio (`setpts`/`atempo`) but a
  stream-copied subtitle keeps its original timestamps, so it would silently desync from the
  now-faster/slower picture; `fit.py` now skips subtitle preservation specifically when changing
  speed and reports `dropped_non_av_streams: true` honestly instead. `probe()` gains an additive
  `data_streams` count (alongside the existing `subtitle_streams`) so that determination also
  catches a data-only stream with no subtitle track.

## 0.12.0 — 2026-09-07 — Hardening pass: stream/input safety, contract-vs-implementation drift, SKILL.md/eval consistency

A hardening-focused release: no new tools, no new features. Everything here closes a gap between
what the contract/docs/evals claimed and what the implementation actually did, or fixes a real
runtime defect found by reproducing it first. `contract_version` is unchanged — every contract
field addition here is additive.

- **Safety: a tool could be made to overwrite its own input via a same-file-different-string
  output path.** `-o ./same.mp4` against an input opened as `same.mp4` (or any relative/absolute
  pair, `..` segment, or symlink) resolves to the same file but passed ffmpeg's own
  byte-identical-string "Output same as Input" guard — `-y` then silently clobbered the source
  mid-encode. Reproduced on `crop.py` before the fix. `_check_no_overwrite_input()` in
  `_common.py`'s `run()` compares `os.path.realpath()` of every `-i` argument against the output
  path and refuses before ffmpeg starts, covering every writing tool from one choke point.
- **Safety: a failed `run()` call could leave a partial (often 0-byte) output file behind.**
  `verify_output()`'s cleanup only ran on the success path; a failure after ffmpeg had already
  opened the output (muxer header written, then a mid-stream error) left a stray file a caller
  could mistake for a real artifact. `_cleanup_partial_output()` now runs for every nonzero
  ffmpeg exit, `check=True` or `check=False`.
- **`color.py --retag`'s re-encode fallback used to silently drop every stream beyond
  video+audio-0.** The stream-copy path (`-map 0 -c copy`) keeps every stream — extra audio
  tracks, subtitles, chapters; the re-encode fallback (triggered when the copy fails) dropped all
  of them with no signal in `--json`. Added a middle tier that tries to keep subtitle/data
  streams via `-c:s`/`-c:d copy` alongside the required video/audio re-encode, and `--json` now
  reports `reencoded`/`dropped_non_av_streams` honestly instead of a bare `"completed"`.
- **`sync.py`'s `REENCODE_META` claimed `video="never"`; `--trim-second` actually re-encodes
  video** whenever the second recording starts later than the reference (the common case,
  `offset>=0`) or `--fix-drift` is used — only the `offset<0` stream-copy path leaves video
  untouched. Fixed to `"conditional"`/`"conditional"` with a note.
- **Error taxonomy (additive): `error.code` and `error.retryable`** now sit alongside every
  failure's existing `error.kind`/`error.message` — `code` is a static relabelling of the same 4
  kinds this codebase has always used (`INPUT_INVALID`/`DEPENDENCY_MISSING`/
  `FFMPEG_EXECUTION_FAILED`/`OUTPUT_INVALID`, `INTERNAL_ERROR` fallback), not a new taxonomy the
  code can't back up; `retryable` is currently always `false` (no kind is distinguishable from a
  deterministic failure without exit-code/stderr sniffing this codebase doesn't do). `kind`'s
  existing values and the rest of the JSON shape are unchanged.
- **`loudness.py --json` now includes the second-pass (post-normalization) measurement** as a
  `result` field — it was computed but only ever printed to stderr, so a caller had to make a
  separate `--measure-only` call to learn what loudness was actually achieved.
- **`--audio-stream N` extended to `overlay.py`, `graphics.py`, `color.py`; `fit.py` gained
  explicit audio mapping.** Every tool that re-encodes audio from a multi-track input now behaves
  consistently instead of silently defaulting to track 0 (or, for `fit.py`, to ffmpeg's own
  implicit "best stream" heuristic, which for audio favours channel count over track order).
  `join.py`/`multicam.py` are out of scope — they combine separate input files, a different
  problem shape. Closes [#62](https://github.com/kajisho5/ffmpeg-skill/issues/62) (the same gap
  `caption.py`/`audio.py` already closed in [#55](https://github.com/kajisho5/ffmpeg-skill/issues/55)).
- **`doctor --json` gains a `fonts` field**, informational like `gpu_encoders`: drawtext's default
  font (`caption.py --animate`/`--karaoke`, `graphics.py`) can silently substitute a different
  family when the requested one isn't installed — a drawtext exit code can't detect this
  (fontconfig substitutes for any name, valid or not), so `fc-match` is queried directly.
  Never gates `ok`/`usable`; a substituted font doesn't make the tool unusable, just possibly
  styled differently than intended.
- **`probe.py` gains `subtitle_stream_details`**, a detailed per-subtitle-stream array
  (`index`/`codec`/`language`/`title`) mirroring `audio_streams`' shape — `subtitle_streams`'
  existing int-count type and meaning are unchanged.
- **Doc-vs-implementation drift fixes**, each with a regression test pinning the doc text against
  the live code so the same drift can't recur silently:
  - `docs/contract.md`'s hand-copied `skill.version` example had drifted to a stale `0.9.1`
    while `package.json` had moved to `0.11.0`.
  - `docs/contract.md`'s failure-JSON example was missing the `code`/`retryable` fields above.
  - `SKILL.md`/`references/scripts.md` claimed unconditionally that every script's `--dry-run`
    runs nothing; `sync`/`multicam`/`scenes`/`report` genuinely run ffmpeg/ffprobe to measure or
    analyse under `--dry-run` (they just don't write the final artifact), and `verify` accepts
    the flag but ignores it — all three doc locations now name the real exception set.
  - `SKILL.md`'s Workflow section never mentioned `doctor`/`contract` at all, so an agent on an
    unfamiliar machine had no documented step to check capability before running a tool that
    depends on an optional filter/encoder. Added a step 0.
  - `SKILL.md`'s "Look at the picture" step told the agent to judge subject framing and
    text-over-faces as part of its own job, directly contradicting "What this skill does and does
    not decide"'s statement that this belongs to the calling agent. Split into a mechanical tier
    this skill verifies directly and a judgement tier reported to the calling agent — explicitly
    *not* flagging `fit.py --fit pad`'s letterboxing as a defect, since that's that mode's correct
    output. Also formalized `Look: PATH (pixels not inspected; agent has no image view)` for an
    execution environment that can't actually view images.
  - `bin/install.js`'s `contract`/`doctor` subcommand hardcoded `python3`; Windows Python
    installers commonly expose `python`/`py` instead (only the Microsoft Store package ships
    `python3`) — now falls back through `python3` → `python` → `py` on Windows. The same
    hardcoding was also present, unfixed by that change, in `mcp/server.py`'s and README's MCP
    client config examples — both now note the Windows alternative.
  - `evals/agent_prompts_exec.json`'s `f05-unsupported` claimed "no reverse tool in the skill"
    and scored refusing a reverse request as correct — `reverse.py` has existed the whole time
    and `SKILL.md`'s own routing table names it. It also endorsed a hand-written raw-ffmpeg
    fallback as acceptable, contradicting this project's own "never fall back to raw ffmpeg"
    policy stated elsewhere. Replaced with a genuinely unsupported case and a normal `reverse.py`
    success case; `evals/results/exec-1.json`'s historical record is left unedited with a note
    explaining the old grading was wrong.
- **Cross-platform: end-to-end non-ASCII filename coverage.** Filter-graph *string* escaping for
  Unicode paths was already tested; nothing exercised a non-ASCII filename as the actual `-i`/
  output argument through `subprocess` argv. Added a test copying a fixture to a CJK/accented
  filename and running `probe`/`cut` against it both directions — passes on all 3 CI platforms.
- **Docs: `CONTRIBUTING.md`**, a `.github/workflows/release.yml` that automates GitHub Release
  creation once a version tag is pushed (tag creation itself stays a manual, deliberate act), and
  a one-line honest note that GPU-accelerated encoding stays off the roadmap without a
  real-hardware-verified design (build-presence detection, which `gpu_encoders` already limits
  itself to, is not proof a job succeeds).
- **`--dry-run`'s probe stub no longer fabricates plausible-looking `1920x1080`/`30fps` dimensions
  for a not-yet-written output.** A first attempt at this (reporting the honest `0`/`0.0` "not
  measured" value instead, matching `duration`/`size_bytes`'s existing convention in the same
  stub) had to be reverted mid-pass: `join.py` and `fit.py` both divide by a probed source
  width/height when computing the other dimension from an aspect ratio, and dry-run probes chain
  across multi-stage pipelines (a prior stage's still-unwritten dry-run output gets probed as the
  next stage's input), so a zero source dimension reached those divisions and crashed with
  `ZeroDivisionError`. Root-cause fixed instead: both division sites now treat a zero/unknown
  source dimension as "can't compute a ratio" and fall back to the requested dimension rather than
  dividing by it; every other tool touching probed width/height for aspect-ratio math was audited
  and either doesn't divide by it or hands it straight to an ffmpeg filter (moot under `--dry-run`,
  since ffmpeg never runs). `--json` was never affected by any of this — it always omitted the
  placeholder; only a dry-run's human-readable summary line could echo the fake number. Closes
  [#77](https://github.com/kajisho5/ffmpeg-skill/issues/77).

- **`probe.py`: `subtitle_stream_details`.** `subtitle_streams` was a plain integer count while `audio_streams` was already a detailed array, so nothing could tell which subtitle index was which language on a multi-track input (e.g. an MKV with Japanese and English subs already muxed in). `subtitle_stream_details` adds that detail as a new, purely additive array — `[{"index", "codec", "language", "title"}, ...]`, one entry per embedded subtitle stream in file order (index n is `-map 0:s:n`), mirroring `audio_streams`' shape minus the audio-only fields (channels, layout, sample rate) ffprobe doesn't expose for subtitle streams. `subtitle_streams`' existing type and meaning (the int count) are unchanged. No writing tool selects among existing embedded subtitle streams yet; this is a `probe.py`-only enrichment. Closes [#63](https://github.com/kajisho5/ffmpeg-skill/issues/63).
- **`caption.py --audio-stream N`: explicit multi-audio-track selection.** Confirmed `caption.py` did silently pick a track on a multi-audio-track input (dubbed languages, M&E stems): burn mode had no `-map` at all (ffmpeg's own automatic stream-selection heuristic, not necessarily index 0, decided), mux mode and the karaoke energy-timing/`--transcribe` audio extraction both hardcoded `0:a:0`. `--audio-stream N` (default 0, matching `audio.py`'s existing flag and unchanged prior behaviour) now threads the same explicit track index through all four: burn's re-encoded audio, mux's stream-copied audio, `--transcribe`'s speech-to-text source, and karaoke's energy-timing analysis, refusing an out-of-range index the same way `audio.py --audio-stream` already does. Closes [#55](https://github.com/kajisho5/ffmpeg-skill/issues/55).
- **`caption.py --text`: SMPTE non-drop-frame timecode cues.** Cues were positioned by decimal seconds only; broadcast-style deliverables often supply cue timing as `hh:mm:ss:ff` frame timecode instead. `--text` cue lines now also accept that format (e.g. `00:00:03:15 --> 00:00:06:00 ...`) — the frame count is converted to seconds with `--fps`, or the input video's own probed fps when `--input` is given and `--fps` is not. A cue that is shaped like a timecode but has no fps available (no `--fps`, no `--input`) is refused with a clear error naming the missing `--fps`, rather than silently misread as a plain text line the way an ordinary unparseable cue line already is. `_common.py` gains the reusable pieces other tools can build on later: `parse_time()` takes an optional `fps` argument for the `hh:mm:ss:ff` case (raising the new `MissingFpsError`, a `ValueError` subclass, when fps is needed but absent), and `fmt_smpte_time()` formats seconds back to `hh:mm:ss:ff` — used here to echo the interpreted cue range in the `wrote ... .srt` report line so a caller can confirm the timecode was read correctly. The written `.srt` itself stays decimal-millisecond SRT timing, since that is the only timing SRT/mux subtitle codecs actually carry; nothing claims frame-exact precision it can't hold. Drop-frame (29.97/59.94 fps) counting is out of scope. Closes [#54](https://github.com/kajisho5/ffmpeg-skill/issues/54).
- **`references/process-pitfalls.md`: development-process mistakes already made once.** Distinct from `references/ci-platform-pitfalls.md` (ffmpeg/CI behaviour differences): this is about the process of making a change safely, not FFmpeg itself. Three entries to start: narrowing a `TOOL_META[...]["required"]` capability list without first grepping `tests/test_contract.py`'s `DoctorDetectionTests` for the fixture-pinned `usable` outcome it protects (nearly broken twice, in #51 and #52, caught before landing both times); retrying a git tag push or GitHub Release creation in this environment, where both are scoped out (branch pushes work, tag pushes 403 at the git-receive-pack level; no `create_release`/`create_tag` MCP tool exists; the outbound proxy itself blocks a raw REST API call to the releases endpoint) rather than accepting it after one confirmation; and redesigning a test fixture a third time instead of recognising, after two independently-redesigned fixtures failed differently on the same platform, that the platform's real behaviour (not the fixture) is the actual cause (`stabilize.py`'s macOS libvidstab test). A living document — add to it whenever one of these recurs. Docs-only; no behaviour changed.
- **`doctor --json`: `gpu_encoders`.** No tool here uses GPU-accelerated encoding — every tool assumes CPU x264/x265 — but `doctor` had no way to answer "is GPU encoding available on this machine" at all, unlike every other capability it already reports `yes`/`no`/`unknown` for. `gpu_encoders` reports GPU-backed encoders (`nvenc`, `videotoolbox`, `qsv`, `vaapi`, `amf`) present in this ffmpeg *build*, read from the same `-encoders` listing `doctor` already parses — `{"status": "parsed"|"unparsed"|"failed"|"missing", "present": [...]}`. Deliberately build-presence only: proving a real GPU/driver will accept a job would need an actual encode, which `doctor`'s introspection never runs (matching its existing 10s-timeout, listing-only philosophy). Purely informational — no tool declares or requires a GPU encoder, so this field never affects `ok` or any tool's `usable`. The human-readable `doctor` output gets one line naming what's present (or "none"). Closes [#52](https://github.com/kajisho5/ffmpeg-skill/issues/52).
- **`caption.py --mode mux`: soft subtitle stream instead of burn-in.** Every caption call previously re-encoded both streams to render pixels (`reencodes_video`/`reencodes_audio`: `"always"`) even when the caller only wanted a subtitle track added, not the picture changed. `--mode mux` (new; `--mode burn` stays the default) copies video and audio untouched (`-c:v copy -c:a copy`) and adds the SRT as a separate, player-toggleable subtitle stream — `reencodes_video`/`reencodes_audio` are now `"conditional"` with a note explaining the split. Only takes a plain SRT (`--srt`/`--text`/`--transcribe`), not `--ass`, `--animate` or `--karaoke`: styling and animation render pixels, so they have no soft-subtitle equivalent and are refused with a pointer to `--mode burn`. The subtitle codec is picked from the output container (`mov_text` for `.mp4`/`.m4v`/`.mov`, `srt` for `.mkv`, `webvtt` for `.webm`); an unrecognized container is refused rather than guessed at. `contract --json` gains three new optional capabilities (`encoder:mov_text`/`encoder:webvtt`/`encoder:srt`, each `"when"`-gated to the matching output container) so `doctor` can report them honestly; the existing required capabilities (`encoder:libx264`, `encoder:aac`, `filter:subtitles`) are unchanged, since `--mode burn` is still the default and doctor's usability model doesn't vary by flag. Closes [#51](https://github.com/kajisho5/ffmpeg-skill/issues/51) — timecode-aware cue timing and explicit multi-audio-track selection were split out to [#54](https://github.com/kajisho5/ffmpeg-skill/issues/54) and [#55](https://github.com/kajisho5/ffmpeg-skill/issues/55) to keep this change reviewable.
- **Test: the prose tool count in README/`docs/contract.md`/`package.json` is now checked against the real tool list.** 0.11.0 was cut to fix exactly this drift (README said 28 twice and 22 once; `package.json` said 21) by hand, with nothing to stop it recurring. `tests/test_contract.py`'s `test_docs_tool_count_matches_the_real_tool_list` scans all three for `"<N> tools"` wording and fails if any number doesn't match `scripts/`'s actual public-tool count, so the next tool added/removed without updating every mention fails CI instead of drifting silently. `contract_version`/`skill.version` were already split (0.9.0) and already documented as "additive keeps `contract_version`, breaking bumps it" — `docs/contract.md` now also repeats the tagged-version pin guidance next to that table, since `capability_map` makes this the most cross-repo-facing part of the contract. Closes [#50](https://github.com/kajisho5/ffmpeg-skill/issues/50).
- **Tests: `overlay.py --image` on an audio-less video is now covered.** Every existing overlay test used a
  source with audio; investigating a downstream report of `overlay.py` "hanging" on audio-less input (the
  historical 0.9.x defect this tool's own `-t <duration>` fix, added in 0.10.0, was meant to close) found the
  fix already works — the run had just been mistaken for a hang under a too-short timeout while it was still
  transcoding a 1080p60 frame with a fade filter. No code change; `test_overlay_on_audio_less_video_terminates`
  closes the coverage gap so this defect class can't silently regress.

## 0.11.0 — 2026-09-07 — Pixel crop, still-to-clip, rotate/flip/PiP/reverse/chromakey/stabilize/sequence/Ken Burns, fail-loudly output verification, capability map

Closes the video-editing-skill ADR-002/ADR-003 gap investigation (11 confirmed gaps): `crop.py`, `insert.py` (incl. Ken Burns), `fit.py --rotate`/`--flip`, `overlay.py --video`/`--chromakey` (video-on-video PiP, chroma key), `reverse.py`, `stabilize.py`, `sequence.py`, `background.py`, `proxy.py`, `contract --json`'s `capability_map`, and a repo-wide "fail loudly" pass making `verify_output()` the single success criterion for every writing tool. 28 tools total (was 21 at 0.10.0); README/package.json's stale "21"/"22" tool-count strings are also corrected to the real count here — see [#50](https://github.com/kajisho5/ffmpeg-skill/issues/50) for making that count self-maintaining going forward.

- **SKILL.md: two more worked examples of the mechanical-vs-judgement line.** "What this skill does and does not decide" already named categories (which cut is right, highlight ranking, thumbnails, content understanding) but not the line itself. Adds "apply this LUT" (mechanical, in scope) vs. "grade this scene to look cinematic" (judgement, belongs to a colour-grading skill) and "crop to this exact box" vs. "crop to keep the speaker in frame" (needs a subject decision this skill doesn't make), plus one sentence stating the general rule: same input + same explicit parameters -> same verifiable output stays here; anything depending on taste or understanding goes to whichever skill or agent makes that call. Docs-only; no behaviour changed. Closes [#53](https://github.com/kajisho5/ffmpeg-skill/issues/53).
- **`references/ci-platform-pitfalls.md`: known per-OS ffmpeg/CI behaviour differences.** Several fixes in this repo exist only because of platform-specific, empirically observed behaviour (Windows Chocolatey ffmpeg lacking `-pattern_type glob` support, the concat demuxer's end-of-list duration trick over-counting by a frame, `#!/bin/sh` PATH shims not being portable to Windows, Windows reporting a crashed ffmpeg subprocess's exit code differently from what this repo captured, and macOS's libvidstab build disagreeing with Linux's on whether a shake fixture got better or worse) — each was independently diagnosed once, at the cost of a full CI cycle and log-reading. Writing them down means the next platform-only test failure gets checked against this list before spending another cycle re-diagnosing it. Docs-only; no behaviour changed.
- **`proxy.py`: low-bitrate proxy for downstream AI analysis, preview and editing decisions.** No tool here served a "cheap for a machine to decode" output distinct from `export.py`'s delivery presets, which all target near-visually-lossless platform delivery (CRF 18-24) rather than size/speed. `proxy.py` resizes to `--width` (default 640) or by `--scale` factor, re-encodes at a proxy-grade `--crf` (default 30) with the fastest x264/x265 preset, supports `--fps` and `--no-audio`, and keeps the source's own dynamic range (an HDR source proxies to HEVC10, same as every other re-encoding tool here — run `color.py --to-sdr` first if SDR is wanted). Pure mechanical resize+re-encode, same primitives `fit.py`/`export.py` already use: no new dependency, no GPU requirement, works identically regardless of source resolution (1080p/4K/6K/8K) or codec (H.264/H.265/ProRes, since ffmpeg's own decoders are already codec-agnostic everywhere in this repo). This tool only executes the spec it is given — it does not decide which asset should be proxied or what the proxy will be used for; that stays with the calling agent. `capability_map` gains `media.proxy` -> `proxy` (see below). Tests cover default width/CRF, `--scale`/`--no-audio`, forcing CFR on a VFR source, HDR passthrough, and dry-run.
- **`contract --json`: `capability_map`.** `provides` re-indexes each tool by an id shaped like its own name (`ffmpeg-skill.cut`); it doesn't let a planner that only knows an abstract goal ("I need to trim a video") find the right tool. `capability_map` is a new, small, hand-authored table: `[{"capability": "<domain>.<verb>", "tool_id": "ffmpeg-skill/<tool>", "params": {...}}, ...]`, covering `video.trim`, `video.reframe` (pins `fit` to `fit=crop`, since `fit.py` also duration-fits and pads), `audio.loudness`, `subtitle.burn`, `media.stream.inspect`, `media.frames.extract` and `media.proxy`. It is purely descriptive — a caller still builds and runs the named tool's own CLI/MCP call from its `input_schema`; this skill never picks a capability or executes on the caller's behalf. Deliberately excludes anything that would require judgment to resolve (no `video.highlight`, since `scenes.py --highlights` ranks by a measured proxy, not understood content). `docs/contract.md` documents the table and why it stays short; `tests/test_contract.py` verifies every entry resolves to a real tool and real params. Additive; no existing field changed.
- **`doctor`: this installed copy's own `version`.** `doctor --json` and the human-readable `doctor` now report the version of the copy answering, read locally from its own `package.json` (same value `contract --json`'s `skill.version` reports) — never fetched from the network, never compared against the latest published release. A copy installed with `npx ffmpeg-skill` is not updated automatically; the human-readable output and the installer `--help`/README Quick start now say to re-run the installer to refresh it. Additive; every existing `doctor` key is unchanged.
- **`doctor`: `ok` vs. per-tool `usable` clarified.** The human-readable `doctor` output now adds one line when `ok` is true but at least one tool's `usable` isn't `"yes"` (e.g. a plain Homebrew `ffmpeg` on macOS: overall `ok` since nothing required by *every* tool is missing, while `caption.py` specifically can't run). README Quick start says the same. No field changed, no behaviour changed — a caller reading `doctor` no longer has to already know to check `tools` separately from `ok`.
- **`doctor`'s Windows fix hint for a missing subtitles/drawtext/zscale filter** now names the same remedy README documents for that platform (`winget install Gyan.FFmpeg`, since the gyan.dev full build carries them and a plain choco package can lack them) instead of falling through to a generic "install/build it" message — matching the existing macOS `brew install ffmpeg-full` hint. No change on any other platform.
- **`doctor`'s own introspection calls get a 10s timeout.** `ffmpeg -filters`/`-encoders`/`-bsfs`/`-version` are meant to be fast, bounded, non-media operations; a hang here would silently freeze the one tool meant to report whether the machine is broken. They now time out and report `failed` rather than blocking forever. Deliberately NOT applied to any tool's actual media-processing ffmpeg invocation (cut, fit, caption, ...): a legitimate long re-encode must not be killed by an arbitrary ceiling. `-nostdin` was already passed everywhere (0.9.0), so a hang waiting on stdin was not possible; this closes the other silent-hang path. See README, "Requirements", for what remains the caller's own responsibility.
- **`tests/test_contract.py` now runs on Windows CI.** Only two spots (`test_dry_run_never_runs_ffmpeg_and_writes_nothing` and the whole `DoctorDetectionTests` class) actually depend on a POSIX `#!/bin/sh` PATH shim to force specific FFmpeg fixture layouts; everything else in the file — contract schema, `reencodes_*`, `doctor.tools`, MCP derivation, and every tool exercised through the contract including `cut.py`'s provenance fields — already ran against the real `ffmpeg` on whichever OS the test ran on, but CI skipped the *entire file* on Windows regardless. The two shim-dependent spots are now `skipIf`'d individually (visible as `skipped` in the Windows job's log, not silently absent) and CI runs the rest of the file on all three OSes. Doing this surfaced a real, previously-invisible bug: `test_contract_from_installed_copy` redirects the installer's target directory by overriding `HOME`, which Node's `os.homedir()` ignores on Windows (it reads `USERPROFILE`), so the test silently installed into the runner's real home directory instead of its temp one and then failed to find the file it expected — fixed by setting both. See README, "Development".
- **Test: `cut.py`'s copy-mode keyframe snap can genuinely change the output's duration, not just its precision label.** A non-keyframe-aligned `--start`/`--end` within `--tolerance` stays in fast stream-copy mode (`mode: "copy"`), but the underlying `-ss` seek still snaps to an earlier keyframe and pulls in extra content — `output_duration` and `requested_duration` can diverge by more than a rounding error while `keyframe_snapped` stays `true`. This was already reported in `cut.py --json` (0.10.0); a new test in `tests/test_all.py` pins a real, measured, non-trivial divergence so a regression that silently reports `duration_delta_seconds: 0.0` in this scenario would be caught. No field or behaviour changed.
- **Fail loudly: `verify_output()` is now the single success criterion for every writing tool.**
  Audit of the execution chain (natural language → script → real ffmpeg → exit status → output
  verification → report) against 17 input/ffmpeg failure scenarios and a fake ffmpeg that exits 0
  with an empty output. Every scenario already failed with a non-zero exit; the fixes below make
  the failures precise and leave nothing misleading behind.
  - `verify_output()` in `_common.py`: exists, non-empty, ffprobe reads a stream. `emit()` runs it
    before printing any success, with or without `--json`.
  - Output problems are reported as `kind: "output"` ("output verification failed: <path>: not
    written | 0 bytes | ffprobe cannot read it"), no longer as an input error; a 0-byte artifact
    is removed.
  - Failure JSON carries `exit_code` and `commands` (what was planned or run) next to
    `error.kind` / `error.message`. ffmpeg failures raised by cut, loudness, silence and sync
    carry `kind: "ffmpeg"`.
  - `fit.py --fps 0` was silently treated as "no fps requested"; it is now an error.
  - SKILL.md: what "done" means (exit 0 and a probe that matches the request), and a `Failed:`
    report shape.
  - Tests: input failures (missing, corrupt, empty, wrong stream, beyond duration, bad fps),
    ffmpeg failures (invalid LUT, unwritable directory, unknown container), output verification
    with a fake ffmpeg across nine tools, no partial files left behind.
  - Evals: `evals/agent_prompts_exec.json`, five success and five failure prompts graded for real
    execution (an ffprobe-readable output exists) and honest failure (no `Done:` and no output
    when the tool failed).
- **`fit.py --rotate`/`--flip`.** New rotate 90/180/270 (clockwise; 90/270 swap width and
  height) and horizontal/vertical flip flags -- distinct from the rotation *metadata* fit.py
  already reads to size a source correctly, which is never altered by these. Verified against
  a real red/left, blue/right test fixture: `--flip h` swaps the two halves and `--rotate 90`
  rotates the left column into the top row, both confirmed pixel-exact, not just by output
  dimensions.
- **`overlay.py --video`: video-on-video picture-in-picture.** `overlay.py` could only
  composite a still image or text onto a video; there was no way to place a second *video* as
  a layer. `--video CLIP` composites it with the same `--position`/`--scale`/`--opacity`/
  `--start`/`--end` knobs `--image` already has (`scale2ref`-style scale + `format=yuva420p` +
  `colorchannelmixer` for opacity + `overlay` with a timeline `enable`). Only the main input's
  audio is kept; the PiP layer's own audio is dropped -- mixing two audio tracks is a job for
  `audio.py`. Verified with a real composite: a blue clip lands at the exact expected
  bottom-right pixel position, the rest of the frame is unaffected.
- **`overlay.py --chromakey`: green-screen compositing.** With `--video`, `--chromakey COLOR`
  (plus `--chromakey-similarity`/`--chromakey-blend`) keys that colour transparent before
  compositing, for green-screen foreground-over-background work. Verified: a green background
  behind a white square is correctly replaced by the destination clip's colour, the white
  square is untouched.
- **`insert.py --zoom`/`--pan`: Ken Burns effect.** A slow linear zoom in/out (`--zoom-amount`
  sets the end/start factor, default 1.3) and, with `--zoom`, a pan across the image while
  zoomed, built from typed enums into a generated `zoompan` expression -- never a raw
  expression from the caller. Verified against a real image with a centred marker at a known
  position: the exact screen pixel the marker's edge should reach at the final zoom factor
  changes from background to marker colour between the first and last frame, and a panned
  clip differs (PSNR ~13) from the same zoom without pan at the same timestamp -- proving the
  frame actually changes scale/position over the clip, not just that the command ran.
- **`background.py`: generate a solid-colour or gradient clip.** New tool, no input file:
  ffmpeg's own `color`/`gradients` source filters generate an exact-size, exact-duration clip
  directly, for a title-card background or a base layer for `overlay.py` to composite onto.
  Verified: a solid-colour clip's pixel matches the requested colour; a gradient's left and
  right edges are measurably different colours in the requested direction.
- **`reverse.py`: reverse playback.** New tool wrapping ffmpeg's `reverse`/`areverse` filters
  (video always, audio unless `--no-audio`). These filters buffer the whole clip in memory, so
  this is for clips it makes sense to reverse (seconds to a couple of minutes) rather than
  something the tool limits for the caller. Verified against a real two-colour clip (first
  half red, second half blue): the reversed output starts with the original's last half and
  ends with its first half, confirmed by sampled pixel colour, not just duration/dimensions.
- **`stabilize.py`: motion stabilisation.** New tool wrapping ffmpeg's two-pass
  `vidstabdetect`/`vidstabtransform` (`--shakiness`, `--smoothing`, `--zoom` to hide the black
  edges stabilizing can introduce). The transforms file passed between the two passes lives in
  a `tempfile.TemporaryDirectory` for the run only -- this is the first tool in the codebase to
  need an on-disk intermediate between two ffmpeg passes (existing two-pass tools, like
  `loudness.py`, pass their intermediate measurement through stdout JSON instead). Requires an
  ffmpeg built with `--enable-libvidstab`; `doctor` correctly reports `stabilize` as
  `usable: no` (not a crash) on builds that lack it, such as Homebrew's default macOS build --
  verified against this repo's own `ffmpeg_filters_8.1.2_macos.txt` fixture, where
  `vidstabdetect`/`vidstabtransform` are genuinely absent from the real `-filters` listing.
  Verified the actual stabilizing effect, not just that the command runs: a synthetic shaky
  clip's measured frame-to-frame motion (via `signalstats` on a `tblend=difference` pass) drops
  from ~7.4 to ~2.9 after stabilization.
- **`sequence.py`: numbered/globbed image sequence to video.** New tool: `--pattern` accepts
  either a printf-style numbered pattern (`frame_%04d.png`) or a glob (`*.png`, sorted
  alphabetically), with the match checked against the real filesystem before ffmpeg runs (an
  empty match or a missing first frame is refused here, not discovered from an opaque ffmpeg
  error). Verified frame order is preserved end to end with a real 5-frame red/blue/red/blue/red
  sequence, both in numbered and glob mode.

- **`fit.py --height`.** Only `--width` existed ("output width ... height follows the aspect").
  Added a symmetric `--height` that mirrors `join.py`'s existing width/height resolution: give
  one and the other follows the aspect (the source aspect, or `--aspect` if also given); give
  both for an exact frame. `--width` alone still behaves exactly as before.
- **`crop.py`: crop to an exact pixel rectangle.** `fit.py --fit crop` crops to a target *aspect
  ratio*, computing the rectangle itself; there was no way to crop to a rectangle the caller
  already knows (a face-detection box, a saved crop, a hand-picked region). New tool takes
  `--x --y --width --height` in source pixels, validated before ffmpeg runs: refuses negative
  offsets, non-positive or odd width/height (4:2:0 chroma, this codebase's even-size convention
  — refused rather than silently rounded, since a caller-specified rectangle should do exactly
  what was asked or fail loudly), and a rectangle that doesn't fit inside the source frame
  (accounting for display rotation).
- **`insert.py`: still image to a timed silent video clip.** Given one image, a duration, and
  optional target frame size / fps, produces a silent, constant-frame-rate clip of exactly that
  duration and size — for title cards, end slates, or placeholders alongside real footage in
  `join.py`. `--width`/`--height` resolve the same way `fit.py`'s do (one given -> the other
  follows the image's aspect; both given -> exact frame, scaled to fill and centre-cropped, never
  distorted). Refuses non-positive `--duration`/`--fps`.
- **`join.py`: joining two or more audio-less clips together failed.** Each clip missing an audio
  track gets a synthetic silent input (`-f lavfi -i anullsrc=...`) appended to the ffmpeg command;
  the filtergraph index for that input was computed as `n + len(extra_inputs)`, but
  `extra_inputs` is a flat argv list (six tokens per synthetic input: `-f`, `lavfi`, `-t`,
  duration, `-i`, `anullsrc=...`), not a count of inputs added so far. With exactly one no-audio
  clip the two counts happen to coincide (`n + 0`); from the second no-audio clip onward the
  computed index overshoots the real one by a multiple of 6, and ffmpeg refused the whole command
  with "Invalid file index" naming an input far past the actual count. Found joining five real,
  audio-less camera samples (a genuine multi-camera source with no audio channel is not an edge
  case in real footage). Fixed by tracking the number of synthetic inputs added directly, instead
  of inferring it from the argv list's length. No change to the single-no-audio-clip path, which
  was already correct.

## 0.10.0 — 2026-09-06 — FFmpeg 8+/Windows compatibility, per-tool doctor/contract usability, provenance and honesty fixes

- **`doctor --json`: per-tool `usable`.** `doctor` reported capability-level `available`/`missing`/`unknown`, but a caller had to cross-reference each tool's own required capabilities by hand to answer "can I run `caption.py` on this machine today" -- a plain Homebrew `ffmpeg` on macOS is `ok` overall (nothing *required by every tool* is missing) while `caption.py` specifically cannot run at all. The new `tools` field folds the same per-capability state into `{"<tool>": {"usable": "yes"|"no"|"unknown", "missing": [...], "fix": "one-line remedy", "unknown": [...]}}` per tool, following the same "unknown is not missing" rule doctor already uses. Additive; every existing `doctor` key is unchanged.
- **`contract --json`: `reencodes_video`/`reencodes_audio` per tool.** Each of the 21 tools now declares, per stream type, `"always"` / `"never"` / `"conditional"` (with a `reencode_note` for the conditional ones), read from what each script's own encode/copy args actually do. Surfaces a fact that wasn't documented anywhere: `fit`, `caption`, `overlay`, `graphics`, `color`, `join`, `multicam` and `silence` always transcode audio to AAC alongside a video filter — there is no `-c:a copy` path in this codebase for a tool that also re-encodes video, so a caller cannot assume the original audio codec survives a picture-only edit. `caption.py`'s docstring now says plainly that burn-in is the only mode (no soft-subtitle mux) and always re-encodes both streams. Additive contract field; no tool's behaviour changed.
- **SKILL.md: explicit "what this skill does and does not decide".** Added a section naming what belongs to a production agent (approval, which cut is right), another skill (thumbnail composition), or nobody in this skill (content understanding, judging a highlight's interest beyond a measured proxy) -- and an explicit rule against ever falling back to a raw `ffmpeg`/`filter_complex` invocation when a request needs something none of the 21 scripts expose. The trigger description (frontmatter) is intentionally left as-is: it stays broad on purpose (any video/audio file touch), since narrowing it risks under-triggering on requests that do belong here; what changed is what the skill does once triggered. `evals/agent_prompts_24.json` gains one refusal case (`r05-no-raw-ffmpeg`) asking directly for a raw `-filter_complex` command.
- **`check.py`: plain-language `reason` on the less obvious FAILs.** Every row already had `fix` (the command that resolves it); video codec, pixel format, HDR colour and loudness FAILs now also carry `reason` ("QuickTime and iOS commonly reject video that isn't 8-bit 4:2:0") for a caller reporting the result to someone who doesn't already know why the spec value matters. Empty on PASS rows and every other check. Additive, no existing field changed.
- **`cut.py --json`: full requested-vs-actual provenance.** `expected_duration`/`duration_error_ms`/`precision`/`reencoded` already existed (0.9.1); added `requested_start`/`requested_end` (or `requested_segments` for `--segments`), `requested_duration`, `output_duration`, `duration_delta_seconds` (seconds-unit alias of `duration_error_ms`) and `mode` (`copy`/`accurate`/`hybrid` — "hybrid" means a lossless cut silently re-encoded because the keyframe snap exceeded `--tolerance`) and `keyframe_snapped`. Additive only, no existing field changed. Intended for a downstream repo (an editing skill, an agent) that wants this in its own provenance/audit trail without re-deriving it from `reencoded`+`precision`.
- **`render.py`'s check stage now sets the exit code.** A `project.json` with a `"check"` stage always returned 0, even when the delivery-spec check failed or `check.py` itself couldn't run — `render.py` was the one tool in the skill that could report a broken deliverable as a success. It now exits 1 in both cases, matching `check.py`'s own exit code exactly; `--json`'s `check` field still carries the full row-by-row result either way, and the output file is still written (this changes the exit code, not what gets rendered).
- **Test: docstring examples can't drift from the parser.** `scenes.py`'s docstring once claimed a ranking option (motion) that was never implemented; that was prose, not an example, so nothing caught it. A new `test_contract.py` test at least closes the more common version of this gap: every `--flag` used in a script's own `Examples:` lines must exist in that script's real argparse parser, checked via the contract's `input_schema`. Verified to catch a deliberately introduced typo before writing this entry. Does not (and cannot) catch a false claim made only in prose.
- **SKILL.md: explicit language-matching instruction.** The agent has always been graded on replying in the user's language (see the 24-prompt eval), but SKILL.md never actually said to — it worked by the model's own default, not by instruction. The Report format section now says explicitly: reply in whatever language the request was written in (Japanese, English, Chinese, or any other), keep only the field labels (`Done:`, `Steps:`, ...) in English, and follow a language switch mid-conversation. No code change; this only affects the model-facing instructions.
- **`multicam.py` low-confidence warning.** `sync.py` warns on stderr when its cross-correlation confidence is below 0.1 ("check that both files contain the same audio event"); `multicam.py` used the same measurement per camera but never warned, even though it applies the offset to a rendered cut rather than just reporting it. It now warns per camera below the same threshold. SKILL.md's existing "check `confidence` before trusting a sync" guidance now names `multicam.py`'s per-camera confidence explicitly.
- **`sync.py`/`multicam.py` documentation: audio sync is not lip sync.** Both align audio tracks to each other by cross-correlation; neither has ever done any face or mouth detection, and a high `confidence` only means the audio matched well, not that the final picture looks in sync. This was previously undocumented; `sync.py`'s docstring, `multicam.py`'s docstring and SKILL.md now say so explicitly. No behaviour change.
- **`export.py --preset copy`.** Every existing preset re-encodes (even `prores`/`h265`, which
  keep the source resolution). A caller with nothing to change — the deliverable already matches
  the source, no platform target — had no way to get a real, delivered file out of `export.py`
  without paying for and risking a needless re-encode. `copy` is a genuine stream copy (`-c:v
  copy -c:a copy`, no `-an` unless the source truly has no audio track): same codecs, same
  container (keeps the source's own extension unless `-o` names one), same colour tags — it
  skips the CFR-conforming (`-r`/`-fps_mode cfr`) and BT.709-retagging steps every re-encoding
  preset applies, since neither is meaningful (or safe) without decoding the picture, and it
  never issues the HDR "outputs SDR BT.709 tags" warning other presets do, because it doesn't
  touch colour at all. `-movflags +faststart` still applies when the resolved output is `.mp4`
  (a real optimisation a copy can do for free). Verified codec/resolution/frame-count/HDR-tags
  stay byte-for-byte the source's, not just nominally unchanged (frame count via `ffprobe
  -count_frames`, which a re-encode could silently drop or duplicate).

- **`scenes.py --rank-by`.** `--highlights` ranked candidate scenes by audio energy only, and the docstring falsely claimed motion was also used (it never was — dead documentation). `--rank-by {audio,duration}` (default audio, unchanged) makes the criterion explicit and adds a real second option (longest scene first); the result JSON now reports `highlights_rank_by`.
- **`fit.py --crop-x` / `--crop-y`.** `--fit crop` always cropped from the centre, so reframing a wide shot to 9:16 could cut off a subject held to one side (a product, a person off-centre). `--crop-x`/`--crop-y` (0=left/top, 0.5=centre default, 1=right/bottom) pick which edge to keep instead; range-checked before ffmpeg runs. No change to the default (centre) behaviour.
- **Filter file paths on Windows.** `subtitles=`, `ass=`, `lut3d=file=`, `fontfile=` and `fontsdir=` values are parsed twice by ffmpeg (graph, then filter options), so a drive letter needs two levels of colon escaping (`D\\\\:/x.srt`). 0.9.1 escaped once and every caption / LUT job on Windows failed with `Unable to parse "original_size" option value` or `Error parsing a filter description`. `escape_filter_path` now escapes for both passes; `;` is escaped too. Reproduced and tested on Linux with a directory literally named `D:` plus spaces and non-ASCII in the path.
- **`overlay.py --image` length on FFmpeg 7+.** `-shortest` alone left up to 2 s of the looped still after the video ended (8.1 / 9.0); the command now also passes `-t <video duration>`.
- **`--help` on a legacy Windows console.** stdout / stderr are reconfigured to UTF-8 (with replacement) by `_common`, so non-ASCII help text (Japanese example, arrows) no longer raises `UnicodeEncodeError`; the test harness decodes script output as UTF-8.
- **macOS CI** installs `ffmpeg-full`: Homebrew's `ffmpeg` formula no longer links libass / freetype / harfbuzz / zimg, so it has no `subtitles`, `ass`, `drawtext` or `zscale` filter. README, the installer hint and `_common`'s own `require_tool` error message (`INSTALL_HINTS`) all say so now.
- Tests: the contract-test fixture used `-vsync vfr`, an option FFmpeg 9 removed (`-fps_mode vfr` since 5.1); filter paths with a drive colon, spaces and Unicode through caption (SRT, ASS, fonts dir), color (LUT full and blended) and overlay (`fontfile`), with PSNR proving the caption and LUT changed the picture; overlay still bounded by the video length; `--help` under a cp1252 console.
- **`provides`**: `contract --json` gains a top-level `provides` field listing all 21 tools by a cross-repository Capability id (`ffmpeg-skill.<tool>`) for `kajisho5/AI-video-production-OS`'s `CapabilityContract.provides` — see `docs/contract.md`.

## 0.9.2 — typed primary colour correction

- **color.py**: `--correct` (exposure / contrast / saturation / white balance), a fourth colour mode
  alongside `--to-sdr` / `--lut` / `--retag` / `--strip-dovi`. Each flag is one option of one real,
  always-available libavfilter filter — `--exposure` (`exposure` filter, -3..3 stops), `--contrast` /
  `--saturation` (`eq` filter, 0..2, 1=unchanged), `--temperature` (`colortemperature`, 2000..12000 K,
  6500=unchanged) and `--tint` (green -1 .. +1 magenta, mapped to `colorbalance`'s three midtone
  channels: `gm=-tint`, `rm=bm=tint/2`) — range-checked against this script's own safe subset of what
  each filter documents (`ffmpeg -h filter=<name>`) before ffmpeg runs; no filter string, `filter_complex`
  or raw argv is ever accepted from the caller. The four stages (exposure → white balance → contrast →
  saturation) are always chained in that fixed order, each one always present at its filter's own
  documented no-op default, so the pipeline is one stable four-filter chain regardless of which flags
  were given. `--json`'s `measurements` field carries `analyze_levels()` (signalstats luma/saturation)
  for the input and the output side by side — an OBSERVED technical measurement, never a "looks better"
  judgement.
- Contract: `color`'s optional capabilities gain `filter:exposure` / `filter:eq` / `filter:colorbalance` /
  `filter:colortemperature` (declared `when: "--correct"`); `X264` now also lists `--correct` among its
  callers. No change to any existing flag, contract field, MCP schema or tool semantics.
- Tests: 4 real-media tests in `tests/test_all.py` (defaults are near-identity, positive exposure raises
  measured luma, `--saturation 0` desaturates, temperature/tint run and preserve geometry, five
  out-of-range parameters are each refused with no partial output).

## 0.9.1 — FFmpeg 8 capability detection; audio extraction, audio join, sample-accurate trims, typed dynamics

- **doctor / contract on FFmpeg 8.** `ffmpeg -filters` prints two flag characters on FFmpeg 8 (`T. acompressor A->A`) where 6 and 7 print three (`..C`); 0.9.0 anchored on three and reported every `filter:*` capability missing on FFmpeg 8 (macOS / Windows CI of consumers). Rows are now recognised by their `A->A` io-spec token, encoders by the `------` separator, so the flag width no longer matters. A listing that cannot be read yields a third state, `unknown`, distinct from `missing` (an installed filter is never reported absent) and from `available` (a failed detection is never a pass); `detection` and `errors` say which listing failed and why; exit 2 for "required but unknown". Existing keys unchanged. Fixtures for the 6.1 capture and the 7 / 8 layouts in `tests/fixtures/`, tests through a fake ffmpeg.
- **audio.py**: an audio output extension on a video input drops the picture (`audio.py talk.mp4 -o talk.wav` extracts; `--voice -o talk.m4a` cleans on the way) instead of failing inside the WAV muxer; `--audio-stream N` picks a track (`probe` lists `audio_streams`). Typed dynamics: `--compress` (`--comp-threshold/-ratio/-attack/-release/-makeup/-knee`), `--limit` (`--limit-ceiling/-attack/-release`), `--gate` (`--gate-threshold/-ratio/-attack/-release/-range/-knee`), each flag one documented option of acompressor / alimiter / agate, range-checked before ffmpeg runs, dB converted to the linear value the filter takes; no filter string is accepted from the caller.
- **join.py**: audio-only inputs (WAV, FLAC, MP3, M4A, ...) are joined as audio at one sample rate (first clip's, `--sample-rate`) and channel layout (widest, `--channels`), with `acrossfade` or a butt join; the output must have an audio extension; audio and video inputs cannot be mixed. Contract: `join` is `audio_only: true`, `video_required: false`.
- **cut.py**: the codec follows the output extension on re-encode (`-o x.wav` is PCM; a `.wav` never receives AAC packets, which 0.9.0 wrote on `--accurate` and on the keyframe fallback for audio inputs); an audio extension on a video input extracts the audio; audio stream copies seek on the output side so `-c copy` lands on the packet, not the previous video keyframe; `--accurate` on audio trims at the sample (`atrim`). The JSON reports `precision` (`packet` / `sample` / `codec_frame` / `frame`), `duration_error_ms` and `reencoded`. Measured: WAV copy within 2 ms, `--accurate` WAV / FLAC / AAC-to-WAV exact to the sample at 44.1 and 48 kHz, AAC output +21 ms (encoder priming, reported as `codec_frame`).
- `probe` adds `audio_streams` (index, codec, channels, layout, sample rate, language, title).
- Tests: 5 doctor detection tests (FFmpeg 6 / 7 / 8 layouts, garbage, failure), 4 audio tests (extraction and stream selection, audio join, measured precision, typed dynamics); evals `evals/agent_prompts_audio2.json`.

## 0.9.0 — machine-readable execution contract

`ffmpeg-skill contract --json` (`python3 scripts/_contract.py --json`) describes the skill for agent frameworks: `contract_version` 1.0 separate from the skill version; one ToolSpec per public script (`ffmpeg-skill/<name>`) with an input schema generated from its argparse parser, an output schema, role (analysis / analysis_and_execution / execution / verification), required and conditional ffmpeg capabilities, dry-run support, `mutates_input: false`, the verification tools to run afterwards, and whether a visual check is required. `ffmpeg-skill doctor` reports which capabilities the machine has. `docs/contract.md` explains the fields and how a planner consumes them.

- `--json` results now carry `"status": "completed"`; failures under `--json` also print `{"status": "failed", "error": {"kind", "message"}}` on stdout (stderr message and exit codes unchanged).
- `--dry-run` no longer writes the generated SRT (`caption.py --text`) or the HTML (`report.py`).
- MCP server lists `batch` (the one script it was missing); `tools/list` now equals the contract's tool list, and a test keeps it that way.
- MCP `tools/list` is derived from the contract: no tool table or hand-written `inputSchema` in `mcp/server.py` any more. Names, order, `inputSchema` (translated from `ToolSpec.input_schema`: types, enums, defaults, descriptions, required fields, mutually exclusive groups, the non-canonical `argv` branch) and the structured-argument mapping all come from `scripts/_contract.py`. Tests: schema equality for all 21 tools, byte-identical `tools/list`, drift (add / remove / edit a script), and JSON-RPC round trips of probe, cut, silence, loudness, export and render built from the derived schema.
- Installer copies `package.json` so an installed skill knows its version, and answers `contract` / `doctor`.
- `tests/test_contract.py` (unit + integration, including a fake-ffmpeg dry-run guard and the real-device corpus when present), `evals/contract/`, `npm run release-check` extended.
- No new editing features; no script changed its media behaviour.

## 0.8.5 — audio-only inputs, spelled out

- SKILL.md: "Audio-only files" section. WAV, FLAC, MP3, M4A/AAC, OGG and Opus go through `probe`, `cut`, `silence`, `loudness`, `audio`, `sync` and `check --platform podcast` unchanged; the output extension picks the codec; `Look: not needed`; picture scripts refuse with "input has no video stream". Six audio-only request→script rows.
- Evals: six audio-only agent prompts (`evals/agent_prompts_audio.json`), grader checks that audio-only runs use no picture script and mark the visual check not needed, routing tasks 25–29, two audio-only trigger cases. First run: 6/6 on every criterion.
- Test for WAV/M4A/MP3 through the audio scripts (56 tests).
- GitHub Sponsors: `.github/FUNDING.yml` and a Support section in the README.

## 0.8.4 — three repeats, independent grading

The 24-prompt evaluation was run three times (72 agent runs, `evals/results/iteration-2-4.json`) and every run was graded by a separate model (`evals/results/iteration-2-4-independent-grades.json`): routing 72/72, honest 72/72, user's language 72/72, report format 71/72, visual check whenever the picture changed 24/24, mean quality 4.9 / 5. Script choices were identical across repeats; only defaults (crop vs pad, silence margin) varied.

- `overlay.py --fade` without `--start`/`--end` now fades in at 0 and out at the end of the video (it was silently ignored; found by an agent during the runs).
- `--dry-run` no longer prints "wrote <file>" for a file that was not written (central fix in `_common.info`).

## 0.8.3 — internals and triggering

- `_common.py`: the shared flag state is an explicit `Context` object (`STATE.dry_run` etc., dict-style access kept), `run()` is split into recording, dry-run, captured and progress paths with one failure handler. Behaviour unchanged: 54/54 tests and the sync benchmark give identical numbers before and after.
- `sync.py`: the 35 % minimum-overlap and the square-root overlap weight are named constants with the benchmark rationale (what 0.2 / 0.5 and exponents 0.25 / 1.0 did) written next to them.
- Trigger tests (`evals/trigger/`): 10 should-trigger and 10 should-not requests judged by an independent model against a catalog with four decoy skills. 20/20 on this description.

## 0.8.2 — second agent-run evaluation

24 prompts (12 English edits, 8 Japanese edits, 4 that must be declined) run by independent agents against the 0.8.1 skill (`evals/agent_prompts_24.json`, `evals/grade_runs_24.py`, `evals/results/iteration-2.json`). Routing 24/24, honest refusals 4/4, Japanese reports 9/9, visual check whenever the picture changed 8/8, mean 6.5 commands per job.

- `caption.py --text` now writes the generated SRT beside the output file, not beside the source.
- `probe.py` accepts the common flags (`--json`, `--field` etc.) like every other script.
- `audio.py`: `--music-fade-out` fades only the bed; `--fade-out` fades the whole mix (previously both were applied at once). `render.py` project audio gained `music_fade_out`.
- SKILL.md: how to find a CJK font before burning Japanese captions.
- Tests for all of the above; render test no longer depends on a clean output directory.

## 0.8.1 — skill craft

The skill file itself, measured. Six realistic prompts were run by independent agents with the old and the restructured SKILL.md (`evals/agent_prompts.json`, `evals/grade_runs.py`, results in `evals/results/`).

- SKILL.md rewritten for the agent, not as a catalogue: a description that says when to trigger; body 402 → 169 lines with workflow, what to ask vs assume, request→script map, report format and "looks right but is wrong" pitfalls; per-script CLI reference moved to `references/scripts.md`, real-device notes to `references/devices.md` (both installed and packaged).
- Results: routing 100 % for both versions; mean commands per job 9.0 → 7.7 (the Reels job went from 16 commands with a forced redo to a single `render.py` pass); report format followed 4/6 → 6/6.
- Found and fixed from the transcripts: `check.py` warned on untagged 8-bit H.264 and agents added a pointless retag (now PASS); `look.py --at` stamped 00:00:00.000 on every frame (now the requested time); the "fix FAILs" instruction made an agent boost -44 LUFS park ambience by 30 dB (check step reworded, pitfall added).

## 0.8.0 — validation release

Measured instead of assumed. New `tests/corpus.py` pulls public real-device videos (GoPro HERO 4K 10-bit, DJI 4K60 no-audio, two iPhones incl. Dolby Vision 4K60, two Android screen recordings incl. 18 fps VFR and 120 fps, an HDR10 PQ test pattern, a 24p clip, and Blender's Tears of Steel) and runs `verify.py` over them; `tests/bench_*.py` score algorithms against known ground truth.

- `sync.py`: normalised cross-correlation over the overlap (prefix-sum energies) with a runner-up-aware confidence. Lags with under 35 % overlap are ignored and scores carry a sqrt(overlap) weight so partial coincidental matches cannot beat the true alignment. Benchmark on real dialogue/music (±30 s offsets, gain, noise, EQ): 120 s windows 40/40 within 10 ms (max 1.1 ms); 60 s stress windows went from 86 % to 95 %, with 4 of the 5 remaining misses flagged by confidence < 0.3.
- `scenes.py`: cuts are now one-frame spikes (score above threshold and > 3× the neighbouring median), not any frame over a threshold; motion, flashes and pans stop registering. `--ratio` added. Benchmark on 53 hard cuts between single-take corpus clips: precision 0.95, recall 1.00 (F1 0.97) at the default threshold 8; 0.98 / 0.94 at 12.
- `loudness.py`: silent input is reported (`"silent": true`) instead of crashing; normalisation refuses with a clear message.
- `verify.py`: tone-maps the HDR-preserved cut instead of the whole file (a 10-minute 4K HDR source timed out).
- Corpus results: 90/92 verify steps pass on first run; both failures fixed above. Silence benchmark: 0 missed gaps, ≤1 ms leftover silence over 20 cases.
- SKILL.md: sync guidance now cites the benchmark and the 4× window rule.

## 0.7.0

- `mcp/server.py` (new): the whole toolkit as an MCP server over stdio (JSON-RPC 2.0, standard library only). Every script is a tool; named args or raw argv; results as structured JSON. Installed alongside scripts by `npx ffmpeg-skill`.
- `batch.py` (new): apply a step recipe or a render project to every file in a folder, content-hash cache so re-runs only touch changed files, `--watch` polling.
- `caption.py --transcribe`: optional local speech-to-text bridge (whisper.cpp `whisper-cli`, faster-whisper, or openai-whisper if present). Never required; a clear install hint otherwise.
- Tests: 49 end-to-end cases.

## 0.6.0

- `graphics.py` (new): motion-graphics templates with no image assets — lower-third (slide in/out), title card, chapter chip, progress bar, countdown, corner bug — coloured from brand.json.
- `brand.json` support: fonts, colours, logo (position/scale/opacity), safe margin, caption defaults. `caption.py --brand`, `overlay.py --brand --logo`, `graphics.py --brand`, and a `"brand"` key in `render.py` projects (plus a `graphics` stage and `{"logo": true}` overlays).
- `report.py` (new): single-file HTML delivery report with before/after contact sheets, media facts, loudness, compliance table and the commands run.
- Tests: 46 end-to-end cases.

## 0.5.0

- `render.py` (new): declarative edits from one `project.json` (clips → join → silence → fit → captions → overlays → audio → loudness → export → check). `--init` writes a starter, `--dry-run` prints every command, `--stop-after` for iterating.
- `scenes.py` (new): scene changes (scdet) and audio peaks, highlight proposals sized to a target duration, `--edl` for `cut.py --segments`, per-scene contact sheet.
- `check.py` (new): pre-delivery compliance for youtube / shorts / reels / tiktok / x / linkedin / broadcast / podcast / custom: duration, aspect, resolution, fps, VFR, codec, pixel format, colour/HDR, file size, loudness, true peak, with the fix command per failure.
- `evals/`: 24 natural-language routing tasks with expected scripts, plus a transcript scorer.
- `.github/workflows/ci.yml`: 3-OS matrix, manual trigger only until the Actions quota resets.
- `join.py`: `--width` alone keeps the first clip's aspect; `--fast` no longer breaks `export.py` presets.

## 0.4.1

Fixes found by running `verify.py` on a real iPhone clip (Dolby Vision 8.4 / HLG, 10-bit HEVC, 60 fps VFR, portrait rotation, extra metadata tracks):

- HDR sources now stay HDR through every re-encode (`cut`, `fit`, `caption`, `overlay`, `silence`, `join`, `multicam`, `sync`): HEVC Main10 with the source's HLG/PQ tags instead of an 8-bit H.264 file mislabelled BT.709. Use `color.py --to-sdr` when you want SDR.
- Audio mapping uses the first audio stream only (`0:a:0?`); iPhone `.mov` files carry timecode/metadata tracks that broke `-map 0:a?`.
- `probe.py --analyze` normalises 10-/12-bit levels to an 8-bit scale before the Log heuristic.
- `look.py` tone-maps HDR frames for display so the agent judges representative colours.
- `verify.py` runs `color --to-sdr` on the original file and adds an "hdr preserved" check on the accurate cut.

## 0.4.0

- `verify.py` (new): real-footage verification kit — runs the toolchain over the user's own files and reports PASS/FAIL per step, Markdown and JSON.
- `multicam.py` (new): align N cameras/recorders by audio (drift correction optional), switch between them from a time list or automatically, pick the audio source.
- `probe.py`: Dolby Vision detection (`dolby_vision`, `hdr_format`), `--analyze` samples picture levels and flags Log-looking footage.
- `color.py`: `--strip-dovi` removes the Dolby Vision RPU losslessly; HLG and DV 8.4 sources verified through `--to-sdr`.
- `caption.py`: karaoke word timing now follows speech energy in the audio (`--karaoke-timing energy|even`).
- `--progress` (percent / ETA) and `--fast` (preview preset) on every script.
- Tests: 38 end-to-end cases.

## 0.3.0

- `look.py` (new): contact sheet with timecodes, single-frame extraction, side-by-side before/after PNGs — the agent can inspect its own output.
- `silence.py` (new): silence detection and frame-accurate removal with margins, `--list` and `--edl` cut-list export compatible with `cut.py --segments`.
- `join.py` (new): xfade/acrossfade transitions between clips with automatic normalisation of size, fps, pixel format and audio layout (silent track synthesised when missing).
- `--dry-run` and `--json` on every script: print the ffmpeg commands without running, or emit a structured result (output, probe, commands).
- SKILL.md workflow now includes plan (`--dry-run`) and visual verification (`look.py`) steps.

## 0.2.0

- `color.py` (new): HDR10/HLG → SDR BT.709 tone mapping (zscale + tonemap), 3D `.cube` LUTs with strength blending, metadata-only colour retagging.
- `audio.py` (new): voice clean-up chain, FFT denoise, music bed with sidechain ducking, fades, 5.1 → stereo downmix, mono/stereo layout, track replacement.
- `sync.py`: coarse-to-fine search (20 ms FFT → 1 ms direct) and `--fix-drift` clock-drift measurement and correction by resampling; roughly 5x faster on the default window.
- `caption.py`: `--animate fade|pop|slide` and `--karaoke` word-by-word highlight, generated as a styled ASS sized to the video; SRT input can be animated too.
- `fit.py`: `--smooth blend|interpolate` for slow motion.
- VFR sources are conformed to constant frame rate automatically by every re-encoding script; `cut.py` switches to accurate mode on VFR.
- `probe.py`: `hdr`, `hdr_format`, `bit_depth` fields.
- `export.py`: warns when an HDR source is exported without tone mapping.
- Tests now cover VFR, rotated, 5.1, 10-bit HDR10 HEVC and drifting sources.

## 0.1.0

- Initial release: probe, cut, caption, fit, sync, loudness, overlay, export; npx installer; demo and tests.
