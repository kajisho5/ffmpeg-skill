# Script reference

Every script prints the same information with `--help`; this file exists so the agent can read several at once. All scripts accept `--dry-run`, `--json`, `--json-brief` (the same JSON result trimmed to `status`, `output`, `dry_run`, `verified`, a compact `summary` of the output probe -- duration_s, width, height, fps, vcodec, acodec, channels, and lufs when measured -- the tool's own keys, and the count of commands instead of the command lines; it implies `--json`, leaves `--json`'s own output untouched, and failures print the usual full failure document), `--fast`, `--progress`, `--timeout SECONDS`, `--overwrite`, `--plan FILE` (the dry run written as a plan document that `render.py FILE` executes later; see render.py; `render.py` and `verify.py` refuse it), `-o OUT` (except `probe`, `check`, `cropdetect`, `scenes`, `batch` and `verify`, which take none); every re-encoding tool and `export.py` also take `--hw`/`--no-hw` (h264/hevc/prores on Apple VideoToolbox, Apple Silicon only, CRF mapped to `-q:v`; off macOS SDR h264/hevc on NVIDIA NVENC when `ffmpeg -encoders` lists `h264_nvenc`/`hevc_nvenc`, CRF+1 as `-cq`; AV1 stays on the CPU; a job VideoToolbox or NVENC itself refuses -- the encoder cannot open (an NVENC driver too old, no NVIDIA GPU) or its compression session fails -- is re-encoded on the CPU and reported in `hw.fallback`/`hw.notes`, any other failure is not retried; a GPU encode adds a `notes` line that its quality is not CRF-equivalent; `FFMPEG_SKILL_HW=1` makes it the default for every tool except `export.py`, whose delivery presets need `--hw` itself; `render.py`/`batch.py --hw`/`--no-hw` apply to every stage, export included; results name the `encoder` that ran); every editing tool that re-encodes (not `export.py`, whose preset decides the codec) also takes `--codec h264|hevc|av1|prores` (the encoder for the re-encode; default x264 for SDR, x265 Main10 for HDR, unchanged) and `--quality N` (CRF scale, default 18 -- 30 for `proxy.py`; up to 63 for av1; ignored by prores). `export.py` has its own `--crf` instead. Every tool refuses (`kind: input`, `error.reason: output_exists`, before anything runs) to replace an existing output unless `--overwrite` is given. Refusals carry `error.reason` and `error.details` (the facts behind the message; `contract --json` → `json_output.error_reasons`), and what a run decided on its own -- a stale output lock taken over, no lock possible, a plan input nobody fingerprinted, an odd-sized frame scaled to even, subtitle streams dropped on a retry (with the first attempt's error), a font substituted, a measurement skipped under `--dry-run`, an encoder list that could not be read, an invalid `FFMPEG_SKILL_TIMEOUT`, and every `warning:` line -- is in `diagnostics: {warnings, fallbacks, skipped}` as well as on stderr (codes: `contract --json` → `json_output.diagnostic_codes`). `--codec av1`/`prores` with no encoder for it refuses `kind: missing_tool`, `error.reason: encoder_missing`; when the encoder list could not be read at all, `kind: ffmpeg`, `encoder_list_unreadable`. Tools that draw text (`overlay.py --text`, `graphics.py`, `caption.py`, `grid.py --label auto`) report `font_used: {asked, file, family, how, substituted}`. `--codec hevc` on SDR writes 8-bit BT.709 HEVC (`hvc1`), `av1` uses SVT-AV1 (libaom fallback), `prores` is 422 HQ and needs an explicit `-o NAME.mov` (or `.mkv`), `h264` refuses an HDR source (`kind: input`, run `color.py --to-sdr` first). `export.py` keeps choosing the codec from its preset and has neither `--codec` nor `--quality`; a `render.py` project cannot choose a codec either -- but `--dry-run` only guarantees nothing is written for writing tools: `probe` (read-only, `--dry-run` changes nothing) still runs ffprobe, and with `--analyze` ffmpeg to sample picture levels, `check`/`sync`/`multicam`/`scenes`/`cropdetect`/`report`/`silence`/`loudness`/`stabilize` still run their ffmpeg/ffprobe measurements (a dry-run plan rests on real numbers; they just don't write the final artifact), `overlay` measures a multi-line `--text`'s lines on FFmpeg 8.0, 8.0.1 and 8.1.0 (one drawtext on a generated frame), `metadata` with `--auto-chapters` and `cut` with `--snap beats` decode the input for their measurement, `render` and `batch` run each stage or step as its own dry run (so a measuring stage measures an input that exists), and `verify` accepts the flag but ignores it entirely (its document says `dry_run: false` and a note says so). Exact per-tool semantics: `contract --json`'s `dry_run` field (or `docs/contract.md`).

## File names and unusable inputs (every tool)

A still whose name holds a `%` (`a%20b.png`, `logo%d.png`) is read as that one file, never as a
numbered sequence. A relative path with a colon given to `--srt`, `--ass`, `--lut`, `--font-file`
or `--fonts-dir` works as written (`./a:b.srt`, `a:b.srt`). An input whose name starts with `-`
is read as a file: pass it after `--` or as `./-name.mp4`; an output starting with `-` is refused
(`output_looks_like_option`; pass `./NAME`). For the primary media input, before ffprobe runs:
`kind: input` with a hint, `input_is_directory`, `input_empty` (0 bytes) or
`input_permission_denied` (the file or a directory on the way to it is not readable; a path that
is not there is "input not found"); `input_not_media` comes after, when ffprobe cannot read it.
A side file (`--lut`, `--srt`, a font) is checked by its own flag, and a tool's own preflight
(`render.py`'s project and template inputs, `join.py --list`) runs before this one; either may
word the same problem differently, without these reasons.
For the output, before ffmpeg runs: `output_extension_missing` and
`output_extension_unknown` (an extension the installed FFmpeg has no muxer for, such as
`out.xyz`; a command that names its format with `-f` is exempt).

## Time grammar (time-taking flags except audio bed starts)

One parser, `time_arg()`, behind every `--start`, `--end`, `--at`, `--from`,
`--duration`, `--segments`, cue file and project field: seconds (`12.5`),
`mm:ss(.fff)` (`1:30`), `hh:mm:ss(.fff)` (`00:01:30.250`; a comma also works,
as in SRT). A four-part `hh:mm:ss:ff` is SMPTE non-drop-frame timecode at the
source's frame rate; append `@fps` (`00:01:02:15@29.97`) to name the rate
yourself, which is the only way for a tool with no input file (`caption.py
--text` without a video, and `--fps` there). A four-part value with no fps
anywhere is `kind: input` naming the flag, as is a field that is not a plain
number (`1:-30`, `0:1e1`) or minutes or seconds of 60 or more (`1:90`; the first
field is not bounded, so `90:00` is 90 minutes; an `.srt` file's own times are
read as FFmpeg reads them). Nothing else about times differs between tools. `audio.py --music-start` and `--effects-start` instead take numeric seconds only.

## Verdict thresholds (what passes)

The numbers behind `verified`, `check.py`'s PASS/WARN/FAIL rows and the cuts the tools make. A
result also carries the tolerance it used in each `verification[]` step (`tolerance`).
Every row names the constant or flag it comes from, and a test holds the table to it
(`test_the_thresholds_table_matches_the_code`).

<!-- thresholds:start -->
| what | value | source | used by |
|---|---|---|---|
| true peak may exceed the dBTP ceiling by | 0.1 dB | `_platforms.TP_TOLERANCE_DB` | `loudness.py`, `check.py`, `export.py` |
| a normalised file is on its `-I` target within | 1.0 LU | `loudness.LUFS_TOLERANCE` | `loudness.py` |
| a levels pass keeps the sound's length to (or one AAC frame, 1024 samples, if longer) | 0.03 s | `loudness.AUDIO_LENGTH_TOLERANCE` | `loudness.py` |
| a joined picture is as long as the clips less the transitions, to (frames) | 1.5 | `join.DURATION_TOLERANCE_FRAMES` | `join.py` |
| ... and at least | 0.05 s | `join.DURATION_TOLERANCE_MIN` | `join.py` |
| the picture and the sound end together, beyond the gap the inputs had, to | 0.25 s | `_common.emit.STREAM_LENGTH_TOLERANCE` | `cut.py`, `join.py`, `export.py` (`stream_lengths`) |
| every kept stream decodes at least one frame in its first and its last | 1.0 s | `_common.emit.DECODE_WINDOW_SECONDS` | `cut.py`, `join.py`, `export.py` (`decode`) |
| a lossless cut may land this far from the asked time before it re-encodes | 0.5 s | `cut.py --tolerance` | `cut.py` |
| silence is sound at or below | -35 dBFS | `silence.py --threshold` | `silence.py` |
| ... lasting at least | 0.6 s | `silence.py --min-silence` | `silence.py` |
| a removed silence is digital silence when 99% of it sits at or below | -90 dBFS | `silence.DIGITAL_SILENCE_DB` | `silence.py` (`silence_kinds`) |
| a cut is flagged when the level around it is within this much of `--threshold` | 10 dB | `silence.CUT_SOUND_MARGIN_DB` | `silence.py` (`cut_warnings`) |
| a track is silent when its peak is at or below | -50 dBFS | `_common.probe.SILENT_PEAK_DBFS` | `check.py`; the `--silence-threshold` default of `join.py`, `audio.py`, `waveform.py` |
| a filler word longer than this is a held vowel, kept | 1.2 s | `_common.decision.FILLER_MAX_WORD` | `silence.py --filler` |
| a pause this long between two tokens of an unspaced script is a word boundary | 0.1 s | `_common.decision.FILLER_BOUNDARY_GAP` | `silence.py --filler` |
| `--content` black: WARN above this share of the duration | 0.10 | `check.BLACK_WARN` | `check.py --content` |
| `--content` black: FAIL at this share | 0.95 | `check.BLACK_FAIL` | `check.py --content` |
| `--content` black: a pixel is black below this share of the luma range | 0.10 | `_common.probe.CONTENT_BLACK_PIX_TH` | `check.py --content` |
| `--content` black: a black run shorter than this is not counted | 0.1 s | `_common.probe.CONTENT_MIN_SPAN` | `check.py --content` |
| `--content` frozen: WARN when the longest span is above this, or above 30% | 3.0 s | `check.FROZEN_WARN_S` | `check.py --content` |
| `--content` frozen: FAIL when one span covers this share | 0.95 | `check.FROZEN_FAIL` | `check.py --content` |
| `--content` frozen: a picture unchanged for at least this long is frozen | 0.5 s | `_common.probe.CONTENT_FREEZE_MIN` | `check.py --content` |
| `--content` frozen: frames this close count as unchanged (freezedetect noise) | -60 dB | `_common.probe.CONTENT_FREEZE_NOISE` | `check.py --content` |
| `--content` silence: WARN above this share below the silent level | 0.50 | `check.SILENCE_WARN` | `check.py --content` |
| `--content` silence: FAIL at this share | 0.95 | `check.SILENCE_FAIL` | `check.py --content` |
| `--content` silence: a silent run shorter than this is not counted | 0.5 s | `_common.probe.CONTENT_SILENCE_MIN` | `check.py --content` |
| `--content` dropout: a gap of sound at or below | -80 dBFS | `_common.probe.CONTENT_DROPOUT_DB` | `check.py --content` |
| ... between (s) and 1 s long, with sound on both sides | 0.02 s | `_common.probe.CONTENT_DROPOUT_MIN` | `check.py --content` |
| `--levels`: FAIL when one frame has more than this share of its luma (or of its chroma) samples out of the legal range | 1.0 % | `check.py --levels-tolerance` | `check.py --levels` |
| `--legalize`: the written file may keep this share of one frame's luma (or chroma) samples out of range (step `legal_levels`) | 1.0 % | `color.LEGALIZE_TOLERANCE_PCT` | `color.py --legalize` |
| a beat grid below this confidence is not snapped to | 0.5 | `_common.decision.BEAT_MIN_CONFIDENCE` | `cut.py --snap beats`, `scenes.py --beats` |
<!-- thresholds:end -->

Delivery targets per platform (`scripts/_platforms.py`). A file passes loudness within the
platform's tolerance of its target, and true peak at or below its ceiling plus 0.1 dB. The
maximum length (and the file size `check.py` reads from the same table) is an upload limit: the
table's as of `_platforms.UPLOAD_LIMITS_AS_OF`, guidance rather than a requirement, because
platforms change it and whoever uploads checks the current one. `check.py` WARNs over it;
`export.py` trims to it unless `--allow-long` and holds the written length to it with no tolerance.

<!-- platforms:start -->
| platform | loudness | tolerance | true peak | max duration |
|---|---|---|---|---|
| `tiktok` | -14 LUFS | ±2 LU | -1 dBTP | 600 s |
| `reels` | -14 LUFS | ±2 LU | -1 dBTP | 90 s |
| `shorts` | -14 LUFS | ±2 LU | -1 dBTP | 180 s |
| `youtube` | -14 LUFS | ±2 LU | -1 dBTP | 43200 s |
| `youtube-hdr` | -14 LUFS | ±2 LU | -1 dBTP | 43200 s |
| `youtube-av1` | -14 LUFS | ±2 LU | -1 dBTP | 43200 s |
| `x` | -14 LUFS | ±3 LU | -1 dBTP | 140 s |
| `linkedin` | -14 LUFS | ±3 LU | -1 dBTP | 600 s |
| `facebook` | -14 LUFS | ±3 LU | -1 dBTP | 14400 s |
| `podcast` | -16 LUFS | ±1 LU | -1 dBTP | — |
| `broadcast` | -23 LUFS | ±1 LU | -1 dBTP | — |
| `custom` | — | ±2 LU | -1 dBTP | — |
<!-- platforms:end -->

## Contents
- probe.py — inspect
- cut.py — cut / join segments
- fit.py — target duration and/or aspect, an exact box, rotate/flip
- crop.py — alias of `fit.py --rect`
- cropdetect.py — measure black bars, report the crop rectangle
- deinterlace.py — deinterlace interlaced footage
- denoise.py — reduce video noise/grain
- redact.py — blur, pixelate, or interpolate away an exact rectangle
- sphere.py — flat viewport extraction from 360/spherical video
- straighten.py — rotate by an arbitrary angle (horizon correction)
- insert.py — still image to a timed silent clip
- background.py — generate a solid-colour or gradient clip
- reverse.py — reverse playback
- stabilize.py — motion stabilisation
- sequence.py — numbered/globbed image sequence to video
- waveform.py — audio visualization and cut-review PNGs
- freeze.py — hold a frame for N seconds
- pad.py — add black/silent padding at the start/end
- speedramp.py — step through different speeds across a clip
- loop.py — repeat a clip
- broll.py — cut away to a B-roll clip and come back
- metadata.py — chapter markers and container tags, streams copied
- grid.py — composite clips into a grid
- silence.py — remove dead air / jump cuts
- join.py — concatenate with transitions
- render.py — the whole edit in one project.json
- Delivery templates — one command per destination
- scenes.py — scene changes and highlight candidates
- check.py — pre-delivery compliance
- batch.py — same recipe over a folder, cached
- caption.py --transcribe — optional local speech-to-text
- MCP server — the toolkit for any MCP client
- graphics.py — motion-graphics templates
- brand.json — one file for fonts, colours, logo, margins
- report.py — HTML delivery report
- multicam.py — align several cameras and switch between them
- verify.py — real-footage verification kit
- look.py — see the result
- caption.py — subtitles (static, animated, karaoke)
- overlay.py — logo, image, title, video picture-in-picture, chroma key
- sync.py — offset detection, alignment, drift correction
- color.py — HDR to SDR, LUTs, colour tags, Dolby Vision
- audio.py — clean-up, music, ducking, layout
- loudness.py — EBU R128 normalisation
- export.py — delivery presets
- proxy.py — low-bitrate proxy for analysis/preview

## Scripts

### probe.py — inspect
```
probe.py INPUT... [--compact] [--field duration|video.fps|...] [--keyframes-near T[,T...] [--keyframe-window 5]]
```
`--keyframes-near` adds `keyframes`: for each time, the video keyframes within `--keyframe-window`
seconds, and the nearest of those at or before it (`before`) and at or after it (`after`; either is
`null` when none is within the window), in seconds from the file's start. These are where a stream copy can start, and where `cut.py --smart` stops re-encoding.
JSON with `duration`, `video{codec,width,height,fps,pix_fmt,field_order,color_space,rotation,variable_frame_rate_suspected,hdr,hdr_signal,bt2020_or_hdr,hdr_format,start_time}`
(`hdr`, and `hdr_signal` equal to it, is true only for a PQ / HLG transfer or Dolby Vision;
`bt2020_or_hdr` also counts BT.2020 primaries on an SDR transfer, which `hdr_format` names "BT.2020 SDR"),
`audio{codec,channels,sample_rate,start_time}` (`start_time`: where the stream starts on the file's
own clock, `null` when unknown). `--compact` gives one line per file. `--field` prints one line
per file: a string as itself and any other value as JSON (`true`, `{"codec": ...}`), an empty
line for a field that is not there; with `--json` every line is JSON (a string quoted, a
missing field `null`).

### cut.py — cut / join segments
```
cut.py INPUT [--start T] [--end T | --duration T] [--segments A-B,C-D,... | --remove A-B,C-D,...] [--accurate | --smart] [--declick-ms 20 | --no-declick] [--edit-list | --no-edit-list] [--keep-hevc | --no-keep-hevc] [--vfr-guard sampled|average|off] [-o OUT]
cut.py INPUT --start T --end T --snap beats [--snap-tolerance 0.12] [--snap-source FILE] [--min-confidence 0.5]
cut.py INPUT --words words.json --word-segments 0-4,7-12 [--onset-search S] [--margin S] [--margin-lead S] [--margin-tail S]
cut.py INPUT --segments A-B,C-D [--audition DIR [--audition-seconds 2]]   # also a small clip of each join, cut from the written cut
```
Times accept `12.5`, `1:30`, `00:01:30.250`. Default is `-c copy` (snaps to
keyframes, instant, lossless); if the snapped result deviates more than
`--tolerance` (0.5 s) from the request, that segment is re-encoded automatically
(CRF 18: x264, or x265 Main10 at CRF 20, always `--quality` + 2, with the source's own tags for an HDR or BT.2020 source;
an SDR HEVC source (not BT.2020: that keeps its Main10 line and colour tags) stays HEVC as x265 8-bit BT.709, on VideoToolbox or NVENC under `--hw`,
by default (`--no-keep-hevc` uses x264);
`--codec` overrides all of them). `--accurate` always re-encodes; `--tolerance -1` never does for a keyframe snap
(a `--segments` join of open-GOP video, one whose later B-frame `.mp4`/`.mov` segment starts
between keyframes, or one that fails its check, still re-cuts).
A still picture is refused (`kind: input`): it has no length to cut, and `insert.py` makes a clip of it.
Multiple segments are concatenated in the order given. `--remove A-B,...` is the inverse: the ranges are dropped (overlaps merged, clamped to the file) and what is left is cut as `--segments` would cut it; a leftover shorter than one frame is not kept, nor (to a video output) one that holds less than one frame of picture, such as sound that runs past the last frame (a note names it), and a removal that leaves nothing is refused. It does not combine with `--segments`, `--start` (even `--start 0`), `--end`, `--duration` or `--snap beats` (a snapped edge could move into a dropped range). Every join the re-encode makes fades the sound for `--declick-ms` (20 ms) on each side, so butted cuts do not click; `--no-declick` butts them, and a stream-copy join (sound copied) is not faded. The result reports `declick_ms` (null when there was no re-encoded join). stderr reports whether
the result was "lossless stream copy" or "re-encoded"; when the snap forced a
re-encode, the result's `lossless_alternative` names the nearest keyframe
`--start` that would stream-copy instead, so the trade can be offered.
A single `.mp4`/`.mov` stream copy keeps its MP4 edit list by default, so the
picture starts at `--start`; `--no-edit-list` shifts its timestamps to zero
instead (`-avoid_negative_ts make_zero`), so the picture starts at the keyframe. With the edit list: `edit_list` and `stored_preroll_seconds` say so, `notes` warns that a
player which ignores edit lists shows the pre-roll, and the copy's length is
judged by its video (a copy that starts where asked but ends past `--tolerance`
re-encodes without offering another `--start`). `av_start_skew_seconds` is
audio start minus video start; a stream copy gets a note when it is more than
max(2 frames, 0.1 s) away from the source's own offset where the picture starts
(the keyframe the copy began from; `--start` with an edit list). It is
reported, not repaired. `-ss`/`-t` are passed to the microsecond; `--accurate`
seeks a second early and trims on the output side, so frames just before a
keyframe are kept. An `--accurate` re-encode of a video does not pass
`-avoid_negative_ts make_zero`, which shifted the picture by the AAC priming
(about 21 ms, more when a B-frame decode time is negative) while the sound
stayed at 0, and `fit.py --fps` then changed the frame count. A start that
lands on a frame leaves that frame at time 0. A start between frames begins on
the next source frame and may keep up to one frame of timestamp. A `.mp4`/`.mov`
edit list hides the priming. A source whose audio starts after its picture keeps
that offset. An audio-only `--accurate` cut
still uses `make_zero`; that priming is what `precision: codec_frame` counts
in the length, and it pads a sound that starts after `--start` with silence. A stream copy to an audio output
cannot: it starts at the sound's first packet, and an `audio_lead_dropped` warning (`{seconds,
segments}`) says how much silence it left out (from one frame of the picture on). `keyframe_snapped` equals `start_snapped`, which is measured: true when a copied picture starts more
than a frame from `--start`, or when its start could not be measured (an unknown start is
never claimed exact); `null` under `--dry-run`.
`--smart` is the keyframe-aware cut for H.264. A cut point between keyframes is re-encoded only
from that point to the next keyframe (and, at the end, from the last keyframe to the end point);
the whole GOPs between are stream-copied. The re-encoded parts are encoded with libx264 matched to
the source stream: profile, level, pixel format, reorder depth (B-frames), frame size, SAR and
colour tags. Every part is written as MPEG-TS, so each keyframe carries its own SPS/PPS and the
decoder switches parameter sets at every join. The parts are joined with the concat demuxer, each
with its exact length stated, and the output keeps the source's time base. The sound is cut from
the source on the same frame grid and encoded once (AAC).

Before it is moved into place, the result is checked:
- the frame count, and one frame per frame duration (no gap, no repeat);
- every copied packet against the source's (MD5 with the parameter-set and delimiter NAL units
  removed);
- framemd5 of every re-encoded part against the same frames decoded from the output, and of the
  first 300 frames of each copied part against the source's;
- the output's stream parameters and time base against the source's.

These are reported in `smart.checks` and as `smart_*` verification steps, and `mode` is `smart`.
When the source cannot be matched, the result is `mode: accurate`, `reencode_reason` holds
`smart_fallback` and `smart: {applied: false, reason, reason_code}`. This happens for:
- a source that is not H.264 8-bit 4:2:0 in Baseline/Main/High;
- an interlaced, variable-rate or HDR source;
- an open GOP at a copy boundary;
- a picture that starts after its sound at a segment's start, or more than 32 segments with sound;
- an ffmpeg write that fails (x264 cannot make the matched High profile at `--quality 0`);
- an output other than `.mp4`/`.mov`/`.m4v`/`.mkv`;
- any check failing.

`--smart` with `--accurate` is refused. `probe.py --keyframes-near T` lists the keyframes around a
time.
`reencode_reason` lists every cause of a re-encode (`requested`, `codec`, `vfr`,
`vfr_inconclusive`, `pcm_container`, `copy_failed`, `stream_lost`, `tolerance`, `concat_fallback`,
`smart`, `smart_fallback`); under `--dry-run`, which does not write or measure the output cut (a `--segments` dry run reads the source's packets), `possible_reencode_reason`
lists the ones a real run may still add to a plan of `mode: copy` or `smart` (`tolerance`: where a
copy lands is measured only from the written file), and a `notes` line says so;
`--segments` adds `segment_precision`; `precision` and `least_exact_precision` are the least exact one.
A `--segments` video copy join adds `join_check` (`packets`, `expected_packets`,
`max_step_seconds`, `audio_offset_ms` per part, `audio_parts_checked`, `ok`: the
written file measured against the source) and `segment_end_snap_seconds` (where
each part's end moved to its keyframe).

**`--audition DIR` (#581)** writes, after the cut, a clip of each join cut from the written file (so a
stream copy's join is heard at the keyframes it landed on, a re-encode's on the frame) and
`DIR/index.json`: silence.py's document (below), plus `path` (the cut's `mode`), `made_from` and the
clips' `commands`; `source_in` is where the next part begins on the source (its keyframe for a copy).
It needs two or more ranges and an existing `DIR`; a dry run writes nothing.

**Word-timed cuts (`--words`, `--word-segments`, #449).** `--word-segments 0-4,7-12` keeps inclusive
0-based word-index ranges of a whisper JSON (every word needs a timing: the indices count them all),
joined in order with `--declick-ms` like `--segments`, which it does not combine with. A range runs
from its first word's start less `--margin-lead` to its last word's end plus `--margin-tail`
(`--margin` is both; no default, so no margin unless asked), the start rounded down and the end up
to the source's frame grid; two ranges the margins make overlap meet at the middle. `--onset-search S`
looks `S` seconds either side of a start for where the sound rises (5 ms blocks: a 15 dB rise that
holds 30 ms, the one nearest the transcript time, never earlier than the previous word's midpoint)
and cuts from that: engines time a word after a pause early as often as late. With no rise there it
says `measured: null` and the transcript time stands. `word_segments` lists each range's words and
text, the transcript's times, the onset (`transcript`, `measured` or `reason`) and `cut`; a dry run
measures and writes nothing. `silence.py --margin-lead/--margin-tail` and `--sentence-*` already cut
dead air with a lead and a tail of their own.

**VFR guard (`--vfr-guard`).** `sampled` (default): `cut.py` samples
the packet timestamps before every copy (up to five 6 s windows; no decoding) into
`vfr_check` (`measured`: `sampled_cfr`, `vfr` or `inconclusive`, plus `guard`) and
re-encodes only on `vfr` / `inconclusive` (reasons `vfr` / `vfr_inconclusive`), so a
phone clip at 29.98 against a nominal 30 copies. `average`: a source
whose nominal and average frame rates differ (`variable_frame_rate_suspected`)
re-encodes as `--accurate` (reason `vfr`), and is then sampled into `vfr_check`; a
`sampled_cfr` there adds a note naming `--vfr-guard sampled`. `off` samples and
keeps the copy with a note.
Irregular timing between the windows is not seen; `--accurate` is always available.

A source with no B-frames (iPhone "Most Compatible" H.264) cuts its parts
from the keyframe at (or before) each start to the end
asked for, each part within `--tolerance`. A stream copy of video is also checked against the span its keyframes allow
(`copy_span`, #620): `snapped_segments` is `[[in, out], ...]`, where each copy can land (the
keyframe it begins at, the end keyframe or the requested end), and the written length is held to the sum of
those spans within one frame plus the source's reorder depth per part, not to `--tolerance`. A copy whose
in or out sits more than 0.25 s from the request adds the warning `copy_drift_large`. A multi-segment
copy also checks the written total against the request (`cut_total_duration`): its tolerance is the
smaller of `--tolerance` and the requested length, with a floor of one frame. A miss keeps the written copy with `verified: false` and a note
that suggests `--accurate`. On B-frame video a copied
`.mp4`/`.mov` part runs from the keyframe at (or before) its start to the first
keyframe at or after its end (never an earlier one), each end within
`--tolerance`, so the join is the source's own frames with no gaps; a later
segment that starts between keyframes there is re-cut (its hidden pre-roll
cannot cross a join). A source with **open GOPs** (x265's default, iPhone "High
Efficiency" HEVC) cannot be copied exactly across a join and is re-cut
(`concat_fallback`, named in `notes`). Every copy join is measured after it is
written (`join_check`): the frame count, each step at a join against the step
its parts predict, and each part's sound against its picture (audio packets
matched to the source; more than 5 ms off fails, a part with no unique match
is unmeasured). One that fails is re-cut. Only windows around the segments
(about 10 s each side, widened as needed) are read from the source, so a long
source costs what its segments do.
The parts are joined by stream copy only when they all copied and match: the
same streams with the same codec parameters, rotation, colour tags and
extradata. Otherwise every segment is **re-cut from
the source** into one re-encode (`concat_fallback`): frame-exact boundaries, the
audio's offset from the video kept, subtitles dropped and reported, and at most
32 segments per ffmpeg call. A segment shorter than one video frame is refused.
With `--accurate` the segments are always cut that way, in one encode (a part
encoded on its own ran an AAC frame past its picture, leaving a hole at every
join). A segment other than the last that runs past the end of the video is
ended with the video when it runs less than a frame past it, and otherwise keeps
its sound with the last frame held -- which forces the re-cut (`concat_fallback`,
named in `notes`). The last segment keeps the source's own sound-only tail.

**`--snap beats`** moves each in/out point to the nearest *measured*
beat within `--snap-tolerance` seconds (default 0.12, about a quarter of a beat
at 120 BPM). The grid comes from the input's own audio, or from
`--snap-source` — either a `scenes.py --beats --json` document (no second
decode) or a separate music file. The snap happens *before* the
keyframe/tolerance decision, so lossless-vs-accurate is judged on where the cut
actually lands.

"Measured" is exact: the only points a cut may move onto are the
`supported_beats` — the grid points a measured onset actually marks — never the
full regular grid, which by construction runs on through a passage with no music
in it. A cut asked for inside that passage stays where it was asked for, and
`snap.grid` is `"supported"` with `snap.grid_points` saying how many there were.
`--min-confidence` must be greater than 0: at 0 every grid is "reliable",
including one measured from noise.

The number of in/out points never changes: a point with no beat inside the
tolerance is returned unchanged, and no point is ever invented. Three
`kind: input` refusals, nothing written:

- confidence below `--min-confidence` → *"no reliable beat grid in this audio
  (confidence 0.21, needs 0.5): cutting to invented beats would move your in/out
  points to times nothing in the audio supports. Re-run with `--snap none`, or
  pass `--snap-source` from a music bed."*
- no audio stream → names `--snap none`.
- no in/out point at all (a whole-file copy) → there is nothing to snap, and
  this tool never proposes cuts of its own.

Result: `snap.mode`, `snap.tolerance`, `snap.confidence`, `snap.tempo_bpm`,
`snap.moved` (one row per point, with `from`/`to`/`delta`/`snapped`),
`snap.snapped`, `snap.unchanged`, `snap.grid`, `snap.grid_points`, and
`snap.source` (`"measured"` or the path). In a `render.py` result, `snap.clips`
carries one entry per snapped clip with `clip` naming its index, and the first
entry's keys are repeated at the top level for a single-clip project. A clip
served from `--cache` was snapped when it was first rendered, and says so
(`source: "cache"`) rather than reporting `snap: null`. A `--snap-source`
document that does
not carry `beat_grid.supported_beats` (one an old version wrote) is refused
rather than treated as if every grid point were supported, as is one whose
`tempo_bpm` is null while it lists beats.
`render.py` forwards a project's `"snap": {"to": "beats", ...}` (project-wide
or per clip) to this flag and reports what came back.

### fit.py — target duration and/or aspect, an exact box, rotate/flip
```
fit.py INPUT [--duration T --method speed|trim [--from-center] [--max-speed 4]]
             [--aspect 16:9|9:16|1:1|4:5|W:H --fit pad|crop|blur [--width W] [--height H] [--pad-color black] [--pad-fill color|blur [--pad-blur 20]]]
             [--rotate 90|180|270] [--flip h|v] [--fps N] [-o OUT]
             [--zoom in|out [--zoom-amount 1.3] [--zoom-start S] [--zoom-duration S] [--crop-x X] [--crop-y Y]]
fit.py INPUT --aspect W:H --fit crop --crop-path FILE [--crop-path-interp step|linear] [--width W] [--height H] [--fps N] [-o OUT]
fit.py INPUT --rect W:H[:X:Y] [--fps N] [-o OUT]
```
`speed` retimes video and audio together (pitch-preserving `atempo`). For
factors above 1.15 or below 1/1.15, choose an explicit `--method speed`
or a slow-motion filter when stretching. The result reports `large_speed_change`.
An implicit large retime fails with `fit_method_required`. The separate
`--max-speed` limit still applies. For slow motion add `--smooth blend`
(frame blending, fast) or `--smooth interpolate` (motion-compensated
`minterpolate`, fluid but roughly 10-20x slower than realtime; its frames are
made at `--fps` when given, else at the source's rate). `trim` keeps
the head (or the middle with `--from-center`). `--width`/`--height` set the
output size: give one and the other follows the aspect (source aspect if
`--aspect` isn't also given); give both for an exact frame. `--aspect` with neither gives that
aspect's delivery frame: 9:16 1080x1920, 16:9 1920x1080, 1:1 1080x1080, 4:5 1080x1350, any other
the source's long side. A `frame_smaller_than_source` warning says when that is smaller than the
source, as for a 4K clip. `--rotate` applies
a new clockwise rotation (90/180/270 swap width/height for 90 and 270 — this
is separate from the rotation *metadata* fit.py already reads to size a
source correctly); `--flip h|v` mirrors the picture; both can combine, rotate
first. `--fps` forces a constant frame rate; VFR sources are conformed
automatically even without it.
`--pad-fill blur` fills the letterbox/pillarbox bars with a blurred, scaled-to-cover copy
of the frame (the look every phone editor gives landscape footage posted as a Short/Reel)
instead of the solid `--pad-color`; `--pad-blur` is the blur radius. `export.py --fit pad`
takes the same two flags. `--fit blur` is the same fill named in one word and with the
background dimmed (`eq brightness=-0.15`) so the picture in front reads as the subject: the
whole frame is kept (nothing cropped), the borders are a blurred copy of it rather than black.
A delivery template asks for it as `"frame": {"aspect": "9:16", "fit": "blur"}`, or
`render.py --template tiktok clip.mp4 --fit blur`. The dimming is applied to SDR sources only:
an `eq` on PQ/HLG code values is not the −15 % perceptual dim it is on SDR, so an HDR source
keeps a blurred but undimmed background (and is never silently tone-mapped); `info` says so.
After a reframe (`--aspect`, `--width`, `--height`) the result's `picture` says where the
picture sits in the frame written: `{x, y, width, height}`, `frame_share` (its share of the
frame's area), `scale` (its width over the source's) and, for `--fit crop`, the source
pixels `cropped` on each side. It is measured by running the frame's own filters on a
uniform frame (no decode of the source), so a 202x360 frame holding a 202x114 picture is told
apart from a full-frame crop without a contact sheet; `subject_framing` stays unverified.
After a crop with a discarded margin, `crop_check` samples the kept source time
range and checks where luma motion falls. It uses edge detail when motion falls
below its measurement threshold. A `crop_content_off_centre` warning may suggest
`--crop-x` or `--crop-y`. An unavailable measurement reports `unmeasured`.
The warning can flag an individual sample even when most motion stayed in frame.
Use `look.py OUTPUT --at TIME` for each `crop_check.review_points[].output_time_estimate`
that is available. To compare a trimmed or retimed output with its input, extract the
source frame separately using the point's `source_time`. The window itself is data before anything
runs: `crop` (dry run, plan and result) gives `{x, y, width, height}` in source pixels and the
scaled frame's offset (#581). `--fit pad` and `--fit blur` state `placed` the same way: the picture's
`{x, y, width, height}` in the frame, `scale`, and the source size, which `picture` measures after a run.
`--crop-path FILE` (#803) moves the `--fit crop` window over time: a `detection-skill/reframe@1` document (`windows[]` of
`{t, shot, x, y, ...}`, one `window` size, `frame_size` checked against the input) or `{"width", "height", "points": [{"t", "x", "y"}]}`,
`t` in seconds on the input's clock and `x`/`y` the window's top-left in the displayed frame. The window (even size, same shape as
`--aspect`) is scaled to the output size; `--crop-path-interp linear` (default) moves between points, `step` holds the earlier one,
and two points at one time or a new reframe `shot` are a cut on one frame. A path shorter than the clip holds its first point before
`first_t` and its last after `last_t` and says so in `notes`. The result's `crop_path` is `{source, schema, points, interpolation,
window, first_t, last_t, clamped_points}` (`clamped_points` is 0: a window outside the frame is refused, `crop_path_window`, never moved;
an unreadable or empty path is `crop_path_invalid`); `crop`, `picture` and `crop_check` are not reported. It is refused beside
`--crop-x/-y`, `--rect`, `--zoom`, `--duration`, `--rotate` and `--flip`. Long paths go to ffmpeg as a `sendcmd` file, not one expression.
`--duration` on a still picture is refused (it has no length: `insert.py` makes a clip of it).
`--zoom in|out` (#647) is a timed push-in or pull-out of the delivered frame (after the
reframe, before the fades): linear from 1 to `--zoom-amount` (in; out goes back), between
`--zoom-start` (output seconds, default 0) and `--zoom-start + --zoom-duration` (default: the
end), the start zoom before and the end zoom held after, toward `--crop-x`/`--crop-y` (with
`--fit crop` the same anchor places the crop). Each frame is scaled (lanczos) and cropped back,
so every frame keeps its timestamp; the zoomed frame is the delivered one upscaled, with no
added detail. An amount of 1 or less (or one that scales the frame past 16384 px), a start at
or past the output's end, a move past it, and
`--zoom` on a still (`insert.py --zoom` animates one) are refused. The result's `zoom` reports
the move, and `zoom.check` compares the output's frame count, timestamps, duration and rate with
the source's packets; it is `measured: false` when the run also trims, retimes or regrids.

### crop.py — alias of `fit.py --rect`
```
crop.py INPUT --width W --height H [--x X --y Y | --center] [-o OUT]
crop.py INPUT --rect W:H[:X:Y] [-o OUT]
```
An alias: it runs the code `fit.py --rect W:H:X:Y` runs and writes the same
file, and is left out of the tool count and `tools/list` (`alias_of: fit` in the contract).
Without `--x/--y` (or with `--center`, or `--rect W:H`) the box is centred: x = (source width -
W) / 2, rounded down. `fit.py --rect` takes no other reframe option in the same run.
Crops to a literal `{x, y, width, height}` rectangle in source pixels —
distinct from `fit.py --fit crop`, which crops to an *aspect ratio* and picks
the rectangle for you. Use this when the rectangle is already known (a
face-detection box, a saved crop, a hand-picked region). The rectangle must
lie entirely inside the source frame (after accounting for display rotation);
`--width`/`--height` must be even (4:2:0 chroma) and are refused, never
rounded, if they aren't; an odd `--x`/`--y` is taken as given. The source's
subtitle track is kept (converted to mov_text in MP4/MOV, SubRip in Matroska);
`dropped_non_av_streams: true` says a subtitle or data stream is not in the output: the
container refused it. A refused data stream (a timecode track) is retried away alone, so the
subtitles beside it stay (`non_av_streams_dropped` fallback, `dropped: ["data"]`).

### cropdetect.py — measure black bars, report the crop rectangle
```
cropdetect.py INPUT [--seconds N] [--samples N] [--limit F] [--round N] [--motion-centre]
```
Measurement only -- writes no file. Samples `--samples` windows spread
across the file (default 5, totalling `--seconds` 10s of footage) and
reports the crop rectangle FFmpeg's `cropdetect` filter found most often, as
`{x, y, width, height}` ready to hand to `fit.py --rect W:H:X:Y`. `source_width` /
`source_height` are that same displayed frame: a 90° or 270° rotation swaps
the stored size, because the filter measures the picture after ffmpeg applies
the tag. Distinct from
`fit.py --fit crop`, which crops to a target aspect ratio it computes
itself with no black-bar measurement involved. A rectangle that matches the
full source frame means no bars were found: a picture that reaches every edge
is reported as the frame itself, and `--round` (default 16) rounds a detected
crop only (1080 is not a multiple of 16). Does not decide whether
removing detected bars is wanted -- genuine letterboxed content (a
scope-ratio film in a 16:9 frame) "detects" the same way as accidental
bars; look at the frame before cropping it away. The windows never overlap: a clip shorter than
`--seconds` is read once from end to end, in as many of them as fit. `windows` / `windows_failed`
say how many windows were sampled and how many ffmpeg could not decode (those
are skipped, with a `cropdetect_windows_failed` warning; all of them failing is
a `kind: ffmpeg` failure). `--limit` is a fraction of the top pixel code, 0..1;
`--limit 1` is written to FFmpeg as that top code (255 for an 8-bit source), since
FFmpeg reads a bare `1` as code 1.

`--motion-centre` reports the motion centroid once per second, sampled
across the same windows: `motion_centre: [{time, x, y, x_frac, y_frac, motion}]`,
`x`/`y` in source pixels and `x_frac`/`y_frac` as a 0..1 fraction of
`source_width`/`source_height`. A frame with no measured motion in a window
reports `x`/`y`/`x_frac`/`y_frac: null` and `motion: 0`. Report only, like the
crop rectangle above -- this hands the calling agent numbers to reframe a 9:16
crop with; it never picks the subject or the crop box itself.

### deinterlace.py — deinterlace interlaced footage
```
deinterlace.py INPUT [--mode frame|field] [--parity auto|tff|bff] [--only-interlaced] [-o OUT]
```
Wraps FFmpeg's `yadif` filter. `--mode frame` (default) keeps the source
frame rate; `--mode field` emits one frame per field, doubling the output
frame rate. `--parity` overrides field order when the container gets it
wrong; `--only-interlaced` skips frames the source doesn't itself mark
interlaced. A file *marked* interlaced is named by `probe.py` (`video.field_order`;
`(interlaced)` with `--compact`), by `check.py`, and in the `notes` of every tool that
encodes its picture, which makes one frame of two fields. Whether an unmarked one needs
deinterlacing is a `look.py` judgement call (visible combing on motion).

### denoise.py — reduce video noise/grain
```
denoise.py INPUT [--strength low|medium|high] [--luma-spatial F] [--chroma-spatial F]
                  [--luma-temporal F] [--chroma-temporal F] [-o OUT]
```
Wraps FFmpeg's `hqdn3d` filter. `--strength` picks a tested preset scaling
all four of hqdn3d's spatial/temporal luma/chroma parameters together; the
four `--luma-*`/`--chroma-*` flags override any of them individually.
Heavier denoising trades fine detail for a cleaner but softer image -- for
audio noise reduction use `audio.py --denoise` instead, this tool only
touches the picture.

### redact.py — blur, pixelate, or interpolate away an exact rectangle
```
redact.py INPUT --x X --y Y --width W --height H [--mode blur|pixelate|delogo]
                 [--blur-strength N] [--block-size N] [-o OUT]
```
Same rectangle convention as `crop.py` -- the rectangle must already be
known (a saved detection box, a hand-picked region); this tool does not
locate faces, plates, logos or burned-in text itself. `--mode blur`
(default) box-blurs the rectangle; `--mode pixelate` mosaics it into
`--block-size`-px blocks, the more unmistakably-redacted look often wanted
for compliance footage. `--mode delogo` runs ffmpeg's `delogo` filter,
which fills the rectangle from the picture around it: a fixed logo or a
burned-in line that does not move. That is a border blend, not inpainting,
and a logo that travels or subtitles that change position are out of
scope. The filter reads a 1 px ring outside the box, so the box cannot
touch the frame edge, and it only interpolates 8-bit YUV (an HDR or 10-bit
source is refused; `color.py --to-sdr` first). Blur and pixelate cover the
rectangle exactly at an odd `--x`/`--y` too (on 4:2:0 the chroma sample on an
odd edge is shared with the pixel outside). The rest of the frame, and
the whole clip's timeline, are untouched -- to cover only part of the
timeline, `cut.py` the clip into segments first.

### sphere.py — flat viewport extraction from 360/spherical video
```
sphere.py INPUT [--input-projection equirect|fisheye|dfisheye|c3x2|c6x1|barrel|cylindrical|hequirect]
                 [--yaw D] [--pitch D] [--roll D] [--h-fov D] [--v-fov D]
                 [--width W] [--height H] [--interp METHOD] [--stereo mono|sbs|tb]
                 [--audio-stream N] [-o OUT]
```
Wraps FFmpeg's `v360` filter to bake out an ordinary flat clip pointed at a
fixed direction — the same "look this way" operation a VR headset or a 360
player's viewport does. `--yaw`/`--pitch`/`--roll` aim the camera (each
-180..180, default 0); `--h-fov`/`--v-fov` set how wide the view is (each
1..170; `--h-fov` defaults to 90, and without `--v-fov` the vertical view is the
one that keeps the output's pixels square, 58.7 at 90 and 1920x1080; a pair that
is not square-pixel is drawn as given and said in `notes`). `--input-projection` must match the source's own
projection (default `equirect`, the most common capture/export format) —
this tool cannot detect it from the pixels, so a wrong value produces a
distorted or garbled output, not an error. There is no subject detection or
tracking here: only the typed aim you give it. For a shot that follows a
moving subject, call this once per keyframe viewpoint from outside this
tool. `--width`/`--height` must be even (4:2:0 chroma); default 1920x1080.

### straighten.py — rotate by an arbitrary angle (horizon correction)
```
straighten.py INPUT --degrees D [--fit crop|pad] [--fill-color C] [-o OUT]
```
Distinct from `fit.py --rotate`, which only turns the picture in exact
90-degree steps -- this wraps FFmpeg's `rotate` filter for a small
corrective tilt (`--degrees`, -45..45). Rotating by a non-90-degree angle
leaves triangular gaps at the corners: `--fit crop` (default) scales up
just enough to fill the frame with no visible gap, losing a thin border of
the original picture; `--fit pad` keeps the full original picture and fills
the gaps with `--fill-color`. Does not measure the tilt itself -- give the
degrees once you can see how far off it is (a `look.py` judgement call).

### insert.py — still image to a timed silent clip
```
insert.py IMAGE --duration T [--width W] [--height H] [--fps N]
                 [--zoom in|out [--zoom-amount 1.3]] [--pan left|right|up|down] [-o OUT]
```
Produces a silent, exact-duration clip from one image. `--width`/`--height`
resolve like `fit.py`'s (one given -> the other follows the image's aspect;
both given -> exact frame, scaled to fill and centre-cropped, never
distorted). `--zoom in|out` is a Ken Burns effect: a slow linear zoom across
the whole clip, ending (zoom in) or starting (zoom out) at `--zoom-amount`
(default 1.3). `--pan` drifts the visible window across the image while
zoomed — it needs `--zoom` (panning uses the extra image area a zoom exposes).

### background.py — generate a solid-colour or gradient clip
```
background.py -o OUT --duration T --width W --height H
              [--color C | --gradient C1:C2 [--angle DEG]]
background.py -o OUT.mov --duration T --width W --height H --transparent
              [--alpha-codec prores4444|qtrle|png|vp9] [--alpha-mode straight|premultiplied]
```
No input file: ffmpeg's own `color`/`gradients` source filters generate the
clip directly. For a title-card background, a placeholder layer, or a base
for `overlay.py` to composite onto. `--width`/`--height` must be even.
`--angle DEG` (any value, 0 = left to right, 90 = top to bottom) runs the gradient from the corner
the direction starts from (C1) to the opposite one (C2).
`--transparent` writes a canvas with alpha 0 in every pixel in an alpha line:
ProRes 4444 with 16-bit alpha (default; `.mov`/`.mkv`), `qtrle` (`.mov`), `png`
(`.mov`/`.mkv`) or `vp9` (`.webm`/`.mkv`). It is the base layer
`graphics.py --keep-alpha` and `overlay.py --keep-alpha` draw one element on, for
a per-element layer with transparency. Every written frame's alpha is read back
(`alpha` step, expected 0); `--color`/`--gradient` do not apply.

### reverse.py — reverse playback
```
reverse.py INPUT [--no-audio] [-o OUT]
```
Reverses video (and audio, unless `--no-audio`) with ffmpeg's `reverse`/
`areverse` filters, which buffer the whole clip in memory — keep this to
clips it makes sense to reverse (seconds to a couple of minutes), not
something this tool limits for you. A `memory_heavy` warning says when the
decoded frames come to more than about 2 GiB (size, chroma, depth and frame
count, not the length alone). A subtitle track is not carried (its cues would keep
their forward times): `source_carry` and a `source_items_dropped` warning say so.

### stabilize.py — motion stabilisation
```
stabilize.py INPUT [--shakiness 1-10] [--smoothing N] [--zoom 0-100] [-o OUT]
```
Two-pass `vidstabdetect`/`vidstabtransform`: pass 1 analyses camera motion to
a temporary transforms file (deleted after the run), pass 2 smooths and
re-renders. `--shakiness` (default 5) trades analysis time for how much
motion it looks for; `--smoothing` (default 15) is how many neighbouring
frames the camera path is averaged over; `--zoom` crops in slightly to hide
the black edges stabilizing can introduce, and is the only zoom applied (0, the
default, keeps the original framing and lets the edges show: vidstab's own
"optimal zoom" is off). Needs an ffmpeg built with
`--enable-libvidstab`; `doctor` reports this tool `usable: no` when that's
missing (a plain Homebrew ffmpeg build, for example) rather than failing at
run time. The frames keep their times, so the source's subtitle track is kept
as `crop.py` keeps it (`dropped_non_av_streams` says when it could not be).
vid.stab aborts on an RGB picture, so an RGB source (a PNG, a qtrle or
PNG-in-MOV clip) is stabilized as a YUV 4:4:4 copy (converted to BT.709 as every SDR RGB
re-encode is, or, for an HDR or BT.2020 RGB source, with the matrix its 10-bit line tags;
FFmpeg's own conversion for an SDR source on a `--codec prores` line), with a note; the
output's pixel format is the encoder line's (`probe.video.pix_fmt`).

### sequence.py — numbered/globbed image sequence to video
```
sequence.py --dir DIR --pattern "frame_%04d.png"|"*.png" --fps N
            [--start-number N] [--width W] [--height H] [-o OUT]
```
Turns a numbered or glob-matched set of still images into a video. Glob
matches are ordered naturally (`img2` before `img10`). The match
is checked on disk before ffmpeg runs (an empty match or a missing first
frame is refused here, not discovered from an opaque ffmpeg error), and every
frame is decoded once (ffprobe) before the encode. When that check completes, a
frame that is not an image it can decode (a text file named `.png`, a truncated
PNG) is refused, `kind: input`, `reason: still_unreadable`, with the frames
named. When ffprobe fails on the frame list or reads back no frame, the frames
are not checked: a note says so and the encode runs.

### waveform.py — audio visualization and cut-review PNGs
```
waveform.py INPUT [--style waveform|spectrum] [--width W] [--height H] [--fps N]
                   [--color C] [--background C] [--waveform-mode M] [--split-channels]
                   [--image PATH] [--image-fit cover|contain|blur]
                   [--position bottom|centre|top|strip] [--vis-height FRAC] [--opacity 0..1]
                   [--platform NAME] [--srt FILE | --text FILE] [--title TEXT] [--brand brand.json]
                   [--on-silent warn|fail] [--silence-threshold -50] [-o OUT]
waveform.py INPUT --at TIME [--at TIME ...] [--window SECONDS] [-o OUT.png]
```
Renders the input's audio as a video: `--style waveform` (default, FFmpeg's
`showwaves`) draws amplitude over time; `--style spectrum` (`showspectrum`)
draws a frequency-over-time heatmap instead, reading more out of dense
mixes at the cost of being less immediately readable. The output always
carries the audio it visualizes. The default output of an audio input is
`<name>_waveform.mp4` (an audio extension cannot hold the picture), and `-o` with an audio
extension is refused. For an audio-only input (no video stream
needed) or any file with an audio track worth visualizing.

For cut review, `--at` draws one waveform PNG per supplied time. The orange line marks
that time and the label states the selected window length. `--window` is the full span
around each point (default 2 seconds, maximum 30). Near either end it is clipped to the
source. For multiple points, the file names use `_01.png`, `_02.png`, and so on.
Use `--audio-stream` to choose the track. The JSON lists the written paths and windows in
`waveforms`, or planned paths and windows in `planned_waveforms` on a dry run.
Listen to the cut when deciding whether it interrupted speech.

**Audiogram.** `--image PATH` puts a local still behind the
visualisation, which is what turns a podcast episode into something postable.
`--image-fit cover` (default) scales to cover and centre-crops; `contain` pads
with `--background`; `blur` uses fit.py's blurred-pad plate. `--position`
places the band (`strip`, the default, is a band of `--vis-height` -- a
fraction of the frame, default 0.35 -- along the bottom, the podcast
convention); `--opacity` fades the visualisation over the plate. `--platform`
takes the frame size and fps from the delivery table and refuses a destination
with no frame (`podcast`) -- the still is fed at that rate, so the plate cannot
quietly decide the output's frame rate, and the run verifies the rate it
announced along with the frame size and the duration. `--image` must be a file
ffmpeg can actually decode: one that is not is refused (`kind: input`) before
any encode starts. `--title` draws one label through graphics.py's
sticker template and `--srt`/`--text` burns captions by running caption.py
afterwards -- both as second processes, so neither of those code paths is
re-implemented here. `--image` must be a readable local file: a URL is refused
(`kind: input`), nothing is fetched, and the skill never invents cover art --
give an image or a colour. The title and caption stages receive `--overwrite`, `--timeout`,
`--fast` and `--dry-run`, and a failed stage reports that tool's own error kind; a missing
`--srt`/`--text` file is refused (`kind: input`) before anything is encoded. Every run's result carries an `audiogram` object (style,
background, image, position, vis_height, platform, captions, title, stages,
verified). A real run peak-measures the input audio: at or below `--silence-threshold`
(default -50 dBFS) the render is a flat line, so `--on-silent warn` (default) renders it with
`silent: true` and a note and `fail` refuses (`kind: input`) before encoding; `silent` is
`null` under `--dry-run`. An `--image` ffprobe reports as 0x0 is refused as undecodable.
`render.py --template audiogram` is the one-call form; it is
deliberately not part of `--template all`.

### freeze.py — hold a frame for N seconds
```
freeze.py INPUT --hold T [--at T] [--mode insert|extend] [-o OUT]
```
`--at` (default: the last frame) is the timestamp to freeze; `--hold` is
how long the freeze lasts. `--mode insert` (default) inserts the hold at
`--at`, pushing everything after it later by `--hold` seconds. `--mode
extend` only works with `--at` at (or past) the clip's end and just makes
the last frame last `--hold` seconds longer, with nothing pushed; `--mode insert` at
the clip's end (no `--at`) does the same. Audio is
silent during the held frame in `--mode insert` (there is no source audio
for a frozen moment that didn't exist before). A hold inside the clip or at
its start drops a subtitle/data track rather than copy it with timestamps that
no longer match the pushed picture (`dropped_non_av_streams: true` in the
result), as `fit.py --method speed` does; a hold of the last frame (`--mode
extend`, or no `--at`) pushes nothing and keeps it.

### pad.py — add black/silent padding at the start/end
```
pad.py INPUT [--start T] [--end T] [--color C] [-o OUT]
```
Distinct from `fit.py --fit pad`, which pads the *frame* (letterbox/
pillarbox bars around each existing frame) -- this pads the *timeline*:
extra seconds of solid colour and silence before and/or after the clip's
existing content (seconds or `mm:ss`). At least one of `--start`/`--end` must be > 0.

### speedramp.py — step through different speeds across a clip
```
speedramp.py INPUT --segment START-END:FACTOR [--segment ...] [-o OUT]
speedramp.py INPUT --speed FACTOR [--start TIME] [--end TIME] [-o OUT]
```
Distinct from `fit.py --duration --method speed`, which applies one
constant factor to the whole clip -- this takes a list of `--segment`
pieces (repeatable) covering the clip start to end with no gaps or
overlaps, each played at its own constant speed (pitch-preserving audio,
matching `fit.py`), then concatenates them: "speed up, then slow way down
for the punch, then speed back up," built from a few constant segments
rather than a continuous curve. `START`/`END` take seconds or `mm:ss`;
`FACTOR` is 0.05..20 (2.0 = twice as fast,
0.5 = half speed). Picking exactly where a ramp should ease in or out is a
judgement call for the calling agent, made concrete here as the segment
boundaries it supplies.
The last segment may end up to 0.5 s before the clip does (a rounded length): what is left after it is
not in the output, and `notes` names the seconds.
`--speed F --start A --end B` (since #676) is one span at F and the rest at 1x, the same command as
`--segment 0-A:1 --segment A-B:F --segment B-END:1`; `--start` defaults to 0 and `--end` to the clip's
end. It is either that or `--segment`, never both, and `--start`/`--end` without `--speed` are refused.
A subtitle/data track in the source is not carried into the retimed/concatenated
output; the result says so with `dropped_non_av_streams: true`.

### loop.py — repeat a clip
```
loop.py INPUT --times N | --duration T [--crossfade S | --boomerang] [-o OUT]
```
`--times` repeats the whole clip that many times back to back (2 =
original + 1 repeat). `--duration` instead loops (and trims the last
repeat) to hit an exact target length. For a background loop, an ambient
bed, or filling a fixed slot length with a short clip. Without `--crossfade`
the loop point is not smoothed: a clip that doesn't already loop cleanly
shows a visible cut/pop at each repeat.
`--crossfade S` makes the clip loop first: its last S seconds (whole frames)
fade into its first S, picture and sound, so each seam continues the motion.
One repeat is then the clip minus S (a 4 s clip with `--crossfade 1` repeats
every 3 s), S may be at most half the clip, and `--times 1` writes one
seamless loop file. The repeat is written losslessly to a temporary file
first, so the output still has a single lossy encode.
Every run except `--boomerang` measures the first seam of the written file
(`seam`: the picture step across it against the typical step between
neighbouring frames, and the sound level step in dB) and checks the length
against the request (`expected_duration`, within 1.5 frames).
`--boomerang` plays the clip forward, then backward (frames 0..N-1, then
N-2..1, repeated), so any clip loops without a jump and neither turnaround
frame is shown twice. `--times` then counts round trips (1 is allowed), and
`--duration` trims the last one. A boomerang is silent (reversed sound plays
backwards; a source's audio is dropped with a `notes` line), so add a bed with
`audio.py`. It holds the decoded clip in memory like `reverse.py` and warns
above ~2 GiB; a clip needs 3 frames at least, and one cycle at most 32767
(ffmpeg's `loop` filter).

### broll.py — cut away to a B-roll clip and come back
```
broll.py A.mp4 --insert B.mp4 --at T [--duration D | --end T2] [--from T3]
               [--insert ... --at ...] [--audio a|b|mix] [--pad-color black] [-o OUT]
```
A plays as it is; during each window B's picture is shown instead (scaled and
padded to A's displayed frame, A's fps; a 90° or 270° rotation swaps the
stored size), and A resumes at its own time when the window
ends -- a cutaway, not a splice, so the output is exactly as long as A. One
`--insert`/`--at` pair per cutaway (`--duration`, `--end`, `--from` are per
cutaway too, or given once for all; defaults 4 s and 0); windows may not
overlap or run past A's end, and B must have enough material from `--from`.
A still picture as B is shown for the whole window.
`--audio a` (default) keeps A's audio untouched and stream-copied; `b` replaces
it inside each window with B's; `mix` plays both. The output's length is
verified against A's.
A subtitle/data track in the source is not carried into the retimed/concatenated
output; the result says so with `dropped_non_av_streams: true`.

### metadata.py — chapter markers and container tags, streams copied
```
metadata.py INPUT [--chapters chapters.txt | --clear-chapters | --auto-chapters]
                  [--min-chapter S] [--max-chapters N] [--from silence|scenes|both]
                  [--silence-threshold dB] [--silence-min S] [--scene-threshold N]
                  [--chapters-out FILE] [--description-out FILE]
                  [--title T] [--artist A] [--album A] [--comment C] [--date D] [--genre G] [-o OUT]
```
`chapters.txt` holds one chapter per line, `TIME TITLE` (cut.py's time syntax:
seconds, mm:ss, hh:mm:ss.ms; a `-`, dash, `|` or `:` between the two, as in
`0:00 - Intro`, is not part of the title); each chapter ends where the next starts and the
last runs to the end of the file. Starts must ascend and lie inside the file.
Every stream is `-c copy` (bit for bit; `probe` reports the result under
`chapters` and `tags`), so this is instant and lossless. Chapter markers need a
container that can hold them (.mp4/.m4v/.m4a/.mov, .mkv/.mka/.webm); `.wav`,
`.gif`, `.mp3` and `.flac` outputs are refused for `--chapters` rather than
silently dropping them. Tags alone are written to any container that has them.
`--clear-chapters` removes existing markers; an empty tag value (`--comment ""`)
clears that tag. Because nothing is converted, an output container that does not take one of
the source's streams as it is refuses the run before ffmpeg starts (`kind: input`, a dry run
too): a SubRip or ASS track into `.mp4`/`.mov`, a mov_text track into `.mkv`, a data stream
(a timecode track) into Matroska or WebM, an attachment outside Matroska. Keep the source's
container (the default output does), or change it first with `export.py --preset copy`, which
converts a text track. An audio-only extension for a source with a picture is refused too
(reason `output_extension_audio_only`).

**Proposed chapters.** `--auto-chapters` measures the file's own
structure instead of reading a file: silencedetect for the pauses (`--from
silence`), scdet for the scene cuts (`--from scenes`), both by default. A
chapter starts where speech resumes; a scene cut within 1 s of one is the same
event and merges to `silence+scene` evidence, which `--max-chapters` never
drops before a single-evidence marker. `--min-chapter` (default 60, a
long-form default) is the shortest chapter, and nothing is proposed within it
of the end of the file. **Two detectors mean two full decodes of the input**
(`notes` says so); `--from silence` is the cheap path. Every title is
`Chapter N` and the result says `"titles": "placeholder"`: the skill proposes
where a chapter starts, it cannot know what is in one -- naming them is the
caller's job, and asking this skill to do it is a refusal.
`--chapters-out FILE` writes the proposal in this tool's own `--chapters`
format, to the millisecond, so the titles can be edited and fed straight back;
`--description-out FILE` writes the YouTube block (`00:00 Chapter 1` per
line, rounded down to the second). The output is still `-c copy`. An input
with no video degrades to `--from silence` with a note; an explicit `--from
scenes` on it is refused, as is `--from silence` on an input with no audio.
The result gains `auto_chapters` (source, min_chapter, proposed, kept,
titles, chapters with their evidence, description_block, files).

### grid.py — composite clips into a grid
```
grid.py CLIP1 CLIP2 [...] --cols N --rows N [--cell-width W] [--cell-height H]
                          [--label auto|none] [--font NAME] [--audio-from I]
                          [--pad] [-o OUT]
```
Letterboxes every clip into a common `--cell-width`x`--cell-height` cell (no
stretching) and tiles them `--cols`x`--rows`, filled left-to-right,
top-to-bottom -- the input count must equal cols*rows exactly. `--label auto`
(default) burns each clip's filename (extension stripped) into its cell's
bottom-right corner; `--label none` skips it. No audio unless `--audio-from`
picks one input's track by index -- mixing every clip's audio together is
rarely useful for a comparison grid, so this tool never does that silently.
Runs only as long as the shortest clip by default; `--pad` instead holds
each shorter clip's last frame (with silence) out to the longest. A still
picture fills its cell for the grid's length; a grid of stills only is refused.

### silence.py — remove dead air / jump cuts

To match the pauses in a finished reference, run `silence.py REFERENCE --extract-profile -o editor.json`.
Preview with `silence.py INPUT --profile editor.json --dry-run`, then supply `-o master.mkv` to render
and verify. [Presets, protected ranges and saved plans](../docs/contract.md#pacing-profiles-and-the-independent-master-gate).
```
silence.py INPUT [--threshold -35] [--min-silence 0.6] [--margin 0.2] [--margin-lead S] [--margin-tail S] [--min-keep 0.2] [--list]
           [--sentence-min-silence S] [--sentence-margin-tail S]  (with --words FILE or --transcribe) [--edl keep.txt] [--timemap map.json|map.csv] [--audition DIR [--audition-seconds 2]] [--speech-aware] [-o OUT]
silence.py INPUT --filler --words transcript.json [--filler-lang auto|en|ja|ko|zh|es|de|fr|pt|it|nl|pl|ru|tr]
           [--filler-words FILE] [--filler-extra W,W] [--filler-keep W,W] [--filler-pad 0.02]
           [--transcribe] [--engine auto|parakeet-mlx|parakeet.cpp|whisper.cpp|faster-whisper|openai-whisper]
           [--model MODEL] [--filler-list] [--max-cuts 400]
```
Runs `silencedetect`, keeps `--margin` seconds of air around speech (none at the start or the
end of the sound, where there is no speech to keep it for), drops
gaps shorter than `--min-silence`, and re-encodes the kept ranges the way `cut.py --segments
--accurate` does: both streams cut on the same frame times, so the sound never drifts from the
picture at the cuts, and a sound that starts late keeps its offset. `--list` prints silences, kept ranges and seconds removed
without rendering; `--edl` saves the kept ranges in `cut.py --segments` format
so the user can edit the list by hand (written once the cut is, as `--timemap` is). `--max-cuts N`
(400) refuses to render more than N removal ranges; `--list` reports them whatever their number. Quiet rooms need `--threshold -40`
to `-45`; noisy ones `-30`. Always tell the user how many seconds were removed.

**Breaths and weak word endings.** `--margin` is the padding kept on each side of every cut
(default 0.2 s; give 0.3 s for a speaker who trails off). It is kept around
silences only: a filler word's cut is the word plus `--filler-pad`. `--margin-tail`
is what is kept after speech ends and `--margin-lead` what is kept before it starts again; each
defaults to `--margin`, and the result's `margins` gives the two values used. A last syllable that
is mostly breath wants more tail than the next word wants lead (`--margin-lead 0.1 --margin-tail
0.4`). `--speech-aware` keeps the short
breaths inside a sentence and cuts only at sentence-boundary pauses. A `--threshold` set too high
(-25, say) counts a weak word ending as silence: the result then warns.

**Pauses inside a sentence and after one.** With word timings (`--words FILE` or `--transcribe`),
`--sentence-min-silence S` and `--sentence-margin-tail S` give a silence that follows a sentence
end its own floor and its own tail; every other silence keeps `--min-silence` and `--margin-tail`.
A sentence end is a transcript word whose text ends in `. ! ? 。 ！ ？ …` (also `।` and `؟`), read
from the transcript and never from the sound; the word before a silence is the last one
whose own midpoint lies before the silence's midpoint, which holds when the engine stretched a
word's timing into the pause. `--words talk.json --min-silence 0.2 --sentence-min-silence
0.3 --margin 0.1 --sentence-margin-tail 0.3` tightens pauses inside a sentence from 0.2 s and
after one from 0.3 s, leaving the sentence end more room. The result lists `silence_positions`
(`sentence_end` or `inside`, one per entry of `silences`) and `sentence` (`min_silence`,
`margin_tail`, `source`, `word_timings`, `sentence_end_words`, `silences`). With no such punctuation
in the transcript no silence is a sentence end: every one uses `--min-silence` and `--margin-tail`,
and the run warns `sentence_ends_not_found`. Not with `--speech-aware`,
which takes a sentence boundary from the pause's length instead; without a transcript the flags
are refused. With `--filler` they turn silence removal on as well (`--filler` alone removes
only the words), reading the same transcript.

**Cut levels.** Every run measures the RMS level 50 ms either side of each cut on the
source (`cut_points`: `source_time`, `output_time`, `edge` out/in, `rms_dbfs` of the loudest
channel, `null` for digital silence; the whole key is `null`, with a `cut_levels_unmeasured`
warning, when the source could not be decoded for it) and lists in `cut_warnings` the cuts whose level is within 10 dB of `--threshold`,
with a `cut_near_sound` warning. Room tone sits well below the threshold; a breath or a word's
weak tail sits just under it. This is a pointer for listening, not a verdict: `verified` is
unchanged, and filler-word cuts (which sit in sound by design) are measured but not flagged.

**`--timemap FILE`** writes the source-to-output time map: every kept range with its
source and output times, and every removed range with the output time it was cut at. `.csv`
gives `type,source_start,source_end,output_start,output_end` rows (a removed row's two output
columns are its cut point); any other path must end in `.json`. Use it to re-time subtitles
made on the source, or to find a removed sentence again. Its times advance by the exact
lengths of the ranges the render cuts on (with a picture, each bound on its nearest frame time;
with sound alone, as asked), rounded only when written, so nothing adds up over many cuts; they
are computed, not measured on the written file. An existing map is refused without `--overwrite`,
and a missing directory or a directory at the path as `kind: input`, before anything runs (a dry
run predicts both); the map is written only after the cut is, so a failed or refused encode
leaves none. A dry run writes nothing.

**`--audition DIR` (#581)** writes, per join between two kept ranges, a short clip of the cut as
it sounds there: `--audition-seconds` (2, 0.5..10) of the range before the join and of the one
after it, each side at most its own range, joined the way the cut is (no fade, the default codec), at most 360
lines high (never enlarged), a fast small encode, `DIR/cut_000.mp4` (`.m4a` for a sound-only
cut), and `DIR/index.json` listing them: `cut_index`, `source_out`, `source_in`, `output_t`,
`clip`, `clip_source`, `join_at` (seconds into the clip) and the measured `duration` and `audio`.
The result's `audition` is the same document. `DIR` must exist; an existing clip or index is
refused without `--overwrite`. The clips come before the cut; under `--list` they are all that is rendered, so the joins
are heard before anything is cut; a range removed at the file's start or end joins nothing and
has no clip. A dry run plans the commands and writes nothing.

**`--filler`** removes filler words as well, through the same
`keep_ranges()` graph with more, shorter ranges. It is **never**
applied without measured word timings: pass `--words` (a whisper JSON carrying
per-word `start`/`end`, or whisper.cpp's `--output-json-full` document) or `--transcribe` (the same local engine `caption.py`
uses, never required). There is no heuristic fallback — finding an "um" by
looking for short quiet blips would cut real speech, so the tool refuses
instead. `--filler-list` reports what would go and writes nothing.
Built-in lists: en, ja, ko, zh, es, de, fr, pt, it, nl, pl, ru, tr. They hold
hesitation sounds only; words that are as often content (`like`, 저, 那个, 啊, ну) are
`--filler-extra` material. Chinese and Japanese are cut only where the transcript shows
a word boundary on each side (punctuation or a 0.1 s pause), because whisper splits them
into tokens rather than words.
`filler.matched_untimed` counts listed words the transcript gives no usable
timing for (not removed, and a `filler_words_untimed` warning), and
`matched_too_long` those longer than a filler (a held vowel, kept).

Built-in lists, one per language:

| lang | words |
|---|---|
| en | um, uh, erm, hmm, mm, mhm, er, ah |
| ja | えー, えーと, えっと, あの, あのー, その, そのー, まあ, なんか |
| ko | 어, 어어, 에, 음, 음음, 으음, 흠 |
| zh | 呃, 呃呃, 嗯, 嗯嗯, 唔 |
| es | eh, este, esto, mmm |
| de | äh, ähm, hm |
| fr | euh, hein |
| pt | é, hum |
| it | ehm |
| nl | eh, ehm, uh, uhm, hm |
| pl | yy, yyy, ee, eee, em, emm, hmm |
| ru | э, ээ, эм, эмм, мм, хм |
| tr | ıı, ııı, ee, eee, hmm |

**Discourse markers are not disfluencies.** `like`, `tipo` and `cioè` are
deliberately *not* in the default lists: they are grammatical words in most
sentences, and removing them cuts meaning rather than noise — a judgement about
content, which this skill does not make. They are reachable with
`--filler-extra like`, which says so in its own `--help`. Japanese `なんか` is
in the `ja` list because leaving it out makes the flag useless for Japanese,
and it is orthographically identical to the pronoun use — so every run that
removes one warns, and `--filler-keep なんか` takes it back out. Matching is
case-folded, punctuation-stripped and whole-token only: `umbrella` survives.

Four refusals, all before any encode:

- `--filler` with neither `--words` nor `--transcribe` → names both flags.
- `--transcribe` with no engine on PATH → the same message `caption.py` gives,
  with its install lines (Parakeet and whisper engines). Engines that were found
  but did not transcribe are named instead, with why (`reason: engine_failed`,
  or `english_only` for a Parakeet engine auto passed over for `--filler-lang`
  that is not English; see `caption.py --transcribe` below).
- `--transcribe` where the engine runs but its build produces no word-level
  timings → names that engine, says some builds do not support word timestamps,
  and points at `--words`. (`--transcribe` drives whichever engine is installed
  with *its* word-timestamp option — whisper.cpp `--output-json-full`,
  faster-whisper `word_timestamps=True`, openai-whisper `--word_timestamps
  True` — because an SRT cannot answer this: a cue has a start and an end, a
  word does not. `--words` is the tested path and the one to prefer.)
- a transcript with segments but no word-level timings → says that cutting on
  segment boundaries would remove whole sentences, and how to re-run whisper.

Results: `filler.removed_count`, `filler.removed_seconds`, `filler.removed`
(one entry per span), `filler.lang`, `filler.list`, `filler.word_timings` and
`filler.warnings`; `--filler-lang auto` refuses (`kind: input`) a transcript in a language with no built-in list, so pass `--filler-words FILE` for it. With `--transcribe`, `filler.source` is `whisper:ENGINE` or
`parakeet:ENGINE` and `filler.transcription` says which engine, model, language
and routing made the words; with no `--filler-lang`, no detectable language and
no Whisper engine that could take it, an English-only Parakeet model is not run
and the call is refused (`reason: english_only`). The existing `removed_seconds` keeps exactly the meaning it
has always had — the seconds of **silence** this run removed, the figure the
same run would report without `--filler` — and `removed_seconds_total` is the
additive sibling covering everything that went. A filler word quiet enough to
sit inside a detected silence is merged into it rather than counted twice, so
the two figures can be equal.

**`--speech-aware`** keeps breaths shorter than `--min-silence` when
they sit inside a sentence, and only cuts at sentence-boundary pauses
(`--min-silence` or longer). It re-runs silence detection at a much shorter
floor to measure the short gaps at all, then classifies each one: shorter than
`--min-silence` is an in-sentence breath (kept, listed in
`speech_aware.breaths`); `--min-silence` or longer is a sentence boundary (cut,
same as the plain flag). It composes with `--filler` through the same
`keep_ranges()`/`merge_spans()` pipeline the filler-inside-a-silence fix
already uses, so `--speech-aware --filler` produces one removal list. `--edl`
writes the resulting cut list exactly as it does today.

### join.py — concatenate with transitions
```
join.py CLIP1 CLIP2 [...] [--transition none|fade|dissolve|wipeleft|slideleft|fadeblack|fadewhite|circleopen]
        [--duration 0.5] [--width W --height H] [--fps N] [--fit pad|crop] [-o OUT]
join.py CLIP1 CLIP2 [...] --copy --transition none [-o OUT]
join.py CLIP1 CLIP2 [...] --transition none --audio-lead S | --audio-lag S [-o OUT]
join.py --list parts.txt [--on-missing fail|skip] [--on-silent warn|fail|skip] [--allow-silent N[,N]] [--silence-threshold -50] [...]
```
The default is `--transition none`: the clips play end to end and the join is their
summed length (`expected_duration`). A crossfade is asked for by name, `--transition fade` (or
`dissolve`, `fadeblack`, ...), with `--duration` its length (default 0.5 s); `--duration` with no
`--transition` is refused (`kind: input`) rather than ignored, and with `--transition none`
named it is ignored, a non-zero value named in the result's `notes`. Up to 4.17.0 the default was a 0.5 s
`fade`, so a call with no `--transition` now writes a longer file: pass `--transition fade` for
the old output.
A still picture among the clips is refused (`kind: input`), with any `--transition` and `--copy`:
it has no length to place, and `insert.py` makes a clip of it.
`--audio-lead S` (J-cut) and `--audio-lag S` (L-cut) move each clip's sound against its picture at
every boundary, sync kept: lead = the next clip's sound starts S before its picture (picture from
S into the next clip, sound without the previous clip's last S); lag = the previous clip's sound runs
S past the picture change. S is whole frames of the output rate; the joined length is the clips'
sum less S per boundary (`expected_duration`), and the result carries `audio_lead_seconds` /
`audio_lag_seconds`. Refused (`error.reason`): with a transition (`audio_cut_transition`), with
`--copy` (`audio_cut_copy`), both together (`audio_cut_both_flags`), S under one frame or not
shorter than a clip (`audio_cut_too_long`); an audio-only join has no picture to move against.
`--copy --transition none` joins by stream copy (the concat demuxer, `-c copy`), no
re-encode, for clips that already match: the first video and first audio stream of every clip must
have the same codec, profile, size, pixel format, frame rate, time base, sample aspect, colour
tags (matrix, range, transfer, primaries), sample rate and channels (cover art is not the video
stream) (and the same codec configuration), no clip may hide frames
before its start with an edit list, every clip must lay out its streams as the first one does
(count and order, cover art included: the concat demuxer maps by position), and in each clip
picture and sound must start, and end (start plus length), within 50 ms of each other (the demuxer starts the next clip where this one's container ends, so the shorter
stream would leave that gap). Anything else is refused before ffmpeg runs (`kind: input`,
`reason: join_copy_mismatch`, `details.clips: [{index?, path, differs}]` naming what differs).
For AAC clips the preflight also works out how far a copy join would move the sound against the
picture at each clip: every later clip's priming (the samples its first packet says to skip) plays
at its seam, and a clip whose sound is longer or shorter than its picture shifts the clips after
it. More than 50 ms at any clip is refused with `details.aac_drift_ms` and, per clip,
`aac_priming_ms` and `sound_delay_ms`. Drop `--copy`, which trims each clip's sound to its picture.
The join is written beside the output and measured before it is renamed into place: its video
packet count must equal the clips' total and its video length their summed length. `mode` is
`copy`. `--copy` does not take `--width`, `--height`, `--fps`, `--sample-rate`, `--channels` or a transition, and an
audio-only join (which resamples every clip to one format) is refused with it.
`--list FILE` reads the clips from a file, one per line in order, paths relative to the
file (blank lines and `#` comments ignored; ffmpeg's `file 'x.wav'` lines and the `ffconcat version` header accepted,
any other concat directive -- `inpoint`, `outpoint`, `duration`, the argument-free `stream` -- refused, since join.py
applies none, unless the line names a file that is there), for the
segments a TTS or render step wrote. Every input -- listed or given as arguments -- is checked
before anything runs: missing, empty (0 bytes) or unreadable as media. By default all of them
are named in one refusal (`kind: input`, `problems: [{index, path, reason}]`, nothing encoded);
`--on-missing skip` joins the usable ones and reports the rest under `skipped` (always present,
`[]` when nothing was). A list with no entries is refused as such, and a skip that leaves fewer
than two inputs is refused rather than "joining" one file. Under `--dry-run` an input that does
not exist yet is an earlier step's output, with either `--on-missing`: it stays in the plan and
is named under `pending: [{index, path}]` and in `notes` (never `skipped`). Its extension stands
in for its streams (any audio extension the skill reads, `.aiff` and `.caf` included: no
picture), so a pending `.mp4` next to measured audio is refused as the mix a real run would
refuse; `expected_duration` is null while any input is pending, and `notes` names the planned
frame, rate or xfade offsets that rest on a pending input's unmeasured placeholder.
Every existing input with an audio stream is also measured (one volumedetect pass, skipped under `--dry-run`): a peak at or below `--silence-threshold` (default -50 dBFS) is silent, the trace of a TTS
call that wrote a valid but empty file. `--on-silent warn` (default) joins it and names it under
`silent: [{index, path, peak_db, at, end}]` (`at`/`end`: where it sits in the output, seconds)
and in `notes`; `fail` refuses it in the same `kind: input` document (`silent (peak -91.0 dBFS)`);
`skip` leaves it out under `skipped`. A pause that is meant to be silent: `--allow-silent 3,7`
(1-based) joins those inputs whatever `--on-silent` says and lists them with `intended: true`,
no warning. A clip without an audio stream is never silent.
Two warnings never refuse or change the command: `short_segments: [{index, path, duration}]`
names a clip shorter than 2 frames at the join's fps (audio-only: 0.05 s), and
`duplicates: [{path, indices}]` a path listed more than once (a repeat can be intended); both
are always present (`[]` when none) and noted.
Normalises every clip to one frame size, fps, `yuv420p`, 48 kHz and one
channel layout (the widest clip's -- a 5.1 clip keeps 5.1 -- or `--channels`;
silent track generated for clips without audio), then chains `xfade` +
`acrossfade` (or `concat` for `--transition none`). Every clip has one length for picture and sound
-- the video stream's, or the audio's when it runs more than a frame longer --
and the shorter stream is padded (silence / last frame held), so every clip's
sound stays with its picture and a plain cut leaves no hole in the video. Output length = sum of clip lengths −
transition × (n−1); `verified` checks the output's video-stream length against it. With a
transition, clips must be longer than 2 × the transition. `--transition none` (the default) is a plain cut.
A subtitle/data track in the source is not carried into the retimed/concatenated
output; the result says so with `dropped_non_av_streams: true`.

### render.py — the whole edit in one project.json
```
render.py --init project.json                # starter file
render.py project.json [--fast] [--dry-run] [--stop-after STAGE] [--work DIR --keep]
render.py project.json --cache DIR [--from STAGE]    # reuse identical stages from a previous run
render.py plan.json [--audit-log FILE]       # execute a plan written by <tool> --plan plan.json
render.py project.json --export-timeline edit.xml|edit.fcpxml|edit.edl|edit.otio   # the cut for an editor, nothing rendered
render.py project.json --intermediate-preset medium   # the stages' own encoder preset instead of superfast
render.py v2.json --compare-project v1.json   # check the render changed only what the project edit changed
render.py project.json --staged               # every stage writes its own file (the default before #357)
render.py project.json --preview              # the whole project as laid out, small and fast: <output>_preview.mp4
```
One encode (#357): a project of one uncut clip whose stages are `fit`, `captions`, `graphics`,
still or text `overlays` and `loudness` (any of them) before a platform `export`, as every platform
`--template` of an uncut clip, is encoded once. Each stage's tool runs up to its encode
(captions laid out against the frame fit plans, loudness measured on the source) and the export
reads the source through their filters: one lossy generation instead of three, and on a 30 s 1080p
reels render about half the time (docs/design-decisions.md has the measurement). `render_path` says `fused` or `staged`, `render_path_reason` why
a project was staged (`--staged`, `--cache`, `--stop-after`, `--preview`, a cut, an audio, silence or
audiogram stage, a video or keyed overlay, a VFR, rotated, HDR or multi-track source, a fit that retimes or trims).
`--preview` (#581) runs every stage at the project's own frame with the `--fast` preset, so captions,
graphics and overlays sit where the final's do, then `proxy.py` makes the delivered picture small (the
short side 540, never enlarged) as `<output>_preview.mp4`; the output itself is not written and no
check runs; the result says `preview: true`. It refuses `--stop-after`, `--export-timeline`,
`--write-project`, `--compare-project`, a plan, a template pack and an audio-only output.
Every result (a dry run's too) has `clips`: each clip's `speed_factor` and, for a one-clip project,
the fit stage's `crop` or `placed` (#581); a dry run takes the window from fit.py's own dry run of the
clip's picture when the fit stage's input is a cut not yet written. Several clips are framed by
join.py and have none.
A real render first runs its own dry run; when that is refused because a stage needs a filter or an
encoder this build lacks (`filter_missing`, `encoder_missing`), the real run is refused with the dry
run's document before the first stage encodes, not after the stages before it (`waveform.py` with a
title or captions does the same).
`--compare-project OLD.json` (#442 phase 4) takes the expected change from the edit instruction,
not from what the agent says it did: the difference between OLD.json and this project becomes
`check.py --compare OLD's-output` with `--expect-changed`, `--expect-audio-changed` and
`--expect-removed`, run after the last stage. Keep the previous project and its render (copy
`project.json` to `v1.json` before editing, and give the new one another `output`). What maps: a
caption cue whose text or times changed is its own span (every cue when a style key changed or
the cues are an ASS file); an overlay or graphic entry added, removed or changed is its old and new
window (no end: to the end); `brand`/`template` are the whole picture, `audio`/`loudness` the whole
sound, `export` both; a later `in` on the first clip and an earlier `out` on the last are removed
spans in the previous render's time, and the cues and layers that moved with the head keep their
content (a video layer, a graphic running to the end, a fading whole-clip overlay and, under an
audio block, a loudness stage or a normalising export, the sound do not). Anything else on the
timeline (a clip added, removed or re-timed otherwise, `transition`, `silence`, `fit`, `frame`,
`audiogram`, `snap`) is refused before the first stage, `--dry-run` included
(`project_diff_not_derivable`, each reason in `details.not_derivable`), since the check would rest
on a guess. The result's `compare_project` holds the derived values, the `differences` they came
from, check.py's document and `ok`: its `change_scope` and `audio_change_scope` rows; `ok: false`
fails the render (`kind: verification`, the file kept). Spans are the window as written, ends
included (an overlay `"end": 2` draws on the frame at 2.000 s, so a 2 s head trim leaves that frame
changed); the floors and limits are check.py's (below). Not with `--stop-after`,
`--export-timeline`, `--write-project`, a pack or a plan.
The optional `stage_pictures` object keeps the fit and export stages' frame geometry under
their stage names. Each report measures its own stage's frame and counts cropped pixels
from that stage's input. `picture` carries the last sizing stage's report when available.
Cache hits replay recorded geometry. Dry runs omit both fields.
A `captions` block with `text` (a cue file) delivers the SRT the captions stage generates as
`<output>.srt` beside the output (`caption_srt`), guarded with the output before the first stage;
it is not delivered (a `caption_srt_not_delivered` skip) when the stage came from `--cache` or the
export trimmed the delivery. A Ctrl-C while a stage that writes the delivery runs (the export)
names a file it had already written there as kept, unverified; a file that was there before and
that the stage left alone is not claimed, and the work directory's files are not called kept when
the directory goes at exit. A stage's `--cache` key also covers the logo and font file its
`--brand` file names.
`--intermediate-preset` (default `superfast`): when the project has an export stage that
re-encodes (any preset but `copy`) and the run goes that far (no `--stop-after` before it), the
stages before it that encode with x264 or x265 (clips, fit, join, silence, captions, graphics,
overlays, audiogram; x265 on the HDR path) encode with this preset instead of `medium`. export.py re-encodes their output and its own
preset sets the delivered quality, so the earlier `medium` passes cost time the file does not
keep: on FFmpeg 8.0.1 a 30 s 1080p reels render took 41.7 s at `veryfast` against 51.8 s at `medium`
(SSIM 0.997 between the two), and in a later run 30 s at `superfast` against 33 s at `veryfast`. Without an export, a project of two or more clips still re-encodes
every clip in the join, so the clip cuts alone take this preset (the join keeps `medium`): two 4 s 1080p
clips rendered in 25.0 s instead of 37.4 s at the same quality. `medium` restores the stages' default; `--fast` still overrides
everything; a stage given its own `--preset` keeps it. The result names it as
`intermediate_preset` (`null` when not applied, and on a one-encode render, which has no intermediate).
`--export-timeline FILE` writes the project's cut as an editor timeline instead of
rendering it: `.xml` (Final Cut Pro 7 XML / XMEML v5: Premiere Pro and Resolve natively),
`.fcpxml` (FCPXML 1.10: Final Cut Pro, DaVinci Resolve), `.edl` (CMX 3600: Premiere, Resolve,
Avid) or `.otio` (OpenTimelineIO JSON: Resolve natively, others through
OTIO's adapters). Clips keep their in/out and speed (an M2 line, a `timeMap`, or a
`LinearTimeWarp`). XMEML writes a `Time Remap`; a retimed clip's start sits on its speed-adjusted grid, and
`timeline.notes` says when that moves it by more than half a source frame. It refuses speeds above 100x; `.fcpxml` and
`.otio` keep the exact source range. `transition` becomes a cross dissolve centred on each cut. XMEML's clips
abut at that cut and use their trimmed source handles under the transition, so its span and cut match FCPXML and OTIO; the clips are trimmed so the
timeline is exactly as long as `join.py`'s crossfade would render it; `audio.music` is its own
track; inline `chapters` are markers. Times take the render's own grammar (`"0:05"`,
`hh:mm:ss:ff` at the source's fps; an `out` past a source's end ends at it, as the render
cuts it, with a note; a chapter metadata.py would refuse is refused). Source positions count
from each source's start timecode (EDL source timecodes at the source rate, drop-frame where the source's is;
the FCPXML asset's `start`; OTIO's `available_range`), so a conform
finds the frames. XMEML can state only an integer timebase plus an NTSC flag, so `.xml`
keeps the sequence rate strict: each `<file>` uses the source rate labelled as the nearest whole rate or, for the
24/30/48/60/120 family only, the nearest NTSC rate, in either case strictly within 0.1%,
while clipitem in/out are counted at the sequence rate; otherwise it refuses the source by name with `.fcpxml` and
`.otio` instead. The sequence is the project's `frame` sized by
fit.py's rule (`{aspect 16:9, width 1920}` is 1920x1080; an aspect alone takes the export
preset's size when the preset has that aspect, else that aspect's delivery frame; an aspect fit.py refuses, such as `16/9`, is
refused unless the project's own `fit.aspect` replaces it in the render), with the project's
`fit` object's aspect, mode, sides and rate in place of the frame's where it gives them, as
the render's fit stage takes them, for one clip or several (#526). A multi-clip
project with an effective `fit: crop` crops each source into the delivery canvas
at the join, so a clip of another aspect fills the frame without padding (#552).
A clip of another aspect gets its spatial conform in FCPXML (`adjust-conform`: `fill` for `frame.fit: crop`,
`fit` for pad); XMEML has no conform field that Premiere and Resolve both honour, so XMEML,
EDL and OTIO leave it to the editor and name it in `not_exported`. XMEML writes a retimed clip's
in/out/duration in the speed-adjusted sequence timebase, so `out - in` equals `end - start`; the
video and linked A1 clipitems carry the matching constant Time Remap effect (`mediatype` video
and audio respectively). A1 gets the matching Cross Fade (+3dB) under a
video dissolve when both clips have sound; in XMEML, when only one has, the sound is cut, not faded, and
`timeline.notes` says so. XMEML also places `image`, `logo` and `video` entries from `overlays[]` on
their own video tracks above V1 with their `start`/`end` in sequence frames, `Basic Motion` (`scale`
and `center` from `position`/`margin`/`platform`/`brand.safe_margin`), and `Opacity`; `text` overlays
and unexported overlay options (`chromakey`, `fade`, or geometry when a layer's dimensions are unknown)
stay in `timeline.not_exported`, while FCPXML, EDL and OTIO keep listing overlays in `not_exported`
unchanged. The music bed stays on its own track. Everything else in the project -- captions,
graphics, unexported overlays, the silence cut, fit, a reframe the format cannot state (and `blur`'s
background), audio processing, loudness, export -- is listed in the result's
`timeline.not_exported` and on stderr, never dropped silently. Media paths are absolute file URLs to the sources, nothing is
copied or encoded, and the existing-output rule applies (`--overwrite` to replace). The
timeline follows the project's numbers exactly; a render of the same project can come out a
few frames longer, because `join.py` offsets its crossfades by each part's container duration,
audio included.
A plan is a single tool's dry run as an artifact: `cut.py in.mp4 --start 2 --end 8
--plan cut.json` writes `{plan_version, tool, argv, inputs (path, size, sha256 of
head+tail), unbound_inputs, commands, output, verify}` and runs nothing
(`unbound_inputs`: inputs that did not exist yet, so carry no fingerprint).
`render.py cut.json` re-fingerprints the inputs (refusing, `kind: input`,
`error.reason: plan_inputs_changed`, if any changed since the plan: every input's
`{path, status, expected, actual}` -- `actual` `"missing"` for a file that is gone --
plus `plan_sha256` and `checked_at` are in `error.details`, and one JSON line goes
to `<plan>.audit.jsonl`, or to `--audit-log FILE`; a log that cannot be written is
a `diagnostics.warnings` entry, never the failure, and a `--dry-run` writes none),
runs the tool with the planned argv, then the verify steps (probe; `check`
for a `--platform` or a platform export preset; add `"content": true` to a check
step for the black/frozen/silence rows), and reports `plan`, `plan_sha256`, `tool`,
`tool_result`, `check` and `unbound_inputs` (each also a `diagnostics.warnings`
entry: nothing checked those files). Show the plan to the user, get the yes, execute:
one round trip instead of re-deriving the command.
Render's `verified` is every stage's: each stage's own verification steps (beyond
its intermediate's probe) are in the result's `verification`, tagged with `stage`,
and each stage's notes are in `notes`, prefixed with its tool -- an export that
misses its platform loudness leaves the render `completed` with `verified: false`
and the note naming the fix. `"check": {"platform": ...}`, `{"content": true}` or
both run `check.py` after the last stage (content alone: the black/frozen/silence
rows, youtube's spec assumed, as `check.py --content` without `--platform`); under
`--dry-run` the check is a `check_dry_run` entry in `diagnostics.skipped`.

`"export": {"preset": "reels", "normalize": true}` forwards `export.py --normalize`
so the rendered file meets the platform's loudness without a separate pass. It is
on by default when the preset is a platform's (`youtube`, `youtube4k`,
`youtube-hdr`, `youtube-av1`, `reels`, `tiktok`, `shorts`, `x`, `linkedin`, `facebook`:
`export.PLATFORM_OF`) and the project has no `loudness` stage; `"normalize": false` opts out.

`"audio": {"stems": {"dialogue": -2, "music": -18, "effects": -24}}` names one
level per element of the mix: `dialogue` is the main track's gain, `music` the
bed's level, `effects` the level of the third file `"audio": {"effects":
"sfx.wav"}` adds (never ducked). Each maps to the flag of the same meaning
(`--gain`, `--music-volume`, `--effects-volume`); an explicit flag next to a
stem wins, and a stems level with no file to apply it to (`effects` without
`"effects"`, `music` without `"music"`) is refused, `kind: input`.
`"audio": {"voice": "light"|"medium"|"strong"}` picks the voice strength
(`true` is `medium`).

An `overlays[]` entry draws one of `"logo": true`, `"image"`, `"text"` or
`"video"` (#326: a picture-in-picture or green-screen layer, `overlay.py
--video`), with `position`, `scale`, `opacity`, `start`, `end`, `margin`,
`platform` (and `fade`, `box`, `font*` for the still/text kinds) mapping to
overlay.py's flags. `scale` is the layer width in px for a logo, image or
video (`"scale": 480` is 480 px of the delivered frame, because the stage
runs after `fit`). A text entry's size is `font_size`; `scale` on a text-only
entry is refused (`kind: input`) rather than drawn at the default font size.
`"chromakey": "0x00ff00"`, `"chromakey_similarity"` and
`"chromakey_blend"` key a colour out of the video layer. A template's
safe margins apply as they do to a logo. Also refused before the
first stage: `video` together with `logo`/`image`/`text` in one entry (a
logo, image and text together still draw the first of them, as before), a
`chromakey*` key without `video`, `chromakey_similarity`/`_blend` without
`chromakey`, and a layer file that does not exist (under `--dry-run` too: no
earlier stage writes it). The layer's content is in the stage's `--cache`
key, so replacing the file re-runs `overlays` and what follows it; paths are
relative to the project file; `--export-timeline` lists the layer under
`not_exported`.

`"chapters"` is a chapters file path, or an inline list of `{"at": TIME,
"title": STR}`; it runs `metadata.py` on the delivered file as the last stage
before `check`, so the markers are in the file that ships (streams copied). The
entries and the file path are validated before the first stage runs, and the
stage plans its `metadata.py` command under `--dry-run`/`--plan` like every
other stage, so the plan lists `chapters` and the run does the same work. An
inline title is one line: a line feed, carriage return or NUL in it is refused
(`kind: input`), since the chapters file holds one `TIME TITLE` line per chapter
and FFmpeg ends a title at NUL. Under `--dry-run` the list is written to a
temporary file, not into the work directory.

**`--stop-after STAGE`** reports what the run did up to there as a full render does (`cache`, `snap`,
`caption`, `render_path`); an audiogram is a stage of its own, after `clips`. **`--stop-after export`** stops once the delivery is written: the chapters and
check stages do not run (and their sections are not read). **Without an export
stage** the delivery is the last stage's file copied as it is (`.mp4`, or the
audio container of an audio-only output), so an output named for another
container (`.webm`, `.mkv`) is refused, `kind: input`, before the first stage
when the copy is certainly an intermediate and at the copy otherwise (a single
uncut clip that no stage touches is its source, copied as it is); `.mov`,
`.m4v`, `.m4a` and `.3gp` are the MP4 family and are accepted.

**The work directory.** Without `--work`, each run makes a new
`<output>_work_<pid>_<random>/` beside the output and removes it at exit (kept
with `--keep`, or by a `--stop-after` preview whose output is in it). `--work
DIR` is used as given and never emptied; a stage file an earlier render wrote
there, still unchanged (size, mtime, inode: `DIR/.ffskill-render-stages.json`
records them), is replaced without `--overwrite`, while any other existing file
is refused as before. A `--dry-run` writes nothing there and removes a `--work`
directory it had to create.

**`--cache DIR`** reuses the artifact of a stage that already ran with
exactly the same arguments and the same inputs. Opt-in only: **there is no
default cache directory** — one appearing on someone's disk unasked would
contradict this tool's "a plan leaves nothing behind" posture. The key is a
sha1 over the stage name, the tool, its arguments (every existing path replaced
by its content hash), the input hashes, the **forwarded** flags (`--fast`,
`--overwrite`, `--timeout`; render.py has no `--codec`), the GPU setting (`--hw`/`--no-hw`,
`FFMPEG_SKILL_HW`), the output's extension, and **the ffmpeg
build banner, the skill version and the contract version**. `--fast` matters as
much as any of them: it rewrites every child's preset to `veryfast`, so without
it in the key a `--cache --fast` draft would be served back to a later run that
asked for the delivery. The banner rather than `major.minor` because two 7.1.x
builds with different libx264 produce different bytes from the same command. Those last three are in the key deliberately: a
different build simply *misses* rather than being asked to trust a file it did
not write, and a stage whose implementation changed cannot serve back an
artifact the old one produced. Each entry is `DIR/<key><ext>` plus a
`DIR/<key>.json` sidecar (stage, versions, creation time, size, seconds). A hit
hardlinks the artifact into the work directory, or copies it where the
filesystem will not link — never moves it, since the cache has to outlive the
run's own cleanup. A miss is work to do, not an error, but never a silent one:
`cache.miss_reasons` says why each stage missed (`not_cached`, `sidecar_missing`,
`artifact_missing`, `sidecar_corrupt`, `artifact_truncated`, `no_output_path`, and
`destination_not_owned` when the file already at a stage's path in `--work` is not one this
render wrote: the stage runs and refuses it by its own overwrite rule), and a
damaged entry (`sidecar_corrupt`, `artifact_truncated`) is also a
`cache_entry_damaged` warning and a line in `DIR/.ffskill-audit.jsonl`. A sidecar keeps
the stage's `verified`, `verification`, `notes` and `diagnostics`, and a hit replays
them, so a cached stage counts toward the render's `verified` as a live one does. A
store that fails is a `cache_store_failed` warning (the run is unaffected). The key is made
again when the stage ends: a stage whose inputs (a `--brand` file's logo or font included)
changed while it ran stores nothing, a `cache_inputs_changed` skip (#540); a change undone
before the stage ends is not seen.

A stage whose flags changed misses the cache, so editing the captions block (for
example to `"fit_size": "off"`) re-runs captions and everything after it and
serves the earlier stages from the cache. A file is keyed by its name, size,
modification time (in nanoseconds) and
first and last MiB, the batch cache's key (`batch.file_key()`); a file whose
mtime was set back to the old value keeps its key. The chapters file an inline
`chapters` list is written to is new every run, so it is keyed by its content
instead, and the chapters stage hits when the delivery under it is the cached
one (an export served from the cache; a delivery copied without an export stage
is a new file, and misses).

`stages_done` is unchanged: a cached stage is still a stage that happened.
Nothing is written under `--dry-run`, which instead reports `cache.would_hit`.
Result: `cache.dir`, `cache.ffmpeg`, `cache.hits`, `cache.misses`,
`cache.miss_reasons`, `cache.saved_seconds`, `cache.entries`. `--from STAGE` starts at that stage and
takes every earlier one from the cache; without `--cache`, or when an earlier
stage is not there, it refuses (`kind: input`) rather than quietly re-encoding
what it promised to skip. An unwritable cache directory is `kind: output`.

`"snap": {"to": "beats", "tolerance": 0.12, "min_confidence": 0.5, "source":
"music.mp3"}` at the project root (or inside one clip) forwards `--snap beats`
to the clip cut for every clip that has `in`/`out`; the measured grid comes back
in the render result's `snap`.

Stages: clips (cut, optional speed) → audiogram → join (transition) → silence → fit →
captions → graphics → overlays → audio → loudness → export → chapters → check. Keys mirror the
CLI flags of each script (table below); a key `render.py` does not read -- at
the top level or in any stage/clip object -- is refused (`kind: input`) naming the
key and the nearest valid one, never silently ignored. Use it whenever an edit has
more than two steps or the user is likely to ask for changes: edit the JSON,
re-render, and the result is reproducible. `--dry-run --json` prints the
complete command plan for review.

<!-- project-keys:start -->
| object | keys |
|---|---|
| `project` | `audio`, `audiogram`, `brand`, `captions`, `chapters`, `check`, `clips`, `export`, `fit`, `frame`, `graphics`, `loudness`, `output`, `overlays`, `silence`, `snap`, `template`, `transition` |
| `clips[]` | `in`, `out`, `snap`, `speed`, `src` |
| `snap` | `min_confidence`, `source`, `to`, `tolerance` |
| `frame` | `aspect`, `fit`, `fps`, `height`, `width` |
| `transition` | `duration`, `type` |
| `silence` | `margin`, `margin_lead`, `margin_tail`, `min_silence`, `threshold` |
| `audiogram` | `background`, `color`, `fps`, `height`, `image`, `image_fit`, `opacity`, `platform`, `position`, `style`, `title`, `vis_height`, `width` |
| `captions` | `animate`, `ass`, `bold`, `box`, `color`, `fit_size`, `fit_size_scope`, `font`, `highlight_color`, `karaoke`, `lang`, `margin`, `max_lines`, `min_duration`, `min_size`, `offset`, `outline`, `position`, `size`, `srt`, `text` |
| `graphics[]` | `bottom`, `duration`, `end`, `from`, `lang`, `margin`, `name`, `platform`, `position`, `primary`, `scale`, `start`, `subtitle`, `template`, `text`, `text_color`, `title`, `top` |
| `overlays[]` | `box`, `chromakey`, `chromakey_blend`, `chromakey_similarity`, `end`, `fade`, `font`, `font_file`, `font_size`, `image`, `logo`, `margin`, `opacity`, `platform`, `position`, `scale`, `start`, `text`, `video` |
| `audio` | `denoise`, `downmix`, `duck`, `duck_amount`, `duck_attack`, `duck_release`, `duck_threshold`, `effects`, `effects_volume`, `fade_in`, `fade_out`, `gain`, `mono`, `music`, `music_fade_out`, `music_loop`, `music_volume`, `replace`, `stems`, `stereo`, `stereo_widen`, `voice` |
| `audio.stems` | `dialogue`, `effects`, `music` |
| `chapters[]` | `at`, `title` |
| `loudness` | `lufs`, `tp` |
| `fit` | `aspect`, `duration`, `fit`, `fps`, `height`, `method`, `smooth`, `width` |
| `export` | `crf`, `fit`, `normalize`, `preset` |
| `check` | `content`, `platform` |
<!-- project-keys:end -->

### Delivery templates — one command per destination
```
render.py --template tiktok INPUT [--cues cues.txt | --srt subs.srt] [--logo logo.png] [--title "..."]
          [--brand brand.json] [--chapters chapters.txt] [--image cover.png] [--fit crop|pad|blur] [-o OUT]
render.py --template all INPUT ...        # or a comma list: one delivery per destination + <stem>_pack.md
render.py --list-templates                # the table below, from the running install
render.py --template tiktok INPUT --write-project project.json    # fill it, edit it, render it later
```
A template is a `render.py` project shipped in `templates/<name>.json` with `$INPUT`, `$OUTPUT`,
`$CUES`/`$SRT`, `$LOGO`, `$TITLE`, `$BRAND`, `$CHAPTERS` and `$IMAGE` placeholders. Filling it substitutes
what the run was given and **drops any block whose placeholder has no value** — no `--logo` means
no overlay stage at all, not an overlay of nothing. The logo is drawn 160 px wide, or as wide as the
`--brand` file's `logo_scale`, like `overlay.py --logo`; `"scale"` in the `--write-project` file changes it. The filled project then renders through the
normal stages, so `--dry-run --json`, `--stop-after` and the work directory behave as always. An
unknown name is refused (`kind: input`) with the list. Output defaults to
`<input>_<template>.mp4` **next to the input** (`.m4a` for an audio-only destination such as
`podcast`) — the same rule for one template and for a pack. A pack writes each destination as
`<input>_<template>.<ext>` and the table as `<input>_pack.md` in the **directory of** `-o`:
`-o packs/talk.mp4` writes into `packs/`, and `-o packs` into the folder that holds `packs`
(the file name in `-o` is not used).
Alias spellings are accepted everywhere one name is: `youtube-shorts`/`yt-shorts` = `shorts`,
`yt` = `youtube`, `instagram`/`ig` = `reels`, `twitter` = `x`, `fb` = `facebook`
(`check.py --platform`, `export.py --preset`, `caption.py`/`graphics.py`/`overlay.py
--platform`, `look.py --safe`, `render.py --template`).

**Caption size on the template path.** A template's caption `size` and
`margin` come from the delivery table, not from a literal in the JSON, so the
filled project also states `"fit_size": "on"`: a size nobody asked for must not
switch off the size fitter the way a stated `--size` does. A template
file that states its own `fit_size`, and a `--brand` whose caption block states a
size, both win. A project may state the policy itself — `"captions": {"fit_size":
"auto"|"on"|"off", "min_size": N, "fit_size_scope": "file"|"cue"}` — and
`"fit_size": "off"` keeps the size and splits a long cue. The
render result carries the caption stage's own block as `caption`.

Under `--dry-run` a pack prints every child's planned commands and its table reads `planned`
with no size or duration: nothing was encoded, so nothing is reported as verified. `--chapters`
reaches a pack's audio destination like it does the single-template form. `--stop-after`,
`--cache`, `--from`, `--work`, `--keep` and `--export-timeline` apply to one render and are
refused with a pack; `--audit-log` is handed to every destination.

Each template's frame, duration limit, loudness target and safe zones come from the one delivery
table (`scripts/_platforms.py`). Safe zones are the fraction of the frame the app's own UI covers;
the template places captions, graphics **and the `--logo` overlay** clear of them, and
`caption.py --platform`, `graphics.py --platform` and `overlay.py --platform` apply them to a
hand-built step:

<!-- templates:start -->
| template | frame | max duration | loudness | safe top | safe bottom | safe left | safe right |
|---|---|---|---|---|---|---|---|
| `audiogram` | 1920x1080 | 43200 s | -14 LUFS | 0.05 | 0.05 | 0.05 | 0.05 |
| `facebook` | 1920x1080 | 14400 s | -14 LUFS | 0.05 | 0.05 | 0.05 | 0.05 |
| `linkedin` | 1080x1080 | 600 s | -14 LUFS | 0.05 | 0.05 | 0.05 | 0.05 |
| `podcast` | audio only | — | -16 LUFS | — | — | — | — |
| `reels` | 1080x1920 | 90 s | -14 LUFS | 0.13 | 0.22 | 0.06 | 0.17 |
| `shorts` | 1080x1920 | 180 s | -14 LUFS | 0.15 | 0.22 | 0.05 | 0.15 |
| `tiktok` | 1080x1920 | 600 s | -14 LUFS | 0.125 | 0.22 | 0.06 | 0.17 |
| `x` | 1280x720 | 140 s | -14 LUFS | 0.05 | 0.05 | 0.05 | 0.05 |
| `youtube` | 1920x1080 | 43200 s | -14 LUFS | 0.05 | 0.05 | 0.05 | 0.05 |
| `youtube-shorts` | 1080x1920 | 180 s | -14 LUFS | 0.15 | 0.22 | 0.05 | 0.15 |
<!-- templates:end -->

`podcast` is audio: silence trim, −16 LUFS / −1 dBTP, chapter markers when `--chapters` is given,
and `check.py --platform podcast`. `--template all` renders `tiktok, reels, shorts, youtube, x,
linkedin, facebook` (not the audio template, not the `youtube-shorts` alias) into
`<stem>_<platform>.mp4`, runs each platform's check and writes `<stem>_pack.md` with one row per
destination; `report.py --pack <stem>_pack.md` renders that table (and refuses a file whose first
table has other columns) as a single HTML page. A pack
whose destinations did not all pass exits non-zero with the per-destination rows in `pack`.

`audiogram` is the one-call form of the podcast-to-video job: an `audiogram` stage runs
**first** (it makes the picture the rest of the chain works on, through `waveform.py --image`),
then captions, a `--title` lower third (graphics, as the youtube template draws it), loudness,
export and check, with `--brand` reaching the audiogram, caption and graphics stages. It needs `--image` (a local file) or a `background`
colour in the project — this skill fetches nothing and invents no cover art; `--template
audiogram` without `--image` is refused before anything runs, and a project with an `audiogram`
and more than one clip is refused (it is drawn from one audio source) — and it is
deliberately **not** part of `--template all`, whose destinations all assume a source that
already has a picture.

### scenes.py — scene changes and highlight candidates
```
scenes.py INPUT [--threshold 8] [--min-scene 1] [--highlights N [--target SECONDS] [--max-scene 15] [--edl picks.txt]] [--sheet scenes.png] [--json]
scenes.py INPUT --beats [--beat-step 0.01] [--beat-range 60-200] [--min-confidence 0.5] [--json]   # INPUT may be audio-only
scenes.py INPUT [--shots] [--audio-peaks] [--speech] [--json]
scenes.py INPUT --find "TEXT" --words words.json [--nth N] [--json]   # when it is said (#692)
```
Lists scenes with audio energy, the loudest moments, and (with
`--highlights`) proposes N ranges that add up to `--target` seconds, biased to
the loudest window of each scene; each range lies inside its scene (it starts at the cut or on
the 0.5 s grid after it, to the hundredth rounded inward). Review the sheet + JSON, adjust the EDL, then
`cut.py --segments`. Cut detection is a one-frame spike test (benchmark on
hard cuts between real single takes: precision 0.95, recall 1.00 at the default
threshold; raise `--threshold` to 12 for 0.98 precision at 0.94 recall).
Dissolves and very slow fades are not cuts and will be missed. Highlights are
a proposal engine, not a judgement of content: tell the user what it picked
and why (energy, scene length).

**`--find TEXT --words FILE` (#692)** answers when a word or phrase is said, from the same words
file `cut.py --words` reads (a whisper JSON with word timings; a word without one refuses the file,
`kind: input`, as `cut.py` does). Nothing else runs: no scene detection, and `--highlights`, `--edl`,
`--target`, `--sheet`, `--beats`, `--shots`, `--audio-peaks` and `--speech` are refused alongside it.
The result's `find` is `{text, words_file, count, nth, matches}`; each match is `{text, start, end,
confidence, words}`, where `start`/`end` are the words' own times, `confidence` is the lowest of their
`probability` values (`null` when a word has none) and `words: [first, last]` are the indices
`cut.py --words FILE --word-segments FIRST-LAST` takes. Case, punctuation (an apostrophe or hyphen
inside a word stays) and full/half width are set aside; a phrase matches consecutive whole words whose
letters, joined, are its letters, so `sale` is not found in `sales`, and in a script without spaces a
token-split word is found from its tokens (and, with nothing to mark where a word ends there, a
token that begins a longer word is found too). Matches do not overlap. `--nth N` keeps the N-th (1 is the
first); `count` still says how many there were. Not said is an answer: `status: completed`,
`matches: []` and a `notes` line. Turning "right after X" into a cut point is the caller's (`end`).
"Where X is shown" has no search here: look with `look.py --tiles`.

**`--beats`** measures the music's beat grid and reports it:

```json
"beats": [0.0, 0.5, 1.0, ...],            // 25 of them over a 12 s click track
"beat_grid": {"tempo_bpm": 120.0, "interval": 0.5, "confidence": 0.997,
              "supported_beats": [0.0, 0.5, 1.0, ...],   // the 24 an onset marks
              "phase": 0.0, "onsets": 24, "supported": 24, "unsupported": 1,
              "method": "rms-flux-autocorrelation", "step_s": 0.01,
              "range_bpm": [60, 200], "usable": true,
              "alternatives": [{"tempo_bpm": 60.0, "phase": 0.0, "strength": 0.96}]}
```

Method: onset strength as the half-wave-rectified first difference of
`log(envelope)`, peaks above `median + 1.5·MAD` over a ±1 s window with a 60 ms
refractory gap, tempo from the autocorrelation of the onset signal inside
`--beat-range` with its half and double checked, phase chosen to catch the most
onset strength. `confidence` is half how far the winning lag stands above the
other lags (in standard deviations) and half the fraction of onsets that land
on the grid. `supported + unsupported == len(beats)` always, and `supported_beats` is that
supported subset — the list `cut.py --snap beats` moves onto.

`beat_grid.alternatives` lists what else the audio repeats at, at most five, strongest first:
`{tempo_bpm, phase, strength}`, each a grid of its own (`phase + k * 60 / tempo_bpm`). Music has
several periods at once, so the tempo chosen can be a half, a double or 4:3 of the beat a listener
counts, or sit on the off-beat; look here before cutting real music to the grid, and when a tempo
you know is not the one reported. `strength` is 0.15 to 1: another tempo's autocorrelation against
the strongest one's, or, for the chosen tempo on another phase, the onset strength there against
the chosen phase's (from 0.5). Over a track of minutes a listed tempo is good to about 1%, a hint
and not a grid to cut on. Noise and speech have such periods too, beside a low `confidence`.
`beats`, `supported_beats`, `confidence` and `cut.py --snap beats` stay on the chosen grid.

**Audio-only input and timing.** INPUT may be a WAV, FLAC, MP3 or any
file with no video stream: no scene detection runs, the file is one scene from 0 to
its duration, and the document carries `"audio_only": true`. `--beats`,
`--audio-peaks`, `--speech` and `--highlights` measure the sound; `--sheet` and
`--shots` need a picture and are refused (`kind: input`). Three things set how close
the grid is to the music:
`beat_grid.step_s` is the envelope's real step (220 samples at 22050 Hz = 9.977 ms
for `--beat-step 0.01`; timing it as 10 ms stretched every time by 0.23 %, 68 ms over
30 s); the tempo and phase are refitted by weighted least squares to the strongest
onset at each grid point, so a tempo between two envelope steps (90 BPM = 0.6667 s)
is not rounded to one (0.67 s, 3.3 ms a beat); and each onset is placed on the
decoded samples (`onset_refinement: "pcm-window-ratio"`) instead of at the start of
its 10 ms block. A grid point within 10 ms before 0 s is the beat at `0.0`; one further before is not reported (it would make `0.0` a snap target the grid does not mark). Measured on
synthetic click tracks at 90 and 120 BPM (first click at 0, 0.137 and 0.25 s): every
beat within 1 ms on WAV/FLAC, 9 ms on MP3 (the encoder's pre-echo), 6 ms through AAC;
the test holds every click to 20 ms.

With `--beats` the file is decoded once, at 22050 Hz, and the 0.5 s scene
envelope is derived from that same pass rather than from a second 8 kHz decode.
One consequence worth knowing: `scenes.py X --json` and `scenes.py X --beats
--json` report very slightly different `audio_rms`/`audio_peak` figures for the
same file, because the two envelopes are built from PCM at different rates. The
scene boundaries and their ranking are unaffected; only the fourth decimal of
the level moves. `--beats` also holds ~2.75x the samples in memory, which is
worth knowing on a feature-length input.

**A beat grid is a measurement of the music's periodicity, not of where a cut
belongs.** A low confidence means the audio has no steady pulse — speech,
ambience, rubato — and the skill will not snap to a grid it cannot measure.
`scenes.py` is the analysis tool, so it *reports* a weak measurement
(`usable: false`) rather than refusing it; refusing belongs to the tools that
would change a file on the strength of it (`cut.py --snap beats`). `--edl` with
`--beats` is unchanged: beats are never written as an EDL, because a beat is
not a cut. No audio stream is a `kind: input` refusal.

**`--shots`, `--audio-peaks`, `--speech`** are three independent
measurements that combine with each other and with `--beats`/`--highlights`:

- `--shots` labels each already-detected scene `static`/`pan`/`motion` by a
  lightweight block-matching optical-flow proxy (frames decoded at 4 fps,
  48x27, no external dependency), reporting `shots: [{start, end, label,
  flow_magnitude}]`. A shot too short to sample two frames is `static` with
  `flow_magnitude: 0` — there is nothing to measure motion between. A proxy,
  the same spirit as `--rank-by`: it reports what a coarse block match saw,
  not what is interesting about the shot.
- `--audio-peaks` reports loudness peaks as measured dBFS: `audio_peaks_db:
  [{time, level}]`. It is separate from the always-on `audio_peaks` list, whose
  entries are a unitless RMS figure used for `--highlights` scoring.
- `--speech` reports a per-second zero-crossing-rate ratio,
  `speech: [{time, speech_music_ratio}]` — speech's rapid consonant
  transients raise the zero-crossing rate; sustained tones (music, room
  tone) cross zero at a steadier rate. `1.0` means "typical for this file's
  own median," not an absolute threshold. This is a measured number, not a
  speech/music classification — nothing here decides which stretch is which.

### check.py — pre-delivery compliance
```
check.py INPUT --platform youtube|shorts|reels|tiktok|x|linkedin|facebook|broadcast|podcast|custom [--no-loudness] [--content] [--compare REF [--expect-changed SPAN[@X,Y,W,H]|none]... [--expect-audio-changed SPAN|none]... [--expect-removed SPAN]... [--change-grid 32|64|96] [--change-floor N]] [--levels bt709|ebu-r103 [--levels-window S] [--levels-tolerance PCT]] [--expect-identity SIZE:MTIME_NS] [--json]
         [--max-duration S] [--aspect 9:16] [--lufs -14] [--tp -1] [--max-mb N]
```
PASS/WARN/FAIL per check with the script that fixes it. Run it as the final
step before reporting a deliverable; fix FAILs, mention WARNs. Without
`--platform` the youtube spec is assumed and the judgement rows (duration,
aspect, fps, resolution, loudness, true peak) come back as WARN with a `notes`
line, not FAIL: name the platform when the file is a delivery for it.
Every row carries `basis`: `requirement` or `guidance`. The `duration` and `file size` rows are
`guidance` when the limit is the platform table's: a file over it (or whose length or size could
not be measured) is WARN, not FAIL, with a `reason` that names the table's date
(`_platforms.UPLOAD_LIMITS_AS_OF`), and it does not make the exit code non-zero by itself. Upload
limits change often and belong to whoever uploads, who checks the platform's current one; the
encoding rows (codec, aspect, resolution, fps, pixel format, colour, loudness, true peak) are
unchanged. `--max-duration S` and `--max-mb N` state the caller's own limit, on any platform
including `custom`: those rows are `requirement` and FAIL when over or not measured (with no
`--platform` at all, `duration` is WARN like the other judgement rows).
`--platform podcast` adds two informational rows: `channels` (PASS for mono or
stereo, WARN above — podcast players downmix 5.1 unpredictably) and `chapters`
(PASS when the container carries at least one marker, WARN `none` otherwise —
write them with `metadata.py --chapters`). Neither can FAIL a delivery, and
neither appears for another platform. The per-platform numbers (duration, aspects,
minimum height, fps, codecs, size, LUFS, true peak, SDR-only) come from the one delivery table
in `scripts/_platforms.py`, which `export.py` and the `render.py` templates read too -- so the
loudness a preset normalises to and the loudness this tool checks are the same value by
construction, not by two lists agreeing.
The `audio` row FAILs (under a loudness target; WARN without one) on a present-but-silent track (peak <= -50 dBFS, the join/audio
`--silence-threshold` default): measured from the loudness pass, or with one volumedetect
pass when `--no-loudness` (or a spec with no loudness target) skips it.
`--expect-identity SIZE:MTIME_NS` ties the check to one run's output: every writing tool
reports `output_identity: {size, mtime_ns}` for the file it wrote, and check.py reports the file it
graded as `input_identity`. With the flag an `identity` row FAILs when they differ, so a check after
a run that failed (leaving an older file at the path) or that another run overwrote does not pass
someone else's file. `--compare REF` measures the picture against a reference in one pass
(ffmpeg's `ssim` and `psnr`, frames paired in decode order): a `similarity` row with the mean SSIM,
the worst frame and its time, and the mean PSNR (`identical` when every pixel matches); WARN under a
mean SSIM of 0.98. Frames of another size are not compared (WARN, "not compared"); a different frame
count is compared pair by pair and named in `notes`, since a dropped frame shifts every later pair.
`--expect-changed` (with `--compare`) declares where the picture is allowed to differ from the
reference, and a `change_scope` row grades the measurement against it: `--expect-changed 12-18`
(a span in this file's time, both ends included, repeatable), `12-18@0,880,1920,200` (only that
rectangle of displayed pixels during the span) or `none`. A change anywhere else is a FAIL with
its span, frame count and place, and a `look.py --compare` command at its start; a declared span
in which nothing changed is a WARN (the edit probably did not apply); two files that are not
encoded alike (codec, pixel format or frame rate) are a WARN and a note. **When the two cannot be
compared (another frame size, another frame count, an unreadable frame count or a failed pass) the
row is FAIL**, since "not measured" must not read as "nothing else changed". The measure: both
pictures as 8-bit RGB, subtracted, each frame area-scaled to 32x18 tiles; a tile changed when its
largest channel is above the floor (`--change-floor`, default 24 of 255). `--change-grid 64` or
`96` (#442) cuts the frame finer, with floors of 32 and 48 measured
across libx264, libx265, libsvtav1, libaom-av1, libvpx-vp9 and ProRes; it is refused where a tile
would be under 30 px (64 needs 1920 px across, 96 needs 2880). A 24x24 logo at 1080p can stay under
the default floor; 64 finds it when it lies inside one tile. The JSON
`change_scope` document has `declared`, `observed`, `undeclared`, `declared_unchanged`, `floor`,
`tile` (the grid used), `frames` and `quiet_peak` (the largest tile that stayed under the floor: how close the
unchanged part came). Limits: a change much smaller than a tile is diluted (a full-contrast
change needs about a tenth of a tile, 19x19 px at 1080p on the default grid); a faint shift over the whole picture
stays under the floor in every tile, and `similarity` is the row for that; it compares the
picture only; an edit that changes the length cannot be paired and FAILs as not compared, unless
`--expect-removed` declares what it cut (below). Compare
two renders made with the same encoder settings: a different preset alone moved every frame's
largest tile to 11 in the measurements behind the default.
`--expect-audio-changed` (#442, with `--compare`) is the same for the sound, same-length edits only
(or with `--expect-removed`):
`--expect-audio-changed 2-3` (a span in this file's time, both ends included, repeatable) or `none`;
a rectangle is refused. Both first audio tracks go to 48 kHz stereo, are subtracted per channel and
cut into 0.1 s windows; a window changed when the difference is louder than -3 dB against the
louder file's own level in it (a codec's error is a fraction of the signal; replaced or muted sound
is 0 dB or more), or the two files' levels in it are more than 2.5 dB apart (a gain change). A
difference under -70 dBFS and a level under -60 dBFS are not compared. The `audio_change_scope`
row and document (`declared`, `observed`, `undeclared`, `declared_unchanged`, `window`, `floor`,
`windows`, `quiet_peak`) follow `change_scope`: FAIL on a change outside the declaration with its
time, and FAIL when not compared (a length more than 0.1 s apart, a missing track, a failed pass);
WARN when a declared span did not change, or when codec, sample rate or channels differ. Spans
are placed on whole windows; a final stretch under one window is not compared. Limits: a gain
change under about 3 dB, or a change confined to a few milliseconds, stays under the floor; sound
at 32 kbps stereo AAC or 64 kbps Opus on noise-like material reads as changed (the codec is then
what is measured); no flag sets the floor.
`--expect-removed START-END` (#442 phase 3, repeatable, with `--expect-changed` or
`--expect-audio-changed`) declares a span of the reference's time that the edit cut out. The
reference is compared with those spans taken out: a reference frame whose time is inside one (start
included, end not) is dropped, and its sound is cut at the same instants and joined. The declared
change spans stay in this file's time. The mapping is declared and not detected: when the counts
still disagree (frames, or a length more than 0.1 s apart) the row FAILs as not compared and says
how many were left; when they agree but a different part was cut, the picture after the join
differs and FAILs as an undeclared change. Both documents gain `removed`. A stream-copy cut lands
on packets: in the measurement its AAC sound came out one packet (21 ms) late, which reads as
changed throughout on noise-like sound; check the sound of a re-encoded (`cut.py --accurate`) cut.
`--content` (opt-in, one decode pass) adds three rows: `black` (share of the duration that is
black: WARN > 10%, FAIL >= 95%), `frozen` (longest frozen span: WARN > max(3 s, 30% of the
duration), FAIL when it covers >= 95%, i.e. the whole video) and `silence` (share below
-50 dBFS: WARN > 50%, FAIL >= 95%); one more audio-only pass adds `dropouts`
(gaps of digital silence, <= -80 dBFS for 20 ms to 1 s with sound on both sides -- lost audio
at a join, a glitched decode; WARN when there is any, never FAIL, because a noise gate makes
them on purpose); one more video pass adds `flashes` (single frames that differ from
both neighbours by >= 12/255 mean luma while the neighbours differ by at most a quarter of that
-- a stray frame at a cut, a decode glitch; WARN when there is any, with the first five times,
never FAIL, because a camera flash or a strobe is real) and a one-frame decode adds `first frame`
(WARN when it is one flat colour, luma spread < 4/255: the frame a feed's autoplay shows first).
Since #574 `frame timing` reads every frame's time from the packets (no decode) and holds the
steps to the file's own median step, not to the stated rate (a file with dropped frames states
an average rate the gap has already lowered): a step more than 1.5 median steps long is a gap of
round(step / median) - 1 missing frames, WARN with the first five times; a repeated time is FAIL;
one frame PASSes. A phone that lowers its rate in low light makes gaps on purpose, so they are a
WARN, never a FAIL.
A render project enables it with `"check": {"platform":
"reels", "content": true}`.
`--levels bt709|ebu-r103` (opt-in, one more decode of every frame) adds a `legal levels` row: the
share of luma samples and of chroma (Cb and Cr) samples outside the standard's legal range, counted
exactly in every frame (each plane through `lutyuv` as an out-of-range mask, its mean read by
`signalstats`; chroma at its own subsampled resolution), the worst frame and its time, and min/max
Y/U/V (a decode that fails part-way is `could not measure`, never a share of the frames read). `bt709` is the nominal range, 16-235 luma and 16-240 chroma at 8 bits (64-940 / 64-960 at
10); `ebu-r103` is EBU R 103's tolerance, luma -1 %..103 % (8-bit 14-241) and chroma as far as RGB
-5 %..105 % reaches (8-bit 5-251). Limits scale with the depth of the planes (nv12 is 8-bit) and round inward. The row
FAILs when one frame has more than `--levels-tolerance` (1 %) of its luma or chroma samples out; it
WARNs, unmeasured, on an RGB or grey picture, and a full-range file is counted against the
limited-range limits with a note. The JSON `levels` document holds the same per clip and per
`--levels-window` seconds (10; 0 for the clip only), plus `brng_pct` (signalstats' BRNG: pixels
with any component outside the fixed nominal range). It counts Y'CbCr codes; it does not convert
to RGB, so an RGB gamut error inside legal Y'CbCr codes is not counted.

### batch.py — same recipe over a folder, cached
```
batch.py FOLDER --recipe batch.json [--force] [--watch SECONDS] [--jobs N|auto] [--json]
```
`batch.json` holds either `steps` (a list of script argv with `{in}`/`{out}`
placeholders, chained) or `project` (a render project applied per file).
Outputs land in `output_dir` with `suffix`, named with the source's extension
unless the recipe sets `ext` -- except a `.webm`, `.mpg`/`.mpeg`, `.vob`, `.flv`, `.ogv`, `.dv` or `.y4m`
source, whose output is `.mp4` (the steps re-encode to H.264/AAC, which those cannot hold; a recipe
that keeps WebM sets `"ext": "webm"`). `glob` matches names without regard to case on every
platform (`"*.mp4"` finds `GOPR0001.MP4`; the letters inside a `[...]` class keep
theirs), and a glob that matches nothing is a note, as are the files a stated glob matches that are left
out because their extension is no video or sound one. A cache skips files already
done with the same recipe: an item's key is its source's `file_key()` (name,
size, mtime in nanoseconds, first and last MiB), the recipe, the GPU setting,
the files the steps name (a path built from the first step's `{in}`, such as
`--image {in}.png`, keyed per item by that file's content; one built from a later step's
`{in}`, an intermediate, makes the item run every time, `cache_miss.reason:
side_input_unresolved`) and, for a project recipe, the project file and every
file it names (music, cues, brand and its logo and font, overlays, chapters,
the clips other than the one each item replaces), read again on every
`--watch` pass. A step that names no `{out}` and no `-o` of its own but reports an output
file (its default output: `metadata.py {in}` writes `<stem>_meta.mp4` beside the source) is
refused, `error.reason: step_writes_without_out`, and the batch stops at that item (the
later rows are `skipped: "recipe_refused"`): its file is not what the next step reads nor
what is delivered. A dry run says so with nothing written; a real run has written that one
file and names it. A step before the last that also writes side files beside its
intermediate (`caption.py --text`'s `.srt`) loses them with the item's work directory: a
`batch_side_file_not_delivered` skip names them. A Ctrl-C while the last step runs reports
a file it had already written at the final path as the row's `kept`. Use `--dry-run` to preview the plan. The recipe's
keys are `glob`, `steps`, `project`, `clip_key`, `output_dir`, `suffix` and `ext`; any
other key is refused before an item runs, with the nearest valid name when one is close, else
with the list of valid keys.
A recipe that runs `cut.py` rolls its calls up: each of those `results` rows carries
`cut_reencoded` (each call's `reencoded`) and `cut_reencode_reasons` (each
`reencode_reason` its calls named, once per call),
and the top level `cut_stream_copy` (`{calls, stream_copy, reencoded,
stream_copy_rate}`) and `cut_reencode_reasons` (counts per reason; `unknown` for a
re-encoded call cached by an earlier 2.x batch); both are `null`
when no `cut.py` step ran. Under `--dry-run` they count the calls' plans, and a planned stream
copy may still re-encode in a real run: each row then carries `cut_possible_reencode_reason`, every
`cut.py` call's `possible_reencode_reason`. A row a real run serves from the cache is served by the
dry run too (`cached: true`): its calls are what the run that stored it measured, and the summary
line counts them apart from the plans.

**`--jobs N`** processes N files at once (threads: the work is
subprocess waiting). Capped at `min(N, cpu_count, 8)` — every item is itself an
ffmpeg that already threads across cores, so beyond a few concurrent encodes
the jobs contend and wall-clock stops improving while memory does not. A number
above the cap is clamped with a note, not refused, and both `jobs` and
`jobs_requested` are in the result. `--jobs auto` is `min(cpu_count, 4)`.

- **One timeout budget for the whole batch**, not one per item: `--timeout` is
  computed into a deadline once, no new item starts after it, and the run exits
  124 `kind: timeout` with the items that never started marked
  `"skipped": "timeout"`. That shared budget applies when a `--timeout` was
  actually given, or when `--jobs > 1` asked for the batch to be treated as one
  piece of work; the default sequential path with the default timeout never
  cuts a long folder off part-way.
- **Determinism**: every item is written into its own slot in one list indexed
  by position in the sorted file list — cached hits included, which is what keeps
  the table in file order when the cache is only partially warm — and each item's
  log lines are buffered and flushed in file order, so the per-item table and the
  log read exactly as a serial run's whatever order the encodes finish in.
- **A failed item is a row, not a dead run**: a step that fails makes its row
  `ok: false` with `error: {step, tool, kind, message, code, reason, details,
  hint, exit_code}` taken from that step's own JSON document (a worker that raised:
  `exception` and its message), and the summary and the table are still printed.
  A recipe error that is the same for every item (a step script outside
  `scripts/`, no steps) is refused before any item runs.
- **`ok` is "every step completed"; `verified` is beside it**: a step that
  completed with `verified: false` (an export's loudness miss) leaves the row
  `ok: true`, `verified: false`, with `unverified: [{step, tool, failed}]`; the
  batch's own `verification` has one `item` step per row and a note names the
  unverified items. A row also carries its steps' `diagnostics` (tagged with `step`).
- **Ctrl-C** (or SIGTERM) stops the running steps and exits 130 (143)
  `kind: interrupted` with a row for every input: finished, `interrupted: true`
  (stopped while running) or `"skipped": "interrupted"` (not started), so `total`
  is the folder's count.
- **The cache serves an output only while it is the file the batch wrote**: an
  entry keeps the output's size and mtime, and an output replaced or edited since
  is processed again (`cache_miss: {reason: output_changed, expected, actual}` on
  the row, a `batch_cache_output_changed` warning; an old
  entry without such a record is processed again once, `entry_unverifiable`).
  A `.ffskill_cache.json` that does not parse is started empty with a
  `batch_cache_reset` warning and a line in `output_dir/.ffskill-audit.jsonl`.
- Each item's intermediates go in a new directory of its own under the work
  directory (`<workdir>/<index>-<random>/`), removed with them when the item
  ends, whatever the outcome: step file names are stem-derived, so
  `clip.mp4` and `clip.mov` sharing a directory, or a rerun meeting an earlier
  run's files, would be refused as someone else's. A step that names no `{out}`
  (`check.py`) passes its input on; when the last step writes nothing, the last
  file written is delivered as the item's output, under its own extension (`.mp4`
  for a video source) unless the recipe sets `ext`. A recipe in which no step names
  `{out}` (a QC pass: `check.py`/`probe.py` on every file) writes nothing: each
  row has `written: false` (`output` keeps its path string), a note says so, and `ok` follows the steps' exit codes.
  Final names that differ only in case are a
  collision (they are one file on macOS and Windows).
- `--watch` composes: each pass is parallel, passes are sequential. A pass processes a
  source only once it has settled: the same size and mtime as at the previous poll, or, the
  first time it is seen, last modified at least one interval ago. Until then its row is
  `"skipped": "settling"` (`ok: false`, not cached), so a file still being copied, downloaded
  or recorded into the folder is not delivered as a fraction of itself; a writer that pauses
  longer than the interval can still be read early, and the pass after it changes again
  processes it again. An output an earlier pass of the same watch delivered, unchanged since,
  is that pass's own and is replaced without `--overwrite`; one someone else replaced or edited,
  or one an earlier run left, is still refused (`output_exists`).
- A `project` recipe's relative paths (`clips[].src`, `audio.music`, `brand`, `captions.srt`,
  `overlays[].image`, `chapters`, ...) are read against the project file's directory, as
  `render.py` reads them: each item's copy of the project carries them absolute.

### caption.py --transcribe — optional local speech-to-text

For Vietnamese, run `doctor --json` and inspect `fonts.scripts.vi`. Use an installed
multilingual Whisper model, for example
`caption.py input.mp4 --transcribe --lang vi --engine faster-whisper --model base`.
To use reviewed captions, pass `--srt vi.srt --lang vi`; keep the SRT in UTF-8.
If automatic lookup cannot verify the font, inspect the burned accents or point
`--fonts-dir` and `--font` at a known face such as Noto Sans or DejaVu Sans.
The burn-in tests use supplied cues and leave speech-recognition accuracy for review.
If `parakeet-mlx`, `parakeet-cli` (parakeet.cpp, with a `.gguf`), `whisper-cli` (whisper.cpp),
`faster-whisper` or `whisper` is installed,
`caption.py input.mp4 --transcribe [--language ja] [--model base] [--engine auto]` writes the
SRT from the audio and burns it (combine with `--animate pop --karaoke`). `--engine auto` (default,
or `FFMPEG_SKILL_ASR_ENGINE`) runs Parakeet for English speech -- an English `--language`, else
English from whisper.cpp's language detector -- and Whisper for any other language. When neither
can name the language, a Whisper engine that can run goes first. When none can (none installed, or
every one failed), an English-only Parakeet model is not run on speech nobody named: the call is
refused before anything is written (`reason: english_only`), so pass `--language`
(`--filler-lang` for `silence.py`), `en` included, or install a Whisper engine for other languages.
`--engine parakeet-mlx|parakeet.cpp|whisper.cpp|faster-whisper|openai-whisper` forces one (a
missing one is `kind: missing_tool`; an installed one that fails is `kind: input`, `reason:
engine_failed`, with its own error line in `detail`). Without a language whisper.cpp is passed
`-l auto` (its own default is English), else the named or detected language, and `-mc 0` (no
previous-text context, so one hallucinated line is not repeated to the end of the file; #318). `--model` is the
whisper model (default `FFMPEG_SKILL_ASR_MODEL`, this machine's default, else `base`); a Parakeet engine takes it only when it names a Parakeet model
(`mlx-community/parakeet-*` or a `.gguf`), else `PARAKEET_MODEL` / `PARAKEET_CPP_MODEL`, else the
English `tdt-0.6b-v2`. A Parakeet model in `FFMPEG_SKILL_ASR_MODEL` goes to the Parakeet engines
only (the Whisper engines keep `base`); one given with `--model` goes to whichever engine runs.
A non-English `--language` on an English-only Parakeet model is refused; a
multilingual (v3) model assumes no language, so it runs when the language is not known. The result's
`transcription` names the engine, model and routing. `silence.py --transcribe` (with `--filler`
or a sentence flag) takes the same `--engine` and `--model`.
Nothing is required: without an engine it prints install hints and the user can supply `--text`
cues instead. When engines are installed but none transcribed, the refusal names each and why
instead (`reason: engine_failed`, or `english_only` for a Parakeet engine auto passed over for
another language). The skill's own code downloads nothing, and every engine transcribes on this
machine -- the audio is never uploaded. An engine may fetch its *model weights* the
first time it runs: parakeet-mlx downloads `mlx-community/parakeet-tdt-0.6b-v2` (or the `--model` /
`PARAKEET_MODEL` repo) from Hugging Face into its cache; faster-whisper (also from Hugging Face)
and openai-whisper (from OpenAI) fetch theirs on first use too. faster-whisper is a library that
runs inside the skill's own process, so its download is made from that process.
`HF_HUB_OFFLINE=1` keeps the Hugging Face ones on the cached copy afterwards. parakeet.cpp and
whisper.cpp only read a model file you downloaded. Always tell the user which engine was used,
and treat the transcript as a draft to review.

### MCP server — the toolkit for any MCP client
`python3 mcp/server.py` speaks MCP over stdio; each script is a tool taking
named args (flags without dashes, underscores for hyphens) or `argv`. Config
for Claude Desktop / Claude Code:
`{"mcpServers": {"ffmpeg-skill": {"command": "python3", "args": ["/Users/you/.claude/skills/ffmpeg-skill/mcp/server.py"]}}}`
(an absolute path: a client starts the server without a shell, so `~` is not expanded).
Inside this skill, call the scripts directly; the server is for other hosts.

### graphics.py — motion-graphics templates
```
graphics.py INPUT --template lower-third|title|chapter|progress|countdown|bug|sticker|hook|meme
            [--name] [--title] [--subtitle] [--text] [--top] [--bottom] [--duration 3]
            [--from N] [--start S] [--end E] [--position CORNER] [--margin PX] [--platform NAME]
            [--brand brand.json] [--primary RRGGBB] [--scale 1.0] [--lang XX]
            [--wrap phrase|measured] [--text-render auto|ass|drawtext] [--write-ass OUT.ass]
            [--emoji auto|color|png|mono|none] [--emoji-assets DIR] [--emoji-scale 1.0] [--emoji-max 60] [-o OUT]
            [--keep-alpha [--alpha-codec prores4444|qtrle|png|vp9] [--alpha-mode straight|premultiplied] | --drop-alpha]
```

`placement` is the union of the template's box over four instants of its own span, measured on the written size (#547); `touches_edge` says which frame edges it reaches (a bar that is full width by design reaches them too).
`--keep-alpha` draws the template on the input's alpha (a canvas from `background.py --transparent`,
or any alpha clip) and writes it in an alpha line (see `background.py`; ProRes 4444 by default) with
the source's colour tags kept (an RGB input that is neither HDR nor BT.2020, on a ProRes 4444/VP9 line: BT.709 YUV, tagged BT.709): boxes and bars are composited as layers with their alpha, drawtext and
libass (`alpha=1`) draw into the alpha, all at 4:4:4. The `alpha` step checks that the written
stream stores an alpha plane, that no frame's alpha fell below the source's, and that the output
did not go opaque in every frame the source was transparent in. Without `--keep-alpha` on a source
whose alpha is used, the output is opaque and the `alpha` step fails (`alpha_dropped`);
`--drop-alpha` says an opaque output is wanted. `--codec` with `--keep-alpha` is refused.

A label too wide for the frame is broken into lines by the same phrase-aware wrap
caption.py uses (`--wrap phrase|measured`; see caption.py above) instead of running off the edge —
the hook card, the meme lines and the sticker chip. A label that already fits is untouched.

Drawn with drawbox/drawtext/overlay — no PNG assets needed. Sizes scale with
the frame's short side; colours, font and safe margin come from `--brand`.
Lower-third slides in over 0.4 s and out over 0.3 s; title/chapter/bug/sticker fade in and out
over 0.3 s, and an emoji PNG with the text it belongs to (hook, meme and countdown do not fade). A `--start`/`--end` window shorter than the two together shares itself between
them (the fades half each, the slide 4:3), so the graphic still leaves faded out or off the frame.
Non-Latin `--name`/`--title`/`--subtitle` text picks a font file by script the
same way `caption.py` does (`--lang XX` disambiguates Han-only text; no font for
the script fails the job). Arabic and Hebrew are already correct through drawtext
on a build with `--enable-libfribidi` (bidi + joining). What drawtext cannot do on
any build is reorder and re-cluster — Devanagari matras, Thai/Lao mark stacking —
because it does not use harfbuzz. `--text-render auto` (the default)
therefore routes a text with any letter of those scripts, also beside another
script, through libass: the template's geometry is written
as a generated `<output>_gfx.ass` (`--write-ass PATH` names it) and burned with
`ass=`, reported as `text_renderer: "ass"` with `script` and `ass` in the JSON.
`--text-render ass` forces the
route; `--text-render drawtext` with a shaping script is refused by name rather
than rendering a wrong frame. See `references/gotchas.md#fonts-by-script`.
`--emoji*` works as on `caption.py` below; a template whose text is *only* emoji
and that this machine can draw none of is `kind: input`, because that frame would
be blank. `--emoji none` strips the clusters from the drawn text, and a job whose
emoji would fall to `mode: mono` is routed through libass (which has a font
fallback chain) instead of drawtext (which does not, and would draw an empty box).
A label that is drawn on more than one line (given with newlines, or wrapped to the
frame) goes through libass the same way on FFmpeg 8.0, 8.0.1 and 8.1.0, whose drawtext
draws the font's missing-glyph box at the end of every line but the last (fixed in
8.0.2 and 8.1.1); `--text-render drawtext` keeps drawtext there and warns.

Every drawn label goes to drawtext as `textfile=<path>:expansion=none`. The file
is UTF-8, mode 0600, in a private per-run temp directory created with
`tempfile.mkdtemp()`, written only when the command that names it actually runs
(so `--dry-run` and the ASS route write nothing) and removed when the process
ends. A plan printed by `--dry-run` therefore names a path that does not exist.

Three social templates: `sticker` (`--text`, a filled chip that pops in at
`--position`), `hook` (`--title --duration 3`, the full-width opening card with a thin progress
bar along the top that empties as the card's time runs out) and `meme` (`--top` / `--bottom`,
upper-case white with a heavy black outline). `--platform NAME` takes each edge's margin from
that destination's safe zone (see "Delivery templates" above), so a sticker stays off TikTok's
like column; `--margin PX` sets all four edges and wins over `--platform`. A `render.py` project's
`graphics[]` entry takes all three, with `text`, `top`, `bottom`, `duration`, `margin` and `platform`.

### brand.json — one file for fonts, colours, logo, margins
```json
{"font": "Noto Sans CJK JP", "font_file": "fonts/NotoSansCJK-Bold.ttc",
 "colors": {"primary": "FF6A00", "text": "FFFFFF", "outline": "000000", "background": "0B1D2A"},
 "logo": "logo.png", "logo_position": "top-right", "logo_scale": 160, "logo_opacity": 0.9,
 "safe_margin": 48, "lang": "ja",
 "styles": {"caption": {"font": "Noto Sans CJK JP", "size": 28, "colour": "FFFFFF", "box": false, "position": "bottom"}},
 "caption": {"size": 28, "position": "bottom", "animate": "pop", "karaoke": true, "bold": true}}
```
`caption.py --brand`, `overlay.py --brand --logo`, `graphics.py --brand`, and
`"brand": "brand.json"` in a render project. Explicit flags still win, one that states a default included
(`--position top-right`, `--margin 24`).
`styles.caption` is the one caption look every project shares —
`{font, size, colour, box, position}`, British or American spelling of colour —
read by `caption.py` and, for `font` and `colour`, by `graphics.py`; it wins
over the older top-level `caption` block where both set the same key, and that
block still carries the burn-in-only defaults (`animate`, `karaoke`, `bold`,
`outline`). `"lang"` is the script hint `--lang` would give. A key no tool
reads is refused, naming it (`loudness`, read by none, gets a note), and a
`font_file` that is not a font is refused where text is drawn with it. When a
user mentions brand guidelines, colours, "our font" or a logo, ask for or
write a brand.json once and reuse it across every output.

### report.py — HTML delivery report
```
report.py --after FINAL [--before SOURCE] [--platform youtube] [--commands cmds.txt] [--notes notes.md] [--title T] [--no-sheets] [-o report.html]
```
One self-contained HTML: before/after facts and contact sheets, loudness,
compliance table with fixes, commands. Produce it for any multi-step job and
hand the path to the user together with the numbers. Each section it builds is a
`verification` step (`loudness` per file with audio, `compliance` for
`--platform` with `passed` saying what the table found, `contact_sheet` per
file; `--platform` takes `check.py`'s names and aliases); a section that could not be built is `ok: false` with the child's
`reason` and `message` and a `report_section_missing` warning, so the report is
`verified: false` rather than silently shorter.

### multicam.py — align several cameras and switch between them
```
multicam.py REF CAM2 [CAM3 ...] [--switch "START-END:CAM,..."|energy [--min-shot 1.5]] | [--auto N]
            [--audio IDX] [--fix-drift] [--edl cuts.txt]
            [--offsets-only] [--width W --height H --fps N] [-o OUT]
```
All inputs are aligned to the first one by audio (same engine as `sync.py`,
`--fix-drift` for long takes). `--switch` names which camera is on screen for
each range of the reference timeline (gaps fall back to camera 0; ranges that overlap are
refused, `kind: input`, since each moment has one camera), `--auto N`
simply alternates every N seconds (a last shot shorter than half of N, and than `--min-shot`,
stays on the camera before it). Under `--fix-drift` a drifting camera's picture is retimed
with its sound (`setpts=(PTS-STARTPTS)/ratio`), so a range lasts its reference length on both;
`--write-project`'s clips name that camera's own in/out, with the ratio as the clip's `speed`
(render.py plays it at that rate, so it lasts its reference length there too), and the project states
`"transition": {"type": "none"}`: a switch is a cut, and render.py's default 0.5 s crossfade at every join
would run the timeline 0.5 s a switch short and move each later switch. Audio comes from the reference unless
`--audio` picks another input, e.g. an external recorder that has no video.
`--offsets-only` reports offsets and confidence without rendering. `cuts` names
the camera actually rendered: a range whose camera has not started yet plays
camera 0, and a `camera_not_started` entry in `diagnostics.fallbacks` names the
camera that was asked for.

**`--switch energy`** auto-switches to whichever camera (of those with
a video stream) measures the loudest audio at each 0.25 s window on the
reference timeline, then folds any run shorter than `--min-shot` (default
1.5 s) into its neighbour so the cut never lingers on a shot too short to
read. A measured loudest-camera pick, the same spirit as `scenes.py
--rank-by audio`: a proxy for who is talking, not a judgement — a loud crowd
or a hot mic wins over a quiet subject exactly like the scene ranking does.
`--edl` (any switch mode) writes the resulting cut list as `cut.py
--segments`-format `START-END` lines; the camera index for each cut is
already in the JSON `cuts` field (`[[start, end, camera], ...]`), which is
what `--edl` leaves out on purpose — one file for an NLE's cut list, one
field for the camera it came from. The multicam timeline needs no dedicated
project format: each cut is a `render.py` clip (`{"src": ..., "in": ...,
"out": ...}` on that camera's own timeline, shifted by its measured offset),
so a switch list can be re-rendered with different `--min-shot` values by
editing `project.json`'s `clips`, not by inventing a second timeline schema.

### verify.py — real-footage verification kit

For a pacing master, run `verify.py master.mkv --source ORIGINAL --profile editor.json --json`.
Include the same `--protect-ranges` file used at edit time. A failing measurement exits nonzero.
```
verify.py FILES_OR_FOLDERS [--quick] [--report verify.md] [--out DIR --keep] [--seconds 6] [--json]
```
Runs the toolchain on the user's own files (phone HDR, GoPro, OBS, Log, Zoom)
and prints a PASS/FAIL table per step (probe, copy cut, accurate cut, fit,
caption, overlay, look, export, loudness, silence, plus `color --to-sdr` for
HDR and `audio --downmix` for >2 channels). Exit code 1 if anything fails.
Each step runs with `--json`, and a failed one keeps its tool's own `kind`,
`reason`, `message` and `exit_code` (`error` is the one-line table cell); a
completed one carries the tool's `verified`. Steps that do not apply are listed
under the file's `skipped` (`quick`, `no_video`, `no_audio`, `not_hdr`,
`not_multichannel`, `input_unreadable`) and as SKIP rows in the report.
`--overwrite` and `--fast` given to verify.py reach every step, so a rerun into the same
`--out` replaces the earlier outputs. The outputs are kept in `--out`, or with `--keep` alone
in a new folder; either is the result's `out_dir` (`null` when they were deleted).
Run this first when a user hands over footage from a device you have not
seen before, and fix or report what fails.

### look.py — see the result
```
look.py INPUT [--tiles 4x3] [--width 1280] [-o sheet.png]         # contact sheet with timecodes (-o basename -> basename_sheet.png)
look.py INPUT --at 2.5 [--at 7] [-o basename]                     # single frames -> basename_2.500s.png
look.py BEFORE --compare AFTER --at 4 [-o cmp.png]                # side-by-side frame (-o basename -> basename_vs_AFTER_0_4.000s.png)
look.py SOURCE --at 12.5 --compare CUT --compare-at 0 -o start.png # requested in-point beside cut start
look.py INPUT --safe tiktok [--at 3]                              # shade what the app's UI covers
look.py INPUT --guides title,action,4:3 [--at 3]                  # broadcast safe-area outlines
```
`--guides` draws safe-area outlines on the PNG only (look.py writes no video, so a guide never
reaches a delivery): `action` 93 % and `title` 90 % of the frame (SMPTE ST 2046-1), and `4:3` the
centre 4:3 window of a wider frame with SD's 90 % action and 80 % title safe inside it (refused on
a frame that is not wider than 4:3). It combines with `--safe PLATFORM` (the app's own UI zones)
and works on a contact sheet's tiles as on a single frame; the result's `guides` lists them.
`--compare-at` sets the right-hand seek on the comparison file's clock. Repeat it once per
`--at`, in the same order. The default uses each `--at` seek on both sides. Each seek is
checked against its own file's duration (`kind: input` if past the end). A still picture
has one seek position, at zero. `comparisons`
pairs each PNG with its two requested seek times. Inspect the frames to judge the cut.
Outputs PNG. View it with the Read tool (or any image viewer) and judge the
frame like an editor would. Use `--compare` to show before/after to the user. `--safe NAME` shades the zones that
destination's own UI covers -- TikTok's description block and like column, the Reels/Shorts
chrome -- on the sheet or the frame, so "is the caption readable" can be answered about the app
rather than about the file. The "wrong aspect" note compares the displayed frame, so a phone
file stored sideways is not flagged when the picture already matches the destination.

### caption.py — subtitles (static, animated, karaoke)
```
caption.py INPUT --srt FILE[:LANG] | --ass FILE | --text CUES.txt [--write-srt OUT.srt]
           [--mode burn|mux] [--srt FILE:LANG ...] [--track-title T ...] [--default-track LANG]
           [--audio-stream N] [--fps N] [--lang XX] [--offset TIME]
           [--max-lines N] [--min-duration S] [--wrap phrase|measured]
           [--font NAME] [--fonts-dir DIR] [--size N] [--color RRGGBB] [--outline N] [--outline-color RRGGBB]
           [--fit-size auto|on|off] [--min-size N] [--fit-size-scope file|cue]
           [--bold] [--box] [--position bottom|top|center|top-left|...] [--margin N]
           [--animate none|fade|pop|slide] [--karaoke [--highlight-color RRGGBB]] [--write-ass OUT.ass]
           [--emoji auto|color|png|mono|none] [--emoji-assets DIR] [--emoji-scale 1.0] [--emoji-max 60] [-o OUT]
caption.py --text CUES.txt --write-srt OUT.srt        # generate the SRT only (--json: a result with `output` the SRT)
```

A burned caption's `placement` is the union of its cues' boxes (rendered at the middle of each, at most 12 cues and always the longest), `touches_edge` included: a caption that runs off the frame reaches left and right (#547). `legibility` stays in `unverified`.
**Side files and `--overwrite`.** The files caption.py writes besides the
video -- the `.srt` from `--text`/`--transcribe` (or `--write-srt`), the generated
`.ass` (or `--write-ass`), `<output>_adjusted.srt`, `<output>_offset.ass` -- are
refused like the video when they already exist, all named together, before speech
recognition and before the first write, dry runs included; `--overwrite` replaces
them. A hand-corrected transcript next to the output is never replaced silently.

**Caption margins.** `--margin` is the **vertical** distance from the
edge, in ASS units against the 288-line script grid (default 30; with
`--platform` it becomes that destination's `safe.top`/`safe.bottom`, e.g. 22 %
of the frame height = 63 units for TikTok's description bar). It is the ASS
Style's `MarginV` and nothing else. The **side** margins come from the
destination's horizontal safe zone — `safe.left` / `safe.right` in
`scripts/_platforms.py`, 6 % and 17 % for TikTok, so a line stays off the
like/share rail — and with no `--platform` from the conventional
`(1 - SAFE_WIDTH_FRACTION)/2 = 5 %` border per side. The wrapper and `--fit-size`
measure against exactly that column (`play_w - MarginL - MarginR`), so the line
breaks the ASS states are the line breaks libass draws.

The `subtitles`/`force_style` burn path (no `--animate`/`--karaoke`) sets `MarginV` only.

**`--fit-size`: the size is fitted before a cue is split.** At the TikTok
caption size (24 ASS units against the 288-line script grid) a line has about
six em, so an ordinary sentence needs four lines, and `--max-lines 2` alone would cut
it into consecutive cues, half of it arriving late. `--fit-size` walks the size down until every cue wraps within
`--max-lines`, and only then lays the cues out.

- `auto` (default) shrinks only a size the *skill* chose. An explicit `--size`,
  or a `brand.json` `styles.caption.size`, is a statement about the look and is
  never overridden.
- `on` always fits, `--size` or not; `off` never does.
- `--min-size` is the floor, default `ass_units(0.045) = 13` — **4.5 % of the
  frame height**, one floor for every destination (87 px of type on a 1920-tall
  frame, above the ~3.5 % where mobile legibility and the platforms' own caption
  UIs bottom out). Nothing per-platform is measured, so nothing is claimed.
- `--fit-size-scope file` (default) uses one size for the whole file; `cue`
  writes a per-cue `{\fsN}` override. A size that changes from cue to cue reads
  as a mistake, so it is opt-in — it exists for the one outlier cue that would
  otherwise shrink a ten-minute file. Each cue is laid out at the size it will
  be **drawn** at: a cue drawn larger has a narrower line in em, so wrapping
  everything to the file-wide budget and then drawing some cues large would put
  lines off the side of the frame.

The text is **never** touched: this skill does not rewrite, shorten or
paraphrase a caption to make it fit. Below the floor the cue is split
and `fit_exhausted: true` says so, with `--min-size` named as the flag
that would go smaller and `|` as the manual break. `--min-size` above `--size`
is a `kind: input` refusal. `--mode mux` is unaffected: soft subtitles carry no
size, so a muxed track is neither fitted, wrapped nor split (a player wraps it at
the size it draws it), and
`--max-lines` or `--wrap measured` with `--mode mux` is refused.

Results, alongside the existing caption stats:
`fit_size`, `size_requested`, `size_used`, `size_floor`, `size_pct_height`,
`shrunk`, `fit_scope`, `fit_exhausted`, and `size_source` (`input` or
`platform-frame`).

**"caption text unchanged".** When the drawn text equals the cues that
were handed in — nothing transcribed, no cue dropped, no cue *split* across two
consecutive cues and no glyph stripped by `--emoji none` — the summary says
`caption text unchanged: the cues were burned exactly as given (line breaks,
timing and type size only)` and the result carries `text_unchanged: true`. It is
the honest sentence for a report, made automatic: only the line breaks, the
timing and the type size ever move, and those do not count as a change. The key
is burn mode only; `--mode mux` never touches the text and omits it.

**Cues that can be seen.** A burn counts the cues it actually draws:
`cues_burned` (non-blank, overlapping `[0, duration]`) and `cues_outside`
(non-blank, wholly after the end or before 0) in the `caption` block, with a
warning note naming the outside count. When no cue is visible — the only cue
starts after the video ends, every cue is blank, or an `--ass` file has no
`Dialogue` lines — the run is refused with `kind: input` (`no cue falls inside
the video (0–3.0 s); first cue starts at 10.0 s`, `every cue is blank`), dry
runs included. `waveform.py --srt` passes the refusal on. `graphics.py` and
`overlay.py` treat whitespace-only `--title`/`--name`/`--text` as missing.

Under `--dry-run`/`--plan` on an input that does not exist yet there is no
geometry to measure. With `--platform` the destination's own frame is used —
that frame *is* what the real run will have, so the planned `FontSize` is the
one the run will burn. Without a platform nothing can stand in for the frame
and `size_used` is `null`, rather than presenting the requested size as a
fitted one. It is `null` too under `--transcribe --dry-run`, where there are no
cues to fit yet. `--fit-size-scope cue` sizes each cue only on the generated-ASS
route (`--animate`, `--karaoke`, emoji overlays); a plain SRT burn draws one size
and reports `fit_scope: file` with a note. With a caller's own `--ass` the file sets its
sizes itself, so `fit_scope` is `null` with a note.

| ASS size | px on 1920 | % frame h | em per line |
|---|---|---|---|
| 24 (default) | 160.0 | 8.3 % | 6.08 |
| 19 | 126.7 | 6.6 % | 7.67 |
| 16 | 106.7 | 5.6 % | 9.11 |
| 13 (floor) | 86.7 | 4.5 % | 11.22 |

Text cue format, one per line: `0:00-0:03 Hello`, `00:00:03.500 --> 00:00:06 Two | lines`,
or `00:00:03:15 --> 00:00:06:00 SMPTE non-drop-frame timecode` (`hh:mm:ss:ff`, frame count
converted with `--fps`, or the input video's own fps when `--input` is given and `--fps` is
not). An `@fps` suffix on a cue boundary overrides that rate. Use `hh:mm:ss;ff` for drop-frame
labels at 29.97 or 59.94 fps. An invalid or skipped drop-frame label is refused. If the cue rate
differs from the probed input rate, `caption_timecode_rate_mismatch` names the affected boundary
and the estimated time difference when the input has a stable frame rate and the label is
valid at that rate. Use seconds or
word-level timestamps from a transcript when the source has a variable frame rate.
Lines without a time run for `--auto-seconds` (3 s) after the previous cue. `|` is a line break.
For Hebrew, Arabic and other right-to-left cues, generated styles use libass's
whole-line bidirectional layout so edge punctuation and karaoke retain their reading order.
An authored `--ass` file uses the styles in that file.
`--animate`/`--karaoke` generate a styled ASS (PlayRes = video size) from the
SRT/text cues: `pop` is the short-form "bouncy" entrance, `--karaoke` fills each
word from `--color` to `--highlight-color` across the cue; `--karaoke-timing
energy` (default) follows the speech loudness in the audio, `even` splits the
cue equally (word timing is derived, not transcribed). SRT markup in the cues is styled the
way ffmpeg's own SRT route styles it: `<i>` `<b>` `<u>` `<s>` and `<font color>` become
ASS overrides and a `{\anN}` keeps its position, measured as no width; any other tag or `{...}`
stays text (escaped), and under `--karaoke` `<font color>` is dropped for the highlight's
colours. The ASS is kept next to the output (same name, `.ass`; `--write-ass PATH` puts it
elsewhere), so the user can hand-tune timings and re-run with `--ass`.
Emoji: `--emoji-assets DIR` is a directory of PNGs named by code point
(`1f389.png`, `1f1ef-1f1f5.png`, `1f469-200d-1f4bb.png` — the Twemoji
convention; Noto Emoji's `emoji_u1f389.png`, `emoji_u0031_20e3.png` are found too), also read from `brand.json` `styles.caption.emoji_assets` and
`FFMPEG_SKILL_EMOJI_ASSETS`. With one, the cue text keeps its place in the ASS
with an invisible placeholder reserving the emoji's box and each PNG is
composited on top (`--emoji-scale` sizes the box, `--emoji-max` caps the count).
Without one the run still succeeds and says `emoji: {"mode": "mono"}` plus a
warning; `--emoji none` strips them; `--emoji color` insists on a colour-capable
libass and refuses otherwise. An emoji is what Unicode draws as one by default: a text
symbol such as `♪ ✓ ★` is never one, and `♥ ✔ ☺` only with VS16 (`♥️`) or a skin tone
after them; the font draws the rest. Nothing is ever downloaded. What this machine can
do: `doctor --json` → `.fonts.emoji`. Details: `references/gotchas.md#emoji`.

Readable by default: every cue is wrapped to the safe area — the
frame width minus the two side margins below, 90 % of it without a `--platform` — at the chosen
`--size`, measured per script — CJK and Thai count a
full em per character, Latin per character from a table read off DejaVu Sans (so
an all-caps line measures as wide as it draws), Cyrillic/Greek about 0.55,
Arabic/Hebrew 0.6, Devanagari 0.7, and a combining mark nothing at all —
breaking between characters for Chinese and Japanese (a katakana word stays whole) and at
spaces otherwise (Korean included: it is written with spaces between words, and a space
that stood at a break is kept when a later pass moves the break), but never between a
character and the combining marks that belong to it (Devanagari matras, Arabic and Hebrew points). Thai is never
broken inside a run: it writes no space inside a phrase and the wrapper has no
dictionary, so the break goes where you put a space or a `|`, and a run with
none stays long on its own line — `caption.py` counts such lines as `overlong`
and says so. A cue that would need more than `--max-lines` (default 2) is split
into consecutive cues sharing its time; a cue shorter than `--min-duration`
(default 1.0 s) is held longer, never past the next cue's start or the end of
the picture (a cue that runs past it ends there, with a note); `--offset
TIME` shifts every cue (seconds, `mm:ss`, `hh:mm:ss.ms` or `hh:mm:ss:ff`, a
leading `-` for earlier) for `--text`, `--srt` and `--ass`. One `cues:` info line reports what changed;
with `--ass`, `caption.ass_shifted` / `ass_unshifted` count the Dialogue lines moved and those whose
timestamps could not be read (copied as they were), and `ass_malformed` the lines that could not be
read at all and are not counted as cues (each above 0 is a warning). A file you passed in is
never edited: the adjusted copy is written next to the output
(`<out>_adjusted.srt`, `<out>_offset.ass`) and burned instead — under `--dry-run`
/`--plan` the planned command names that same copy and the plan says where it
comes from, but nothing is written until the real run. `--min-duration` and
`--offset` also work with `--write-srt` alone; `--max-lines` does not, because
wrapping needs the input video's real frame size.

Phrase-aware breaking, `--wrap phrase` (default) — four rules over the
break positions that already fit, so a line is never widened and the line count
never changes: **R1** never inside a word, and a hyphenated token may break only
after its hyphen (never after a non-breaking `‑`, nor a leading/trailing
one); **R2** no line that is a lone digit, one or two punctuation characters, or
a single kana, checked at every boundary rather than only the last; **R3** for
Japanese and Chinese, a break is preferred after `。、！？」』），；：` and (Japanese
only) after a particle — a particle attaches to the word before it, so kinsoku
forbids opening a line with one — discouraged between a kanji stem and its
okurigana, and forbidden before a small kana, `ー`, a closing bracket or the
fullwidth `，；：．` (and after an opening bracket); in `phrase` mode the first
fill does not take such a break either while a permitted one fits, so a cue of three or more lines, and each
piece of a cue split past `--max-lines`, keeps the punctuation on the line it
ends; **R4**
for en/es/pt/fr/de/it, an article or preposition is kept with the phrase it
governs: the break before it is preferred and the break after it penalised (a
frozen table, matched case-folded; `--lang`, else the script detector, picks the
set, and with no language the union of the six is used). `--wrap measured` wraps
by width only. The result's
`caption` object carries the layout counts plus `wrap` and `phrase_breaks`.
For Chinese cues, phrase wrapping keeps a short list of common two-character words,
including `视频`/`視頻`, `效果` and `功能`, on the same line when they fit.
This list works in Simplified and Traditional captions, including when the script is
inferred. Use manual line breaks for other words that should stay together.
graphics.py takes the same flag for the labels that can hold more than one line
(the hook card, the meme lines, the sticker chip). The breaker never rewrites,
shortens or translates the text: a cue that cannot fit `--max-lines` is split
into consecutive cues, as it always was.

Several languages in one file: `--srt` is repeatable and each file may
carry a `:lang` suffix — `--mode mux --srt en.srt:en --srt ja.srt:ja --srt
es.srt:es -o ep.mkv` writes one deliverable with three language-tagged,
toggleable streams and copies the video and audio bit for bit. The suffix splits
on the last colon, and only when the tail is a BCP-47-shaped code *and* the whole
token is not itself a file on disk, so `C:\subs\en.srt` and a file named
`a:b.srt` are never mangled; a single `--srt` with no suffix still takes
`--language` (in a mux only: a burn reads `--language` as the script and wrap
hint, not as a track tag). `--offset` shifts every added track (each later one as a
`<output>_trackN.srt` copy); `--min-duration` lengthens the first `--srt`'s cues
only, and a note says so when it changed them. `--track-title` names a track (repeated in `--srt` order;
otherwise a frozen display-name table, and a code the table does not know gets
the code itself — never a guessed or translated name), `--default-track LANG`
marks one for auto-selection. Every other new track is explicitly marked *not*
default, because ffmpeg otherwise flags the first one itself -- so with no
`--default-track` a Matroska file really does leave every track off. Two tracks with the same code, a
code that is not BCP-47-shaped, a `--default-track` no track carries, and more
than one `--srt` with `--mode burn` are all refused. **Container note:** `.mp4`
and `.mov` accept several `mov_text` tracks but many players show only the
first, and MPEG-4 stores an ISO-639-2 code — a two-letter one is silently
dropped, so this tool converts it (`en` → `eng`); Matroska keeps the code you
give. Past two tracks in an MPEG-4 container the result carries a note
recommending `.mkv`. Two further MPEG-4 limits are reported rather than papered
over: it has no per-track title the muxer writes back (so `tracks[].title` is
`null` there, with a note) and it always enables its first subtitle track
whatever disposition is asked for (so that track is reported `default: true`,
again with a note). `.mkv` has neither limit. The result gains `tracks` and `subtitle_tracks`; check.py
prints an informational `subtitles` row (WARN for an untagged stream, never
counted in `failed`). The skill never translates and never generates a second
language.

Fonts by script: with no `--font` and no font named in your brand file, the
script of the cue text (Japanese, Chinese, Korean, Arabic, Hebrew, Devanagari,
Bengali, Gurmukhi, Gujarati, Tamil, Telugu, Kannada, Malayalam, Sinhala, Thai,
Lao, Khmer, Myanmar, Cyrillic, Greek) picks a font file
that covers it, logged as `font: <file>
(covers ko)`. Han-only text is read as Chinese unless `--lang ja|ko` (or
brand.json `"lang"`) says otherwise; `--language` is the same flag, and still
tags the subtitle stream under `--mode mux` and sets `--transcribe`'s language.
No font for the script fails the job (`kind: input`) instead of rendering boxes
— but only when fontconfig answered: with no working `fc-list` the coverage is
`unknown`, and the job runs with the font as given behind one info line. An
explicit font is always kept, with an info line when it does not cover the text;
`--fonts-dir` is searched first and checked with `fc-scan`, and a directory that
does not cover the script gets one line and a font resolved by script anyway. A directory
with no face named `--font` leaves libass to fontconfig, and `font_used` reports what
fontconfig resolves (`substituted: true` only when that is another family); one holding the
family only in other styles than the one asked names no `file`, with a note. `doctor --json` `fonts.scripts` lists what this machine can render. See
`references/gotchas.md#fonts-by-script` (RTL: use captions, not drawtext).

`--karaoke` uses real per-word timings when there are any: the ones the speech engine gives with
`--transcribe`, else a `<stem>.json` or `<stem>.words.json` next to the SRT in a shape `--words` reads
(openai-whisper's `{"segments": [{"words": [{"word", "start", "end"}]}]}`, whisper.cpp's `--output-json-full`).
A cue they do not cover word for word is timed by `--karaoke-timing`, an estimate: `notes` says how many cues that is. The
highlight waits for the first word (the silence before it is an empty `\k` in
`sweep`, an event with no active word in `word`), and `--offset` moves the word
timings with the cues. With `--karaoke-style word` each word is its own event, and
`--animate` is spread over them as the cue's one envelope: it fades in at the
first event and out at the last, and a slide or a pop carries on across them.
`--animate slide` ends on the line's own anchor (`--position`, a cue's `{\anN}`,
the side margins).

`--mode burn` (default) renders subtitles into the picture and always
re-encodes both streams. `--mode mux` copies video and audio untouched and
adds the SRT as a separate, player-toggleable subtitle stream instead —
takes only a plain SRT (`--srt`/`--text`/`--transcribe`, not `--ass`, since
styling has no soft-subtitle equivalent) and no `--animate`/`--karaoke`. The
subtitle codec follows the output container: `mov_text` for `.mp4`/`.m4v`/`.mov`,
`srt` for `.mkv`, `webvtt` for `.webm`.
`--audio-stream N` (default 0, the first track) picks which audio stream of a
multi-track input (dubbed languages, M&E stems) is kept — applies to burn's
re-encoded audio, mux's stream-copied audio, `--transcribe`'s speech-to-text
source, and karaoke's energy-timing analysis alike, so all four agree on the
same track instead of each silently defaulting to whichever one ffmpeg's own
stream selection would have picked.

### overlay.py — logo, image, title, video picture-in-picture, chroma key
```
overlay.py INPUT --image PNG [--scale W | --scale-percent P] | --text "..." [--font-file F.ttf] [--font-size N] [--box]
                  [--emoji auto|mono|none]
                  | --video CLIP [--chromakey COLOR [--chromakey-similarity 0-1] [--chromakey-blend 0-1]]
                    [--place SRC_START-SRC_END@AT ...]
           [--position top-right|bottom-left|center|X,Y] [--margin N] [--platform NAME] [--start T] [--end T] [--fade S] [--opacity 0-1] [-o OUT]
           [--keep-alpha [--alpha-codec prores4444|qtrle|png|vp9] [--alpha-mode straight|premultiplied] | --drop-alpha]
```

The result's `placement` is the box the layer landed in, `{x, y, width, height, frame_width, frame_height, touches_edge}`, measured by rendering the same filter graph over a black and a white frame of the written size at the end of the fade-in (#547): `touches_edge` names the frame edges it reaches. `rendered_placement` leaves `unverified` when it is measured.
`--keep-alpha` composites onto the input's alpha (a `background.py --transparent` canvas or an alpha
clip) and writes the result in an alpha line with the source's tags kept (an RGB input that is neither HDR nor BT.2020, on a
ProRes 4444/VP9 line: BT.709 YUV, tagged BT.709), checked as
`graphics.py --keep-alpha` is. A `--video` layer with alpha keeps it: VP9 with alpha (`export.py
--preset vp9-alpha`) is decoded with libvpx-vp9 (FFmpeg's own VP9 decoder drops the alpha), and an
RGB layer (qtrle, PNG in .mov, e.g. a `graphics.py --keep-alpha` element) is converted to BT.709 with
its alpha plane. Before, both covered the picture as an opaque rectangle. Without
`--keep-alpha` on an input whose alpha is used, the `alpha` step fails (`alpha_dropped`) unless
`--drop-alpha` is given.
`--platform NAME` takes each edge's margin from that destination's safe zone
(`scripts/_platforms.py`), so a template's top-left logo clears TikTok's status bar instead of
sitting 24 px into it; an explicit `--margin` (or a brand `safe_margin`) wins.
`--scale-percent` and those margins use the displayed frame width and height:
a 90° or 270° rotation swaps the stored size, which is the frame the overlay
is composited on.
Alpha in PNGs is respected. Fades apply to the overlay only; the video keeps
playing. `--scale` / `--scale-percent` set the width of an image, logo or
`--video` layer. They are refused with `--text`: text size is `--font-size`.
`--video` composites a second video as a picture-in-picture layer
(same position/scale/opacity/time-range knobs as `--image`); only the main
input's audio is kept, the PiP layer's own audio is dropped. `--chromakey`
(with `--video`) keys out that colour first for green-screen compositing.

`--place SRC_START-SRC_END@AT` (with `--video`, repeatable) shows only that range
of the layer, starting at `AT` on the main timeline; outside its placed ranges
the layer is hidden and the main picture is untouched. One pass lays several
pieces of one layer at their own times -- e.g. graphics rendered back to back
(only the seconds that have graphics) and placed where each belongs:
`--video cues.mov --position 0,0 --margin 0 --place 0-2.5@12 --place 2.5-6@40`.
An `hh:mm:ss:ff` timecode counts the layer's frames in `SRC_START-SRC_END` and
the main video's in `AT` (an `@fps` suffix names the rate explicitly).
Refused (`kind: input`): a range that ends before it starts, negative times,
two pieces overlapping on the main timeline, a range past the layer's last
picture (by more than half a frame), a
piece starting after the main video ends, `--place` without `--video`, and
`--place` with `--start`/`--end`/`--fade` (the placements already say when).

`--fade S` fades the overlay in at `--start` (or 0); the fade-out happens
only at `--end`, so a logo with no `--end` stays to the last frame.

The drawn text goes to drawtext in a **file** (`textfile=`,
`expansion=none`), so `'` and `%` survive verbatim. `overlay.py` draws through drawtext, which cannot shape
Devanagari/Thai-class scripts and cannot load a colour emoji font: any letter of a
shaping script is refused by name pointing at `caption.py`/`graphics.py`, and
`--emoji png|color` is refused the same way (`--emoji mono`, the default here,
draws whatever glyph the text font has; `--emoji none` strips them).
A multi-line `--text` is one block: the lines are left-aligned and the block is
placed by `--position`. FFmpeg 8.0, 8.0.1 and 8.1.0 draw the font's missing-glyph box
at each line break, so on those releases each line gets its own drawtext at the
place the block puts it (measured by one drawtext run on a generated frame, also
under `--dry-run`); the picture is the one a fixed release draws.

### sync.py — offset detection, alignment, drift correction
```
sync.py REFERENCE SOURCE [SOURCE ...] [--json] [--max-offset 30] [--analyze-seconds 120]
        [--fix-drift [--drift-window 60]] [--replace-audio | --trim-second] [-o OUT]
```
Cross-correlates loudness envelopes: coarse FFT search (20 ms), then a direct
1 ms refinement (pure Python, a 2-minute window takes ~1-3 s). Positive offset
= the source recording started later, so `--trim-second`/`--replace-audio` delay it by that
much (a negative one drops its first -offset seconds). `--replace-audio` writes the reference
video with the source file's audio aligned (video stream copied); the output
keeps the reference's full length -- a shorter or head-trimmed source file is
padded with silence, never allowed to cut the picture.
`--trim-second` writes the source file shifted to the reference timeline. A video source file is
re-encoded from the frame at the trim point (a stream copy would start at the keyframe before it);
a sound-only one is stream-copied (to the packet: within an AAC frame). Its start timecode moves
with the trim or the padded head. A subtitle track is not carried where the picture moved, nor by
`--replace-audio` (a `source_items_dropped` warning says so).
`--fix-drift` measures the offset again near the end of the overlap, reports
the clock difference in ppm, and resamples the source file so a 60-minute
take stays in sync (typical consumer devices drift 20-500 ppm = up to 1.8 s/h).
Use it whenever the recording is longer than ~10 minutes. A correction that
could not be measured is skipped and says why: `drift_skipped_reason` is
`too_short` (no tail window far enough from the head) or `low_confidence`
(top level for one source, and in each `sources` entry; null when applied).
Check `confidence`
(0–1, normalised correlation with a runner-up penalty: the best other peak more than five
steps from the winner); below 0.3 the match is doubtful. A clean match can read near 1.0 and a
tie between two offsets reads at most 0.5. The benchmark below was measured at 3.8.8, whose
confidence read lower; on real dialogue/music (±30 s offsets, gain, noise, EQ):
with the default 120 s window 40/40 within 10 ms (max 1.1 ms); with a 60 s
window 95 %, misses flagged below 0.3. Keep `--analyze-seconds` at least 4×
`--max-offset` (default 120 s vs 30 s): lags with under 35 % overlap are
ignored, so an offset larger than ~60 % of the window cannot be found.

**One reference, 1+ SOURCE.** With exactly one SOURCE the result has
`second`, `offset_seconds`, `confidence`,
`meaning`, `drift` at the top level, `--replace-audio`/`--trim-second`
available, and the same measurement under
`sources: [{path, offset_s, confidence, drift_ppm}]` list. With 2+ SOURCEs the
result is one offsets JSON, `{reference, sources: [...]}`, and no flat
`second`/`offset_seconds` (there is no single pair to put there);
`--replace-audio`/`--trim-second` refuse with `kind: input`, since each writes
one synced output and there is more than one source to choose from. This is
the same offset/drift measurement `multicam.py` already loops over per camera
internally (it imports `sync.measure_offset`); `sync.py`'s own N-source CLI
now exposes that loop directly, for aligning cameras without cutting between
them.

### color.py — HDR to SDR, LUTs, colour tags, Dolby Vision
```
color.py INPUT --to-sdr [--tonemap hable|mobius|reinhard|clip|linear|gamma] [--peak 1000] [--desat 0] [-o OUT]
color.py INPUT --lut grade.cube [--lut-strength 0..1] [-o OUT]
color.py INPUT --retag bt709|bt2020-pq|bt2020-hlg|bt601 [-o OUT]      # metadata only, stream copy (checked with ffprobe)
color.py INPUT --strip-dovi [-o OUT]                                 # drop the Dolby Vision RPU, keep the HLG/HDR10 base layer (stream copy)
color.py INPUT --to-sdr|--lut F|--correct ... --legalize bt709|ebu-r103                 # legal-range clamp after the 4:2:0 conversion, measured
color.py INPUT --correct [--exposure -3..3] [--contrast 0..2] [--saturation 0..2] [--gamma 0.1..10]
         [--temperature 2000..12000] [--tint -1..1] [--lift -1..1] [--gain -1..1]
         [--levels-in-black 0..255] [--levels-in-white 0..255] [--levels-out-black 0..255] [--levels-out-white 0..255]
         [--curves color_negative|cross_process|darker|increase_contrast|lighter|linear_contrast|medium_contrast|negative|strong_contrast|vintage] [-o OUT]
color.py INPUT --correct ... | --lut grade.cube ... -o OUT.mov [--keep-alpha [--alpha-codec prores4444|qtrle|png|vp9] [--alpha-mode straight|premultiplied] [--source-alpha-mode straight|premultiplied] | --drop-alpha]
```
`--source-alpha-mode premultiplied` (with `--keep-alpha`, #453) says the source stores its colour already
multiplied by the alpha: the colour is divided by the alpha (RGB, alpha 0 left as it is) before the
grade and multiplied again after, so a lift, a gamma or a LUT grades the straight colour and a partly
transparent edge is not lifted or darkened. The written colour is premultiplied (`alpha_mode`) unless
`--alpha-mode straight` is given; the alpha is not touched. The mode is named in the result's
`source_alpha_mode` and the `alpha` step. `straight` (default) grades the colour as stored, as before;
without `--keep-alpha` the flag is refused (`error.reason` `source_alpha_mode_needs_keep_alpha`).
`--keep-alpha` (with `--correct` or `--lut`) grades an alpha clip and keeps its alpha: the alpha is
split off before the grade, never touched, and merged back in front of the alpha line (ProRes 4444
by default, `--alpha-codec qtrle|png|vp9`); the grade runs at 4:4:4 and the source's colour tags are
kept (no BT.709 conversion, as `--codec prores`). An RGB source that is neither HDR nor BT.2020 (qtrle, PNG in `.mov`) has no matrix
to keep: a ProRes 4444 or VP9 line of it is BT.709 YUV and tagged BT.709 (an HDR or BT.2020 one is not: FFmpeg's own conversion makes its YUV, as before), a qtrle or PNG line keeps
its RGB. The `alpha` step compares the written alpha with
the source's frame by frame on 64x36 copies, each within 2 of 255. A source without an alpha plane is
refused. Without `--keep-alpha`, a grade of a source whose alpha is used writes opaque H.264 and the
`alpha` step fails (`reason: alpha_dropped`, `verified: false`); `--drop-alpha` makes it a note
instead. `--retag`/`--strip-dovi` are stream copies and keep the alpha as they keep every pixel;
when `--retag`'s copy cannot carry the tags it falls back to an H.264 re-encode, which holds no
alpha, and on a source whose alpha is used that run's `alpha` step fails (`alpha_dropped`).
A source that stores an alpha plane whose alpha cannot be read fails the step too
(`source_alpha_unmeasured`), and a VP9 source with alpha needs the libvpx-vp9 decoder
(`error.reason: decoder_missing` without it).
`--correct` is typed primary colour correction, no filter string ever accepted:
`--exposure`/`--contrast`/`--saturation`/`--gamma` (`exposure`/`eq` filters),
`--temperature`/`--tint`/`--lift`/`--gain` (`colortemperature`/`colorbalance`
filters — `--tint` sets midtones, `--lift` shadows, `--gain` highlights, a
classic three-way correction), `--levels-*` (`colorlevels`, 8-bit units
converted to the filter's own 0..1 range, only added to the chain when at
least one is given) and `--curves` (the `curves` filter's own built-in
presets, only added when given). Every flag is range-checked against this
script's own safe subset of what `ffmpeg -h filter=<name>` documents before
ffmpeg runs. `--json`'s `measurements` reports `analyze_levels()` (signalstats
luma/saturation) for input and output side by side.

`--legalize bt709|ebu-r103` (with `--to-sdr`, `--lut` or `--correct`; `--correct` with no
correction values clamps only) is the last filter before the encoder: the picture is made 8-bit
4:2:0 (a full-range source is scaled to limited range first) and every luma and chroma sample is clamped (`lutyuv` `clip()`) into the limits `check.py
--levels` counts against. Clamping after the subsampling matters: a clamp ahead of it lets the
chroma filter's overshoot put samples back out. The written file is then measured the same way
(`legalize.output`), and the `legal_levels` verification step fails when one frame keeps more than
1 % of its luma or chroma samples out: the encoder's error around a hard-clamped area can move a
few decoded samples a code or more past the limit (a `legalize_residual` warning gives the
shares; a lower `--quality` value shrinks them). Refused with `--retag`/`--strip-dovi` (stream
copies) and with `--codec` other than h264 or `--keep-alpha` (its alpha line), which would convert the
clamped picture again; `--drop-alpha` combines with it.

iPhone "HDR" video is Dolby Vision profile 8.4 on an HLG base layer:
`probe.py` reports `hdr_format: Dolby Vision profile 8` and `--to-sdr`
tone-maps it from the HLG base layer. When the user wants to keep HDR but
players mis-render the DV layer, `--strip-dovi` removes it losslessly.
`--to-sdr` does a real conversion: linearise (zscale, PQ or HLG, 1.0 = 100 nits),
tone-map the source peak to SDR white (`--peak` nits for PQ, default 1000; HLG
always peaks at 1000; default `hable`, `mobius` keeps more highlight detail; FFmpeg's CPU
`tonemap` filter has no BT.2390 curve), then BT.709 gamma + matrix. `look.py` shows an
HDR source through the same chain at its defaults. Refuses when probe says the
input is not HDR unless `--force`. `--lut` applies a 3D .cube with
tetrahedral interpolation (Log→709 conversions, creative looks); blend with
`--lut-strength`. Everything else in the skill assumes SDR BT.709, so run this
first on HDR or Log sources.

`--retag` relabels, never converts. H.264, HEVC, MPEG-2, AV1 and VP9 carry
their colour description in the stream itself, and decoders read that before
the container's, so the stream copy rewrites it with the codec's
`*_metadata` bitstream filter (the coded pictures are untouched) as well as
the container's `colr`/Colour. Every run then probes the output, stream and
first decoded frame (from FFmpeg 8.1 the two can disagree): when either
still reads other tags (a codec without such a filter, or a build that lacks
it) or the copy fails, the video is re-encoded with the tags on its frames
(`setparams`), `reencoded: true` and a `notes` line say so, and the check is
`verification`'s `color_tags` step. Tags that are still wrong after the
re-encode fail the run with `kind: verification`. The re-encode is H.264
unless `--codec` says otherwise, so an output container that cannot hold it
(`.webm`) is refused before it runs (`kind: input`, reason `output_container_codecs`) instead of
completing with the old tags.

### audio.py — clean-up, music, ducking, layout
```
audio.py INPUT [--voice [light|medium|strong]] [--denoise [--denoise-strength 25]] [--gain dB]
         [--music FILE [--music-start S] [--music-volume -14] [--duck [--duck-amount 12] [--duck-threshold -26.02]
          [--duck-attack 20] [--duck-release 400]] [--music-loop]]
         [--effects FILE [--effects-start S] [--effects-volume -14]] [--stereo-widen 0..1]
         [--pan P] [--music-pan P] [--effects-pan P] [--pan-law -3|-4.5|-6|0]
         [--fade-in S] [--fade-out S] [--stereo | --mono | --downmix] [--replace FILE]
         [--tempo FACTOR] [--length-samples N] [--channel N] [--sample-rate HZ] [-o OUT]
audio.py INPUT (--gain-envelope FILE.json | --gain-point T=DB ... [--gain-interpolation linear_db|linear_amplitude|step])
         [--gain-envelope-target main|music|effects] [-o OUT]
audio.py INPUT --track FILE [--track FILE ...] [--track-name NAME ...] [--track-lang CODE ...] [--audio-stream N] -o OUT.mov|.mkv|.mp4
```
`--denoise` is `afftdn=nf=-N:tn=1`, where N is `--denoise-strength`, the noise
floor in dB below full scale (20..60, default 25). It is the starting floor that
`tn=1` then tracks, not an amount removed; ffmpeg's `nf` accepts -80..-20 only, so
values under 20 are refused before ffmpeg runs.

`--voice` takes a strength; a bare `--voice` is `medium`, the chain it has always
produced. The exact filter chains:

| level | chain |
| --- | --- |
| `light` | `highpass=f=80,acompressor=threshold=-18dB:ratio=2:attack=5:release=80:makeup=1` |
| `medium` | `highpass=f=80,deesser=i=0.4,afftdn=nf=-25:tn=1,acompressor=threshold=-18dB:ratio=3:attack=5:release=80:makeup=2` |
| `strong` | the `medium` chain, then `deesser=i=0.6,acompressor=threshold=-24dB:ratio=4:attack=5:release=120:makeup=3,alimiter=limit=0.891251:level=disabled:latency=1` |

`light` for a good room (rumble and level only, noise floor and sibilance left
alone), `medium` for a normal talking head, `strong` for phone/laptop audio.
`strong` is the only level with a limiter, so it is the only one whose peaks
stop at −1 dBFS: `medium` (the default, and the chain a bare `--voice` gets) can
clip a hot source, since its make-up gain has nothing above it — normalise
afterwards with `loudness.py`, or use `strong`, which measures quieter and safer.
`--voice` with `--denoise` runs the level's chain with `afftdn=nf=-N:tn=1` at
`--denoise-strength`: `light`, which has no denoise of its own, gets it after the
highpass, and `medium`/`strong` run their own denoise stage at that strength
(25 by default, the chain they have without `--denoise`). A parameter of a switch
that is off is refused, as the `--duck-*` flags are: `--denoise-strength` without
`--denoise`, `--music-volume`, `--music-fade-out` or `--music-loop` without `--music`,
`--effects-volume`, `--music-start` or `--effects-start` without its bed (a value equal to the
default is not seen as given).
`--duck` lowers the music by `--duck-amount` dB (0..60, default 12) while the speech is above
`--duck-threshold`, and leaves it at its level in the pauses: a sidechain gate keyed by the
speech passes the bed under speech, and that part, scaled by `-(1 - 10^(-amount/20))`, is added
back to the bed (`sidechaingate=threshold=0.05:ratio=9000:range=0:knee=1:attack=20:release=400`, then
`volume=-0.748811` for 12 dB, by default). `--duck-threshold DB` (default −26.02 dBFS, i.e. the 0.05 linear),
`--duck-attack MS` (20) and `--duck-release MS` (400) move each one; a lower
threshold ducks on quieter speech, a shorter release brings the bed back faster.
`--json`'s `audio` block reports the settings the run actually used.
`--music-start SECONDS` and `--effects-start SECONDS` (finite, 0..100000; default 0) place a bed on
the output timeline. A bed is mixed sample by sample with the main sound, so bed sound mixed after a gap in the main
sound's timestamps plays later on the file timeline by the gap, with or without a start. For a non-zero start and known mix rate, the bed is resampled to that rate before
a sample-unit `adelay` of `round((start - lead) * rate)` samples, where `lead` is a late main sound's
start offset beside a copied picture (0 otherwise), however small. A zero start leaves the bed where it is without the option and adds neither filter;
a dry run with an unknown rate plans an integer-millisecond `adelay`. The delayed bed's timestamps are then set from its sample count
(`asetpts=N/SR/TB`), because on FFmpeg 7.1 and 8.0 `adelay` padding can have unset timestamps that the bed's trim drops. The delayed music is what loops, fades and is ducked;
effects remain outside ducking. A non-zero start before a copied picture's late main sound is
refused with the sound's start time. A start whose rounded sample is at or after the earliest
known of the processed main sound's end, the output end and the input length the bed is cut to is
also refused: `--length-samples` can shorten that bound but does not extend it. An end that is not
known is left out; with none known (a pending input under `--dry-run`) there is no such check. Beside
a copied picture, a non-zero start is refused when an MPEG-TS/PS `--replace` has its own picture and
a positive sound offset; extract its sound to WAV or FLAC first. A non-zero start option without its bed, and either start beside `--track`, is refused.
`--effects FILE` mixes a third track (sound effects, atmos) at
`--effects-volume` and is never ducked — effects are cut to the picture.
Every `--music` / `--effects` / `--replace` file is checked before ffmpeg runs (under
`--dry-run` too): missing, empty, unreadable or with no audio stream, all of them are named in
one refusal (`kind: input`, `problems: [{flag, path, reason}]`).
Each of those files, and under `--duck` the voice, is also measured (whole-file peak;
not under `--dry-run`): at or below `--silence-threshold` (default -50 dBFS) it is silent.
`--on-silent warn` (default) mixes it anyway and reports `silent: [{flag, path, peak_db}]`
plus a note; `--on-silent fail` adds it to the same refusal with reason `silent (peak X dBFS)`.
`--pan P` (#809; -1 full left, 0 centre, +1 full right) writes stereo with a stated law, `--pan-law` (-3 default,
-4.5, -6, 0: the dB each side loses at the centre). A mono source is placed: left/right gains are
cos/sin((P+1)pi/4) at -3 (constant power, what `--stereo` does at P=0: -3.01 dB a side), (1-P)/2 and (1+P)/2 at -6,
their geometric mean at -4.5, min(1, 1-P) and min(1, 1+P) at 0. A stereo source is balanced, not summed: each side
stays in its own channel (no left-to-right bleed), the near side is untouched and the far side falls by the law's gain
over its gain at the centre, so P=0 is a null. `--music-pan` and `--effects-pan` do the same to a bed before it is
ducked and mixed, with the same `--pan-law`. The order is `--channel` or `--downmix` first (one kept channel is
placed, a fold-down balanced), `--stereo-widen` next, the pan last, so the position asked is the position written. The
filter is `pan=stereo|c0=GL*c0|c1=GR*c0` (`c1` for a stereo source). The result's `pan` has one entry per panned
source, keyed by its flag: `{position, law, mode: place|balance, gains_db: {left, right}}` (null where the pan
silences a side). Refused (`kind: input`): a position outside -1..1 or a law that is not listed (`pan_range`),
`--pan-law` with nothing to pan, a bed pan with no bed, `--pan` beside `--mono` or `--stereo`
(`pan_conflict`), a track of more than two channels without `--downmix` (`pan_channels`), and any pan beside
`--track` (`track_rebuilds_sound`). The length is unchanged.
`--stereo-widen 0..1` widens the stereo image (`extrastereo=m=1+2*amount`) and
needs a real stereo source: it scales the side signal (L−R), so a mono track
duplicated to two channels has nothing to scale. A 1-channel input is refused
(`kind: input`) — `--stereo` duplicates it but does not widen it — and more than
two channels are refused unless `--downmix` is given too, in which case the
widening runs on the stereo fold-down. `--downmix` folds 5.1/7.1 to stereo with
the ITU-R BS.775 weights (centre and surrounds at -3 dB, LFE dropped), scaled so
each side's gains sum to 1: in-phase channels cannot clip, and a front channel
alone comes out 7.7 dB lower than it went in (9.9 dB on 7.1; follow with `loudness.py`).
`--mono` averages a stereo pair,
leaves a 1-channel input untouched and downmixes >2 channels through
swresample. Video is always stream-copied, and so is a subtitle/data track
when the container can hold it (`dropped_non_av_streams` says when it could not).
`--limit` (and `--voice strong`'s limiter) is `alimiter` with `level=disabled:latency=1`: the
look-ahead is compensated, so the limited sound starts on the input's own sample instead of
`--limit-attack` (5 ms, 240 samples at 48 kHz) late against the picture (#476). With `--music`
or `--effects` both limiters run on the mix, after the beds are added: the combined mix is
limited before it is encoded. A lossy output (`.m4a`, `.mp3`, `.opus`, AAC beside a
picture) can then peak over the ceiling, since the encoder works after the limiter; use
`loudness.py` for final levels, which measures the written file. Without a bed they run on the
main track.
`--limit-mode true-peak` (#806; `sample`, the default, is the limiter above, byte for byte) holds
`--limit-ceiling` in dBTP: the limiter runs between `aresample` to 4x the sample rate and back
(`aresample=192000:filter_size=128:cutoff=0.995,alimiter=...,aresample=48000:...` on 48 kHz sound; the
longer filter keeps the 20 kHz third octave, which swresample's default took 0.6 dB off, #842), so a peak between
two samples is limited as the sample it becomes in a decoder's resampler. The way back from 4x adds a little
where the limiter worked hard (25 dB of drive over a -1.1 dBTP ceiling came back at -0.6): when the `true_peak`
step is over, the run is repeated with the 4x limit lowered by the excess, up to three runs in all, and a
file still over the ceiling then fails with `kind: verification` (the output is kept). `alimiter`'s `latency=1` is
in time, so the sound is not delayed and the length is kept. The result gains `limiter:
{mode, ceiling_dbtp, oversample}` (this mode only) and a verification step `true_peak`
(`{expected: the ceiling, measured: ebur128's true peak of the written audio, tolerance: 0.1,
ok}`; `reason: not_measured` when it could not be read, `silent` for digital silence); a real run
only, `--dry-run` shows the graph and measures nothing. Sound already under the ceiling comes back
within the resampler's error (a null test of 2 s of four tones, 440 Hz to 15 kHz, measured -92 dBFS
RMS), not bit for bit. A lossy output can still peak over the ceiling after the encoder; the
step measures the written file, so it says so. An input whose rate a dry run cannot read is planned at 48 kHz.
`--gain-envelope FILE` / `--gain-point T=DB` (#808) ride the level over time: a list of (time, dB) points on the
input's clock, `{"interpolation": "linear_db", "points": [{"t": 12.0, "gain_db": 0}, {"t": 12.2, "gain_db": -6}]}` or one
`--gain-point 12.2=-6` per point (repeatable; `--gain-interpolation` for these). Before the first point and after the last
the end values hold. `linear_db` (default) is a straight line in dB between points, `linear_amplitude` a straight line in
amplitude, `step` a jump at each point (equal times are a jump, `step` only). Gain is -96..24 dB per point, `t` is 0 or
more and strictly increasing, at most 10000 points. It is applied per sample, `aeval=exprs='val(ch)*...'` with the gain an
expression of the sample's own time (a balanced `if(lt(t,T),..,..)` tree, so a sample costs log2(points); a graph past
one argument goes to ffmpeg in a file as every long graph does), not `volume=eval=frame`, which steps once per frame
(1024 samples). `--gain` is added to it (it runs first), `--fade-in`/`--fade-out` come after it, `--duck` is independent
(an envelope on `--gain-envelope-target music` is applied to the bed before it is ducked and mixed; `effects` likewise;
`main` is the default). A bed target without a start keeps #808's output-length bound; with a start, `t` is the bed's own time from where its
sound begins and points are bounded by how far the bed is heard (one pass unless music loops, and never past the output's end). Refused before ffmpeg runs, kind `input`: `gain_envelope_invalid`
(an unreadable or malformed file, no points or over 10000, a `--gain-point` that is not `T=DB`, an unknown interpolation),
`gain_envelope_order`, `gain_envelope_range`, `gain_envelope_past_end` (a point later than the target media, 10 ms of slack),
`gain_envelope_conflict` (`--gain-envelope` with `--gain-point` or `--gain-interpolation`, `--tempo`, or a target bed that was not given) and, beside
`--track`, `track_rebuilds_sound`. The result's `gain_envelope` is `{points, interpolation, target, first_t, last_t, measured}`;
where the envelope is all that changes the main track's level (no `--voice`, `--denoise`, dynamics, bed, fade, channel
change or `--replace`) a real run adds a `gain_envelope` step that measures the source's and the written file's RMS in up to
six windows, one in the middle of each stretch of the envelope of at least 4 ms, and holds the difference to the envelope's
gain there within 0.5 dB (`reason: not_measured` when no window could be read); otherwise `measured` is false and nothing
is claimed. The sound's length in samples and a copied picture are as in any other `audio.py` run.

`--eq BAND` (repeatable), `--eq-file FILE` and `--eq-max-gain DB` (#804) are a typed parametric EQ: `TYPE:FREQ[:GAIN][:q=Q][:order=1|2]`
with TYPE `peak` (ffmpeg's `equalizer`, Q 1), `lowshelf` / `highshelf` (Q 0.7071) or `highpass` / `lowpass` (-3 dB at FREQ, 2 poles,
`order=1` for one; no gain), e.g. `--eq peak:1000:+3:q=1.0 --eq lowshelf:120:-2 --eq highpass:40`. All are IIR biquads, so the
sound is not delayed and the length is kept (a click at sample 4800 comes out at 4800; a 12 kHz low-pass moves it one sample).
The bands run in the order given, on the main track (not the beds), after `--voice` and before `--gain`, the gate, the
compressor and the limiter, in double precision; `--voice` keeps its own highpass and `--eq` adds to it. Frequency
20 Hz..min(20 kHz, 0.45 x the rate the bands run at: the track's, or `--sample-rate` when lower), gain -24..+24 dB, Q 0.1..20, at
most 31 bands: anything outside is refused before ffmpeg runs (`eq_out_of_range`), as are a band over `--eq-max-gain` (`eq_over_max_gain`,
either sign), an unknown type or option (`eq_band_invalid`), `--eq` with `--eq-file` (`eq_flags`) and `--eq` beside `--track`.
`--eq-file` is JSON: `{"bands": [{"type": "peak", "freq_hz": 1000, "gain_db": 3, "q": 1.0}, ...]}` (the same bands, the same
checks), or a curve `{"grid": "third_octave", "gains_db": {"63": 1.5, "125": 1.0, ...}}` on the `octave` (31.5 Hz..16 kHz) or
`third_octave` (ISO 266, 25 Hz..20 kHz) grid, a centre left out being 0 dB and one the grid lacks `eq_grid_centre`. A curve is
one peaking band per centre (Q 0.8 octave, 2 third-octave) whose gains are solved so that the response averaged over each
band is the gain asked: neighbouring bands overlap, so the gains applied differ from the asked ones (`target_db` beside `gain_db`
in `eq`, `eq_curve.max_fit_error_db` the modelled error left), and a curve that is not smooth needs larger ones (a lone +6 dB
centre takes +16 dB there and -8.7 dB beside it). On pink noise the third-octave and octave bands of the output measured within
0.15 and 0.09 dB of the input's plus the gain asked (`loudness.py --measure-only --bands`). A gain of 0 applies no band: the sound is
bit for bit the input's. `--eq-max-gain` holds a curve's asked and applied gains both. A boost raises the level, and a peak at
full scale in a 16-bit file is a clip: the `eq_peak` step measures the written file and fails with `reason: clipped`; follow a boost
with `loudness.py` for final levels. Result: `eq` (the bands applied), `eq_curve` (a curve only).
The typed dynamics flags speak dB where the filter takes a linear value: a knee
(`--comp-knee`, `--gate-knee`) is 0..18.06 dB, the filters' linear 1..8, default 9.03 dB
(2.82843); the defaults `--help` gives are ffmpeg's own, in the flag's unit.
`--bitrate` is the AAC rate beside a picture (192k) and the rate of a lossy audio output's
codec (`.m4a`/`.aac` 256k, `.mp3` `-q:a 0`, `.ogg` `-q:a 6`, `.opus` 128k when it is not given);
`.wav`, `.aif`/`.aiff` and `.caf` (PCM), and `.flac` and `.mka` (FLAC), refuse it. A `--music-fade-out` on a bed shorter than the output (and
not `--music-loop`ed) ends where the bed ends.
With `--replace`, `--music` or a kept picture the sound is padded with silence or trimmed to the
source's length counted in samples at the track's rate (`apad=whole_len=N,atrim=end_sample=N`),
so it is exact to the sample, not to the millisecond (#478). Sound that starts after the picture
keeps its start and still ends with the picture (a trim on the timestamp follows the count).
A fade-out ends where the output ends, which is `--length-samples` when that is given.
`--tempo FACTOR` (0.1..10) changes the main track's tempo and keeps its pitch: `atempo` stages of
0.5..2.0 whose product is the factor (3 is `atempo=2,atempo=1.5`, 0.3 is `atempo=0.5,atempo=0.6`).
atempo's own output length is close to, not exactly, the input's divided by the factor, so
`--length-samples N` pads with silence or trims the output to exactly N samples per channel at the
track's rate; the result's `length_samples` verification step decodes the written track and counts
them (exact for PCM/FLAC/ALAC, within one codec frame for a lossy codec). Both need an audio output,
or for `--tempo` a `--replace` track beside the picture: the input's own sound beside its
stream-copied picture would drift from it (`fit.py --method speed` retimes both). `timing` reports
`{tempo, atempo, length_samples, sample_rate}`.
`--channel N` keeps channel N of the track (0-based, `pan=mono|c0=cN`, first in the chain) as a
1-channel output, or both sides of a stereo one with `--stereo`; an index past the track's channels
and `--downmix` are refused. `--sample-rate HZ` (1000..768000) resamples the output (`aresample`,
after the mix and the fades; `--length-samples` counts in this rate). Each is read back from the
output by probe as a verification step, `channels` and `sample_rate` (`expected`, `measured`), and
the `audio` block reports `channel` and `sample_rate`.
For a stereo recording with only the right microphone usable, run
`audio.py in.wav --channel 1 --stereo -o recovered.wav`. FFmpeg's equal-power mono-to-stereo
upmix sends the same signal to L and R at 1/√2 of the selected channel's amplitude (about
−3.01 dB per side). Run `loudness.py` after this for final levels.

`--track FILE` (repeatable, #420) writes several audio streams into one file, one per source: the
input's own sound (`--audio-stream N`) first, then the first audio stream of each FILE, after the
input's picture (stream-copied; an audio input writes no picture). Each track is written as it is
(no filter runs): its own channel layout, sample rate and length (nothing is padded or trimmed), as
PCM 24-bit in `.mov` and `.mkv` and AAC (`--bitrate`, default 192k) in `.mp4`. `--track-name NAME`
(alias `--track-title`, as caption.py's) and `--track-lang CODE` (alias `--track-language`) are repeated in the same
order, the input's own sound first; an empty value leaves that track as its source has it. Either
label may also be given with no `--track` at all (#807): it then names the input's own sound alone,
written by the same path, and the refusals beside the labels alone name the label flags, not `--track`.
A language is an ISO 639-2 code of three lowercase letters. `.mov` keeps only the languages QuickTime
has a code for (`eng`, `jpn`, `fra`, `ger`, `chi` ...; `deu` and `zho` read back as none), `.mp4` and `.mkv` keep
any; a name is the title tag in `.mkv` and the handler name in `.mov` and `.mp4`. The result's `tracks`
lists each stream of the written file: `index`, `file` (its source), `title`, `language`,
`channels` and `duration` (the decoder's count, seconds), read back from the output; a
`track_tags` step compares the names and languages asked with the file (`verified` is false when
one was not kept) and the `streams` step counts the audio streams. A track longer than the picture
is kept whole and warned (`track_longer_than_picture`). Refused, with `error.reason`: an output that is
not `.mov`, `.mkv` or `.mp4` (`track_container`; a WAV holds one stream, and FFmpeg's MXF muxer
stores no names or languages and cuts every track to the shortest), a flag that changes the sound
(`track_rebuilds_sound`: run audio.py on each stem first, then add the results), more titles or
languages than tracks (`track_labels`), and a language that is not three letters (`track_language`).
A BWF or multitrack WAV with a start timecode is not written.

### loudness.py — EBU R128 normalisation
```
loudness.py INPUT [-I -14] [--tp -1] [--lra 11] [--measure-only] [-o OUT]
loudness.py INPUT --versions=streaming,ebu-r128,broadcast-jp[,-16/-1.5] [--lra 11]
loudness.py INPUT --measure-only [--bands octave|third_octave [--per-channel]] [--stereo-width] [--start T] [--end T]   # #805
```
`--versions` writes one file per target from the one master, each a full
two-pass normalisation measured after: `streaming` (-14 LUFS / -1 dBTP),
`ebu-r128` (-23 / -1), `broadcast-jp` (-24 LKFS / -1, ARIB TR-B32), or any
`LUFS/TP` pair (write `--versions=...` when the list starts with a `-`). Files are `<name>_loudnorm_<target>.<ext>` (`-o` is refused);
the result's `versions` lists each target, file and measurement, its
verification steps carry a `version` key, and `verified` holds only when every
version met its own target. An empty list (`--versions=`) is refused, and so is a `--plan` path
that is one of the version files.

The channel layout is kept: stereo stays stereo. Only the first audio track is normalised and
written; a source with more gets an `audio_tracks_dropped` warning naming their layouts.

For Japanese broadcast audio, take the output path from the `broadcast-jp` entry in
`versions` and run `check.py FILE --platform broadcast --lufs -24 --tp -1 --json`.
The explicit target matters: the broadcast platform defaults to EBU −23 LUFS.
Read the loudness and true-peak rows separately. The tool accepts −24 LKFS ±1 LU
and a −1 dBTP ceiling with +0.1 dB measurement tolerance. A clip shorter than one
400 ms gating block may have a measurable peak and no integrated measurement.
An audio-only master can meet both audio requirements while failing video requirements.
`--lra N` is the loudness-range target in LU (default 11): lower it to squeeze a
wide-dynamic mix into a phone speaker, raise it to leave a film mix alone.
`--json` reports the measured range on both sides — `measured.input_lra` for the
input, `result.input_lra` for the written file, with `targets` echoing the
requested lufs / tp / lra.

Two-pass `loudnorm`: measure, then apply with measured values (linear mode when
the true-peak ceiling allows). An audio output of a source whose sound starts after its picture
holds that lead as silence, so the sound keeps its place (as in `audio.py` and `cut.py --accurate`). A video output
stream-copies the picture and carries subtitle/data tracks where supported (`dropped_non_av_streams` reports a track the container refused).
Audio-only outputs such as `.mka` keep the sound. Audio becomes AAC in
video containers or the codec matching the extension (.wav, .aif/.aiff, .caf → PCM, .flac/.mka → FLAC, .mp3).
The written file is measured again: a lossy encoder can push peaks past the
ceiling loudnorm held (ffmpeg's AAC at 192k turned one transient from -2.4 to
+3.7 dBFS). When it does, the tool re-encodes -- first at 256k then 320k if you
did not pass `--audio-bitrate` (an `.m4a`/`.aac` output starts at its 256k, so only 320k is
left), then with the loudnorm ceiling lowered by the overshoot -- until the file itself meets
`--tp`. A pinned `--audio-bitrate` reaches an audio output's codec as well as a video
container's AAC;
`.wav`/`.flac`/`.aif`/`.aiff`/`.caf`/`.mka` refuse it. `result` reports
`tp_ceiling_used`, `audio_bitrate_used`, `encodes`, and a `note` when the
integrated loudness ended more than 1 LU from the target because of it.

**`--measure-only --bands GRID --stereo-width` (#805)** add the average level per fixed band and the
stereo width to the measurement, beside the unchanged `measured`. `bands` is `{grid, weighting, unit,
window, gate, levels, per_channel, method, decode_passes, notes}`: `levels` is `[{centre_hz, low_hz,
high_hz, level_db}]` for the `octave` (31.5 Hz..16 kHz) or `third_octave` (ISO 266, 25 Hz..20 kHz)
grid. The centres are the nominal ones; the edges are the exact base-2 ones around 1 kHz, as
used. `level_db` is unweighted dBFS, the RMS of the band (a full-scale sine is -3.01), the mean power
of the blocks the gate keeps through an 8th-order Butterworth band-pass (-3 dB at the edges, 0 dB at
the centre) computed in the tool; a steady tone at -20 dBFS reads -23 in its band and 30 dB or more
less two bands away. The gate is on the whole sound's block power: absolute -70 dBFS, then 20 dB
under the mean of what passed (`gate`: `threshold_dbfs`, `blocks_used`, `blocks_total`, `block_seconds`
of 0.05 s, longer for a window over 5 minutes), so silence does not pull the average down, and a part
more than 20 dB under the rest is left out too. A level that no block could give is `null` and `notes`
says `not measured: ...` (silent, or shorter than one block); a band whose upper edge is not below
Nyquist is left out and named in `notes`. `--start`/`--end` (seconds or mm:ss from the sound's first
sample) pick the window; `window` is what was measured, to a whole block. `--per-channel` adds
`per_channel: [{channel, levels}]`. `--stereo-width` adds `stereo_width: {correlation,
side_to_mid_db, gate_threshold_dbfs, window, method, decode_passes}` over the same gated blocks:
the L/R correlation (zero lag, the mean not removed) and 10 log10 of side energy over mid energy;
a ratio beyond 120 dB either way is held at 120 with a `note`; anything but two channels is `null`
with a `note`. The bands and the width come from one decode (`decode_passes: 1`); the `measured`
loudnorm pass is a second, so a run with both reads the file twice. The other flags are refused
without `--measure-only` and a window without `--bands` or `--stereo-width`.

### export.py — delivery presets
```
export.py INPUT --preset youtube|youtube4k|reels|tiktok|shorts|linkedin|facebook|x|youtube-hdr|youtube-av1|prores|dnxhr-lb|dnxhr-sq|dnxhr-hq|dnxhr-hqx|dnxhr-444|prores4444|prores4444xq|qtrle|vp9-alpha|hap-alpha|png-sequence|key-fill|h265|gif|copy
                [--fit pad|crop] [--no-scale] [--allow-long] [--crf N | --max-mb MB] [--normalize | --no-normalize] [-o OUT]
                [--gif-fps N] [--gif-dither bayer|sierra2_4a|floyd_steinberg|none] [--gif-colors N]
export.py INPUT --preset copy --repair [-o OUT]
export.py --list                                        # the presets, one per line; under --json the same lines in `notes`
```
A still picture is refused (`kind: input`) by every preset: a delivery has a length, and
`insert.py` makes a clip of it.
Presets with a fixed width and height report `picture` after a real scaled export. It
describes the foreground rectangle and crop using the same fields as `fit.py`. It is
absent with `--no-scale` or under `--dry-run`. Inspect the written frame to judge framing.
Editing masters (`prores`, `dnxhr-lb/sq/hq/hqx/444`, and the alpha presets) keep the source's size,
rate and colour tags and read the written codec and profile back (`codec` verification step).
The alpha presets `prores4444`, `prores4444xq` (16-bit alpha), `qtrle`, `vp9-alpha` (WebM, Opus)
`hap-alpha` (an ffmpeg built with snappy; width and height multiples of 4) and `png-sequence` refuse a source
without alpha, take `--alpha-mode straight|premultiplied` (default straight, reported as
`alpha_mode`), and compare the mean alpha of each written frame with the source's, frame by frame
on 64x36 copies, each within 2 of 255 (a region smaller than the copy's pixels can lose its alpha
unseen; `alpha` step; a different frame count falls back to the mean and the most transparent frame,
`comparison.paired: false`). `png-sequence` (#841) writes every frame as `<stem>_000001.png` ... into a new folder
(`-o` names the folder, which must not exist or be empty; default `<stem>_png-sequence`), RGBA, or `rgba64be` for a
source deeper than 8 bits, with `manifest.json` beside the frames (`frames`, `rate`, `start_timecode`, `pix_fmt`, `width`,
`height`, `files: [{name, sha256}]`); no sound. ffmpeg writes into a hidden sibling folder the run made and the folder is
moved into place after the check (the `frames` step: the count against the source's, beside `alpha`); the result has
`outputs: [folder]`, `sequence` and `manifest`, and top-level `output` is null. A VP9 source is decoded with libvpx-vp9 (the
native decoder drops the alpha); a dry run decides from the pixel format and a VP9 stream's
`alpha_mode` tag without decoding. Under `--hw` these presets stay on the CPU (VideoToolbox's ProRes
is 422 HQ, with no alpha), and a note says so. EXR image sequences are not written by `export.py`.
`--preset key-fill` writes a switcher's key/fill pair from an alpha source in one run: the fill
(`-o`, the colour; `--alpha-mode premultiplied` premultiplies it) and the key (`<out stem>_key.mov`,
the alpha as a luma matte: alpha 255 is video white, 0 black), both ProRes 422 HQ with the source's
start timecode. It checks both have the same size, frame count, rate and video length (`key_fill_pair`)
and the key's level against the source's alpha over every frame (`key_level`), and reports both
SHA-256 hashes (`fill_sha256`, `key.sha256`). Both paths are guarded like `-o` (not the input, not
an existing file without `--overwrite`, written through a temp file); the source's subtitle/data
streams are not written (`non_av_streams.dropped`, `reason: key_fill`); `--max-mb` is refused.
`--repair` (`--preset copy` only) remuxes a damaged file: timestamps are regenerated
(`-fflags +genpts`), packets flagged corrupt are dropped (`+discardcorrupt`), demuxing goes on past
errors (`-err_detect ignore_err`) and negative timestamps are shifted to zero. The input is read,
never written. Both files are decoded once at `-v warning` and the lines counted:
`repair: {before, after}`, each `{timestamp_warnings, decode_errors}`, and a `repair` verification
step that fails when the output has more timestamp warnings than the input (decode errors are log
lines whose count changes with the container, so they are reported, not compared). A remux cannot
rebuild a damaged frame, so decode errors that remain are a `repair_incomplete` warning and a `notes` line (a
re-encoding preset decodes past them).
`--max-mb MB` fits the file under MB MiB: the preset's x264 line gets the video bitrate the
running time leaves after the preset's audio bitrate (97% of the budget; the rest is container
overhead) in place of its CRF, and the encode runs in two passes. The written size is measured: a
`file_size` verification step. If the encoder overshoots, the export exits nonzero and
retains the file with a `size_over_limit` warning. Refused for a preset that does not encode
with x264 (and under `--hw`), with `--crf`,
for a source with no duration, and when the budget leaves under 100 kb/s for the picture.
The GIF preset takes `--gif-fps N` (default 12), `--gif-dither bayer|sierra2_4a|floyd_steinberg|none`
(default `bayer`, for flat screen content; the other two suit photographs and gradients, where bayer
leaves a crosshatch) and `--gif-colors N` (2..256, default 256; one entry is the transparent one).
Each is refused without `--preset gif`. `--gif-fps` ends at 50: a GIF times its frames in 1/100 s,
and a browser shows one shorter than 2/100 for 10/100, so 60 fps plays almost three times too slowly.
Scales into the preset frame (pad by default), tags BT.709 (a BT.601-matrix or RGB source is converted to it, as by every re-encode), sets `+faststart`,
trims to the table's platform maximums (Reels 90 s, X 140 s; the table's as of its date, and
platforms change them) unless `--allow-long`, and says
so: `trimmed: {from, to}` and a `notes` line. For every platform preset (youtube, youtube4k, youtube-hdr, youtube-av1, reels, tiktok,
shorts, linkedin, facebook, x) the written file is measured, and
a usable measurement outside the platform's LUFS / true-peak spec runs
`loudness.py` on it by default (audio re-encoded, video copied;
`loudness.normalized: true`), so a platform export is one command instead of
export, loudness, export again. That pass can still leave the file outside the
spec (`loudness_outside_spec` beside `normalized: true`), and silent sound is
not corrected (`silent: true`); `loudness.ok` and `verified` say what was
achieved. With `--no-normalize` the
level is measured and only reported, the result's `loudness` (and a `notes`
line) naming the `loudness.py` call that fixes it. A
measurement that cannot be read is `loudness.measured: false` (values null) with
a failing `{step: loudness, ok: false, reason: not_measured}` and a
`loudness_not_measured` warning, so the export is `verified: false` rather than
unchecked. When a platform export returns `loudness`, `normalized: false` means the
export did not apply a correction pass. The human-readable measurement also states
whether export applied correction. For a vertical crop, run the Reels,
TikTok or Shorts preset to reach that platform's explicit frame size.

Subtitle and data streams (a soft-subtitle track muxed upstream, a camera's timecode) are kept
when the container can hold them: copied as they are, or a text track converted to the
container's own (mov_text in .mp4/.mov, SubRip in .mkv). A platform trim cuts the track at the
same point as the picture. A data stream the container refuses is dropped on its own retry, so
the subtitles are not lost with it (`non_av_streams_dropped` fallback). `non_av_streams: {kept,
dropped}` lists each source stream with its codec, its `output_codec` or the `reason` it was
dropped (`write_failed`, `gif`, `not_in_output`), read back from the written file; `dropped_non_av_streams`
is true when any was dropped, with a `notes` line. A GIF holds none. When the source has such a
stream, the picture and the sound are mapped explicitly: the first video stream that is not a
cover picture and the first audio stream, the ones `probe` describes.

Each social destination is its own preset: `tiktok`
(1080x1920, max 600 s), `shorts` (1080x1920, max 180 s), `reels` (1080x1920, max 90 s),
`linkedin` (1080x1080), `facebook` (1920x1080), each with its platform's loudness spec from the
same table `check.py` reads, so `--normalize` and the check agree. `youtube-hdr` writes HEVC
Main10 keeping the source's own HDR10/HLG tags and refuses an SDR source (`kind: input`, hinting
at `--preset youtube`) rather than labelling SDR as HDR; `youtube-av1` encodes AV1 with
SVT-AV1 (libaom fallback) and refuses with `kind: missing_tool` on an ffmpeg built with
neither.

### proxy.py — low-bitrate proxy for analysis/preview
```
proxy.py INPUT [--width W | --scale F] [--quality N] [--fps N] [--no-audio] [-o OUT]
```
Not a delivery preset: resizes to `--width` (default 640) or by `--scale`
factor, never wider than the source and never under 2 px (a `notes` line says
when either caps the width asked), re-encodes at a proxy-grade `--quality` (default 30) with the fastest
x264/x265 preset, keeps the source's own dynamic range (HDR stays HDR;
run `color.py --to-sdr` first if SDR is wanted) and keeps a subtitle/data
track when the container can hold it (`dropped_non_av_streams`). Only executes the spec
given — does not decide which asset to proxy or what for.
