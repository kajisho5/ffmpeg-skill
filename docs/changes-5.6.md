# What came into ffmpeg-skill 5.6

Keep using `edit` for an ordinary edit and `render` for a render project. The same executable now also
handles a conversation across takes, and many of the operations of 19 skills that the author of ffmpeg-skill had published
one by one, each in a repository of its own. What is built in needs none of those repositories. For what is marked open in
[the list](legacy-commands.md), keep the skill it came from.

## The 19 skills

Each is still there to read, and each was made by the author of ffmpeg-skill.

| Repository | What it was for |
|---|---|
| [audio-production-skill](https://github.com/kajisho5/audio-production-skill) | mixing, music, ducking and loudness |
| [color-grading-skill](https://github.com/kajisho5/color-grading-skill) | colour, looks and matching cameras |
| [detection-skill](https://github.com/kajisho5/detection-skill) | faces, text and objects in the picture |
| [diarization-skill](https://github.com/kajisho5/diarization-skill) | who speaks when |
| [dubbing-skill](https://github.com/kajisho5/dubbing-skill) | narration and dubbing in time with the picture |
| [hyperframes-skill](https://github.com/kajisho5/hyperframes-skill) | HTML scenes as video |
| [ingest-skill](https://github.com/kajisho5/ingest-skill) | copies from camera cards, checked |
| [media-analysis-skill](https://github.com/kajisho5/media-analysis-skill) | measuring picture and sound |
| [motion-graphics-skill](https://github.com/kajisho5/motion-graphics-skill) | titles and moving graphics |
| [nle-bridge-skill](https://github.com/kajisho5/nle-bridge-skill) | timelines for other editors (EDL, OTIO) |
| [qc-skill](https://github.com/kajisho5/qc-skill) | checks before delivery |
| [remotion-ffmpeg-skill](https://github.com/kajisho5/remotion-ffmpeg-skill) | Remotion graphics on footage |
| [slide-sync-skill](https://github.com/kajisho5/slide-sync-skill) | slide changes in a talk |
| [sound-design-skill](https://github.com/kajisho5/sound-design-skill) | sound effects and atmosphere |
| [subtitle-skill](https://github.com/kajisho5/subtitle-skill) | subtitle files and their layout |
| [thumbnail-skill](https://github.com/kajisho5/thumbnail-skill) | thumbnails |
| [transcription-skill](https://github.com/kajisho5/transcription-skill) | speech to text |
| [video-editing-skill](https://github.com/kajisho5/video-editing-skill) | cutting and joining |
| [voice-enhance-skill](https://github.com/kajisho5/voice-enhance-skill) | clearer voices |

## Maintenance updates

- 5.6.2 distinguishes missing measurements and dependencies from valid scores and bad requests.
- 5.6.3 improves shot boundaries and recovery after a brief face occlusion. Framing reports
  describe sampled observations and planned positions. They cannot certify every rendered frame.
- 5.6.4 adds [speaker switches and subtitle clocks](interview.md). Supply speaker positions
  and either turns or saved inference output. See the [legacy command lookup](legacy-commands.md)
  for the 19 upstream contracts and known gaps.
- 5.6.5 adds [isolation guidance](../SECURITY.md#untrusted-uploads) and protects custom
  model directories on uninstall.

## From video-use to a local edit

Suppose you recorded the introduction three times and the answer twice. Compare the readings, put the
selected lines in order, then land a title on the first word of the answer. The local CLI implements the
workflow of [video-use](https://github.com/browser-use/video-use/tree/43cfc566833548093455c9d4a46bd69913b7e552)
in Rust. Each row below is an action of `video-editing/takes`.

| The job | Action | What to review |
|---|---|---|
| Inventory a folder, import timed words or transcribe missing takes | `prepare` | Audio track, gaps, candidate ranges and warnings |
| Transcribe one take locally | `listen` | Word times and quiet tracks |
| Compare repeated lines without opening the videos | `pack` | Each reading with the source ID and time range |
| Check a pause or a handoff | `timeline` | Frames, waveform and word positions |
| Choose a look | `grades` | Luma, saturation and suggested settings |
| Check a selection before encoding | `plan` | Word edges, frame counts and any overrun |
| Give an animator the edited clock | `export` | Word and overlay frames, SRT and optional dialogue peaks |
| Write and check a revision | `render` | Decoded joins, overlays, levels, notes and a snapshot |

```sh
ffmpeg-skill video-editing/takes '{"action":"prepare","directory":"shoot","listen":true,"suggest":true}' --json
```

For local transcription, run `ffmpeg-skill setup speech` once. You can instead supply transcripts with
word times. Imported Scribe JSON can include speakers and sound events. The built-in listener does not
infer these labels. Play the source recording to check a reading. The editor chooses the best reading
and approves the sequence. See the
[full example and review steps](takes.md) for how to prepare the EDL, preview and revise.

The takes master is SDR with one video stream and one stereo audio stream. Keep the source files for
alternate audio, embedded captions, timecode data and HDR. This workflow does not upload recordings,
launch other agents or run the upstream Python scripts.

## What opens in the browser

Use `ffmpeg-skill review talk.mp4` to open the existing editor. There you can cut words, change the
title, move the frame and export. The takes workflow runs from the CLI. Its filmstrips show the actual
cut with the waveform and word times. They are PNGs for inspection. Change the selected ranges in the
EDL to revise a multi-take edit.

## From the specialist skills to the same executable

Run `ffmpeg-skill contract --names --json`, then `ffmpeg-skill contract NAME --json` for the exact operation before calling it. Each action below
is an example. Some reuse a single tool that was already available. Others do a calculation, import a
project or call a separately installed engine. A row does not imply support for every upstream option.

| Source skill | A job you can do | Where to start |
|---|---|---|
| video-editing-skill | Repeat a shot and carry word times through an edit | `video-editing/run`, `video-editing/ripple` |
| audio-production-skill | Match a reference recording and deliver separate tracks | `audio-production/run` with `MATCH_REFERENCE` or `MIX_TRACKS` |
| color-grading-skill | Compare camera colors after encoding or transform between color spaces | `color-grading/run` with `MATCH_CAMERA` or `OCIO_TRANSFORM` |
| motion-graphics-skill | Lay out names from CSV and avoid reserved areas | `motion-graphics/lower_thirds`, `motion-graphics/place` |
| subtitle-skill | Wrap CJK captions and write ruby where the format allows it | `subtitle/generate` |
| thumbnail-skill | Keep the subject in a crop and compare candidate frames | `thumbnail/crop`, `thumbnail/contact_sheet` |
| nle-bridge-skill | Exchange EDL or OTIO and compare edits | `nle-bridge/import`, `nle-bridge/otio`, `nle-bridge/diff` |
| slide-sync-skill | Decide between scored pages and write chapters | `slide-sync/decide`, `slide-sync/embed` |
| media-analysis-skill | Pick highlights from scored observations within a budget | `media-analysis/highlights` |
| qc-skill | Check cut points, caption coverage and missing streams | `qc/cuts`, `qc/word_sync`, `qc/streams` |
| transcription-skill | Find words and choose what to remove | `transcription/find`, `transcription/select` |
| ingest-skill | Copy and read back footage, or make a proxy | `ingest/copy`, `ingest/proxy` |
| voice-enhance-skill | Check the length of processed audio and put it back | `voice-enhance/check`, `voice-enhance/remux` |
| detection-skill | Read text and map boxes to the source | `detection/ocr`, `detection/map` |
| diarization-skill | Attach speaker turns to words and score assignments | `diarization/assign`, `diarization/score` |
| dubbing-skill | Check consent, disclosure and the time available for a line | `dubbing/fit`, `dubbing/timing` |
| sound-design-skill | Place cues and check a loop boundary | `sound-design/cues`, `sound-design/seam-check` |
| remotion-ffmpeg-skill | Convert times to frames and render an approved project | `remotion-ffmpeg/frames`, `remotion-ffmpeg/render` |
| hyperframes-skill | Render and check size, rate, alpha and sound | `hyperframes/render`, `hyperframes/verify` |

## What to install and check

- Built-in calculations use the Rust executable alone. For local media work use FFmpeg and ffprobe.
  MCP's `tool` can run the built-in calculations, media routes and supported project requests.
- The takes workflow and external engine calls require the trusted CLI. They are unavailable under
  engine root restrictions. OCIO, OCR, inference and browser rendering require their respective tools.
  Older provider commands may require Python or Node. No automatic fallback runs those commands.
- A completed calculation can still return `FAIL` or `UNKNOWN`. Check the verdict and measure the
  written output. Missing values are distinct from a measured zero.
- For setup, limits and example inputs see [production operations](../extensions/README.md).
  For frame cuts and ripple constraints see the [feature map](feature-map.md).
