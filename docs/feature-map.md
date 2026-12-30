# Updating one media feature

See [the 19 earlier skills](legacy-commands.md) for command mappings and [one-camera interviews](interview.md) for speaker and subtitle timing.

Start with `ffmpeg-skill edit` for ordinary editing. Use MCP's `edit` for the
same operation. The separate `tools --json` catalogue lists individual tools
such as `cut`, `color` and `render` available through MCP's `tool` entry.
Keep the existing edit plan and render project format when a job needs several
operations. Register a new command only when its inputs and result cannot be
expressed by one already present.

[Production workflows](../extensions/README.md) describes the native JSON
operations, optional upstream commands and the Agent injection point. For camera
matching start in [camera.rs](../src/features/projects/graph/camera.rs). For stream retention
change [quality.rs](../src/features/native/quality.rs) and the probe normalizer.

## Production operations

| Change | Owner | Regression |
|---|---|---|
| Conversation, packed takes, word-safe cuts and join previews | [takes.rs](../src/features/integrations/takes.rs), [render](../src/features/integrations/takes/render.rs), [workflow](takes.md) | Reordered dialogue, audio fades, captions after overlays and decoded cut images |
| Parameter translation to an existing tool | [media.json](../extensions/media.json) and [media.rs](../src/features/media.rs) | Media option registry and specialist media case |
| Older project envelopes and graph restrictions | [projects.rs](../src/features/projects.rs), [operation list](../extensions/projects.json) | One-step import and rejected unknown options |
| Ordering, shared outputs and project validation | [graph.rs](../src/features/projects/graph.rs) | Forward references, cycles, late failure and existing files |
| Multi-source edits and source timestamps | [video_fx.rs](../src/features/projects/video_fx.rs), [timeline.rs](../src/features/projects/timeline.rs) | Repeated shots, trimmed words, clipped cues and frame counts |
| Track mixing and grouped deliveries | [sound.rs](../src/features/projects/sound.rs), [groups.rs](../src/features/projects/graph/groups.rs) | Ducking repeatability, channel silence and readback |
| Spectral match and true peak control | [reference.rs](../src/features/projects/sound/reference.rs) | Re-measure the rendered master |
| Camera matching | [camera.rs](../src/features/projects/graph/camera.rs), [matrix solver](../src/features/native/color.rs), [residuals](../src/features/projects/graph/camera/delta.rs) | Aligned SDR samples, paired patches and encoded residual |
| OpenColorIO | [ocio.rs](../src/features/projects/graph/ocio.rs), [accuracy.rs](../src/features/projects/graph/ocio/accuracy.rs) | Cube ordering, output tags, 193-point float reference and missing executables |
| Subtitle layout | [compose.rs](../src/features/native/text/compose.rs), [lines.rs](../src/features/native/text/lines.rs), [ASS](../src/features/native/text/compose/ass.rs) | Five writers, CJK breaks, unsupported styles and ruby anchors |
| OpenTimelineIO | [otio.rs](../src/features/native/otio.rs), [EDL clock](../src/features/native/edl.rs) | Gaps, transitions, multicam, file URLs and drop frames |
| Optional inference | [workers.rs](../src/features/integrations/workers.rs), [ocr.rs](../src/features/integrations/ocr.rs) | Malformed replies, duplicate frames, missing languages and consent gate |
| Optional rendering | [render.rs](../src/features/integrations/render.rs), [timing.rs](../src/features/integrations/render/timing.rs) | Independent duration, decoded count, audio and alpha |
| Card copy and first ASC MHL generation | [ingest.rs](../src/features/media/ingest.rs) | Reject mismatched resume, parse history and protect existing copies |
| Word selection and removal windows | [selection.rs](../src/features/native/selection.rs), [speech.rs](../src/features/native/speech.rs) | Feed spans into the existing ripple planner |
| Color profile and LUT baking | [native/color.rs](../src/features/native/color.rs) | Cube text, digest and output levels |
| Loudness changes at the loop boundary | [media/pcm.rs](../src/features/media/pcm.rs) | Decoded WAV sample count and seam measurements |
| EDL timecode, cut events and diffs | [edl.rs](../src/features/native/edl.rs) | Drop-frame rollover and import round trip |
| Subtitle exchange | [text.rs](../src/features/native/text.rs) and adjacent XML templates | Duplicate IDs, escapes and cue timing |
| Lower thirds from CSV | [graphics.rs](../src/features/native/graphics.rs) | Quoted names and invalid CSV |
| Detection, OCR and diarization scores | [metrics.rs](../src/features/native/metrics.rs) | Unmatched detections, overlaps, unknown speakers |
| Delivery checks | [quality.rs](../src/features/native/quality.rs) | Missing measurements and lost streams |

Run `tests/changed.py` with the built executable and both `--only 'native operations'`
and `--only 'specialist media'` in separate invocations. The first compares
the CLI and MCP without media tools on PATH. The second renders fixtures.


## Where to change a feature

| Change | First file to open | Boundary to check |
|---|---|---|
| Ordinary cuts, order and frame selection | [edit/work.rs](../src/edit/work.rs) and [plan::whole](../crates/editing/src/plan.rs) | Check `edit --cut` and `--only` independently of `cut --remove` and `--segments` |
| Position of a kept range | [placement.rs](../crates/editing/src/placement.rs) | One source at a time. Check exact frame offsets, inverse projection and repeated ranges |
| Words, captions and chapters in an edit | [Timing](../src/edit/work.rs) and [pace.rs](../crates/editing/src/pace.rs) | [letters.rs](../src/edit/letters.rs) and [about.rs](../src/edit/about.rs) apply their own display and duration rules |
| Ordinary picture adjustments | [edit/picture.rs](../src/edit/picture.rs) | Check the `edit` filter chain separately from advanced grading |
| Primary grade, curves, LUT matrix | [color/grading.rs](../src/tools/color/grading.rs) | [color.rs](../src/tools/color.rs) owns command options, LUT loading, execution, retagging and verification |
| HDR conversion and legal levels | [color.rs](../src/color.rs), [levels.rs](../src/levels.rs) | Shared by other tools. Check HDR tags and remeasure output levels |
| Ordered frame CUT parameters | [editing/cut.rs](../crates/editing/src/cut.rs) | [cut.rs](../src/tools/cut.rs) handles input bounds, frame grid, audio and result verification |
| Ripple edges, margins and edit list | [ripple.rs](../crates/editing/src/ripple.rs) | [cut/request.rs](../src/tools/cut/request.rs) validates the source and output clocks |
| Word timing and transcript text | [ripple/transcript.rs](../crates/editing/src/ripple/transcript.rs) | Test words crossing both edges and languages with no spaces |
| External SRT and WebVTT timing | [ripple/subtitles.rs](../crates/editing/src/ripple/subtitles.rs) | Check cue settings, dropped cues and millisecond rounding |
| Keyframes and copy joins | [cutting.rs](../src/cutting.rs), [smart.rs](../src/smart.rs) | Compare copy, smart and full re-encode separately |
| Audio balance and EQ | [audio.rs](../src/tools/audio.rs), [mixing.rs](../src/mixing.rs), [eq.rs](../src/eq.rs) | Measure track count, sync and loudness |
| Captions | [caption.rs](../src/tools/caption.rs), [captions.rs](../src/captions.rs) | Keep source and record time distinct, test cues crossing cuts |
| Motion graphics and stills | [graphics.rs](../src/tools/graphics.rs), [layers.rs](../src/layers.rs) | Check transparency, safe areas, typography and still-only input |
| Input facts and output checks | [probe.rs](../src/probe.rs), [emit.rs](../src/emit.rs) | Unknown measurements must remain distinguishable from zero |

For example, to change the tint response, edit the tint mapping in
`grading::correction_chain`, add a local filter-order test and compare actual
frames with the release. A change to the allowed tint range also needs the
option help in the parent. Check `src/color.rs` only if the shared conversion
itself changes.

Keep calculations that read no files under `crates/editing/src`. Put command-specific
execution in `src/tools/<command>/`. Use the existing probe and runner for media
I/O. Keep model execution and external renderers optional. Add no dependency on
an adjacent checkout to the base build.

## Choosing where an edit belongs

* `edit in.mp4 --cut 1-1.4,2-2.6 --captions source.srt --captions-to out.srt -o out.mp4`
  removes the ranges and moves the remaining cues. `--from` and `--to`
  select a range. The option `--trim` trims quiet ends.
* `cut --segments` preserves the order and multiplicity of a list. The CUT
  adapter below uses the same path. `edit --only` can merge touching,
  overlapping or repeated ranges in forward order. `cut --remove --accurate`
  and `edit --cut` can select different frames between boundaries.
* Use the ripple job below for word ownership, edge windows, explicit EDL
  events or preservation of VTT identifiers and settings. The ordinary
  caption writer rebuilds cues and does not preserve those VTT fields.
* A `render` project joins clips with a transition by default. For adjacent
  hard cuts, choose `"transition": {"type": "none"}` in `project.json`.

### From a source frame to the output

`placement::placed` assigns a local start and exclusive end to every retained
range in order. The calling part owns the source and rate. Keeping this map
local lets two uses of the same source refer to different output positions.
`Part::pieces_of` reads it backwards for a window of output frames. Ripple
uses integer positions for its EDL and text lookup. Only ripple can assume
that the ranges are sorted and disjoint when it looks up a word midpoint.

For general editing, `pace::went` uses the same placement in seconds to keep
the established subframe precision and 20 ms merge rule. `Work::timing` uses
the output frame rate for the part's start including any crossfade.
`Timing::went` applies speed once for words, chapters and single-input
external cues. External captions for multiple inputs already use output time.
Keep source rounding, speed, transitions and text policy outside `placed`.

## Compatibility with one frame CUT

The additive `--cut-params` option takes the parameters of one CUT. The input
and output stay explicit. The JSON cannot choose an executable or a path.

```sh
ffmpeg-skill cut in.mp4 -o out.mp4 --json --cut-params \
  '{"keep":[{"start":2.4,"end":3.4},{"start":{"rational":"2/5"},"end":1.4}],"precision":"frame"}'
```

Each of 1–500 ranges has a start and an exclusive end. Order and repetitions
matter. The default precision is frame. Times are nonnegative decimal seconds,
a rational object, or a frame count with a fraction string for fps or timebase.
The editor normalizes additional legacy time spellings to rationals. The tool
rounds to microseconds half up and uses the existing accurate frame grid.
End overshoot up to 100 ms follows the editor's container tolerance. The input
must have a measured duration, one video and zero or one audio stream. A
changed or unmeasured stream count fails verification. A failed verification
may leave a file for inspection. Publish only a successful result.

The optional video-editing adapter selects the option by name and argument type
from `tools --json`. Released 5.5.2 uses the existing `--segments --accurate`
path. The editor and Agent still use Python. They require an explicit engine
directory containing the native binary. A scripts checkout keeps its old path.
Until the corresponding editor and Agent changes are installed, use the native
CLI or MCP directly. For CUT the adapter accepts a single frame operation with no
encoding override, size cap or segment cache. Other precision modes retain
their existing direct CLI interface.

## Ripple edits

For the transcript-aware job, use `cut` locally or through the MCP `tool` call.
The job is UTF-8 JSON (up to 64 MiB). A minimal example with both text tracks follows.

```json
{
  "spans": [{"start": 1, "end": 1.4}, {"start": 2, "end": 2.6}],
  "transcript": {"language": "ja", "segments": [
    {"start": 0.7, "end": 2.88, "words": [
      {"text": "前", "start": 0.7, "end": 0.78},
      {"text": "ええと", "start": 1.1, "end": 1.18},
      {"text": "後", "start": 2.8, "end": 2.88}
    ]}
  ]},
  "subtitles": [{"format": "vtt", "text": "WEBVTT\n\nid\n00:00.700 --> 00:02.880 align:start\n前後\n"}]
}
```

```sh
ffmpeg-skill cut in.mp4 --ripple job.json -o edited.mp4 --dry-run --json > preview.json
# After reviewing the cuts, use the same source and job.
ffmpeg-skill cut in.mp4 --ripple job.json -o edited.mp4 --json > result.json
```

Read `ripple.events` for source and record frame ranges, `ripple.cuts` and
`ripple.dropped` for decisions, and `ripple.cut_params` for the exact kept
ranges. The JSON contains the text outputs in `ripple.transcript.document`
and `ripple.subtitles[i].text`. No path inside the job can create a file.
The example maps the last word to 1.800–1.880 s at 25 fps.

* Give 1–5000 spans, with at most 500 kept ranges after merging. Endpoints
  are nonnegative seconds (number, decimal string or fraction string).
  Round half up on the video grid. A removed range includes its start and
  excludes its end. Empty cuts are listed. Reject overlapping source spans,
  an empty result, or an edit that removes no whole frame.
* For `transcript-selection@1`, pass its `spans` including the `in` and `out`
  windows. Optional `margins.after_kept` and `margins.before_kept` default to
  0.20 and 0.10 seconds respectively. Supply measured `silences` as pairs of
  seconds from `ffmpeg-skill silence in.mp4 --list --threshold=-40 --min-silence 0.05 --json`.
  Omit the array to use margins alone. The editor requests measurement by
  default and accepts `silence: false` to disable it.
* A word or wordless segment is removed if its midpoint falls in a cut.
  Clip surviving endpoints to the joins and write times at microsecond
  precision. Rebuild partial segment text from the surviving words.
  SRT and WebVTT cue text stays verbatim, even when a spoken word disappears.
  Drop cues with no time left at millisecond precision. WebVTT inline timing
  and timestamp maps require separate handling and are refused.
* This path requires one constant-rate video at the source origin with a
  measured frame count, zero or one audio stream, and no embedded data or
  subtitle streams. Use MP4, MOV or M4V output. Check presentation timestamps
  against the frame grid on input and output. Missing measurements, a changed
  rate or a wrong frame count fail the run. The full timestamp scan costs
  time and memory proportional to the number of video packets.
* The editor accepts the existing `video-editing/ripple@1` file request. It
  checks the workspace, asks the binary for a plan, writes the EDL and text
  outputs and returns a proposal. Its single transcript-only CONDENSE can
  then be rendered with `video-editing run`. General speed rules and review
  renders stay on the old path. Use an explicit scripts checkout to roll back.

## Verification

```sh
cargo test -p editing placement::
cargo test -p editing cut::
cargo test -p editing ripple::
cargo test -p ffmpeg-skill-rs grading::tests
cargo test -p ffmpeg-skill-rs stream_tests
cargo build --release
python3 tests/changed.py --program target/release/ffmpeg-skill --only 'typed cut'
python3 tests/changed.py --program target/release/ffmpeg-skill --only ripple
python3 tests/changed.py --program target/release/ffmpeg-skill --only 'short middle'
python3 tests/edit.py --program target/release/ffmpeg-skill --part wishes,clock --only words --only kept
python3 tests/compare.py --before target/out --now target/release --tool cut
python3 tests/compare.py --before target/out --now target/release --tool color
```

See [port.md](port.md) to prepare the release reference. For a new operation
record the old input, scope, executable test and remaining differences here.
Whole-repository retirement is a separate decision.

### Optional local build cache

If you already use sccache, reuse Rust dependency builds across clean output
directories. Keep the wrapper local to the build command so a checkout still
works without it. In a POSIX shell with sccache on PATH:

```sh
RUSTC_WRAPPER=sccache CARGO_INCREMENTAL=0 cargo build --release --locked -p editing
sccache --show-stats
```

Omit `-p editing` to build the full program. The executable still needs
linking. Retain Cargo's normal incremental builds for quick local edits
when they work better. Neither tool is needed to run a prebuilt program.
