# Cut a conversation from several takes

`video-editing/takes` runs in the local CLI. It accepts a single JSON request or
`- --json` with the request on stdin. Check `contract --json` under `integrations`
before using it. A successful command and editorial approval are separate results.

## Read the footage

Run from the folder containing the sources.

```sh
ffmpeg-skill video-editing/takes '{"action":"prepare","sources":{"A":"a.mp4","B":"b.mov"},"transcripts":{"A":"a.json","B":"b.json"},"suggest":true}' --json
```

* Omit transcripts for inventory alone. Use `"listen":true` to transcribe missing
  takes with the local speech model and the same cache as `edit`. Install that
  model with `ffmpeg-skill setup speech` if needed. Optional `language` and
  zero-based `audio_track` select the language and sound. The track is retained
  in the EDL. No API key, network transcription or Python helper is used.
* Import Scribe word JSON or a list of segments with word timestamps. Each
  word needs `text` or `word`, `start` and `end` in seconds. Optional
  `speaker_id` and `type` preserve speakers and audio events. Local speech
  recognition alone does not supply the speaker labels and events of Scribe.
  Review the original recording for missing syllables and fillers.
* Each run has its own folder inside `edit/` (override with `edit_dir`).
  Read `takes_packed.md` for repeated phrases, mistakes and required moments.
  Lines split at speaker changes and gaps of at least `silence` seconds (default
  0.5). Recorded gaps between words can contain other sounds.
* `suggest` uses the existing English and Japanese filler lexicon to propose
  retained ranges, in take ID order. It skips takes without words and needs
  non-overlapping word timestamps in the other takes. Review and reorder these candidates, especially laughter, intentional
  pauses, false starts and overlapping speakers. Otherwise `ranges` starts empty.
* To inspect a small window, use the source and its transcript, for example
  `{"action":"timeline","input":"a.mp4","start":1,"end":4,"transcript":"a.json"}`.
  The result is a PNG with a filmstrip, waveform, time labels, gaps and available
  speaker and word labels. Use narrower windows for crowded labels. The window
  must be within the picture and 0.04 to 120 seconds long. Audio defaults to
  track zero. Use `audio_track` to inspect another.

## Plan and agree

Keep the prepared EDL's source hashes and timing files. A changed source requires
a fresh preparation. Paths in an EDL resolve from its folder. Here is a standalone
example for an existing `edit/edl.json` using `edit/transcripts/A.json` and
`edit/transcripts/B.json`.

```json
{
  "sources": {"A":"../a.mp4","B":"../b.mov"},
  "ranges": [
    {"source":"B","start":1,"end":4,"beat":"question"},
    {"source":"A","start":0,"end":6,"grade":"neutral_punch"}
  ],
  "grade":"auto",
  "padding":0.08,
  "fps":"30000/1001",
  "overlays":[{"file":"title.mov","start_in_output":1.5,"duration":1}],
  "subtitles":"auto",
  "captions":{"font":"Arial","size":18,"margin":35}
}
```

```sh
ffmpeg-skill video-editing/takes '{"action":"plan","edl":"edit/edl.json"}' --json
```

Use the EDL path returned by prepare if starting from a generated EDL. The plan
lists the actual start, end, output time and number of frames of each range.
A range touching a word includes it in full. Padding is 0.03–0.2 seconds where
space permits. Frame rounding must preserve the word. Missing timing is marked
in the plan. No word protection is possible for an untranscribed source.
Check the order, omissions, aspect, pacing, approximate duration, grade,
graphics and caption style with the person requesting the edit.

## Work from a shoot folder

    ffmpeg-skill video-editing/takes '{"action":"prepare","directory":"shoot","listen":true,"suggest":true}' --json
    ffmpeg-skill video-editing/takes '{"action":"timeline","input":"shoot/A.MP4","start":0,"end":3,"n_frames":10}' --json

Choose `directory` or `sources`. Folder scans include visible MP4, M4V, MOV,
MKV, AVI, WebM and MXF files at the top level, skipping links and subfolders.
Duplicate stems require explicit IDs. The default preparation folder here is
`shoot/edit`. Add `"reuse_transcripts":true` to reuse `edit/transcripts/A.json`
for `A.MP4` (track zero) or `A.track1.json` for track one. Explicit transcripts
take priority. Verify imported timestamps against the footage. A bare
transcript has no source fingerprint. With `listen`, a track below -60 dBFS
is skipped before starting the listener. Check `warnings` and available tracks.
Automatic subtitles can include shots with measured digital silence alongside
transcribed speech. A quiet signal alone cannot establish silence.

Timeline images have 8 columns by default, selectable from 2 to 16.
Shading and `gaps` show gaps of at least 400 ms in the timed entries. Listen
for reactions and breaths there. Check adjacent frames before shortening
a pause or a speaker handoff. Mark false starts, compare alternative readings
and preserve the reason for the selected take in `ranges[].reason`.

## Time graphics and sound to the edit

The EDL accepts version 1, `beat`, `quote` and `reason` on each selection.
Optional `total_duration_s` is a cross-check. `plan` reports `duration_matches`
and `render` refuses a discrepancy over one output frame. Recheck the edit
after word padding or frame rounding. An explicit `canvas` overrides the
quality preset's dimensions, including in draft. Both dimensions must be
even and between 16 and 4096. Use paths relative to the EDL or absolute
paths. For `edit/edl.json` use `title.mov` to read `edit/title.mov`.

Merge these fields into an EDL with at least three spoken words.
Choose a word with room on both sides for the graphic.

```json
{
  "canvas":[1080,1920],
  "overlays":[
    {"graphic":{"template":"lower-third","name":"Alex","title":"Host"},
     "land_on_word":2,"reveal":0.4,"duration":2}
  ],
  "mix":{
    "music":{"file":"bed.wav","gain_db":-14,"duck_db":12,"fade_out":0.8,"loop":true},
    "effects":[{"file":"click.wav","land_on_word":2,"gain_db":-6}]
  }
}
```

* `land_on_word` counts spoken words from zero **after** cutting and reordering.
  Audio events do not count. Recheck word indices after changing selections.
  `reveal` starts the overlay that many seconds before the word. Alternatively,
  use `start_in_output` for an overlay or `at` for an effect in output seconds.
* Use a local `file` for a rendered animation. Set `"still":true` to hold its
  first frame, including a transparent PNG. For a native animated plate use
  `graphic` in its place for 0.5–60 seconds. Templates include `lower-third`
  (name, optional title), `title` (title, optional subtitle), `chapter` or `bug`
  (title), and `sticker` (text). These use `graphics` and retain the transparent
  `graphic-N.mov` for review. Use a canvas of at least 64 pixels per side.
* Supply local audio you have permission to use. The optional bed defaults
  to -14 dB. `duck_db` (0–60) reduces the bed under speech.
  `fade_out` is in seconds. Gains range from -96 to +24 dB. Up to 16 effects
  of at most 30 seconds each use the first stereo sample above -30 dB relative
  to that effect's peak. Inspect `mix.effects` for the delay or leading trim
  at 48 kHz. Silent effects are rejected. Effects end at the end of the edit.
  Ducking shares the audio tool's speech detector. The mix remains floating
  point through to the mastering pass, even for coincident peaks. Normalization
  runs once on the full mix. Hot mixes receive a uniform gain reduction before
  measurement to stay within the loudness filter's input range. See
  `pre_master_attenuation_db` in the review. If you disable normalization,
  allow headroom for summed peaks.

## Render, inspect, resume

```sh
ffmpeg-skill video-editing/takes '{"action":"render","edl":"edit/edl.json","approved":true,"quality":"preview","inspect":true,"note":"Keep both answers"}' --json
```

* After agreement set `approved` to true. Use `draft` for speed, `preview` for
  review and `final` for delivery. The first selected picture supplies the aspect
  and default rate. The long edge is 1280 pixels for draft and 1920 otherwise.
  Other shapes fit with bars. Use an explicit fps for variable-rate sources.
* Each shot receives its own grade and 30 ms sound fades. Video-only shots
  receive silence. The intermediate join copies H.264 and PCM streams. With
  overlays or captions, intermediate picture compression is lossless. Allow
  extra temporary space for this. Each path has one lossy picture encode. The
  composite places each overlay at its output time, then burns the subtitles.
  The master contains one picture and one stereo AAC track. Keep original
  files for alternate sound, embedded text, data streams and HDR delivery.
  HDR input needs FFmpeg with zscale and tonemap for SDR output. Use libx264,
  libass and a font with the required glyphs. The existing two-pass loudness
  tool targets -14 LUFS and -1 dBTP. Use `"normalize":false` for silent footage
  or to skip normalization.
* Grades are `none` (default), `auto`, `subtle`, `neutral_punch`,
  `warm_cinematic` or numeric settings such as `eq=contrast=1.1:saturation=0.98`.
  Custom executable filters are outside the EDL. For other looks prepare a
  graded source first. Capture the approved file in the source hashes.
* Use `subtitles:"auto"` with timed words, a path to an output-timed SRT, or
  omit subtitles. Automatic captions use invisible word joiners to protect literal
  angle brackets, braces and backslashes from subtitle markup. Auto creates uppercase pairs, splitting at pauses, speaker
  changes and punctuation, allowing a third word for very fast speech. Set
  `captions.words` and `captions.uppercase` to override grouping and case.
* For animation, agree on content, size, timing and alpha at each placement.
  Use the existing optional Remotion or HyperFrames integrations, or supply
  a compatible pre-rendered asset from Manim or PIL. Independent assets may
  be made concurrently if authorized. Supply overlay files at output size.
  They start at the top left. Their audio is excluded.
* Every render gets a fresh directory beside its EDL. Read `timeline.json`,
  `project.md`, the optional `master.srt` and the video. The command counts
  decoded frames and compares picture and sound duration. Each join has
  a PNG from the **rendered video** covering up to 1.5 seconds either side.
  Compare the stereo sample peaks within 1 and 10 ms of the join.
  `check_audio` flags a high central peak for listening. This heuristic cannot
  establish that a cut sounds good. Keep `needs_review` until the edit has been
  watched and heard. Inspect subtitle coverage, visual continuity, pops, word
  endings and the start and end of every overlay.
* Read the returned `evidence` file (`review.json`). With `"inspect":true`,
  check the first and last two seconds and three intermediate samples
  (one sample for videos up to two seconds). Each range gets an RMS reading
  measured on the delivery. Check silence and sections 15 dB or more below
  the loudest. Check integrated loudness outside -14 ±1 LUFS and true peak
  above -1 dBTP. Nonfinite readings become null and require review.
* Each revision keeps the input EDL as `edl.snapshot.json`. To revisit it,
  copy it under a fresh name beside the original EDL so relative paths work.
  To carry the selected revision's notes forward, pass its `project.md` path
  as `previous` in the next render request. The new `project.md` includes the
  prior history and this revision's decisions. Earlier files stay untouched.
* Record the user's decisions and corrections in the chosen revision's notes.
  Reopen its parent EDL for changes. Re-render only within the approved brief,
  up to three correction attempts before reporting unresolved issues. Review
  the final render again. A preview never overwrites an earlier selection.

## Scope and credit

Adapted from [Browser Use's video-use](https://github.com/browser-use/video-use/tree/43cfc566833548093455c9d4a46bd69913b7e552)
under the [MIT license](../LICENSE). This is a Rust implementation of the
local workflow. It accepts the fields above, rejects unknown fields and does
not execute the upstream helpers. The agent chooses takes, directs animation,
reviews results and maintains the editorial history. External transcription,
VPS hosting, chat bots and automatic sub-agent dispatch are outside the CLI.
