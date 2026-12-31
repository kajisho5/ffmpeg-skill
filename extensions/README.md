# Optional production workflows

Ordinary editing uses `ffmpeg-skill edit`. A typed frame CUT and ripple rendering
use `cut --cut-params` and `cut --ripple`. Use `render` for an existing project.
There is one executable. A prebuilt binary needs no Rust toolchain or Python.
Media work needs FFmpeg and ffprobe. The JSON computations can run alone.

For multi-take dialogue, see [transcript-led editing and join review](../docs/takes.md).

## Discover what is present

```sh
ffmpeg-skill contract --names --json            # every name, 4 KB
ffmpeg-skill contract qc/streams --json         # what one of them takes
ffmpeg-skill contract --json                    # all of it, 290 KB, for a program
ffmpeg-skill contract --diagnose --json
ffmpeg-skill video-editing/ripple '{"rate":"25/1","frames":100,"job":{"spans":[{"start":1,"end":2}]}}' --json
ffmpeg-skill qc/streams '{"input":{"data_streams":1},"output":{"stream_counts":{"data":0}}}' --json
```

* `tools` is the set of single media tools. The option properties in `input_schema`
  aid capability detection. For positional syntax and cross-option constraints
  consult the tool's help and parser.
* `native` lists deterministic JSON operations. Pass one UTF-8 document, or
  `-` on stdin up to 16 MiB. See [examples.json](examples.json) for one complete
  request per operation. MCP accepts the same name with inline JSON in the
  existing `tool` arguments, e.g. `{"name":"qc/streams","args":["{\"input\":{}}","--json"]}`. A successful calculation has status
  `completed`. Quality decisions require a separate `result.verdict == "PASS"`.
  Missing measurements stay unknown. Supplying only `input` to `qc/streams`
  normalizes its counts without certifying an output.
* `providers` is the pinned upstream inventory. Its names belong to the upstream
  protocol even if a native computation uses similar words. `located` reports a
  matching source marker, entry point and runtime lookup. It gives no assurance
  about remaining dependencies or individual operations. Use the selected
  provider's own `contract`, `doctor`, per-operation results and output checks.
  `contract --diagnose` reports the local FFmpeg checks and selected filter
  requirements for legacy probe, frame and slide clients.

## Native media operations and project import

`contract --json` has four native capability tables. Check the
operation name before sending a job. A listed operation may still need filters,
codecs or valid input media. The provider catalog is a separate interface.

| Table | Input | Result |
|---|---|---|
| `native` | Inline JSON, see [examples](examples.json) | Calculation or measurement comparison |
| `media` | `input`, `params`, plus `output` for writers. Concatenation uses `inputs` | Underlying tool result and a fresh probe for ordinary writers. Copy returns the readback SHA-256. |
| `single_operation_importers` | One supported older request with working-directory-relative paths | A native response envelope. Original response and sidecar formats remain available through providers. |
| `project_graphs` | Supported operations for multi-step video, audio, grading and graphics requests | Ordered operations and measured outputs. Video includes the source timeline. |

The [media registry](media.json) describes required parameters, permitted names
and fixed flags. Values starting with `@` require Rust translation. Query
`ffmpeg-skill audio-production/filler_remove --help` to inspect one route.
In `audio-production/noise_reduction`, `strength_db` is the level under which sound counts as noise, in dB below
full scale: 20 takes more away than 60.
Use `"dry_run":true` inside the job for a writer that supports it. PCM and
copy operations reject dry runs. Check `result.dry_run` before using a path.
No operation automatically retries through a provider.

```sh
ffmpeg-skill video-editing/cut '{"input":"a.mp4","output":"clip.mp4","params":{"keep":[{"start":0.5,"end":2}],"precision":"frame"}}' --json
ffmpeg-skill audio-production/filler_remove '{"input":"a.wav","output":"short.wav","params":{"words":[{"start":0.4,"end":0.7,"text":"えーと"}],"lexicon":{"presets":["ja"]}}}' --json
ffmpeg-skill color-grading/legalize '{"input":"a.mp4","output":"legal.mp4","params":{"profile":"bt709","knee":0.95,"lut_size":33}}' --json
ffmpeg-skill ingest/copy '{"input":"a.mp4","output":"verified.mp4","params":{"resume":true}}' --json
ffmpeg-skill sound-design/loop-bed '{"input":"a.wav","output":"bed.wav","params":{"duration":2,"crossfade":0.25,"search":0}}' --json
```

For `ingest/proxy`, libx264 uses one encoding thread to prevent intermittent
one-level chroma differences between repeated encodes on the same machine.
This may slow down large proxies. For the same setting on the standalone
command use `proxy INPUT --x264-single-thread -o OUTPUT.mp4`. Other encoders
and the usual standalone defaults are unchanged.

For `transcription/select`, word indices are inclusive. Pass `result.spans`,
the original transcript and any subtitles into the existing ripple job. Word
overlap defaults to refusal. Explicit inclusion also reports the affected
positions. To protect both tracks, render through `cut --ripple`; an audio-only
cut does not retime external files. `qc/word_sync` assigns by midpoint and
reports words outside every cue. An empty detection list and an unmeasured
list have distinct meanings in `qc/cuts`.

Grading checks the subtitle and data counts of the written file. If retention
cannot be verified, the job reports an error and the file needs inspection.
This check measures counts, not stream content. Inspect the legal-range
measurements separately. PCM loop shaping accepts one mono/stereo PCM WAV
stream at 8–96 kHz, up to 32 million frames. It checks the wrap before
publication. Ingest resumes only a complete file with matching bytes. Both
operations require a filesystem that supports hard links for exclusive
publication. Use a fresh output name.

For a fresh directory tree use `ingest/copy` with `params.recursive=true`.
The destination must be separate. Resume only reuses complete matching files.
Empty folders are made too, and a copied file keeps its date where the disk can hold one.
An existing history or manifest blocks the copy. A successful transfer writes a
first ASC MHL generation with a C4 chain and a SHA-256 manifest. Check
`result.verified` before using the copy. Retain the original card.

### Search speech across words and speaker turns

`transcription/find` keeps the existing `words` and `query` form for whole words.
Use `phrase` with one inline `transcript` or an ordered list of `transcripts` to
search inside words and across segments. For example, this search finds 音響設計
across two adjacent words.

```json
{
  "phrase": "音響設計",
  "transcript": {
    "language": "ja",
    "segments": [
      {"id": "s1", "text": "音響設計の話", "start": 0, "end": 2,
       "words": [
         {"start": 0, "end": 0.5, "text": "音響"},
         {"start": 0.5, "end": 1.1, "text": "設計の"},
         {"start": 1.1, "end": 2, "text": "話"}
       ]}
    ]
  }
}
```

The hit spans 0 to 1.1 seconds and includes word indices 0 and 1. The matched
text stops at 計, but the time range extends to the end of the word 設計の.
If a segment has no words, the hit reports segment timing and null word
indices. Review the context and speaker IDs before choosing a cut.

For both search and selection, either number every word from zero in
transcript order or omit all indices. A missing word speaker inherits the
segment speaker. An explicit `"speaker_id": null` means unknown.
Phrase timing includes the earliest start and latest end of the matched
units, including when their timestamps overlap slightly.

The phrase search follows the [upstream matching rules](https://github.com/kajisho5/transcription-skill/blob/5485c60100ec525d804f79e2533bdb1748d68ecc/src/transcription_skill/search.py).
It folds width, case, kana dashes and punctuation. Set `context` to 0–10
segments per side (default 1). Optional `fuzzy` accepts 0.5–1.0. Exact and
normalized hits take precedence over approximate matches. Each hit is checked
for literal spelling at its own position, ignoring whitespace. A query such
as `design!` requires the adjacent `!` for an exact match even though the
displayed span ends at the last letter. Up to 100 documents
and 500 phrase characters are supported. Fuzzy search is restricted to 64
normalized characters and a work limit per document.

Supply the documents inline. Search checks segment and word timing, order
and indices. It does not validate upstream provenance or read file paths.
Split large searches if they exceed 4 million normalized characters per
transcript, 10,000 hits or 16 MiB of hit data.

## Older project requests

The [single-operation list](projects.json) describes the original short path.
Check `contract --json` under `project_graphs` for additional operation types.
Use the same `/run` route and project-relative paths. A supported operation
name does not imply support for every parameter. For example, in a directory
containing two videos, run `ffmpeg-skill video-editing/run - --json` with this input.

```json
{
  "schema": "video-editing/request@1",
  "project": {
    "id": "example",
    "sources": [{"id":"a","path":"a.mp4"},{"id":"b","path":"b.mp4"}],
    "operations": [
      {"id":"take","type":"TRIM","input":"a","params":{"start":1,"end":2}},
      {"id":"film","type":"CONCAT","inputs":["b","take","b"]}
    ],
    "outputs": [{"id":"main","operation":"film","path":"film.mp4"}]
  },
  "timing": {"a":{"words":[{"start":1.25,"end":1.5,"text":"hello"}]}}
}
```

The graph preserves order and repeated input references, resolves forward
references and rejects cycles. Supply existing parent directories and fresh
output names. All targets are prepared before publication. A failure during
the final links can leave earlier targets in place. Inspect each output.
`result.outputs[].timeline` describes the source ranges. Optional `timing`
takes words and subtitles by source ID in seconds. The transformed entries
are returned under each output's `timing`. Export these separately if needed.
For the single-clip ripple writer with subtitle files use `cut --ripple`.

Use `SILENCE_REMOVE` in an audio project for caller-observed ranges with
margin and minimum duration. Direct `audio-production/silence_remove`
runs the detector. `DYNAMICS` takes nested gate, compressor and limiter
settings. Audio tracks can supply ranges and gains. Use `MIX_AT` for offsets, `STEMS`
for groups, `MIX_TRACKS` for separate language tracks and `LOUDNESS_SET`
for delivery versions. For `MATCH_REFERENCE`, put the target first and the
reference second. Inspect the post-render measurements. Grading supports
chained operations on one source. Graphics applies elements in array order.
A `shape` is an even-sized opaque rectangle with optional overlay opacity.
Supply a six-digit RGB color and explicit start and end times.
Continue using the full motion-graphics provider for advanced layout.

EDL import and export handle hard cuts with
AX reels, V and A through A4, source comments and stable IDs. The source
frame includes the asset timecode origin. The NLE diff compares those IDs.

### Grading projects

Use `color-grading/run` and the same operation graph for both transforms.
An operation has `input: "source"` or a prior producer and a `parameters` object.

* `MATCH_CAMERA` takes a relative `reference_path`, seconds `at` and
  `reference_at`, and `model` (`curves` by default or `matrix`). Use matching
  SDR frames. For different framing, give `patches` as semicolon-separated
  normalized `x,y,w,h` rectangles. A pair uses `reference/input` with a slash.
  Inspect the before, predicted and encoded CIEDE2000 residuals separately.
* `OCIO_TRANSFORM` takes `source_space` and either `destination_space` or
  `display` and `view`. Specify `output_tags` for other destinations. Install
  OpenColorIO 2.x native `ociobakelut` on PATH. The default config is
  `ocio://studio-config-latest`. Pin a built-in config for repeatability.
  Only trusted unrestricted jobs may use a local .ocio file. Supported LUT
  sizes are 17, 33, 65, 129 and 161 per axis. The optional `ocioconvert` executable
  plus FFmpeg EXR support enable an independent float chart comparison.
  Check both `accuracy.measured` and `accuracy.within_1_1023` before claiming
  one-code accuracy. Named looks have no independent chart measurement.
  An unmeasured bake carries a reason. Set `require_one_code: true` to
  reject an unmeasured or out-of-tolerance chart before publishing.
  `clamp_after_interpolation: true` retains out-of-range LUT samples and
  clips after interpolation for chart evaluation. Use the default for
  legacy node clipping. The chart excludes encoding and display errors.
  The LUT receives RGB decoded with the source matrix (BT.709 when
  unspecified). The destination matrix and tags are applied together.
  This corrects older PQ/HLG output that retained BT.709 sample values
  under BT.2020 tags. For a separately baked, full-strength transform,
  use `color INPUT --lut FILE --lut-target bt2020-pq -o OUTPUT`.
  The LUT must implement the requested gamut and transfer conversion.
  This route encodes 8-bit 4:2:0. It cannot certify a 10-bit HDR master.
* Both paths require the first audio stream when selecting audio. Use the
  existing provider for unsupported selections. Selection of a transform
  does not imply that a particular OCIO build or config is installed.

### Captions and OTIO

`subtitle/generate` accepts a document with `format`, `id`, `language` and
`cues`. Cue fields are `id`, `start`, `end` (seconds), `text`, optional
`speaker`, `style` and ordered `ruby` pairs with `base` and `text`.
For example, pipe this document to `ffmpeg-skill subtitle/generate - --json`.

```json
{"format":"ttml","id":"demo","language":"ja","cues":[{"id":"1","start":0,"end":1.5,"text":"東京へ","ruby":[{"base":"東京","text":"とうきょう"}],"style":{"vertical":true,"bold":true}}]}
```

Set `max_width` for Japanese, Chinese or Korean line breaking. TTML and
WebVTT can represent ruby directly. EBU-TT-D and SRT use explanatory
parentheses. ASS requires canvas `width` and `height` and draws ruby in
another layer. Check glyph coverage with the intended font. Layout depends
on the output format. Unsupported style combinations can be refused.
For exact legacy breaks, `legacy_codepoint_wrap: true` can split combining
marks. The default keeps combining marks with their base. Ruby bases
stay together during wrapping. Reduce the base or increase the width
when it cannot fit. SRT escapes literal markup even in styled cues.
Use `subtitle/run` to write a file in the current workspace.

`nle-bridge/otio` accepts exactly one of `timeline` (export a normalized
nle-bridge timeline in frames) and `otio` (import a Timeline JSON object).
See [examples](examples.json). Read export warnings and imported
`timeline.warnings`. Audio gain metadata needs review in the destination NLE.
Inspect time effects and track properties before using an imported plan.
Flatten unsupported generators or nested sequences before import.
At mixed frame rates the importer rounds cumulative edit points.
It refuses clips that collapse to zero frames and conflicting availability
ranges for one URL. For sources with a known timecode and no duration,
the export stores the origin in `metadata.nle_bridge.origin_frames`.
Relative media URLs stay relative by default. For old exports only,
`legacy_file_urls: true` prefixes relative paths with `file://`, which
some readers interpret as a network location.

`diarization/assign` preserves zero-duration ASR words with a null speaker.
When each uninterrupted utterance is known to have just one speaker,
`one_speaker_per_utterance: true` uses the longest total speaker duration
across exactly adjacent exclusive turns. Ties retain original turns.
Overlapping turns require the default per-word mode. No gaps are filled.

### Trusted engine calls

`contract --json` lists these routes in `integrations`. They can execute
installed code and are reserved for a trusted CLI or an explicitly approved
Agent invocation. They are unavailable through MCP or under root restrictions.
Review project code, input files, model permissions and dependencies before
running them. No provider lookup or automatic package installation occurs.

* `detection/ocr` runs Tesseract on decoded PNGs. Supply `input`, `lang`
  (for example `eng`), optional seconds array `at`, `level` (`line` or
  `word`), `psm`, `min_score` or `vertical`. Install traineddata for every
  requested language, including `jpn_vert` for vertical Japanese. Coordinates
  are in the returned image dimensions. Optional `analysis_width` resizes
  the OCR input and maps boxes back to source pixels. Times are the requested sample times.
* `<domain>/infer` accepts `engine_id` and the prepared `request` from the
  corresponding engine protocol. The six domains are detection, transcription,
  diarization, voice-enhance, dubbing and sound-design. Set an absolute
  `FFMPEG_SKILL_WORKERS` directory containing executables named after domains
  (including .exe on Windows). Each receives request and result JSON file paths.
  Alternatively set `FFMPEG_SKILL_MODEL_PYTHON` to an absolute interpreter with
  the chosen engine package installed. It runs the fixed engines.worker module
  in isolated mode. Network isolation remains the host's responsibility.
  The host must authorize the requests and prepare media and model files.
  PySceneDetect and TransNetV2 return clip boundaries in `data` and
  must cover all consecutive input frames from index zero. A regular
  detector instead returns one result for each supplied frame.
  EzAudio requires the top-level `acknowledge_ezaudio_training_data`
  flag after the operator reviews the training data notice.
  Dubbing requires top-level `consent: true` and nonempty `disclosure`.
  Reference audio also requires a consent record at `request.params.consent_path`
  and an engine that verifies it. Audio jobs publish new WAV files only.
* `remotion-ffmpeg/render` and `hyperframes/render` take `project`, `output`,
  `fps`, `width`, `height`, `frames`, `audio` and `alpha`. Use MP4 for H.264
  and MOV for ProRes. Prepare the Node project and browser first. Use an
  absolute `FFMPEG_SKILL_HYPERFRAMES_CLI` for a separately installed
  hyperframes.mjs. Remotion needs `src/index.ts`, a `composition` and a
  measured `timeline` with media staged in public. Optional controls include
  `frame_range` (inclusive pair), `fast`, `crf`, `codec`, `options`, `frame`
  and `font`. Overlay mode returns the alpha layer. Compose it with the
  existing overlay tool. Supply expected output size after preview scaling.
  Frame count and stream presence are checked by decoding. Alpha jobs also
  check the alpha plane of every frame. The clip must contain both visible
  and non-opaque pixels. Fully transparent lead-ins and pauses are allowed.

Keep the optional providers for unsupported request fields, project preparation,
engine-specific services and additional renderer options.

An Agent worker can use the Agent CLI transport for a pre-approved request.
Set the working directory and engine read/write roots when creating the
worker. Authorization remains with the host. No provider directory is needed.

```python
from extensions.agent import NativeOperations
engine = NativeOperations("/opt/bin/ffmpeg-skill")
if "qc/cuts" in engine.native:
    report = engine.invoke_approved("qc/cuts", {
        "expected": [1.0], "detected": [1.02], "fps": 25, "window_sec": 0.04,
    })
    print(report["verdict"])
```

## Install selected compatibility providers

Obtain the named upstream repositories under one parent. The exact revisions
in [catalog.json](catalog.json) must be available locally. For example, with
Git and Python 3.12 or newer in a trusted source tree, from the repository root,

```sh
python3 extensions/build.py /absolute/checkouts /absolute/providers --only audio-production color-grading
export FFMPEG_SKILL_EXTENSIONS=/absolute/providers
ffmpeg-skill provider/color-grading contract --json
ffmpeg-skill provider/color-grading doctor --json
ffmpeg-skill provider/color-grading plan request.json --workspace . --json
```

Omit `--only` to export all repositories. The builder uses Git archive and
applies local compatibility changes to fresh copies. It refuses an existing
destination. A previously built directory can be used directly. Choose a
trusted, non-user-writable location for shared deployments. The commit marker
supports version checks, not authentication. Never accept a provider directory
from a media project. There is no download on startup. Unset the environment
variable to disable the entire compatibility layer.

The provider command accepts the original arguments and returns the original
stdout and exit code once launched. The launcher's own dependency errors use
exit 2. Use a Python environment with the chosen package's dependencies.
For HyperFrames use Node 22+ and run `npm ci` in its exported directory. A
compatible browser is needed for rendering. Remotion uses its own project
dependencies and browser. Consult each provider's README for models, licensing,
offline behavior and renderer requirements. Source copies retain their own
documentation and licenses. Some upstream help still describes 4.x discovery.
The engine selected by this launcher is the running executable.

These programs execute local code, can read and write files and can use network
services according to their own options. They are limited to explicit CLI calls
and excluded from MCP. The launcher refuses them under engine root restrictions.
MCP can still run the native calculations. Do not remove root restrictions
from an untrusted session.

## Optional video-production-agent host

[agent.py](agent.py) is an opt-in factory for a trusted Python host that already
has the matching Agent package. It checks each requested adapter's live contract,
uses the Agent's own classes and path policy, and keeps its pins unchanged.
Construct it for **one job** with stable environment, workspace and input roots.
Use it at the host's adapter injection point. Automatic discovery, task approval,
publishing and the Agent's general 4.x engine adapter stay separate.

```python
from extensions.agent import router
from video_agent.service import Service

# Run from the ffmpeg-skill source checkout, with the Agent importable.
routes = router("/opt/bin/ffmpeg-skill", "/job", ["/inputs"],
                only=["video-editing", "color-grading"])
host = Service(workspace="/job", adapter=routes)
```

The default selects located providers. Use `only` when a specific set is
required. This router contains the selected adapters only. It does not install
Velisa registrations or approve a job. Check each provider's doctor before use.
The transcription adapter defaults to offline mode. Other providers have their
own network and consent controls.

## Changes and verification

Extend the owning module in [src/features/native](../src/features/native)
and register the operation in [native.rs](../src/features/native.rs). Change
the original media tool for rendering behavior. For example camera patch fitting
lives in `native/color.rs`, while FFmpeg grading is in `src/tools/color/grading.rs`.
Ripple math and word timing live in `crates/editing/src/ripple`. Shared provider
transport lives in [ff_native.py](ff_native.py). Upstream-specific changes
live in the corresponding file under [patches](patches). Update the revision
and operation list together on a repin, rebuild into a new directory and rerun
the native, provider and Agent checks before switching directories.

```sh
cargo test --locked
cargo build --release --locked
python3 tests/changed.py --program target/release/ffmpeg-skill --only 'native operations'
python3 tests/mcp.py --program target/release/ffmpeg-skill
```

The native test deliberately removes runtimes from PATH, checks the examples
through CLI and MCP, and checks missing measurements and invalid requests.
The examples cover arithmetic and validation. They cannot attest to a model's
accuracy, a library's licensing or a complete media delivery.

### Scoring and engine failures in 5.6.2

- Treat a null `diarization/score` result field `der` as unmeasured. Check
  `reason` for `empty_reference` or `reference_below_resolution`. A smaller
  `step` may recover very short intervals. Absolute durations remain in seconds.
- `detection/score` requires positive intersection even at threshold 0.
  This differs from the older provider's inclusive comparison at zero.
- For OCR, external workers and renderers, check `error.kind` on exit 2.
  `dependency` indicates missing software or trained data, `input` an invalid
  request, `execution` a failed engine and `verification` invalid output.
  Configure `HYPERFRAMES_BROWSER_PATH` for an explicit local browser.
  A browser failure inside the renderer can also surface as an execution error.
