# ffmpeg-skill execution contract

`ffmpeg-skill contract --json` (or `python3 scripts/_contract.py --json`) prints a
machine-readable description of this skill: which tools exist, what each one needs,
takes and writes, how its result is verified, and what an agent may assume about
dry-run, input preservation and repeatability. It is the interface a planning agent
consumes instead of reading `SKILL.md`, which stays written for a coding agent that
follows the workflow by hand.

The whole document is about 950 KB, almost all of it the `tools` entries: 41 tools and one alias (`crop`, see "Aliases"). `--tool NAME`
(repeatable; `cut` or `cut.py`) keeps only the named tools under `tools`, in the order given,
and every other key as it is: about 55 to 85 KB for one tool. An unknown name is refused (exit
2) with the list of tools, and `doctor` does not take the flag.

The contract is derived from the code that runs, not maintained beside it:

- the tool list is every script in `scripts/` that does not start with `_`;
- every `input_schema` is generated from the script's own `argparse` parser at the
  moment the contract is printed, so a new flag appears in the contract with no other edit;
- the facts a parser cannot express (role, required ffmpeg components, verification
  policy, visual-check policy) live in one table in `scripts/_contract.py` and are
  checked against the scripts, the MCP server and the installer by `tests/test_contract.py`.

## Versions

| Field | Meaning | Changes when |
|---|---|---|
| `contract_version` | shape of this document (`2.0`) | a key is renamed, removed or changes meaning |
| `skill.version` | the npm / package.json version (`4.40.44`) | any release |

A release that adds a tool or a flag keeps `contract_version`; a breaking change to the
ToolSpec shape bumps it. Consumers pin on `contract_version` and read `skill.version`
for provenance. Consumers should also pin `ffmpeg-skill` itself by npm version or git
tag, not by tracking `main` — see README, "Development", "Releasing".

The prose tool count in this file, README, `SKILL.md` and `package.json`'s description is
not generated (it reads naturally in a sentence), so `tests/test_contract.py`'s
`test_docs_tool_count_matches_the_real_tool_list` checks all five against the real count
from `scripts/` on every CI run instead — a stale count fails a test rather than drifting
silently. (`SKILL.md` was added to that check after its "the 28 scripts" sat stale through
twelve tool additions while the other three files were correct.)

## Stability guarantee (4.x)

1.0.0 was published on 2026-09-11 (by accident: see CHANGELOG.md's 1.0.0 entry; the number
is kept rather than burned). From 1.0.3 on, the number is treated as the promise it implies;
2.0.0 (2026-09-22) is the first deliberate break, listed under "What 2.0 changed" below,
3.0.0 the second ("What 3.0 changed") and 4.0.0 the third ("What 4.0 changed").

4.x splits the promise by tool. Each tool's `stability` in `contract --json` says which half it is
under:

- **`stable`**: the 12 core tools (`render`, `look`, `caption`, `export`, `check`, `fit`, `cut`,
  `audio`, `loudness`, `graphics`, `silence`, `probe`; the MCP server's default `tools/list`). The
  table below holds for them for the whole of 4.x, as it held for every tool in 3.x.
- **`beta`**: the other 29 (and the `crop` alias). The same table holds, except that an argument or an output key may be
  removed, renamed or made required in a minor release after it has been listed in `deprecated`
  for one minor release (not the three steps below). Tool names and script names are not
  removed in 4.x.

A beta tool becomes stable in a minor release, with a CHANGELOG line; a stable tool does not
become beta before 5.0.

| Surface | Promise |
|---|---|
| Tool ids (`ffmpeg-skill/<name>`) and script names | never removed or renamed |
| CLI arguments (`argparse` dests, flags, positionals) | never removed, renamed, or made newly required; new optional arguments may be added |
| `--json` output keys, and the keys of `contract --json` / `doctor --json` | never removed or given a different type; new keys may be added |
| Exit codes (0 success, 1 failure incl. ffmpeg failures, 2 unknown/undecidable in `doctor`, 124 timeout, 127 missing tool, 128+signal interrupted) | unchanged |
| `contract_version` (`2.0`) | unchanged; a ToolSpec shape change is a major |
| MCP `tools/list` names and `inputSchema` property names | derived from the above, so covered by the same promise |
| Behaviour of a tool for the same input and arguments | may change only to fix a defect or to track an FFmpeg change, and every such change gets a CHANGELOG line |

One behaviour change in 4.x is the owner's decision rather than a defect fix (2026-11-27, #681):
`join.py` (a `beta` tool) joins end to end when no `--transition` is given, the clips' summed
length; up to 4.17.0 its default was a 0.5 s `fade`. `--transition fade` writes what the old default
wrote, and `--duration` without a transition is refused (`kind: input`) instead of ignored.
`render.py` projects keep their 0.5 s fade default and render as before.

Not covered: the exact wording of `--help` text, descriptions, stderr messages, and the
`details`/`notes` free-text fields of JSON output; the internals under `scripts/_*.py`;
the evals harness; the development skills under `.claude/`.

The promise is enforced, not remembered: `tests/test_contract.py`'s
`test_mcp_tool_surface_matches_the_frozen_1x_snapshot` pins every tool's argument names and
which are required against `tests/fixtures/mcp_tools.json`. A removal, rename or newly
required argument fails CI; an addition fails until the snapshot is regenerated
(`UPDATE_MCP_SNAPSHOT=1 python3 tests/test_contract.py`), so the diff of the fixture shows a
reviewer exactly what grew.

## Deprecation policy

Something that has to go (an argument superseded by a better one, an output key that turned
out to be misleading) is retired in three steps, never in one:

1. **Deprecate** in a minor release: the old form keeps working unchanged, a one-line warning
   naming the replacement is printed to stderr when it is used, the CHANGELOG entry says
   "deprecated", and `--help` marks it `(deprecated: use ...)`.
2. **Keep** it for at least two further minor releases or 90 days, whichever is longer.
3. **Remove** it only in the next major, listed in that release's CHANGELOG under
   "Removed", together with the version that first deprecated it.

A defect fix that changes behaviour is not a deprecation: it ships in a patch with a
CHANGELOG line, and if the old behaviour was something a caller could reasonably have relied
on, the line says so.

`contract --json` carries a top-level `deprecated` list, next to `contract_version`: one entry per
thing the next major removes (or, for a beta tool's argument, the next minor), `{"what", "since", "replacement", "removed_in", "where"}` with `where`
naming the surface (`cli`, `json`, `mcp`, `behaviour`). It was empty in 2.0.0, and it is empty again
in 3.0.0: its two 2.x entries, **running on Python 3.9** (`since: 2.10.9`) and **running on
FFmpeg 5.x** (`since: 2.14.0`), were settled by 3.0.0 and moved to `removed`
(`removed_in: 3.0.0`). The 2.x warning lines are gone with them. From 4.20.2 to 4.22.0 it listed `overlay.py --emoji-assets`,
`--emoji-scale` and `--emoji-max` (the beta rule): overlay draws text with drawtext and never read them, so
each parsed, did nothing and said so with the warning `deprecated_option` (#749); 4.22.3 removes them, and
overlay.py now refuses them as unknown options. Since 4.38.0 it lists **running on Python 3.10**
(`removed_in: 5.0.0`, #838): a 3.10 interpreter keeps working through 4.x, and `doctor` and the `npx`
installer print one warning line naming Python 3.11+. 3.0.0 requires Python 3.10+ and
FFmpeg 6.1+: every tool refuses an `ffmpeg`/`ffprobe` whose version it can read as older than 6.1
(`kind: missing_tool`, `error.reason: ffmpeg_unsupported`; a git or vendor build whose version is
unreadable is not refused), `doctor` names an unsupported Python or FFmpeg in `unsupported` and
reports `ok: false`, and the `npx` installer skips a Python older than 3.10 and prints the same
"not supported" line for an older FFmpeg.
`tests/test_contract.py` refuses a package.json major bump that still lists an entry that major should remove, or that
comes before step 2's window has passed -- unless the waiver is written here, as 2.0.0's and 3.0.0's are.

**2.0.0 waived the 90-day half of step 2.** Its deprecations date from 1.10.0 (2026-09-13), so
the policy's earliest 2.0.0 was 2026-12-12; on 2026-09-22 the maintainer decided not to wait.
The other half held with room to spare: sixteen minor releases (1.11-1.26) carried every one
of them, each already had a 1.x opt-in to the 2.0 behaviour (`--quality`,
`FFMPEG_SKILL_MCP_LEAN=1`, `hdr_signal`, `FFMPEG_SKILL_NO_OVERWRITE=1`), and the one change a
caller could not have prepared for mechanically -- promoting `result_v2` -- was withdrawn
rather than shipped early (below).

**3.0.0 waived the 90-day half of step 2.**

Its deprecations date from 2.10.9 (2026-10-22, Python 3.9) and 2.14.0 (2026-10-24, FFmpeg 5.x), so
the policy's earliest 3.0.0 was 2027-01-22; the maintainer decided not to wait. The other half held:
ten minor releases (2.15-2.24) carried both deprecations, and each had a way to prepare -- run
Python 3.10+ and FFmpeg 6.1+. The `cut.py` defaults that changed in 3.0 were not deprecations but
decisions recorded in 2.x (`docs/design-decisions.md`), and each already had an opt-in flag in 2.x
(`--edit-list`, `--keep-hevc`, `--vfr-guard sampled`).

## What 2.0 changed

`contract --json`'s `removed` list is the machine-readable form of this table, one entry per
change with the version that deprecated it.

| What changed in 2.0.0 | Deprecated in | 2.0 behaviour | Migrating from 1.x |
|---|---|---|---|
| `--crf` as an alias of `--quality` on every re-encoding tool that takes `--quality` (`export.py` keeps `--crf`: its preset chooses the encoder) | 1.10.0 | removed; `--quality N` defaults to what `--crf` did (18, `proxy.py` 30) | Pass `--quality` where you passed `--crf`; `--crf` is now an unknown argument |
| `json` and `progress` in the MCP `inputSchema` | 1.10.0 | left out of every schema (as `FFMPEG_SKILL_MCP_LEAN=1` did); the transport sets them itself | Nothing: a client that still sends them is not refused |
| `hdr` in `probe` meaning "BT.2020 primaries *or* a PQ/HLG transfer" | 1.10.0 | `hdr` is true only for PQ / HLG / Dolby Vision, equal to `hdr_signal` (kept); `bt2020_or_hdr` carries the 1.x meaning, and every editing tool still routes on it | Key on `bt2020_or_hdr` where you meant the old `hdr` (e.g. "needs the 10-bit path"); `hdr_format` still names `BT.2020 SDR` |
| Overwriting an existing output with only a warning | 1.10.0 | refused (`kind: input`, before anything runs, dry runs included) unless `--overwrite` | Pass `--overwrite` where a replacement is intended; `FFMPEG_SKILL_NO_OVERWRITE` no longer does anything |
| The `result_v2` preview key and `FFMPEG_SKILL_RESULT_V2` | 1.10.0 (the v1 keys it was to replace) | removed; the top-level keys are the 2.0 shape, unchanged | Read the top-level keys; `--json-brief` for a short document |

The v1 success keys were deprecated in 1.10.0 in favour of `result_v2`. 2.0 withdrew that
deprecation instead: `result_v2` decided whether a key landed in `metrics` or in `details` by its
value (a number went to `metrics`, the same key holding `null` went to `details`), so a caller
could not know where to look without knowing the value first, and every consumer of every tool's
JSON would have been rewritten for that. The flat keys, typed per tool in `output_schema`, stay.

## What 3.0 changed

`contract --json`'s `removed` list carries the two floor changes (`removed_in: 3.0.0`); the
`cut.py` rows were decided in 2.x and recorded in `docs/design-decisions.md` ("Decided for 3.0").

| What changed in 3.0.0 | Deprecated in | 3.0 behaviour | Migrating from 2.x |
|---|---|---|---|
| Running on FFmpeg 5.x (`requirements.ffmpeg` `>=5.0`) | 2.14.0 | `requirements.ffmpeg`/`ffprobe` are `>=6.1`. Every tool refuses an `ffmpeg`/`ffprobe` whose version it can read as older than 6.1 (`kind: missing_tool`, exit 127, `error.reason: ffmpeg_unsupported`, `details: {version, required}`); a git/vendor build whose version is unreadable is not refused. `doctor` lists it in `unsupported` with `ok: false`; the `npx` installer prints the same "not supported" line. CI dropped its 5.1.1 job | Install FFmpeg 6.1 or later (Ubuntu 24.04's apt package is 6.1) |
| Running on Python 3.9 (`requirements.python` `>=3.9`) | 2.10.9 | `requirements.python` is `>=3.10 (standard library only)`. The `npx` installer skips an older interpreter (and warns when none is found); `doctor` lists it in `unsupported` with `ok: false`. CI's floor is 3.10 | Run the scripts with Python 3.10 or later |
| `cut.py` defaults: `-avoid_negative_ts make_zero` on a single `.mp4`/`.mov` stream copy; x264 for an SDR HEVC source's re-encode; `--vfr-guard average` | decided in 2.x (`docs/design-decisions.md`) | the edit list is kept by default (`edit_list: true`, the picture starts at `--start`); an SDR HEVC source's re-encode stays HEVC; `--vfr-guard` defaults to `sampled`. `--edit-list` and `--keep-hevc` are still accepted | `--no-edit-list`, `--no-keep-hevc` and `--vfr-guard average` restore the 2.x behaviour |
| `cut.py`'s `precision` and `keyframe_snapped` | decided in 2.x (`docs/design-decisions.md`) | `precision` is the least exact segment's, equal to `least_exact_precision` (which stays); `keyframe_snapped` equals `start_snapped`: a copied start really moved (boolean, or `null` under `--dry-run`). `contract_version` is `2.0` | Read `start_snapped`/`keyframe_snapped` for "did the start move"; a 2.x "stream copy end to end" test is `reencoded: false` |

## What 4.0 changed

Each row was a 3.x behaviour a caller could have relied on, so it waited for a major (#632). None
removes a tool, a flag or an output key.

| What changed in 4.0.0 | 3.x behaviour | 4.0 behaviour | Migrating from 3.x |
|---|---|---|---|
| The promise is split by tool (`stability`) | every tool under the same promise | the 12 core ones `stable`, the other 29 `beta` (see "Stability guarantee (4.x)") | Read `stability` in `contract --json`; pin a version if you depend on a beta tool's arguments |
| `export.py`, a single-file video delivery (not GIF) that misses a required property: a missing picture or sound stream, the wrong video codec (for an editing master also its profile and pixel format), preset size or fixed frame rate, or a duration or `--max-mb` limit (#620) | exit 0 with `verified: false` | exit 1, `kind: verification`, the failed steps listed and the file kept. A failed loudness step still only sets `verified: false` | Read the exit status (or `status`) for a delivery that misses a required property, and keep reading `verified`: a loudness miss is still exit 0 with `verified: false` |
| `fit.py --duration` whose implicit speed factor is above 1.15 or below 1/1.15 (#582) | retimed, with `large_speed_change` among the warnings | refused before ffmpeg runs, `error.reason: fit_method_required` (`details: {factor, threshold, source_duration, target_duration}`), dry runs with a known length included | Pass `--method speed` to retime or `--method trim` to trim; `--smooth blend` or `--smooth interpolate` also chooses a retime |
| Delivery templates (`render.py --template`) (#575) | platform checks only | the template's `check` also runs `check.py --content` (black frames, freezes, flashes, silence, dropouts); a failed row fails the render and keeps the file | Fill the template with `--write-project` and set `"check": {"platform": "...", "content": false}` |
| `export.py` with a platform preset (`reels`, `youtube`, `x`, ...) on a source that misses the platform's loudness (#579) | delivered as it was, with `loudness.ok: false` and a warning; `--normalize` corrected it | corrected by default (`loudness.normalized: true`) | Pass `--no-normalize` to keep the sound as it is and only report |
| `join.py --copy` of AAC clips whose sound a copy join would put more than 50 ms behind or ahead of the picture at some clip (#610) | joined, `verified: true`, the sound 32 ms later at every join on the clips measured (10.7 ms earlier per join when each clip's sound is shorter than its picture) | refused before anything is written, `error.reason: join_copy_mismatch` with `details.aac_drift_ms` and each clip's priming and predicted delay | Drop `--copy` (each clip's sound is decoded and trimmed to its picture), or join fewer clips per copy |
| `caption.py --transcribe` and `silence.py --transcribe` under `--engine auto`, with no language named, none detectable, and only an English-only Parakeet model able to run (no Whisper engine, or every one failed) | transcribed as English, `verified: true`, with a top-level `notes` line and the warning `asr_language_assumed` saying the transcript is wrong if the speech is not English | refused before anything is transcribed or written, `kind: input`, `error.reason: english_only` (`engine_failed` when a Whisper engine ran and failed), `engines[].detail` naming the flag. `asr_language_assumed` and `silence.py`'s `notes` are gone | Name the language (`--language en`, `--filler-lang en`), install a Whisper engine, or give Parakeet a multilingual (v3) model |
| An input that is empty, a directory, not media, or unreadable by this user; an output extension the build has no muxer for (#558) | ffprobe's raw lines (`kind: input`, no reason), "input not found" for a permission error, and `kind: ffmpeg` after a completed dry run for `out.xyz` | `kind: input` with `error.reason` `input_empty`, `input_is_directory`, `input_not_media`, `input_permission_denied` or `output_extension_unknown`, dry runs included | Match on `error.reason`, not on the message |

## Skill

```json
{
  "contract_version": "2.0",
  "deprecated": [],
  "removed": [{"what": "...", "since": "1.10.0", "replacement": "...", "removed_in": "2.0.0", "where": "cli | json | mcp | behaviour"},
              {"what": "running on FFmpeg 5.x (the requirements.ffmpeg floor)", "since": "2.14.0", "replacement": "FFmpeg 6.1 or later; ...", "removed_in": "3.0.0", "where": "behaviour"}],
  "skill": {"id": "ffmpeg-skill", "version": "4.40.44", "execution_mode": "local", "kind": "execution",
            "entrypoints": {"cli": "...", "mcp": "...", "contract": "...", "doctor": "..."},
            "not_provided": ["AI reasoning", "decisions", "production plans", "project IR", "approvals", "network access", "transcription engine"]},
  "requirements": {"python": ">=3.10 (standard library only)", "ffmpeg": ">=6.1", "ffprobe": ">=6.1"},
  "execution": {"shell": false, "arbitrary_executables": false, "network": false,
                "model_downloads": {"when": "...", "in_process": {"faster-whisper": "..."},
                                    "child_process": {"parakeet-mlx": "...", "openai-whisper": "..."},
                                    "none": ["whisper.cpp", "parakeet.cpp"], "offline": "..."},
                "input_mutation": false}
}
```

ffmpeg-skill is an execution skill. It measures, transforms and verifies media with
local FFmpeg. It does not reason, plan, decide, or hold a project model; those belong
to the agent that calls it.

## ToolSpec

One entry per tool under `tools`, sorted by id. Tool ids are stable:
`ffmpeg-skill/<script name>` (`ffmpeg-skill/cut`, `ffmpeg-skill/loudness`, …).

| Field | Meaning |
|---|---|
| `id`, `name`, `version`, `executable` | `ffmpeg-skill/cut`, `cut`, skill version, `scripts/cut.py` |
| `examples[]` | `{prompts[], command}` (1.21.0): SKILL.md's own "User says" / "Do" table rows for this tool (for a tool that table does not name, `references/requests.md`'s, #687), machine-readable — `prompts` is the row's phrasing(s), `command` the row's `Do` text with the markdown backticks stripped. Every tool has at least one; parsed from SKILL.md at read time, so it never drifts from the table a person reads |
| `role` | `analysis`, `analysis_and_execution`, `execution` or `verification` (see below) |
| `capabilities.required` | ffmpeg components the tool always needs |
| `capabilities.optional[]` | `{capability, when}`: needed only for that flag or input |
| `inputs`, `outputs` | asset kinds consumed and artifact kinds produced, in words |
| `input_schema` | generated from argparse: `properties` keyed by dest with `type`, `cli`, `enum`, `default`, `description`; `required`; `positional` (order); `mutually_exclusive` |
| `output_schema` | what `--json` prints on stdout |
| `supports_dry_run`, `dry_run` | whether `--dry-run` plans without running ffmpeg or writing files |
| `supports_json` | whether `--json` exists |
| `supports_json_brief` | whether `--json-brief` exists (1.11.0): the same success document with `probe` replaced by a compact `summary` (`duration_s`, `width`, `height`, `fps`, `vcodec`, `acodec`, `channels`, and `lufs` when the tool measured one), `commands` replaced by the number of commands run, and the per-step `verification` list dropped (its verdict stays in `verified`; since #682 a step that did not pass stays in it). Tool-specific keys are unchanged, `--json`'s own output is unchanged, and a failure prints the same failure document either way |
| `mutates_input` | always `false`: no tool overwrites its input |
| `stability` | `stable` (the 12 core tools) or `beta` (the other 29); since 4.0.0, see "Stability guarantee (4.x)" |
| `produces_artifact` | writes a file (media, PNG, HTML, EDL) |
| `verification` | `{required, tools}`: which tools to run on the output afterwards |
| `requires_visual_verification` | the picture changed; run `ffmpeg-skill/look` and inspect the PNG |
| `unverified_properties` | 2.18: the output properties this tool does not measure, the same list its results carry as `unverified` (empty when the tool names none) |
| `reencodes_video`, `reencodes_audio` | `"always"` / `"never"` / `"conditional"`, meaning *when that stream is present in the input* — not whether the tool touches the file at all. `"conditional"` tools (`cut`, `export`, `render`, `batch`, `verify`, `caption`, `color`, `join`) carry a `reencode_note` explaining what it depends on — for `caption`, `--mode burn` (default) always re-encodes both streams, `--mode mux` copies both untouched; for `color`, `--strip-dovi` and `--retag` are a stream copy of both (retag only re-encodes if the copy attempt fails or ffprobe still reads the old tags on the copy), while `--to-sdr` / `--lut` / `--correct` always re-encode both; for `join`, `--copy --transition none` copies both, every other join re-encodes both. Several visual tools (`fit`, `overlay`, `graphics`, `multicam`, `silence`) are `"always"` on audio too: this codebase never mixes `-c:v` re-encode with `-c:a copy` in one call, so a caller cannot assume the original audio codec survives just because only the picture changed |
| `audio_only` | accepts an audio-only input (WAV, MP3, M4A, FLAC, OGG, Opus, MKA) |
| `video_required` | refuses an input without a video stream ("input has no video stream") |
| | `scenes` has `audio_only: true` and `video_required: false` after 3.2.0: an audio-only file is one scene, measured by `--beats`, `--audio-peaks`, `--speech` and `--highlights` (result key `audio_only: true`); `--sheet` and `--shots` refuse it. `render` has `audio_only: true` and `video_required: false` since 2.17.4: `--template podcast` and `--template audiogram` take an audio file. `join` has them since 0.9.1: audio-only inputs are joined as audio (no `look` needed then); mixing audio and video inputs is refused |
| `deterministic_inputs`, `idempotency_hint` | see Repeatability |
| `mcp` | the MCP tool name and its positional arguments |
| `alias_of` | only on an alias (4.19, #683): the tool that does its job, e.g. `fit` on `crop` |

### Aliases

A tool folded into another keeps its script, its CLI options, its MCP name and its schema, and is
marked `alias_of` (`_contract.ALIASES`). It is left out of what is advertised: the tool count,
SKILL.md's table, README's Tools section and `tools/list`, full or default. `tools/call` runs it by
name and the 1.x snapshot still pins its arguments. `crop` is the one alias: `crop.py --x X --y Y
--width W --height H` runs the code `fit.py --rect W:H:X:Y` runs and writes the same file. Both
take the box without `--x/--y` (or `X:Y`) as a centred one.

### Roles

Every tool is in exactly one row; `tests/test_contract.py`'s
`test_contract_md_role_and_verification_tables_match_the_contract` compares both tables below with
`contract --json`. A parenthesis after a name is a note, not part of it.

| Role | Tools |
|---|---|
| `analysis` (measures, writes no media) | cropdetect, probe, scenes (`--sheet` draws a contact sheet PNG, `--edl` writes a text list) |
| `analysis_and_execution` (measures by default or with a flag, can also write) | loudness (`--measure-only`), silence (`--list`), sync (offset JSON without `-o`) |
| `execution` (writes a new artifact) | audio, background, batch, broll, caption, color, crop, cut, deinterlace, denoise, export, fit, freeze, graphics, grid, insert, join, loop, metadata, multicam, overlay, pad, proxy, redact, render, reverse, sequence, speedramp, sphere, stabilize, straighten, waveform |
| `verification` (checks or shows an artifact) | check, look, report, verify |

`batch` writes one artifact per input only when a recipe step names `{out}` (or the recipe is a
render project): a recipe in which no step does (a QC pass of `check.py`/`probe.py`) writes none,
and each `results` row carries `written: false` beside its usual `output` path, which stays a
string (#415).
A step that names no `{out}` and no `-o` of its own but whose `--json` document reports an
`output` (its default output, written beside its input) is refused (`kind: input`,
`error.reason: step_writes_without_out`) and the batch stops at that item: later rows are
`skipped: "recipe_refused"`. Under `--dry-run` nothing is written; a real run has written that one
file, and `error.details.file` names it (#510).

### Verification policy

The workflow in `SKILL.md` is "probe first, verify last". The contract states it per tool:

| Tool | After it wrote an artifact, run |
|---|---|
| audio, batch, cut, metadata, silence, sync | probe |
| export, loudness | probe, check |
| background, broll, caption, color, crop, deinterlace, denoise, fit, freeze, graphics, grid, insert, join, loop, multicam, overlay, pad, proxy, redact, reverse, sequence, speedramp, sphere, stabilize, straighten, waveform | probe, look |
| render | probe, check, look |
| check, cropdetect, look, probe, report, scenes, verify | nothing (they measure or are the verification) |

`requires_visual_verification` is `true` exactly for the tools whose row above names `look`:
the tools that make or change a picture. `join` of audio-only inputs and `render`'s audio
templates write no picture, but the flag is per tool, not per run. Audio-only tools and
audio-only inputs never need `look`; the report line is `Look: not needed`. `check`
rows carry `kind: format` (fix it) or `kind: judgement` (decide with the user), and `basis`:
`requirement` (the row can FAIL) or `guidance`. The `duration` and `file size` rows are `basis: guidance`
when their limit is the platform table's upload limit (`scripts/_platforms.py`, dated
`UPLOAD_LIMITS_AS_OF`): over it, or not measurable against it, is WARN with a `reason` naming the
table's date, never FAIL, and does not make `check` exit non-zero. Platforms change upload limits
and whoever uploads checks the current one. A limit the caller states (`--max-duration`, `--max-mb`)
is the caller's requirement: `basis: requirement`, FAIL when over or not measured (with no `--platform`
named, `duration` is WARN as every judgement row is).
The `audio` row FAILs (WARN when no loudness target applies) when the track is present but silent (peak at or below -50 dBFS, from
the loudness pass or, when loudness is skipped, one volumedetect pass). `check --content`
(opt-in; render.py `"check": {"content": true}`) adds `black`, `frozen` and `silence` rows
from one decode pass, `dropouts` (2.17) from one audio-only pass, and `flashes` and `first frame` (2.23) from one
video-only pass and a one-frame decode, and `frame timing` (#574) from the packets' times, no decode; without it the row set is unchanged.
`--compare REF` adds `similarity` (SSIM/PSNR against a reference); with it, `--expect-changed
SPAN[@X,Y,W,H]|none` adds `change_scope`, which FAILs on a change outside the declared spans and when
the two files could not be compared, and WARNs when a declared span did not change. `--expect-audio-changed
SPAN|none` is the sound's side (#442): an `audio_change_scope` row from a windowed difference of the two
decoded tracks (0.1 s windows, same length only), graded the same way, with the `audio_change_scope` document.
`--expect-removed START-END` (#442 phase 3) declares what a cut took out of the reference, which is
then compared with those spans removed; both documents gain `removed`. `--change-grid 32|64|96`
(#442) sets the tiles across (60, 30 or 20 px at 1080p; down is 9/16 of it), each with its own surveyed floor,
and is refused where a tile would be under 30 px (64 needs 1920 px across, 96 needs 2880); `change_scope`'s `tile` names the grid used. `--expect-identity SIZE:MTIME_NS`
adds `identity`, against the `output_identity` every writing tool reports (2.24). `--levels
bt709|ebu-r103` adds `legal levels` (the share of luma and chroma samples outside the legal range,
counted in every frame; FAIL when one frame passes `--levels-tolerance`, 1 %) and the `levels`
document. Thresholds: `docs/design-decisions.md` ("check.py --content", "broadcast legal levels").

### Dry run

`supports_dry_run` is measured, not declared: `tests/test_contract.py` runs every tool whose
`dry_run.ffmpeg_execution` is `none` (and `cut` and `metadata` without their measuring flags)
with `--dry-run` behind a fake `ffmpeg` that records any call, and asserts that no
call happened and no file appeared; the `analysis_only` tools in that test run with the real
ffmpeg and are checked for files only. Under `--dry-run` a tool prints the command lines
it would run, reports `dry_run: true`, and never reports an output probe. The
exceptions are stated per tool in the contract's `dry_run` field: `probe` and `check` are
read-only (ffprobe still runs; `probe` decodes with ffmpeg only with `--analyze`, to sample
picture levels); `sync`, `multicam`, `scenes`, `cropdetect`, `report`, `silence`,
`loudness` and `stabilize` still run their ffmpeg/ffprobe measurements (the analysis is the
tool's job; only the artifact is skipped, including side files such as `--edl`, `--sheet` or a
generated `.ass`), `overlay` measures the lines of a multi-line `--text` with one drawtext on a
generated frame on FFmpeg 8.0, 8.0.1 and 8.1.0 (it draws them one by one there), `metadata`
with `--auto-chapters` and `cut` with `--snap beats` decode the input for their measurement,
`render` and `batch` run each stage or step as its own dry run (a measuring stage measures an
input that exists), and `verify` does not support dry-run (its steps run, and its document says
`dry_run: false`). `tests/test_contract.py` runs the dry run of every tool that supports one
behind an ffmpeg that logs each decode and asserts that every tool that decoded is in
`DRY_RUN_ANALYSIS`. `SKILL.md`, `README.md`, `references/scripts.md` and `references/flags.md`
repeat the same list (a test checks each names every tool in it); the contract is the authority.
"No file" leaves out one file the user asked for: with `FFMPEG_SKILL_USAGE_LOG` set, a dry run
appends its line to the usage record like any run ([JSON output](#json-output)).

A dry run and a real run report the same missing filter or encoder. `render.py`, and `waveform.py`
with `--title`, `--srt` or `--text`, run their work as stages, and a stage finds a component the
build lacks only when it runs; so a real run of either first runs its own dry run (the same
command line with `--dry-run`) and, when that is refused with `filter_missing` or
`encoder_missing`, is refused with the same document (kind, message, `reason`, `details`, hint,
`stage`) before the first stage encodes. Any other outcome of that dry run is left to the real
run (#510).

`cut.py --dry-run` does not write the cut, so it does not know where a single stream copy lands:
a plan of `mode: copy` (or `smart`) names in `possible_reencode_reason` the `reencode_reason`
values a real run may still add, and a `notes` line says the same: `tolerance` when the copy is
judged by its written length (a copy that lands `--tolerance` or more from the requested cut is
re-encoded, `mode: hybrid`), `copy_failed` and `stream_lost` on every copy, `concat_fallback` on a
`--segments` copy join, `smart_fallback` for `--smart`. It is `[]` in a real run and for a plan
that already re-encodes. `batch.py --dry-run`'s `cut_stream_copy` counts those plans, and the calls
of a row a real run serves from the cache (`cached: true`, served by the dry run too) as the run that
stored it measured them; its summary line says the two apart (#540).

`--codec h264|hevc|av1|prores` and `--quality N` (1.8) are on every tool that re-encodes,
marked `common`. They are resolved in one place
(`_common.encoder_args()`): hevc keeps an HDR source Main10 with its tags and writes 8-bit
BT.709 for SDR; av1 is SVT-AV1 with libaom as the fallback; prores is 422 HQ and needs a
`.mov`/`.mkv` output; h264 refuses an HDR source (`kind: input`). `--quality` is the CRF scale, and an HDR
source's HEVC line runs at that value + 2 (`encode.crf` states it, 51 at most);
its default is the tool's own (18, `proxy.py` 30). 1.x also accepted `--crf` as an alias; 2.0
removed it (`export.py` keeps its own `--crf`). Without `--codec` the encoder is what it always was (x264 for SDR, x265
Main10 for HDR), so the flags add no behaviour to a caller that does not pass them.
Every SDR line except prores is tagged BT.709; a source whose matrix is BT.601 (`smpte170m`,
`bt470bg`, or `fcc`/`smpte240m`) is converted to it in the filter graph (`colorspace`, matrix
only; `_common.bt709_matrix_filter()`), so the label and the pixels agree. An untagged or BT.709
source adds no filter, and the tags themselves never convert (`bt709_tag_args()`). An RGB picture
(a PNG or JPEG still, a PNG sequence, a qtrle clip, an `overlay --image` logo, an emoji PNG,
`waveform --image`) is converted to BT.709 YUV explicitly (`scale=out_color_matrix=bt709`; a JPEG is
a `bt470bg` source); `grid.py` converts each cell by its own tags. An RGB source that probes HDR
or BT.2020 keeps the 10-bit line, and its YUV is made with the matrix that line tags
(`scale=out_color_matrix=bt2020`, tagged `bt2020nc`; `_common.color.hdr_rgb_matrix_filter()`, #544);
an 8-bit BT.709 line given such a source (an `export.py` fixed preset, `grid.py`) and an alpha line
do not convert it. Where a converted picture meets an
untagged one in a mixing filter, the untagged one is labelled BT.709 (`setparams`, tags only), so
FFmpeg 7.1+'s colourspace negotiation converts neither (`join`, `multicam`, `broll` and `overlay --video`
too, beside a converted clip). A colour a tool draws from a hex or named value (a pad, `tpad` or
`rotate` fill, `drawtext` and libass text and boxes, a `graphics.py` box or bar, `background.py`'s
`color`/`gradients`, `waveform.py`'s plate and waves) lands in the same BT.709: from FFmpeg 7.1
an untagged picture is labelled for the drawing filters, before 7.1 the drawing runs on an RGB copy
and only the pixels it touched are taken from it (`_common.drawn_chain()`); a grey changes nothing.
`cut.py` re-encodes an SDR HEVC source as x265 8-bit BT.709 (the default since 3.0.0, `--keep-hevc`;
`--no-keep-hevc` uses x264 as 2.x did); an HDR or BT.2020 source keeps the Main10 line with its own
colour tags either way. The
encoder each value needs is listed under the tool's optional capabilities (`--codec hevc` and
so on). `export.py` refuses `--codec`: its presets decide the codec.

`--hw` / `--no-hw` are on the same tools and on `export.py`, marked `common`;
`render.py` and `batch.py` take them for every stage they run. They are two booleans in the
input schema (`hw`, `no_hw`; MCP sends `--hw` for `hw: true` and `--no-hw` for `no_hw: true`),
mutually exclusive. `--hw` moves an h264/hevc/prores encode to Apple VideoToolbox (Apple Silicon
only; AV1 stays on the CPU), and off macOS an SDR h264/hevc encode to NVIDIA NVENC when
`ffmpeg -encoders` lists `h264_nvenc`/`hevc_nvenc` (#694; otherwise it stays on the CPU with a note); `--no-hw` keeps it on the CPU even when `FFMPEG_SKILL_HW=1` makes the
GPU this machine's default. Neither changes anything for a caller that passes neither on a
machine without the variable, with one exception: on a build whose `ffmpeg -encoders` has no
`libx264` (or no `libx265`) but has the matching VideoToolbox encoder, on Apple Silicon, an H.264
(or HEVC) encode takes VideoToolbox without `--hw` -- `export.py`'s presets too, which
`FFMPEG_SKILL_HW` never moves -- because there is no CPU encoder to choose instead; `--no-hw` still
asks for the CPU and gets what ffmpeg says about it. What ran is in the result's `encoder` and `hw`
(see the keys added after 2.2.2, and `doctor`'s `gpu_encoders` and `covered_by` below).

`FFMPEG_SKILL_ENCODE` (unreleased, #576) holds a project's house encoder settings, comma-separated:
`codec=h264|hevc|av1|prores`, `quality=N`, `preset=<x264 preset>`, `hw=0|1`, and a bare `locked`
(`FFMPEG_SKILL_ENCODE=codec=h264,quality=18,preset=medium,locked`). A flag the call leaves out takes
the house value: `--codec`, `--quality`, an x264 `--preset`, and `--hw`/`--no-hw` as
`FFMPEG_SKILL_HW` would (so not on `export.py`'s delivery presets, which keep their own codec and
CRF; `render.py` passes no `--intermediate-preset` to its stages when a preset is pinned). Unlocked,
a flag the call gives still wins. With `locked`, a flag given with another value, and `--fast`
where a preset is pinned, is refused before ffmpeg runs, dry runs included (`kind: input`,
`error.reason: encode_policy`, `details: {key, asked, policy}`). An entry that does not read is
refused the same way (`details: {entry}`) by every tool the variable applies to: a house setting is
never skipped. Unset, nothing changes. `render.py`'s and `batch.py`'s cache keys include it when set.

`--plan FILE` (1.6) is a dry run that also writes a plan document: `{"plan_version": 1,
"tool", "argv", "cwd", "inputs": [{"path", "size", "sha256_head_tail"}], "commands",
"unbound_inputs", "output", "verify": [{"tool": "probe"}, {"tool": "check", "platform"}], "notes"}`. It
implies `--dry-run`, so the same execution rules apply; `inputs` covers the `-i` files of the
planned commands, existing file arguments and the media, text, JSON, subtitle, LUT or font
inputs the tool registers as it reads them. Both `--flag FILE` and `--flag=FILE` bind the same
registered input. `unbound_inputs` (absolute paths, additive to version 1)
names the inputs that did not exist yet when the plan was made (an earlier step's output), which
therefore carry no fingerprint. Tools that print their document without `--json`
(`probe`, the analysis tools) still write the plan at exit; `verify.py` and `render.py`
refuse `--plan` (their steps run for real; a project file is already a plan). `render.py FILE` executes a plan:
it refuses (`kind: input`, `error.reason: plan_inputs_changed`) when an input's size or head/tail
hash differs from the plan, with every input's `{path, status, expected, actual}` in
`error.details.inputs` (`actual` is `"missing"` for a file that is gone) beside `plan_sha256` and
`checked_at`, and appends one record to the audit log (below); a wrong `plan_version`, an unknown
tool, a vanished `cwd` or a malformed `argv` is refused the same way under its own reason. It then
runs the tool with the planned `argv`, then the verify steps (a `check` step may also carry
`"content": true`, added by hand, for `check.py --content`), and reports `plan`, `plan_sha256`,
`tool`, `tool_result`, `check` and `unbound_inputs` (each one also a `diagnostics.warnings` entry:
nothing checked that file). `plan_version` is bumped when the execution document's shape changes.

With `fit.py --duration`, dry-run JSON, saved plans and completed results include a `timing`
object with `method`, `source_duration`, `target_duration`, `speed_factor` and `retimed`. Durations
are in seconds. The speed factor is the computed source/target ratio for `speed`, and 1 for
`trim`. `retimed` says whether the command includes a speed change. A ratio within 0.0001 of 1
leaves the speed unchanged. A dry run without a usable input length reports a null source
duration, factor and retime decision for `speed`. Saving a plan checks that its input still
matches the fingerprint taken before measuring it. Plan execution uses `argv` and measures
the output duration separately.

With `fit.py --fit crop` and a source whose size is known, dry-run JSON, saved plans and completed
results also include a `crop` object (#581): the window kept, `{x, y, width, height}` in the
source's displayed pixels (rounded), `source_width`, `source_height`, and `scaled` (`x`, `y`,
`width`, `height`, `frame_width`, `frame_height`: the offset and size in the scaled frame the crop
filter cuts from). It is computed from the numbers the crop filter is built from, not measured;
`picture`, after a real run, is the measurement. A dry run whose input is not there yet has none.

`silence.py --audition DIR` (#581) writes, per join between two kept ranges, a short clip of the
cut as it sounds there and `DIR/index.json` listing them; the result's `audition` is the same
document (`dir`, `index`, `seconds`, `height`, `count`, `cuts`). Each entry of `cuts` has
`cut_index`, `source_out`, `source_in`, `output_t` (the join's time in the cut), `clip`,
`clip_source` (the two source ranges joined), `join_at` (seconds into the clip) and `duration` and
`audio`, measured on the written clip (`null` under `--dry-run`). A clip holds at most
`--audition-seconds` (2 by default, 0.5..10) of each side, never more than that side's own range,
joined the way the cut is (no fade), at most 360 lines high and never enlarged, in the default
codec whatever `--codec` says, `.mp4` (`.m4a`
for a sound-only cut). A range removed at the file's start or end joins nothing and has no clip.
`DIR` must exist (`output_dir_missing`); an existing clip or index is `output_exists` without
`--overwrite`, and so is an existing `-o`, before the first clip. Under `--list` the clips are rendered and nothing else is; otherwise they are
written before the cut, which they do not need. `--max-cuts` bounds the number of clips, under `--list` too. A dry run
writes nothing. `--audition-seconds` without `--audition`, and
`--audition` with `--filler-list`, `--profile`, `--protect-ranges` or `--extract-profile`, are
refused.

With `fit.py --fit pad` or `--fit blur` and a source whose size is known, the same documents carry
`placed` (#581 part 2): where the picture lands in the frame, `{x, y, width, height, frame_width,
frame_height, scale, source_width, source_height}`, from the filters' own rules (scale rounds half
away from zero; pad floors the picture's size and offset to the chroma grid of the line written,
4:2:0, or 4:2:2 for `--codec prores`; the blur graph floors only the offset, to the source's grid).
`picture`, after a real run, is the measurement.

`cut.py --audition DIR [--audition-seconds S]` (#581 part 2) writes the same clips and index for the
joins of a `--segments`, `--remove` or `--word-segments` cut, but cut from the file the cut wrote,
after it: a stream copy joins where its keyframes landed (`source_in` is the keyframe, as in
`snapped_segments`) and a re-encode on the frame, so a clip is the join as it was made. The result's
`audition` adds `path` (the cut's `mode`), `made_from` (the output) and `commands` (the clips'
lines; the result's `commands` and `encoder` stay the cut's); `clip_source` is the range of the
written cut a clip holds. One range has no join and is refused, as is `--audition-seconds` without
`--audition`; `DIR` must exist (`output_dir_missing`), and every clip and the index are guarded
before the cut. A dry run plans the clips (`duration` null) and writes nothing.

`render.py` results, dry runs included, carry `clips` (#581 part 2): per project clip `{clip, src,
speed_factor, crop, placed}`. `speed_factor` is that clip's speed stage's (1.0 with none); in a dry
run whose clip is cut first it is computed from the planned length the stage's `--duration` is built
from. `crop` and `placed` are the fit stage's for a one-clip project (in a dry run whose fit input is
not written yet, from `fit.py`'s own dry run of the clip's picture, which the cut and the speed stage
keep); with several clips `join.py` frames each and they are `null`. The fit stage's `timing` is
passed on as `timing`.

`render.py --preview` (#581 part 2) renders the whole project at its own frame, every stage at the
`--fast` preset, so captions, graphics and overlays are laid out as the final's, then makes the
delivered picture small with `proxy.py` (the short side 540, never enlarged, quality 30) into
`<output>_preview.mp4` beside the output; the project's output is not written, the export (when the
project has one) writes into the work directory, the check stage is not run (`check_preview`), and
the result has `preview: true` and no `picture` (that was the full frame). It refuses `--stop-after`,
`--export-timeline`, `--write-project`, `--init`, `--list-templates`, `--compare-project` (it checks a
full-size render), a saved plan, a template pack and an audio-only output.

New `sequence` plans add a complete-file `sha256_full` fingerprint for each selected frame
in `inputs`. The additive `sequence_frames_sha256` field binds their order and contents.
The tool checks the same fingerprints again before saving the plan. Replay, including replay with
`--dry-run`, refuses a changed selection as `plan_inputs_changed`. For printf patterns the
selection ends at the first gap. Older plans without the field still run and warn
with `plan_sequence_unbound`; regenerate the plan to check the selection.

### Repeatability

No tool keeps state or uses randomness. `deterministic_inputs` is `false` only for
`verify` and `cropdetect`, whose output includes timings or machine state. `idempotency_hint` says what "same inputs"
gives you:

| Hint | Tools |
|---|---|
| `bit_exact` | probe, check, scenes, look, metadata, background |
| `content_equivalent` (same media, bytes may differ between encoder builds) | every encoding tool, cut, sync, report |
| `cached` | batch (content-hash cache, re-runs skip unchanged inputs); render **when `--cache DIR` is given** — the hint stays `content_equivalent` because that is what render is without the flag, and the cache is opt-in |
| `environment_dependent` | verify, cropdetect |

The hints describe the CPU encoders. Under `--hw`, or `FFMPEG_SKILL_HW=1` on the machine, a tool
that encodes video runs VideoToolbox or NVENC, whose bytes are not promised identical from run to run:
treat such a result as `content_equivalent` at best. That includes `background`, whose hint stays
`bit_exact` within 2.x. The variable belongs to the machine, so the same flags can give x264 bytes
on one machine and GPU bytes on another; `encoder` in the result says which.

## `provides`

`provides` lists these 41 tools and the `crop` alias by a cross-repository Capability id, for
`kajisho5/AI-video-production-OS`'s `CapabilityContract.provides`
(`docs/SPEC.md` there), matching the ids already assigned to this Skill in
that project's own `docs/CAPABILITY_MATRIX.md` section 9 ("ffmpeg-skill's
21 raw tools ... are Capabilities in their own right, independent of the
higher-level Skills that delegate to them"): `[{"id": "ffmpeg-skill.<tool>",
"lifecycle": "EXPERIMENTAL", "tool_id": "ffmpeg-skill/<tool>"}, ...]`, one
entry per tool, sorted by id. The Capability id uses a dot
(`ffmpeg-skill.cut`) - the `<domain>.<verb>` shape every other Skill's
Capability ids use elsewhere in that project (`video.trim`, `audio.gain`,
...), with `ffmpeg-skill` as the domain - while `tool_id` carries this
contract's own slash-shaped `id` (`ffmpeg-skill/cut`) unchanged. It is
purely additive: derived from `public_tools()`, saying nothing `tools[]`
doesn't already say, only indexed by Capability id instead of tool name.

## `capability_map`

`provides` re-indexes each tool by an id shaped like the tool name
(`ffmpeg-skill.cut`); it doesn't tell a caller that "I need to trim a
video" resolves to `cut`. `capability_map` is the small, hand-authored
table that closes that gap: `[{"capability": "<domain>.<verb>", "tool_id":
"ffmpeg-skill/<tool>", "params": {...}}, ...]`. A planner that only knows
an abstract goal (`video.trim`, `audio.loudness`, `subtitle.burn`,
`media.stream.inspect`, `media.frames.extract`, `media.proxy`) looks it up here to find
the tool, then builds and runs that tool's own call from its
`input_schema` exactly as it would have if it already knew the tool name -
`capability_map` never executes anything itself, and this skill never
picks a capability on the caller's behalf.

Some entries also fix one or more `params` where the capability names a
*specific* behaviour narrower than the whole tool: `video.reframe` maps
to `fit` with `params: {"fit": "crop"}`, because `fit.py` also does
duration-fit and letterbox padding, and only the crop mode is a
"reframe". A caller resolving `video.reframe` should treat those params
as fixed inputs to that tool's own schema, not as optional defaults.

This list is deliberately short and will stay short: a capability is only
added when resolving it is a mechanical, no-judgment lookup. There is no
`video.highlight` entry, for instance, because `scenes.py --highlights`
ranks candidates by a measured proxy (audio energy or duration), never by
understood content - offering it as a blindly-delegable capability would
misrepresent what it does (see SKILL.md, "What this skill does and does
not decide"). `media.proxy` (a low-bitrate, fast-decode proxy for
downstream analysis/preview, distinct from `export.py`'s delivery
presets) resolves to `proxy` - itself a mechanical resize + re-encode
with no opinion on which asset should be proxied or what for.

## Delivery table and templates (1.14)

`scripts/_platforms.py` is the one table every delivery tool reads. Per destination
(`tiktok`, `reels`, `shorts`, `youtube`, `youtube-hdr`, `youtube-av1`, `x`, `linkedin`,
`facebook`, `podcast`, plus the `broadcast` / `custom` compliance targets):

| field | meaning |
|---|---|
| `frame` | `{w, h, aspect}` the destination is delivered at, or `null` for an audio-only one |
| `fps` | the frame rate a delivery is conformed to (`null`: leave the source's alone) |
| `spec` | `check.py`'s row values: `max_duration`, `aspects`, `min_height`, `fps_max`, `codecs`, `max_bytes`, `lufs`, `lufs_tol`, `tp`, `sdr_only` |
| `safe` | the fraction of the frame the app's own UI covers, per edge (`top`, `bottom`, `left`, `right`) |
| `caption` | caption defaults a template uses: `size` (fraction of frame height), `position`, `box`, `outline`, `animate` |
| `preset` | the `export.py` preset that writes this destination |
| `check` | the `check.py` platform a delivery is verified against |

It is an internal module (leading underscore), not a tool: the public tool count is unchanged.
`check.py`'s `SPECS`, `export.py`'s `PRESETS` (each platform preset's frame and duration cap)
and `export.py`'s `PLATFORM_OF` are all built from it, so the loudness `export.py --normalize`
targets, the frame it writes, the cap it trims at and the spec `check.py` enforces are one
value. Two presets deliberately differ from their destination's row and say so in the code:
`youtube4k` delivers to YouTube at 2160p, and no `youtube*` preset trims at YouTube's 12-hour
limit (`check.py` reports it instead). `_platforms.resolve()` is the one alias map -- 
`youtube-shorts`/`yt-shorts` = `shorts`, `yt` = `youtube`, `instagram`/`ig` = `reels`,
`twitter` = `x`, `fb` = `facebook` -- and `check.py --platform`, `export.py --preset`,
`caption.py`/`graphics.py`/`overlay.py --platform`, `look.py --safe` and
`render.py --template` all accept those spellings.

New in the same release, all additive: `export.py --preset tiktok|shorts|linkedin|facebook`
(real presets, not aliases of `reels`/`youtube`), `--preset youtube-hdr` (HEVC Main10 keeping
the source's HDR tags; `kind: input` on an SDR source) and `--preset youtube-av1`
(`kind: missing_tool`, `error.reason: encoder_missing`, when the build has neither SVT-AV1 nor
libaom; `kind: ffmpeg`, `encoder_list_unreadable`, when its encoder list could not be read at all,
which says nothing about the build); `caption.py --platform`
and `graphics.py --platform` / `--margin` and `overlay.py --platform` (margins from the safe
zone, an explicit `--margin`/`--position` wins); `look.py --safe NAME`; `fit.py --fit blur`; `report.py --pack`;
`graphics.py --template sticker|hook|meme`; and `render.py --template NAME INPUT`
(`--cues/--srt/--logo/--title/--brand/--chapters/--fit/-o/--write-project/--list-templates`),
which fills a `templates/<name>.json` project shipped with the skill. `--template all` or a
comma-separated list renders every named destination and writes a `<stem>_pack.md` table.
A project may now carry `"template"` (the name it was filled from) and `"frame": {"fit": ...}`.

Shipped delivery templates set `check.content: true`. When the render reaches the check stage,
it runs `check.py --content`
on the written file in addition to its platform checks. Content rows only apply to present
streams. A FAIL verdict keeps the written file and returns `kind: verification` with the check
report. A template dry run that reaches the check stage reports `check_dry_run` and leaves
`check` null. To run only the
platform checks, use `--write-project` and set `check.content` to false before rendering.
When retrying after a failed content check, choose a new output or pass `--overwrite`
to intentionally replace the retained file.
Ordinary projects still enable content checks with their own `check.content` setting.

A `fit.py --aspect 9:16 --fit crop` result uses source-derived dimensions unless
width or height was requested. The Reels preset delivers 1080×1920. When a platform export returns
`loudness`, `loudness.normalized` records whether export ran the correction pass,
and `loudness.ok` records whether the delivered audio meets the target. An unreadable or
too-short reading has `loudness.ok: null`. A silent track is reported with `silent: true`
and receives no correction.

## Capabilities

`doctor --json` reports `fonts.scripts.vi` separately for Vietnamese. Its
`available`/ `missing`/ `unknown` status reflects a fontconfig Vietnamese
coverage match or a known Windows font. Caption font selection uses that lookup
for Latin cues marked `--lang vi` or containing common Vietnamese diacritics.
For an explicit family, the coverage diagnostic uses the selected regular or
bold face when it can be identified, including its index in a font collection.
If the selected face cannot be checked, the result records `font_coverage_unverified`.

Names: `ffmpeg`, `ffprobe`, `encoder:<name>`, `decoder:<name>`, `filter:<name>`, `bsf:<name>`,
`external:whisper`, `external:parakeet`. `capabilities.required` is the union of every tool's required list;
`optional` the union of the conditional ones. With detection (the default)
`available`, `missing` and `missing_optional` are added from `doctor`, which reads
`ffmpeg -encoders / -decoders / -filters / -bsfs` and looks for a local whisper or Parakeet. Pass `--static`
to omit detection. Nothing from the environment other than those lists, the
ffmpeg/ffprobe/python versions and the paths of the ffmpeg/ffprobe binaries the tools run
(`ffmpeg_path`, `ffprobe_path`; a font file's path under `fonts` is the other one) is printed; no
environment variables (`doctor`'s `hw.default_on` is a boolean derived from `FFMPEG_SKILL_HW`,
never its value). The two binary paths can sit under a home directory, so read a pasted `doctor`
before posting it.

`filter:delogo` is optional on `redact` (`--mode delogo`). The filter fills a fixed
rectangle from a 1 px ring of the surrounding picture. It is a border blend,
not inpainting, and its pixel formats are 8-bit YUV, so an HDR or 10-bit
source is refused (`color.py --to-sdr` first). `filter:boxblur` stays required
on `redact`, because `--mode blur` is the default.

`external:whisper` is **optional** for two tools since 1.17: `caption.py`
(`--transcribe`) and `silence.py` (`--transcribe` with `--filler`, or since 3.6 with a sentence flag). Neither requires
it — both take a transcript the caller already has (`--srt`/`--words`), and
both refuse with the same install lines when asked to make one with no
engine present. Whisper is never a dependency of this skill.
`external:parakeet` is the same kind of optional capability for the same two flags:
parakeet-mlx, or parakeet-cli with a `.gguf` model it can find. Either engine family
satisfies `--transcribe`; `--engine auto` (the default, or `FFMPEG_SKILL_ASR_ENGINE`) runs
Parakeet for English speech and Whisper for every other language. `--model` (both tools) is the
model; without it `FFMPEG_SKILL_ASR_MODEL` is this machine's default, else `base`. An explicit
`--model` goes to whichever engine runs; a Parakeet model in the variable goes to the Parakeet
engines only, and the Whisper engines keep `base`. `doctor` reports neither variable (it prints no
environment values); the result's `transcription.model` names the model that ran. When no `--language` is given
and no detector can name it, a Whisper engine that can run takes it (whisper.cpp is passed
`-l auto`: its own default is English). When no Whisper engine can take it
(none is installed, every one failed, or `--model` names a Parakeet model), an English-only
Parakeet model is not run on speech nobody named (4.0.0): the call is refused before anything is
transcribed or written (`error.reason: english_only`, or `engine_failed` when a Whisper engine ran
and failed; `engines[].detail` names the flag, `--language` or `--filler-lang`). A multilingual
(v3) Parakeet model assumes nothing and runs. Every whisper.cpp
command that writes a transcript is also passed `-mc 0` (no previous-text context, so one
hallucinated line is not repeated to the end of the file); its language detection is not. The result's
`transcription` says which engine, model and routing decision produced the cues (in every
`--mode`, `mux` included).
Every engine transcribes on the machine running the skill, and the audio is never uploaded. The
skill's own code opens no network connection (`execution.network: false`), but an engine may
fetch its model weights on first use: parakeet-mlx downloads its default
`mlx-community/parakeet-tdt-0.6b-v2` from Hugging Face and openai-whisper its model from OpenAI,
each in its own child process. faster-whisper is a Python library the skill runs inside its own
process, so its first-run download from Hugging Face is made by the skill's process;
`HF_HUB_OFFLINE=1` keeps it (and parakeet-mlx) on the cached copy after that. parakeet.cpp and
whisper.cpp read a model file the user downloaded. `execution.model_downloads` says the same in the
contract, engine by engine, so a caller that sandboxes the network can tell before a first
`--transcribe` that faster-whisper's fetch comes from the skill's own process.

`doctor` has three states per capability. `available` and `missing` come from a listing
that was read; `unknown` means the listing that would prove the capability could not be
read (`ffmpeg -filters` in a layout the parser does not recognise, or ffmpeg exiting
non-zero), and it is never folded into `missing`, so an installed filter is not reported
absent, nor into `available`, so a failed detection is not a pass. `detection` gives the
status (`parsed`, `unparsed`, `failed`, `missing`), row count and detail of each listing;
`errors` lists the unreadable ones. `filter:drawtext` is also rendered once, with the
`fontfile=` the tools pass by default: a crash there makes it `missing`; a crash only on a
bare fontconfig lookup leaves it `available` and adds a `notes` entry (`--font-file`, not a
bare `--font <family>`, on that machine). The filter parser recognises the FFmpeg 6/7 layout
(three flag characters, `..C acompressor A->A`) and the FFmpeg 8 layout (two, `T.
acompressor A->A`) by the io-spec token, so the flag width does not matter; fixtures for
both live in `tests/fixtures/`.

`ffmpeg-skill doctor` exits 0 when every required capability is available, 1 when one is
missing or the Python/FFmpeg is below the floor (`unsupported`, 3.0.0), 2 when none of those
holds but a required capability is unknown. `ok` is true only for 0. The
keys of 0.9.0 (`available`, `missing`, `missing_optional`, `ok`) are unchanged.

`doctor`'s `unsupported` (3.0.0) lists one line per requirements floor this machine is below: a
Python older than 3.10, or an `ffmpeg` whose version reads as older than 6.1 (a git/vendor version
that is not a release number is never listed). The lines are also printed to stderr, and a
non-empty list makes `ok` false and the exit code non-zero; `[]` on a supported machine.

One capability can be neither: `encoder:libx264` (`encoder:libx265`) absent from the build while
`h264_videotoolbox` (`hevc_videotoolbox`) is in it, on a machine that can run VideoToolbox (the
check `--hw` uses: macOS on Apple Silicon). The tools encode with VideoToolbox there without
`--hw`, so the capability is left out of `available`, `missing` and `missing_optional` -- it is not
in the build, and it blocks nothing -- and is named in the additive `covered_by`:
`{"encoder:libx264": "encoder:h264_videotoolbox"}` (`{}` for every other build, which reports what
it always did). `ok` and the per-tool `usable` follow what will run, a tool that needs the covered
capability lists it in its own `covered_by`, and `notes` says its output is not CRF-equivalent.
The contract's `capabilities.required`/`optional` lists still name `encoder:libx264`: they say what
the tool needs from a build, not which encoder satisfies it on a given machine.

`doctor`'s `tools` field folds that same per-capability `state` into a per-tool answer:
`{"<tool>": {"usable": "yes"|"no"|"unknown", "missing": [...], "fix": "...", "unknown": [...], "covered_by": {...}}}`.
`missing`/`unknown` list only that tool's own required capabilities that are in that state
(`missing` is absent when there is none, same for `unknown`); `fix` is a one-line, plain-language
remedy for each missing capability, joined with "; " when there is more than one. Since 3.0.0 a
Python or FFmpeg below the floor makes every tool `usable: "no"`, with doctor's `unsupported`
lines repeated under the tool's `unsupported` and the upgrade in `fix`. This exists so
a caller does not have to cross-reference `available`/`missing` against each tool's own required
capabilities by hand to answer "can I run `caption.py` on this machine right now" -- `doctor`
passing overall does not mean every tool is usable (a plain Homebrew `ffmpeg` on macOS is `ok`
for tools that don't need `subtitles`/`drawtext`/`zscale`, but `caption.usable` is `"no"`).

`doctor`'s `ffmpeg_path`, `ffmpeg_source`, `ffprobe_path` and `ffprobe_source` name the binary the
tools actually run (`null` when none is on PATH). `*_source` is `"path"` (what PATH resolves) or
`"homebrew-ffmpeg-full"`: on macOS, when the binary PATH resolves is Homebrew's lean `ffmpeg` /
`ffmpeg@N` formula (its real path is under `<prefix>/Cellar/ffmpeg…`) and the same prefix has the
keg-only `opt/ffmpeg-full/bin/<name>`, the tools run that one (#317), because `brew install
ffmpeg-full` does not put it on PATH and the lean build has no drawtext/subtitles/zscale. Nothing
else is substituted. `ffmpeg` and `ffprobe` (version strings) keep their meaning; the four keys are
additive.

`doctor` reports the selected FFmpeg executable's build license under `ffmpeg_license` in JSON
and in the human-readable report. It reads the executable's `-L` notice locally with a 10-second
timeout. The field is an SPDX identifier for a recognized GPL or LGPL notice, `"nonfree"` for
FFmpeg's nonfree build notice, or `null` when the binary or its notice could not be read or
recognized. The result is informational and leaves capability decisions and the exit code unchanged.

`doctor`'s `ffmpeg_tested` field (#556) says whether the FFmpeg the tools run is one the test suite covers:
`{tested: "6.x-9.x", build: release|git|unknown, covered, why?}`. When it is not (another major, a git
or vendor build, an unreadable version), doctor prints a warning line and every tool adds one
`ffmpeg_version_untested` warning to its result; nothing is refused and the run goes on as before.

`doctor`'s `ffmpeg_security` field compares the `ffmpeg` and `ffprobe` versions with a small table of
high-severity FFmpeg CVEs and the first upstream release on each branch that carries the fix. The table is
hand-maintained in `scripts/_contract.py` (`FFMPEG_ADVISORIES`), copied from
<https://ffmpeg.org/security.html> and last checked on 2026-10-22; the document repeats both as `source`
and `checked`. Nothing is fetched: the check is offline, like the rest of the skill. On that date it holds one row:

| CVE | What | CVSS | First fixed upstream |
|---|---|---|---|
| CVE-2026-8461 ("PixelSmash") | MagicYUV decoder heap out-of-bounds write | 8.8 | 8.0.3 (8.0 branch), 8.1.2 (8.1), 9.0 (9.0); no 7.1.x, 7.0.x or 6.1.x release is listed with the fix |

AISLE's CVE-2026-64830..64835 were not on security.html on that date, so they have no row yet.

`{"source": "https://ffmpeg.org/security.html", "checked": "2026-10-22", "ffmpeg": {"version": "...", "status":
"older_than_fix"|"not_older"|"unknown", "advisories": [{"cve", "name", "component", "kind", "cvss",
"first_fix", "fix_on_branch", "branch"}]}, "ffprobe": {...}, "warnings": ["..."]}`. The leading upstream
number is read from the version (`8.0.1-3ubuntu2` is 8.0.1). A version on a branch the table lists is
compared with that branch's fixing release; a version on an older branch, which has no fixing release, with
the oldest release that has it (`fix_on_branch: false`). A version with no release number (a git snapshot,
`N-12345-g…`), or no binary, is `unknown` and never warned about. Each distinct version that is older gets one
line in `warnings`, also printed to stderr (in plain and `--json` mode). The line says the build is older than
the upstream fix and that a distribution package may have backported it without changing the version; it does
not say the build is vulnerable, and it names an update command (apt for an Ubuntu/Debian version, else by
platform). Like `gpu_encoders` and `fonts`, it never affects `ok`, any tool's `usable` or the exit code.

`doctor`'s `gpu_encoders` field reports GPU-backed encoders (`nvenc`, `videotoolbox`, `qsv`,
`vaapi`, `amf`) present in this ffmpeg *build*, read from `-encoders` alone — `{"status":
"parsed"|"unparsed"|"failed"|"missing", "present": [...]}`. It proves the build shipped the
capability, not that the GPU/driver on this machine will accept a job (that needs a real
encode, which this introspection never runs). No tool declares or requires a GPU encoder, so
`gpu_encoders` never affects `ok` or any tool's `usable` (`covered_by`, above, is the one place a
VideoToolbox encoder counts, and only for a libx264/libx265 the build lacks). `--hw` (and
`FFMPEG_SKILL_HW=1`, which `export.py`'s delivery presets ignore) puts h264/hevc/prores encodes on
VideoToolbox on Apple Silicon only, and off macOS SDR h264/hevc encodes on NVENC where the build lists it, never by default (a build without libx264/libx265 excepted). A job VideoToolbox or NVENC refuses (the encoder could
not open, or its compression session failed) is re-encoded on the CPU and said so in the result's
`hw.fallback`/`hw.notes`; any other failure is not retried. When `FFMPEG_SKILL_HW=1` rather than `--hw` chose the GPU and the GPU ran,
`hw.notes` also says so, with the file-size cost and `--no-hw` as the remedy for a final
deliverable. `doctor`'s `hw` field is `{platform_ok, default_on}` (`platform_ok` off macOS: the build lists
`h264_nvenc` or `hevc_nvenc`, which does not prove the driver takes a job) — normalised
booleans, never the environment value.

`doctor`'s `fonts` field reports whether the default drawtext font (`caption.py`'s
`--animate`/`--karaoke`, `graphics.py`'s templates — `BRAND_DEFAULTS["font"]`, `"DejaVu Sans"`)
is actually installed — `{"default_font": "...", "status": "available"|"missing"|"unknown",
"detail": "..."}`. drawtext's `font=` is a fontconfig name lookup, and fontconfig silently
substitutes the closest match for *any* name, known or not — a missing font never fails the
encode, so drawtext's own exit code cannot detect it. `fc-match` is queried instead: `available`
when it resolves the name to itself, `missing` when it substitutes a different family, `unknown`
when `fc-match` itself is not on PATH or fails. Like `gpu_encoders`, this is purely informational
and never affects `ok` or any tool's `usable` — a substituted font is not a broken tool, just a
typeface the caller didn't ask for.

Since 1.12 the same field also carries `scripts`: one entry per writing system the tools detect,
`{"ja": {"status": "available"|"missing"|"unknown", "file": "/path/to/font.ttc"|null}, "zh": ...,
"ko": ..., "ar": ..., "he": ..., "hi": ..., "bn": ..., "ta": ..., "th": ..., "lo": ..., "ru": ...,
"el": ...}` (`bn`, `ta` and `lo` were added in 1.15). It answers "which
languages can this machine actually render", which no filter or encoder capability asks:
`available` means `fc-list :lang=<code>` (Linux/macOS) or a known system font file (Windows) covers
the script, `missing` means fontconfig knows none, `unknown` means there is no working fontconfig to
ask (no `fc-list` on PATH, or it failed). `caption.py`, `graphics.py` and `overlay.py --text` resolve
a font by script automatically and fail with `kind: input` rather than render boxes **only for
`missing`**: `unknown` is not `missing` here any more than anywhere else in this document — the job
runs with the font as given and a `font_coverage_unverified` warning says the coverage could not be verified. So a
`missing` script here is a job that will not run until a font is installed — but, like the default
font, it never affects `ok` or any tool's
`usable` (the tool works, this machine just has no glyphs for that language). The plain-text
`doctor` summarises the whole map on one `fonts:` line, which also carries the default font's
`detail` in brackets when its status is not `available` and that detail is short enough to keep the
line to one screen width; a longer explanation, and the per-script files, are `--json` only.
`--lang`/`--language` (caption, graphics) is the hint that says whether Han-only text is Chinese,
Japanese or Korean.

Since 1.15 `fonts` also carries `emoji`: `{"mode": "color"|"png"|"mono"|"none", "color_font": "Noto
Color Emoji"|null, "color_font_file": "..."|null, "libass_color": true|false|null, "libass_glyph": true|false|null, "assets":
"/path"|null, "detail": "...", "fix": "..."}`. `libass_color` comes from a **render probe** — one
64x64 frame with an emoji cue through `subtitles=`, chroma-tested — because an installed colour
emoji family proves nothing: Noto Color Emoji installs cleanly on builds whose libass still draws a
monochrome outline. `null` means the probe was not run: `contract --json --static` (and every other
static/JSON-only path) skips it, exactly as it skips the rest of the environment detection. `mode`
is `color` when the probe says colour, else `png` when an emoji assets directory resolves, else
`mono` when some installed face has a glyph, else `none`. Since 3.1.2 `libass_glyph` asks a second
question when there is no colour: does libass draw an emoji glyph at all, or only what it draws for
U+10FFFD, a code point no font has (the empty `.notdef` box Apple Color Emoji gives libass on macOS)?
`false` makes `mode` `none` (`png` when an emoji assets directory resolves: the PNG route draws
them). `caption.py --emoji mono` (which never uses assets) then refuses (`kind: input`) rather than
burn empty boxes; `--emoji auto` leaves the emoji out of the drawn text, as with no emoji face at all,
and says so (warning `emoji_not_drawn`). A `--fonts-dir` is searched by the probe too. Informational like the rest of `fonts`:
it never moves `ok` or any tool's `usable`.

`caption.py`, `graphics.py` and `overlay.py` gained `--emoji auto|color|png|mono|none`,
`--emoji-assets DIR`, `--emoji-scale FLOAT` and `--emoji-max N` in 1.15 (`overlay.py` never read the last
three: deprecated in 4.20.2 and removed in 4.22.3, #749); `graphics.py` also gained
`--text-render auto|ass|drawtext` and `--write-ass PATH`. New success keys: `emoji`
(`{"mode", "count", "clusters", "assets", "missing", "overlays"}`) on `caption.py` and
`graphics.py`, and `text_renderer` (`"ass"`|`"drawtext"`), `script` and `ass` (the generated file,
when one was written) on `graphics.py`. `--json-brief` carries `emoji.mode` and `emoji.count` only.
All additive: `contract_version` stayed 1.0 (it became 2.0 in 3.0.0).

## Invocation

Structured arguments are the canonical way to call a tool, on the CLI or through MCP.
The mapping is stated in `invocation.structured.argument_mapping`: positionals in
`input_schema.positional` order, `key` → `--key` with `_` → `-`, booleans as bare flags,
arrays repeated, `output` → `-o`, `loudness.lufs` → `-I`. `--json` is appended for every
tool except `probe` (JSON by default) and `look`.

A value is always a value. One that starts with `-` is passed as a single `--long-flag=value`
token (`{"text": "-50%"}` → `--text=-50%`, `{"lufs": -16}` → `--lufs=-16`), because argparse
reads a separate token that starts with `-` as the next option. When any positional starts with
`-`, every positional follows `--` after all the options, so `{"inputs": ["--plan=x"]}` names a
file called `--plan=x` instead of setting `--plan`. `render.py` builds its stage commands the
same way (`_common.option_args`), so an overlay or a title that starts with `-` works in a
project too.

The MCP server also accepts `{"argv": [...]}` for CLI compatibility. That path is
marked `canonical: false`: it is still bound to the named script and never reaches a
shell, but an agent ecosystem should use the structured form. No tool, CLI or MCP,
runs a shell, evaluates strings, or executes anything other than the named script,
`ffmpeg` and `ffprobe`.

Every input of every `ffmpeg` and `ffprobe` command a tool runs carries
`-protocol_whitelist file` (#572), so a file a demuxer finds named inside another file is opened
as a local file or not at all; `commands` shows it. `FFMPEG_SKILL_ROOTS` (unset by default) names
the directories a run may use, separated by `os.pathsep` (`:`, `;` on Windows), each absolute:
when it is set, an input or an output that does not resolve under one of them, symlinks
followed, is refused before ffmpeg runs, dry runs included (`kind: input`,
`error.reason: path_outside_roots`, details `{path, resolved, roots, ignored}`; an entry that is
not absolute allows nothing and is listed in `ignored`). It covers the inputs and the output of
every ffmpeg/ffprobe command, every file a tool writes itself (side files, `--plan`), the text
and JSON files it reads (projects, recipes, brands, subtitles), `color.py --lut`, and
`render.py --work`/`--cache`/`--audit-log` and `batch.py`'s `output_dir`/`--work`. The system
temp directory is always allowed, because the tools keep their intermediates there, and so is
reading the skill's own `templates/`; a font is not checked. `verify.py` reports a step refused
this way as that step's failure (`kind: verification`), as it does any step's.

## JSON output

`wrote` is the document's first line after `status`, under `--json-brief` too, when a media file was written: its length, `(ASKED N s: M s
longer|shorter)` when that misses `expected_duration` by more than 40 ms, the frame and rate, and
whether it holds picture and sound. It restates measured fields for a reader of the top of the
document; a program reads `probe` and `duration_error_ms`.

The common result writer computes `verified` from the output probe or an equivalent
artifact check and requires every verification step to pass. `lossless` is true
only when a successful FFmpeg stream-copy write can be traced to the current
output and the run recorded no re-encode. Stream copy can still trim the timeline,
change metadata or drop tracks.

Under `--dry-run`, both flags are false. Top-level output measurements such as
`output_duration`, width and height are absent or null until measured. Timing
targets such as `expected_duration` and measurements of existing inputs remain available.
`probe.py` reports null for facts about a pending input.

Non-finite numbers never reach a `--json` document (2.2.6): every tool prints through one
writer that turns `-inf` / `inf` into the strings `"-inf"` / `"inf"` (the spelling
`loudness.py` already used for a silent input) and NaN into `null`, then serialises with
`allow_nan=False`, so a strict JSON parser reads every document. A silent file's loudness is
therefore `"lufs": "-inf"`, never `-Infinity`.

`audio.py` (2.2.6) measures the whole-file peak of every `--music` / `--replace` / `--effects`
file and, under `--duck`, of the voice: at or below `--silence-threshold` (default -50 dBFS)
the track is silent. `--on-silent warn` (default) mixes it and adds `silent: [{flag, path,
peak_db}]` plus a `notes` line; `--on-silent fail` names it in the single `kind: input`
refusal's `problems` with reason `"silent (peak X dBFS)"`. A real run measures every file
that exists. `export.py`'s `loudness` gains `silent: true` for a silent output, whose note
says "output audio is silent" instead of recommending `loudness.py`.

Per-tool keys added in 1.13: `audio` (`audio.py`) reports the mix it built — the
`--voice` level, `stereo_widen`, whether an `--effects` bed was mixed, and with
`--music` the `music_volume` plus a `duck` object naming the threshold (dB and
linear), ratio (the sidechain gate's 9000 since A134), attack, release and `amount_db`
(the depth in dB the bed is lowered under speech) actually used, or `null` when `--duck` was not
given. Since #486 `audio.py` also reports `timing`, `{tempo, atempo, length_samples, sample_rate}`:
the `--tempo` factor and the atempo stages (each 0.5..2.0) it was built from, `--length-samples`,
and the rate that count is in (`null` before a pending input is measured); with
`--length-samples` a `length_samples` verification step decodes the written track and counts its
samples (`expected`, `measured`, `tolerance_samples`: 0 for PCM/FLAC/ALAC, one codec frame for a
lossy codec; `reason: not_measured` and `ok: false` when the count cannot be read).
Since #487 `audio.py --sample-rate HZ` resamples the output and `--channel N` keeps one channel by
index (0-based); the `audio` block reports `channel` and `sample_rate` (`null` when not asked), and
each is read back from the output by probe as a verification step, `sample_rate` and `channels`
(`{expected, measured}`; 1 channel, or 2 with `--stereo`; `reason: not_measured` when probe cannot
read it).
Since #816 the `audio` block also reports `music_start` with music and `effects_start` with effects,
in seconds (default 0). A bed is mixed sample by sample with the main sound, so bed sound mixed after a gap in the main
sound's timestamps plays later on the file timeline by the gap, with or without a start. For a non-zero start and known mix rate, the bed is resampled to that rate
before a sample-unit `adelay` of `round((start - lead) * rate)` samples, where `lead` is a late main
sound's start offset beside a copied picture (0 otherwise), however small; a dry run with no known
rate plans an integer-millisecond delay. The delayed bed's timestamps are then set from its sample count
(`asetpts=N/SR/TB`), because on FFmpeg 7.1 and 8.0 `adelay` padding can have unset timestamps that the bed's trim drops. A zero start leaves the bed where it is without the option and adds
neither filter. A non-zero start must not precede that offset, and must be strictly before the
earliest known of the processed main sound's end, the written output end and the input length the
bed is cut to (`--length-samples` may shorten that bound but does not extend it). An end that is not
known is left out of the bound; with none known (a pending input under `--dry-run`) there is no such
check. Beside a copied picture, a non-zero start is refused when an MPEG-TS/PS `--replace` file has
its own picture and a positive sound offset; extract its sound to WAV or FLAC first.
`loudness.py` reports `measured` (the input's loudnorm measurement,
including `input_lra`) and `targets` (the requested lufs / tp / lra).
`check.py --platform podcast` adds two informational rows to `checks`,
`channels` and `chapters`.

Per-tool keys added in 1.16, all additive (no 1.15 key is removed, renamed or
given a different type):

| key | tool | what it holds |
|---|---|---|
| `caption` | `caption.py` | the cue-layout counts the run only printed before (`shifted`, `wrapped`, `rebalanced`, `split`, `extended`, `dropped`) plus `wrap` (`"phrase"` or `"measured"`) and `phrase_breaks`, the number of cues a phrase rule broke somewhere the 1.15 width rule would not. `broken_inside_word` (1.18.4) counts atoms hard-sliced at the live column's edge because they did not fit alone even at the size floor — never a rewrite, the sliced pieces are the exact original characters. `overlong` is now residual: it fires only when even a single character is wider than the column |
| `tracks`, `subtitle_tracks` | `caption.py --mode mux` | one entry per subtitle stream in the output — `{index, file, language, title, codec, default, cues, kept_from_input}`; a stream the input already carried has `file: null` and `kept_from_input: true`. `subtitle_tracks` is the total. Every field describes the file as written, not as asked for: an MPEG-4 output reports `title: null` (the muxer stores none) and `default: true` on its first track (the muxer always enables it), each with a `notes` line |
| `auto_chapters` | `metadata.py --auto-chapters` | `{source, min_chapter, max_chapters, proposed, kept, titles, chapters, description_block, files}`. `titles` is always `"placeholder"`: the machine-readable form of "the skill did not name these". Each chapter carries its `evidence` (`start`, `silence`, `scene`, or `silence+scene` with the span, its length and the cut time) |
| `audiogram` | `waveform.py` (video mode) | `{style, background, image, position, vis_height, platform, captions, title, stages, verified}`. `background` is `"image"` or `"color"`; `verified` is true when the render probes at the asked-for frame size, frame rate and within 0.05 s of the source audio, and is `false` under `--dry-run`, where nothing was rendered to verify |
| `waveforms`, `planned_waveforms` | `waveform.py --at` | One row per requested PNG, `{output, time, start, end, window_seconds, marker_x}`. Times are on the input's clock. A dry run uses `planned_waveforms` with `verified: false`. A real run lists `waveforms` and checks each PNG's codec and dimensions under `verification`. |

Per-tool keys added in 1.17, all additive:

| key | tool | what it holds |
|---|---|---|
| `fit_size`, `size_requested`, `size_used`, `size_floor`, `size_pct_height`, `shrunk`, `fit_scope`, `fit_exhausted` | `caption.py` | siblings inside the same `caption` block: which mode fitted the size (`auto`/`on`/`off`), the size asked for and the size used in ASS units, the floor (13 = 4.5 % of the frame height), that size as a percentage of the frame, how many cues the shrink rescued, `file` or `cue` scope, whether the floor was reached with cues still split, and `size_source` (`input`, or `platform-frame` when a plan was written before the input existed). `size_used` is `null` when there was no geometry to fit against at all, and when no fit ran (a `--transcribe --dry-run` has no cues yet; a stated `--size` or `--fit-size off` is the size used and is reported); `fit_scope` is the scope applied: `cue` only on the generated-ASS route, `file` (with a `notes` line) when `--fit-size-scope cue` met the plain SRT burn |
| `beats`, `beat_grid` | `scenes.py --beats` | the measured beat times, and `{supported_beats, tempo_bpm, interval, confidence, phase, onsets, supported, unsupported, method, step_s, range_bpm, usable}`. `supported_beats` is the subset of the regular grid that a measured onset marks — the only list a tool that moves a cut may snap to. `usable` is `confidence >= --min-confidence`; a low confidence is reported, not refused — `scenes.py` measures, it does not act |
| `snap` | `cut.py --snap beats`, `render.py` | `{mode, tolerance, confidence, tempo_bpm, grid, grid_points, moved, snapped, unchanged, source}`. `grid` is `"supported"`: points are moved only onto grid points a measured onset marks, never onto the regular grid's continuation through a silent passage. `moved` has exactly one row per in/out point given (`from`, `to`, `delta`, `snapped`, `beat_index`) — a point is never added or dropped, and `to` is always either a measured beat or the caller's own value |
| `filler`, `removed_seconds_total` | `silence.py --filler` | `{lang, source, engine, words, removed, removed_count, removed_seconds, removed_words, word_timings, list, warnings}`. The existing `removed_seconds` is unchanged in name and meaning — the seconds of *silence* removed, which is what it has always held — and `removed_seconds_total` is the additive sibling covering silence plus filler |
| `jobs`, `jobs_requested`, `wall_seconds`, `item_seconds_total`, `timed_out` | `batch.py` | the parallelism actually applied and the number asked for, the batch's wall clock, the sum of the per-item times (so the speed-up can be quoted), and whether the shared timeout budget ran out. A timed-out item carries `"skipped": "timeout"` in its result row |
| `timeline` | `render.py --export-timeline FILE` | `.xml` writes Final Cut Pro 7 XML / XMEML v5 for Premiere Pro and Resolve; `.fcpxml`, `.edl` and `.otio` remain available. `{format, rate, duration, frames, clips, transition, transition_frames, music, markers, notes, not_exported}` holds the written timeline's own numbers (`rate` is exact, `"30000/1001"` for 29.97) and what the project asked for that an editor timeline cannot carry. XMEML carries the cut, constant speed, video dissolves, linked clip audio, `image`/`logo`/`video` entries from `overlays[]` on upper video tracks (timing, `position`, `scale` and `opacity`), music and markers; it writes a matching audio crossfade when both adjacent clips have sound, and its `notes` says when sound on only one side is cut at a written picture dissolve or when no picture dissolve is written. `not_exported` lists overlays (in `.xml`, text overlays and unexported overlay options such as `chromakey`, `fade`, or geometry that cannot be mapped), fit/reframe, captions, graphics, audio processing and the other project operations the neutral timeline does not carry. Nothing is encoded (`commands: []`); `verified` means the file was written and reads back as its format (`verification` step `parse`) -- not that an editor opened it |
| `templates` | `render.py --list-templates --json` | one row per shipped template: `{template, destination, frame: {width, height} or null for an audio destination, fit, max_duration, lufs, safe: {top, bottom, left, right}}` (unreleased: before, the table was printed under `--json` too). `render.py --init FILE --json` prints the plain success document with `output` the file it wrote |
| `cache` | `render.py --cache` | `{dir, ffmpeg, hits, misses, miss_reasons, saved_seconds, entries}`, plus `would_hit` under `--dry-run`. `miss_reasons` (unreleased, additive): `[{stage, reason, ...}]`, `reason` one of `not_cached`, `sidecar_missing`, `artifact_missing`, `sidecar_corrupt`, `artifact_truncated`, `no_output_path`, `destination_not_owned` (a file already at the stage's path in `--work` is not one this render wrote). The ffmpeg build banner, the skill version, the contract version, the forwarded flags (`--fast`, `--codec`, …), the GPU setting (`FFMPEG_SKILL_HW` and whether `--hw`/`--no-hw` made it explicit) and the output's extension are all part of every key, so a cache is never reused across any of them — a `--fast` draft is never served to a run that did not ask for one |
| `render_path`, `render_path_reason` | `render.py` (#357) | `fused` when the picture and the sound were encoded once, `staged` when every stage wrote a file of its own (`--staged` asks for it). Fused needs one uncut clip whose stages are `fit`, `captions` (emoji drawn as PNGs included), `graphics`, still or text `overlays` and `loudness` (each optional) before a platform `export`: fit, caption and loudness are run as themselves up to their encode, against the frame fit plans (an internal variable between `render.py` and its children, not a flag), and the export reads the source through their filters, the loudness measured on the source. `render_path_reason` is `null` when fused, else one code: `staged_requested`, `cache`, `stop_after`, `preview` (a preview never writes the final), `no_encoding_export`, `export_not_a_platform_preset`, `clips_cut_or_joined`, `audiogram_stage`, `silence_stage`, `graphics_stage` (a template whose plan refused or does not read into the one graph), `overlays_stage` (a video or keyed layer, or one whose plan does not read into the one graph), `audio_stage`, `source_variable_frame_rate`, `source_rotated_or_anamorphic`, `source_hdr`, `source_subtitle_or_data_streams`, `source_several_audio_tracks`, `fit_not_planned`, `captions_not_planned`, `loudness_not_planned` (the stage refused its plan: the staged path runs it and says why), `fit_not_one_picture_chain` (a retime, trim or fade), `fit_changes_frame_rate`, `captions_not_one_picture_chain` (a caption plan with a sound filter, or a graph over another stream; emoji drawn as PNG overlays read into the one graph). Fused, `stage_pictures` has no `fit` entry (fit wrote no file to measure) and the loudness stage's check is made on the delivery the export measured. On a result that reached the delivery |
| `intermediate_preset` | `render.py` | The x264/x265 preset the stages before an encoding export ran at, and the clip cuts before a join of two or more clips: `--intermediate-preset`, default `superfast` since 2.16 (`veryfast` in 2.15). `null` when no stage received it: no encoding export was reached and no join of two or more clips, `--fast`, `--stop-after` before the export (or at `clips`), a `copy` export, or nothing but the export encoded. Present on every render result, early stops included |

Per-tool keys added in 1.17.1, all additive:

| key | tool | what it holds |
|---|---|---|
| `caption` | `render.py` | the caption stage's own block, forwarded verbatim from `caption.py` (the cue-layout counts plus the fit-size keys above), so a template run can be read for `split` and `size_used` without re-running the stage. `null` when the project has no captions stage — and also when the captions stage came from the `--cache` (a cache hit carries no stage document, so a second `render.py … --cache DIR` run reports `caption: null` while `stages_done` still lists `captions`). `caption.py --mode mux` writes no `caption` block at all |
| `cues_burned`, `cues_outside` | `caption.py` | siblings inside the `caption` block, **burn mode only** (2.2.6): `cues_burned` counts the non-blank cues that overlap `[0, duration]` of the video and are drawn, `cues_outside` the non-blank cues wholly outside it (each also named in `notes`). A burn where none is visible — every cue after the end, every cue blank, an `--ass` with no `Dialogue` lines — is refused with `kind: input` instead of reporting `verified: true`; `waveform.py --srt` passes that refusal on with the same kind |
| `text_unchanged` | `caption.py` | a sibling inside the `caption` block, **burn mode only** (`--mode mux` never touches the text and omits the key): `true` when the drawn text equals the cues that were handed in — nothing transcribed, no cue dropped, no cue **split** across two consecutive cues and no glyph stripped (`--emoji none`). Wrapping, line breaks and timing do not count: the words are the same. This tool never rewrites, shortens or translates a cue, so the key is a statement of what happened, not a judgement of the text |


`scenes.py --find TEXT --words FILE` (#692) adds `find`: `{text, words_file, count, nth, matches:
[{text, start, end, confidence, words: [first, last]}]}`, the times the words file gives, and the
indices `cut.py --word-segments` takes. A run with `--find` measures nothing else (no `scenes`). Not said
is `status: completed` with `matches: []` and a note; a words file with an untimed word is refused,
`kind: input`.

`audio.py --gain-envelope FILE` / `--gain-point T=DB` (#808) adds `gain_envelope`: `{points, interpolation, target,
first_t, last_t, measured}` and, in a real run of the main track where the envelope alone changes its level
(`measured: true`), a verification step `gain_envelope`: `{tolerance: 0.5, windows: [{start, end, expected_db,
measured_db, ok}], ok}` (`reason: not_measured`, `ok: false` when no window could be read). A dry run, a bed
(`--gain-envelope-target music|effects`) and a run that changes the level some other way too have `measured: false`
and no step. A bed target without a start keeps #808's output-length bound; with a start, `t` is the bed's
own time from where its sound begins and points are bounded by how far the bed is heard (one pass unless
music loops, and never past the output's end). Refused before ffmpeg runs,
kind `input`: `gain_envelope_invalid`, `gain_envelope_order`,
`gain_envelope_range`, `gain_envelope_past_end`, `gain_envelope_conflict`.

`audio.py --limit --limit-mode true-peak` (#806) adds `limiter`: `{mode: "true-peak", ceiling_dbtp,
oversample: 4}` (absent in the default `sample` mode, which is unchanged), and, in a real run, a
verification step `true_peak`: `{expected: the ceiling, measured: the written audio's true peak in dBTP, tolerance: 0.1,
ok}` (`reason: not_measured`, `ok: false` when it could not be read; `reason: silent`, `measured: null`
for digital silence). A dry run shows the plan and measures nothing.

`loudness.py --measure-only --bands GRID` and `--stereo-width` (#805) add `bands` and `stereo_width`
beside the unchanged `measured`: the average level per octave or third-octave band (unweighted dBFS,
over the blocks a gate keeps, edges as used) and the L/R correlation and side-to-mid ratio. A level
or a width that could not be measured is `null` with a note, never a number; `decode_passes` says
how many decodes the block took (1; the `measured` pass is another). Details in `references/scripts.md`.

`audio.py --eq BAND` / `--eq-file FILE` / `--eq-max-gain DB` (#804) is a typed parametric EQ on the main track
(after `--voice`, before `--gain` and the dynamics; refused beside `--track`). A band is `TYPE:FREQ[:GAIN][:q=Q][:order=1|2]`,
TYPE `peak`, `lowshelf`, `highshelf`, `highpass` or `lowpass`, or an object `{type, freq_hz, gain_db, q, order}` in a
`{"bands": [...]}` file; a curve file is `{"grid": "octave" | "third_octave", "gains_db": {centre: dB}}`. Ranges: frequency
20 Hz..min(20 kHz, 0.45 x the rate the bands run at, the track's or `--sample-rate` when that is lower), gain -24..+24 dB,
Q 0.1..20, at most 31 bands; each is refused before ffmpeg runs, a dry run included, as `eq_out_of_range` (never clamped),
an unreadable band as `eq_band_invalid`, a gain beyond `--eq-max-gain` (either sign; a curve is held to it as asked and as
applied) as `eq_over_max_gain`, a centre the grid lacks as `eq_grid_centre`, a bad file as `eq_file_invalid`, and
`--eq` with `--eq-file` (or `--eq-max-gain` with neither) as `eq_flags`. The result adds `eq`: the bands applied, in order,
`{type, freq_hz, gain_db, q[, order][, target_db]}` (`gain_db` null for a pass band; a dry run lists the plan), and for a curve
`eq_curve: {grid, q, max_fit_error_db}`. A band that can raise the level adds, in a real run, the verification step `eq_peak`:
`{expected: "below -0.01 dBFS", measured: the written audio's sample peak, ok}`, `ok: false` with `reason: clipped` when the
peak is at full scale, `not_measured` when it could not be read, `silent` for digital silence.

`audio.py --pan`, `--music-pan` and `--effects-pan` (#809) add `pan`: one entry per panned source keyed by
its flag, `{position, law, mode, gains_db: {left, right}}` (absent without a pan). `mode` is `place` for a mono
source written as stereo and `balance` for a stereo source (each side kept in its channel, the far side
lowered by the law); `gains_db` is null for a side the pan silences. The refusal reasons are `pan_range`,
`pan_conflict` and `pan_channels`, all `kind: input`.

Per-tool keys added in 1.18.0, all additive:

| key | tool | what it holds |
|---|---|---|
| `shots` | `scenes.py --shots` | `[{start, end, label, flow_magnitude}]` per detected scene, `label` one of `static`/`pan`/`motion` from a lightweight block-matching optical-flow proxy (frames decoded at 4 fps, 48x27, no external dependency). A shot too short to sample two frames is `static` with `flow_magnitude: 0` |
| `audio_peaks_db` | `scenes.py --audio-peaks` | `[{time, level}]`, measured dBFS loudness peaks. A **new** key: the pre-existing `audio_peaks` (always reported, unrelated unitless RMS figures used for `--highlights` scoring) keeps its 1.0 meaning unchanged |
| `speech` | `scenes.py --speech` | `[{time, speech_music_ratio}]`, a per-second zero-crossing-rate ratio against the file's own median — a measured proxy, not a speech/music classification |
| `motion_centre` | `cropdetect.py --motion-centre` | `[{time, x, y, x_frac, y_frac, motion}]` per second, sampled over the same windows as the crop-bar detection. `x`/`y` are source pixels, `x_frac`/`y_frac` a 0..1 fraction of `source_width`/`source_height`. Those two sizes are the displayed frame (a 90° or 270° rotation swaps the stored size), the same frame the crop rectangle and `crop.py` use. A window with no measured motion reports `x`/`y`/`x_frac`/`y_frac: null`. Report only — this tool never picks a reframe |
| `speech_aware`, `speech_aware.breaths` | `silence.py --speech-aware` | `{min_silence, floor, breaths_kept, breaths_kept_seconds, breaths}`. `breaths` are the sub-`--min-silence` gaps kept because they sit inside a sentence; the removal list (`silences`, `keep`, `removed_seconds`) already reflects the speech-aware classification. Composes with `--filler` through the same `keep_ranges()`/`merge_spans()` pipeline, so `--speech-aware --filler` produces one removal list |
| `sources` | `sync.py` | `[{path, offset_s, confidence, drift_ppm}]`, one entry per SOURCE. Present for every run, including the original single-SOURCE shape (where it mirrors the top-level `second`/`offset_seconds`/`confidence` additively). With 2+ SOURCEs it is the *only* per-source shape: there is no top-level `second`/`offset_seconds` because there is no single pair to put there |
| `switch_mode`, `min_shot` | `multicam.py --switch energy` | `"energy"` and the `--min-shot` value used (default 1.5s), alongside the existing `cuts` (`[[start, end, camera], ...]`) which already carries the camera index for `--edl`'s companion cut list |

Per-tool keys added after 2.2.2, all additive:

| key | tool | what it holds |
|---|---|---|
| `boomerang`, `notes` | `loop.py` | `boomerang` is `true` for `--boomerang` (frames 0..N-1 then N-2..1, repeated, so neither turnaround frame is shown twice); `notes` says the audio was dropped when the source had any (a boomerang is silent) |
| `sdr_path`, `notes` | `color.py --to-sdr` | `sdr_path` is `"tonemap"` for PQ / HLG / Dolby Vision input (and `--force` on an untagged file) or `"gamut"` for BT.2020 primaries on an SDR transfer, which is converted to BT.709 without a tone map (`--tonemap`/`--peak`/`--desat` do not apply); `notes` says which path was taken and why |
| `silent` | `join.py` (every run) | `[{index, path, peak_db, at, end}]`: inputs whose whole-file audio peak (volumedetect) is at or below `--silence-threshold` (default -50 dBFS) and that `--on-silent warn` (default) joined anyway, with a `notes` line; `at`/`end` are where the input sits in the output, in seconds (a transition overlaps its neighbours). An input named by `--allow-silent N[,N]` (1-based) is a planned pause: always joined, listed with `intended: true`, no warning or note, whatever `--on-silent` says. `[]` otherwise. `--on-silent fail` names them in the `kind: input` refusal's `problems` (reason `silent (peak -91.0 dBFS)`), `skip` lists them under `skipped`. An input with no audio stream is never silent; `verified` is unaffected |
| `short_segments`, `duplicates` | `join.py` (every run) | warnings, never refusals, and the join command is unchanged: `short_segments: [{index, path, duration}]` names each measured input shorter than 2 frames at the join's fps (an audio-only join: shorter than 0.05 s); `duplicates: [{path, indices}]` names a path (compared resolved) listed more than once — repeating a clip can be intended. `[]` when none; each non-empty one adds a `notes` line |
| `silent` | `waveform.py` (video mode) | `true` when the input audio's whole-file peak is at or below `--silence-threshold` (default -50 dBFS), which draws a flat line; `--on-silent warn` (default) renders it anyway with a `notes` line, `fail` refuses (`kind: input`) before ffmpeg runs. `false` when audible, `null` under `--dry-run` (nothing measured). `verified` is unaffected |
| `encode`, `preview` (unreleased, #576) | every re-encoding tool, `export.py`, `render.py`, `batch.py`'s rows | `encode`: the settings the last video encode ran with, read off its command line as `encoder` is (absent when nothing encoded video): `{codec, crf, preset, hw, policy}`, `crf` and `preset` `null` where the encoder takes none (ProRes, VideoToolbox, whose `-q:v` is in `commands`), `policy` `{locked, applied}` (the keys `FFMPEG_SKILL_ENCODE` set for this tool's own flags, the call not giving them) or `null` when the variable is unset. Two runs whose `encode` differs drifted. `preview: true` when `--fast` made the output a preview (absent otherwise): it is not a final |
| `encoder`, `hw`, `notes` | every re-encoding tool, `export.py`, `render.py`, `batch.py` (and its rows), `waveform.py` | `encoder`: the video encoder the last command ran (after any GPU→CPU fallback; under `--dry-run`, the planned one), `copy` for a stream copy; absent when no command encoded video. A tool that runs other tools reports its stages': `render.py` its stages and an executed plan's tool, `waveform.py` the title/caption stage that writes its file (its `commands` include that stage's). `hw` is present when the GPU (VideoToolbox; NVENC off macOS) was asked for (`--hw`, `FFMPEG_SKILL_HW=1`, or a stage or `batch.py` item that reported it), on `export.py` when `FFMPEG_SKILL_HW=1` is set but its delivery preset does not take it, and when an encode ran on VideoToolbox because the build has no `libx264`/`libx265`: `{requested, source: flag\|env\|auto, used, fallback, notes}`. `requested` says whether this run's encodes were asked onto VideoToolbox (`false` for that export, and for `source: "auto"`, where nobody asked: `notes` names the missing CPU encoder and the one that ran, and `--no-hw` is not offered as a remedy since there is no CPU encoder to go back to; a job VideoToolbox refuses there is a plain `kind: ffmpeg` failure, not retried), `used` whether the encoder that ran last is a GPU one, VideoToolbox or NVENC (`null` under `--dry-run`, which ran nothing, and when the tool encoded nothing itself: `batch.py`, whose top-level `hw` gathers its items' `requested`/`source`/`fallback`/`notes` while each `results` row carries the item's own `encoder`, and `hw`/`notes` when VideoToolbox was asked for), `fallback` whether a job VideoToolbox refused was re-encoded on the CPU, and `notes` why. Only a VideoToolbox failure (the encoder could not open, or its compression session failed) is retried on the CPU; any other failure is reported as it happened, once. Every VideoToolbox encode adds a top-level `notes` line: its quality is not CRF-equivalent (`--quality` / a preset's CRF maps to `-q:v` approximately), and `verified` stays what it is for every tool, the measured properties of the output. A `kind: ffmpeg` failure under `--hw` / `FFMPEG_SKILL_HW` carries `encoder` and `hw` for the command that ran last (a stage's, when `render.py`/`waveform.py` re-raise it); when the command itself failed inside the run (not a tool's own check afterwards, such as `cut.py`'s), its message also names that encoder |
| `transcription` | `caption.py --transcribe` (every `--mode`); inside `filler` for `silence.py --filler --transcribe` | `{routing, detected_language?, engine, model, language}`: the engine and model that made the transcript; `language` is the language the engine was told -- the one named (`--language`, `--filler-lang`), else the one auto's detector named -- and, when nothing was named, the language the engine decoded where it reports one (whisper.cpp's word-timing JSON, faster-whisper, openai-whisper's word-timing JSON), else `null`; `detected_language` is present when auto's whisper.cpp detector named one; `routing` says why `--engine auto` chose the engine (`"requested"` for a named engine), ending `, no Parakeet engine transcribed it` when auto chose Parakeet and a Whisper engine made the transcript after every Parakeet engine failed |
| `reencode_reason`, `segment_precision`, `least_exact_precision`, `start_snapped` | `cut.py` (every run) | `reencode_reason`: why anything was re-encoded, distinct values in first-seen order, `[]` for a clean copy: `requested` (`--accurate`), `codec` (`--codec`), `vfr`, `vfr_inconclusive`, `pcm_container`, `copy_failed`, `stream_lost` (the copy wrote no video or no audio: an MPEG-TS copy whose window holds no video keyframe, #367), `tolerance`, `concat_fallback` (a `--segments` join that could not stay a stream copy, which now also sets `reencoded: true` and `mode: hybrid`; it reported `copy` before). `segment_precision`: each `--segments` segment's precision (`null` for one segment); `least_exact_precision`: the least exact of them, on every run. Since 3.0.0 `precision` is the least exact segment's, equal to `least_exact_precision`, and `keyframe_snapped` equals `start_snapped` (2.x: `precision` was the whole run's, `packet` only when nothing re-encoded, and `keyframe_snapped` was `precision == "packet"`, a stream copy end to end; see "What 3.0 changed"). `start_snapped`: measured, `true` when a copied segment's picture starts more than one frame from its requested start (or its start could not be measured: an unknown start is never claimed exact), `false` when every start is where asked or everything re-encoded, `null` under `--dry-run`. `requested_segments`/`requested_duration` keep their meaning, the request clamped to the media's duration: a segment ended with the video (less than a frame of sound trimmed) shows in `duration_delta_seconds` and a `notes` line |
| `snapped_segments`, `copy_drift_large`; step `copy_span` | `cut.py` (a stream copy of video) | `snapped_segments`: `[[in, out], ...]`, one pair per segment on the source's clock, where the copy can land, from the source's keyframes: `in` is the keyframe it begins at (the first picture at or after the start when an MP4 edit list hides the pre-roll, so `in` is then the start), `out` the end keyframe of a `--segments` part on B-frame `.mp4`/`.mov`, else the requested end; read it against `requested_start`/`requested_end`/`requested_segments`. `null` for a re-encode, an audio-only copy and `--dry-run`. `verification[]` step `copy_span` holds the written picture's length (the container's, plus 0.05 s, where the format states no stream length) to the sum of the spans, within one frame plus the source's reorder depth per part (`provenance: input_premeasurement`); a miss is `ok: false`, `verified: false`, exit 0, the file kept, with a note suggesting `--accurate`. A copy whose in or out sits more than 0.25 s from the request (half the default `--tolerance`) also adds the warning `copy_drift_large` `{seconds, threshold}`. The older step `cut_total_duration` (a `--segments`/`--remove` copy's total against the request, within `--tolerance`, `provenance: user_specified`) stays beside it, and an audio-only copy has only that one |
| `caption_srt` | `render.py` | the SRT the captions stage generated from a `captions.text` cue file, delivered as `<output>.srt` beside the output and guarded with it before the first stage (an existing one is refused without `--overwrite`, an input is never replaced); the planned path under `--dry-run`; `null` with no such stage, captions from `srt`/`ass`, `--stop-after` before the export, or when it was not delivered: a `caption_srt_not_delivered` skip says why (`cached`: the stage came from `--cache`, which keeps its video only; `timeline_changed`: the export trimmed the delivery, so the cue times are not its own) (#510) |
| `compare_project`; step `compare_project` | `render.py NEW.json --compare-project OLD.json` (#442 phase 4) | `{project, reference, differences, expect_changed, expect_audio_changed, expect_removed, check, ok}`. The reference is OLD's own output, the previous render (refused when it is missing, and as `output_is_input` when it is the new output). Each project key that differs is mapped to check.py's declaration: a caption cue that changed (or every cue, when the captions' style changed or the cues are an ASS file) and an overlay or graphic entry whose definition or window changed are their own spans; `brand` and `template` are the whole picture, `audio` and `loudness` the whole sound, `export` both; a later `in` on the first clip and an earlier `out` on the last are removed spans of the previous render's time (and move every later cue and layer by the head's length, so one that moved with them is unchanged, while a video layer, a graphic that runs to the clip's end and a fading whole-clip overlay are changed; a cut under an `audio` block, a `loudness` stage or a normalising export is the whole sound); `output`, `check` and `chapters` change no frame. Any other difference (a clip added, removed or re-timed otherwise, `transition`, `silence`, `fit`, `frame`, `audiogram`, `snap`) is refused before the first stage, dry runs included (`error.reason: project_diff_not_derivable`, `details.not_derivable`): the check is never run against a guessed scope. After the last stage `check.py OUTPUT --compare REFERENCE` runs with the derived flags; `ok` is whether its `change_scope` and `audio_change_scope` rows passed, and `ok: false` fails the render (`kind: verification`, the file kept). Under `--dry-run` the declaration is reported and `check`/`ok` are `null` (a `check_dry_run` skip). It does not combine with `--stop-after`, `--export-timeline`, `--write-project`, a pack or a plan |
| `kept` | `batch.py` `results` rows | an item stopped by Ctrl-C/SIGTERM while its last step ran, when that step had already written a file at the final path that was not there when it started (`export.py --normalize` keeps its encode during the loudness pass): the path, on disk and unverified. `render.py` reports the same in its failure document's `output` and message: a stage that writes the delivery is watched (size, mtime, inode before it starts), and a file it left there is kept, while one it did not change is not claimed (#510) |
| `possible_reencode_reason` | `cut.py` (every run) | under `--dry-run`, the `reencode_reason` values a real run may still add to a plan of `mode: copy` or `smart` (then `hybrid` or `accurate`), since the dry run does not write or measure the output cut (a `--segments` dry run does read the source's packets, and judges each part against `--tolerance` from them): `copy_failed` and `stream_lost` on every planned copy, `tolerance` when a copied part is judged by its written length (a single segment, video or audio-only; a `--segments` part of a source with no B-frames, a Matroska/MPEG-TS part or an audio-only part; not under `--tolerance -1`), `concat_fallback` on a `--segments` stream-copy join, `smart_fallback` for `--smart`; a `notes` line says the same. `[]` in a real run and for a plan that already re-encodes (#510) |
| `edit_list`, `stored_preroll_seconds`, `av_start_skew_seconds`, `notes` | `cut.py` (every run) | `edit_list`: `true` only for a single-segment `.mp4`/`.m4v`/`.mov` stream copy, which by default since 3.0.0 keeps the MP4 edit list the copy writes (`--no-edit-list` restores 2.x's `-avoid_negative_ts make_zero`): the keyframe's pre-roll is stored but hidden, so the picture starts at `--start`. `stored_preroll_seconds`: with `edit_list`, the seconds decoded from the keyframe the copy's seek lands on (measured with the seek ffmpeg makes) up to the first presented frame; `null` otherwise. With an edit list a copy is judged by its video's length (a `notes` line says so when the container is longer), and one that starts where asked but ends past `--tolerance` re-encodes (`tolerance`) without a `lossless_alternative`. `av_start_skew_seconds`: the output's audio start minus its video start (`null` when either is missing or under `--dry-run`); on a stream copy, when it is more than max(2 frames, 0.1 s) away from the source's own audio/video offset where the copy's picture starts (the keyframe it began from; `--start` with an edit list), a `notes` line names `--accurate`, and the edit list for a single `.mp4`/`.mov` copy whose start snapped under `--no-edit-list`. A re-encode carries no such note. The skew is reported, never repaired. `notes`: what the run did that a caller should know, in plain sentences (`[]` when nothing) |
| `video.start_time`, `audio.start_time` | `probe.py` (and every `probe` block a tool returns) | where each stream starts, in seconds on the file's own clock (ffprobe's stream `start_time`; `null` when unknown). A video stream that starts after its audio, or the reverse, is how a lossless cut's A/V skew shows; `cut.py` reads them for `av_start_skew_seconds` |
| `cut_possible_reencode_reason` | `batch.py` `results` rows, under `--dry-run` | per `cut.py` call of the row, that call's `possible_reencode_reason` (`[]` for a call whose plan already re-encodes): what a real run may still re-encode a planned copy for; not on a row served from the cache (`cached: true`), whose calls were measured by the run that stored it. The dry run's summary line points at it (#510 review, #540) |
| `cut_reencode_reasons` | `batch.py` (and its `results` rows) | a row whose recipe ran `cut.py` lists each `reencode_reason` its `cut.py` calls named, once per call, beside `cut_reencoded`; the top level counts them across the folder (`{}` when no call re-encoded, `null` when no `cut.py` step ran) on a completed batch, as `cut_stream_copy` does: a failure document carries `results`, whose rows hold each row's reasons; a re-encoded call in a row served from a cache an earlier 2.x batch wrote, which recorded no reasons, counts as `unknown`. `cut_stream_copy` is unchanged |
| `vfr_check` | `cut.py` (a video input that could still stream-copy) | the sampled frame timing, `{heuristic: true, measured, method: "sampled", guard, windows, deltas}`; `measured` is `sampled_cfr`, `vfr` or `inconclusive`. `--vfr-guard average` (2.x's default) keeps the 2.x guard: a source whose nominal and average frame rates differ (`variable_frame_rate_suspected`) re-encodes as `--accurate` (reason `vfr`, stderr says "variable-frame-rate"), and only then is the timing sampled and reported, with a `notes` line naming `--vfr-guard sampled` when it measured `sampled_cfr`; the key is absent otherwise. `--vfr-guard sampled` (the default since 3.0.0) samples before every copy and re-encodes on `vfr` (reason `vfr`) or `inconclusive` (fewer than 20 intervals; `vfr_inconclusive`); `--vfr-guard off` samples and keeps the copy, with a `notes` line. Absent for audio-only input or output, `--accurate`, `--codec` and a pending `--dry-run` input |
| `join_check`, `segment_end_snap_seconds` | `cut.py --segments` | `join_check`: a video stream-copy join measured by demuxing, `{packets, expected_packets, max_step_seconds, audio_offset_ms, audio_parts_checked, ok}`. `expected_packets` counts the source's video packets from each part's start keyframe to its end (or the end of the video); `max_step_seconds` is the largest presentation step, `null` when `vfr_check` measured anything but `sampled_cfr` (a `--vfr-guard off` join of variable timing: count only), and each step at a join must be the step its parts predict within 1 ms. `audio_offset_ms`: per part, its sound's shift minus its picture's in ms (+ = sound late), from audio packets matched by CRC32 to the source stream shaped like the joined audio (FFmpeg's default selection may copy one other than `a:0`; an MPEG-TS source's AAC is hashed without its ADTS headers); `null` for a part with no unique match (digital silence, a periodic tone), and as a whole when the source has no audio or the video check failed. `audio_parts_checked` counts the measured parts. `ok` is the conjunction (count, steps, every measured part within 5 ms); `ok: false` means the join was re-cut (`concat_fallback`) and this is the failed measurement. `null` for a single segment, audio, `--dry-run`, any re-encode forced for every segment, a segment that re-encoded, or a join re-cut before a copy was tried (open GOPs, a later B-frame segment starting between keyframes, parts that differ, a concat error). `segment_end_snap_seconds`: per segment, the signed seconds its end moved to the keyframe the copied part stops at, the first at or after the requested end (`null` for a part that reaches the end of the video, a part of a source with no B-frames, cut to its requested end as in 2.5.1, or a Matroska/MPEG-TS part, which is not snapped); `null` as a whole unless the output is those copied parts |

Keys added in 2.18, all additive. They make a result carry what the VDC paper
(Verification-Driven Coding) calls the co-reported items: what was measured against what, how far,
from where the expected value came, and what was not measured.

| key | tool | what it holds |
|---|---|---|
| `verification[].property`, `expected`, `measured`, `delta`, `tolerance`, `provenance` | steps that measure a property (join's `duration`, loudness's `loudness`, export's `loudness`, every `streams` step) | the property measured, its expected and measured values, their difference, the tolerance applied, and where the expected value came from: `specification` (the platform table), `user_specified` (a flag), `independent_measurement`, or `input_premeasurement` (the input's own probe) |
| `verification[]` step `streams` | `cut.py`, `join.py`, `export.py` | the output's video/audio streams against the ones the input had and the operation was not told to drop (an audio extension drops the picture, a GIF the sound). A missing stream is `ok: false` with `missing`, so the result is `verified: false` (#367: a TS cut that lost its video) |
| `verification[].attribution` | any step with `ok: false` | `unresolved` until a tool knows whether the artifact, the reference, the measuring instrument or the expected value's provenance is at fault. A caller does not re-run on an unresolved failure: a re-run can hide which one it was |
| `unverified` | every writing tool `UNVERIFIED` names (`_common/emit.py`) | the output's properties this tool did not measure, e.g. `caption`'s `rendered_placement`, `sync`'s `lip_sync`. `verified` is about the measured properties only; a report that passes the verdict on must pass this list with it. The contract carries the same list per tool as `unverified_properties` |
| `audio_substituted` | `join.py` (video join) | the clips that had no audio stream, whose span of the join is generated silence; `notes` says the same |
| loudness `tolerance.tp` | `loudness.py`, `export.py`, and `check.py`'s true-peak row | the one dBTP margin every tool applies (`_platforms.TP_TOLERANCE_DB`, 0.1 dB); before 2.18 it was 0.1, 0.05 and 0.0 in the three tools |

Keys added in 2.20, all additive, from the same paper's baseline experiment (each was a length or a
silence a tool reported as fine while another measurement disagreed):

| key | tool | what it holds |
|---|---|---|
| `verification[]` step `duration` | `export.py` (a preset with a platform maximum, without `--allow-long`) | the written file's length against the maximum, measured as `check.py` measures it (the container's duration, `tolerance` 0). A length that cannot be read fails the step with `reason: not_measured`. The step verifies the trim `export.py` itself made; `check.py` reports the same table limit as guidance (WARN) |
| `verification[]` step `duration` (`property: audio_duration`) | `loudness.py` | the output's sound against the input's, to one AAC frame (at least 0.03 s): a levels pass changes no timing. A length that cannot be read fails the step with `reason: not_measured` |
| `inputs_duration`, `transition_shortening`; step `duration`'s `inputs_total` | `join.py` | the clips' own total and how much the transitions took out of it. `expected_duration` is derived from the transition the join applied, so it cannot show that on its own |
| `frame_rate`, `clip_frames`, `transition_frames` | `join.py` (video join; added after 3.6.2) | the join's rate as an exact fraction (`"30000/1001"`), the whole frames of it each clip holds (its sound is cut to the samples those frames last), and the frames each transition overlaps (`--duration` rounded to whole frames, at least 1; `0` for `--transition none`). Lengths and xfade offsets are counted in these frames, never in rounded seconds (#455, #468); `inputs_duration` and `expected_duration` are derived from them. A pending `--dry-run` input counts 0 frames |
| `audio_lead_seconds`, `audio_lag_seconds` | `join.py --audio-lead` / `--audio-lag` (video join, #675) | the J-cut or L-cut applied at every boundary, `--audio-lead`/`--audio-lag` rounded to whole frames of the join's rate (only the key of the flag given is present). `expected_duration` is the clips' sum less this per boundary, and `inputs_duration` / `transition_shortening` are left out because the cut, not a transition, took the time. Refused with `error.reason` `audio_cut_transition`, `audio_cut_copy`, `audio_cut_both_flags` or `audio_cut_too_long` (under one frame, or not shorter than a clip) |
| `tracks` | `audio.py --track` (#420) | one entry per audio stream of the written file, in order, the input's own sound first: `{index, file, title, language, channels, duration}`. `file` is the source; the other four are read back from the output (ffprobe's tags and channels, the decoder's count for `duration`, seconds), `null` where the file holds none or the length could not be counted; a dry run lists the names and languages asked, with `channels` and `duration` null. A `track_tags` step compares the names and languages asked with the file (`.mov` stores a language only from QuickTime's table, so one it does not keep fails the step), the `streams` step counts the audio streams, and a `track_duration` step with `reason: not_measured` says a length could not be counted. A track longer than the picture by more than a frame is kept whole and warned (`track_longer_than_picture`) |
| `margins` | `silence.py` | `{lead, tail}`: the seconds of each silence kept before speech starts (`--margin-lead`) and after it ends (`--margin-tail`); both equal `--margin` unless one is named. Absent under `--filler` with neither `--speech-aware` nor a sentence flag, which removes no silences |
| `silence_positions`, `sentence` | `silence.py --sentence-min-silence` / `--sentence-margin-tail` | per entry of `silences`, `sentence_end` when the transcript word before it ends in sentence-final punctuation, else `inside`; and `{min_silence, margin_tail, source, word_timings, sentence_end_words, silences}`. `sentence_end_words: 0` means the transcript had no such punctuation, so every silence used `--min-silence` and `--margin-tail` (warning `sentence_ends_not_found`) |
| `silence_kinds`, `silence_breakdown` | `silence.py` | per detected silence, `digital` (at or below -90 dBFS) or `below_threshold` (quiet sound under `--threshold`), and the count and seconds of each with the level that defines it |

Keys added after 2.21, all additive (#367 follow-up, and a report of a filename with a space that
lost 40 s of sound with no error):

| key | tool | what it holds |
|---|---|---|
| step `streams`'s `expected_count`, `measured_count` | `cut.py`, `join.py`, `export.py` | how many video and audio streams the output should have and has. These writers map one of each, so a count below the expected one is `missing`; `expected`/`measured` keep their booleans |
| `verification[]` step `stream_lengths` (`property: stream_end`) | `cut.py`, `join.py`, `export.py`, when the output keeps both picture and sound | where each stream ends (`ends`: start plus its own length, the DURATION tag in Matroska/WebM) and how far before the later one (`shortfall`). The inputs' own gap is allowed (`input_shortfall`, summed over join's clips; for cut.py only the gap inside the requested ranges) plus `tolerance` (`_common.emit.STREAM_LENGTH_TOLERANCE`, 0.25 s); a stream that ends earlier is named in `short` and fails the step. Ends, not lengths: a stream that only starts late is cut's start-skew note. An output length that cannot be read fails with `reason: not_measured`, and so does an output gap when an input's own stream length could not be read (`input_shortfall: null`: the gap may be the input's) |
| `verification[]` step `decode` (`property: decodable`) | `cut.py`, `join.py`, `export.py` | `frames`: per kept stream, how many frames ffmpeg decoded from the first `window` seconds (`_common.emit.DECODE_WINDOW_SECONDS`, 1 s) and from its last `window` before the stream's own end (the read starts `DECODE_SEEK_MARGIN_SECONDS`, 10 s, earlier so a seek past the last keyframe still decodes, but only frames still on screen in the window count; a tail with no frame is read once more from up to `DECODE_LONG_GOP_SECONDS`, 60 s, earlier, for a GOP longer than the margin). A stream with no frame at either end is named in `undecodable` and fails the step; one with no end time of its own (the container's is the longest stream's) has its tail `not_measured`, which fails the step without calling it undecodable. `join.py` runs it on an audio-only join too |
| `probe.start_time` | `probe.py` and every output probe | where the file's timeline starts (the container's start time; MPEG-TS starts at about 1.4 s). A `-ss`, a cut's `--start`, a time a tool reads or names on the picture alone (look.py, the review page's stills, scenes.py, check.py --levels) and the decode check's reads count from here (#766) |
| `probe.stream_counts` | `probe.py` and every output probe | `{video, audio}`: how many picture streams (a cover picture is not one) and sound streams the file carries |
| `probe.video.tagged_duration` | `probe.py` and every output probe | the video stream's DURATION tag in seconds (Matroska/WebM give no stream duration), as `audio.tagged_duration` since 2.20 |
| `probe.timecode` | `probe.py` and every output probe | `{value, drop_frame, source}` (added in 3.0.0): the source's start timecode, the first `HH:MM:SS[:;.]FF` `timecode` tag from the video stream, then a `tmcd` data stream, then the container. `drop_frame` is true for a `;` or `.` before the frames field; `source` is `stream:<ffprobe index>` or `format`. All three are `null` when nothing carries one; a malformed tag is skipped, not repaired |

Keys added after 2.21.1, all additive (requests on X: a map of what a silence cut removed, and a
pointer to cuts that may sit in a breath):

| key | tool | what it holds |
|---|---|---|
| `timemap` | `silence.py --timemap FILE` | the path the time map was written to (`.json`: `{kept: [{source_start, source_end, output_start, output_end}], removed: [{source_start, source_end, output_time}]}`; `.csv`: `type,source_start,source_end,output_start,output_end` rows, a removed row's output columns both its cut point). Output times are the sums of the ranges the render cuts on (with a picture each bound moved to its nearest frame time, never before 0; with sound alone the range as asked), unrounded until they are written to the millisecond, so no error adds up over many cuts. They are computed, not measured on the written file. Nothing is written under `--dry-run` |
| `cut_points` | `silence.py` (every run that cuts) | per cut, `{source_time, output_time, edge, rms_dbfs}`: the RMS level 50 ms either side of the cut on the source, the loudest channel (`null` for digital silence), `edge` `out` where the source is left and `in` where it is picked up; `filler: true` on an edge that sits on a removed filler word. The whole key is `null` when the source could not be decoded for the measurement (`cut_levels_unmeasured` warning): unmeasured, not silent |
| `cut_warnings` | `silence.py` | the `cut_points` (not filler cuts) whose level is within `silence.CUT_SOUND_MARGIN_DB` (10 dB) of `--threshold`: a breath or a word's weak tail may be cut there. A `cut_near_sound` warning names them. `verified` is unchanged: this is where to listen, not a measured failure |

Keys added after 2.22.1, additive (an agent muxing soft subtitles before a platform export found
the track gone and nothing in the result saying so):

| key | tool | what it holds |
|---|---|---|
| `non_av_streams` | `export.py` | the source's subtitle and data streams: `{kept: [{type, index, codec, language, output_codec}], dropped: [{type, index, codec, language, reason}]}` (`index` is the n-th stream of its type; `language` on subtitles). Read back from the written file; under `--dry-run`, as planned. A subtitle track is copied when the container holds it, else converted to the container's text track (`mov_text` in .mp4/.mov, SubRip in .mkv); a platform trim cuts it with the picture. `reason`: `write_failed` (the attempt that mapped it failed and the encode ran again without it; the error is in its `non_av_streams_dropped` fallback, whose `dropped` says data alone first, then subtitles too), `gif`, `not_in_output` |
| `dropped_non_av_streams` | `export.py` | `true` when `non_av_streams.dropped` is not empty (a `notes` line too), as on the tools that use `run_keeping_subtitles()` |

Keys added after 3.1.8, additive (delivery masters and versions, #417-#423):

| key | tool | what it holds |
|---|---|---|
| `alpha_mode`; `verification[]` steps `codec`, `alpha` | `export.py` alpha presets (`prores4444`, `prores4444xq`, `qtrle`, `vp9-alpha`, `hap-alpha`, `png-sequence`); `codec` also on `prores` and `dnxhr-*` | `alpha_mode`: `straight` or `premultiplied` (`--alpha-mode`). `codec`: the written codec, profile and pixel format against the preset's. `alpha`: the written file's alpha against the source's frame by frame (the mean alpha of a 64x36 copy of each frame), each within 2 of 255 (`comparison: {ok, paired, worst_delta, worst_frame}`; with a different frame count, a conformed variable-rate source, the mean and the most transparent frame, `paired: false`; `frames: {expected, measured}`, each `{mean, min, frames}`). A source without alpha is refused; a dry run decides on the pixel format and a VP9 stream's `alpha_mode` tag without decoding. A VP9 source is decoded with libvpx-vp9, and these presets stay on the CPU under `--hw` (a note says so) |
| `outputs`, `sequence`, `manifest`; step `frames` | `export.py --preset png-sequence` (#841) | `outputs`: the folder of frames (top-level `output` is null). `sequence`: `{frames, rate, start_timecode, pix_fmt, width, height}`. `manifest`: the folder's `manifest.json`, the same fields and `files: [{name, sha256}]`. `frames`: the written frame count against the source's. The frames are `<stem>_000001.png` ..., written into a hidden sibling folder and moved into place after the check; a folder that exists and is not empty is refused (`output_exists`) |
| `key`, `fill_sha256`; steps `key_fill_pair`, `key_level` | `export.py --preset key-fill` | the key file `{output (<out stem>_key.mov), identity, sha256, timecode}` and the fill's SHA-256. `key_fill_pair`: width, height, frame count, rate and the video streams' lengths equal on both; `key_level`: the key's level against the source's alpha over every frame. Both paths are guarded as outputs (not the input, not an existing file without `--overwrite`); the source's subtitle/data streams are reported in `non_av_streams.dropped` with `reason: key_fill`. `--max-mb` is refused |
| `versions`, `outputs` | `loudness.py --versions` | one row per target `{target, output, targets, result}` (top-level `output` is null) and the files written; each version's `loudness` and `duration` steps carry `version`, and `verified` holds only when every version met its own target. An empty list is refused; a `--plan` path that is one of the version files is refused (`output_path_taken`) |
| `crossfade`, `expected_duration`, `seam` | `loop.py` | `crossfade`: the fade in seconds, whole frames; `expected_duration`: the length asked for, checked by the `duration` step within 1.5 frames; `seam`: the first seam measured (`video_step` against `video_typical_step`, `audio_level_step_db`) |
| `guides` | `look.py --guides` | each outline drawn on the PNG (`action` 0.93, `title` 0.90 of the frame, or the `4:3` centre cut with its own); a frame (either clip under `--compare`) no wider than 4:3 refuses `4:3` |
| `comparisons` | `look.py --compare` | One `{output, input_seek, compare_seek}` row per PNG, with requested positions in seconds on each input's clock. Repeat `--compare-at` once per `--at` to give the right side separate times. Otherwise both sides use `--at`. A dry run reports the planned image paths and seeks. The tool leaves the visual match to the reviewer. |
| `levels`; row `legal levels` | `check.py --levels bt709\|ebu-r103` | `{standard, reference, bit_depth, legal {y, c}, window_seconds, frames, out_of_range_pct {y, u, v, chroma}, brng_pct, worst_frame {time, y_pct, chroma_pct}, min {y, u, v}, max {y, u, v}, windows [{start, end, ...the same}]}`: `legal` is the inclusive code range at the file's bit depth, the shares are percentages of samples (chroma: Cb and Cr together, at their own resolution), counted exactly per frame, and `brng_pct` is signalstats' BRNG (pixels with any component outside the fixed nominal range) |
| `legalize`; step `legal_levels` | `color.py --legalize bt709\|ebu-r103` (with `--to-sdr`, `--lut` or `--correct`) | `{standard, reference, legal, output}`: `output` is the `levels` document of the written file; the step fails (`verified: false`, status `completed`) when one frame keeps more than 1 % of its luma or chroma samples out of range after the encode, with a `legalize_residual` warning whenever any sample is out |
| `smart`; `mode` `smart`; `reencode_reason` `smart` / `smart_fallback`; steps `smart_frames`, `smart_packets`, `smart_decode`, `smart_params` | `cut.py --smart` | `{applied, parts [{segment, kind: reencode\|copy, start, end, frames}], reencoded_frames, copied_frames, matched, encoder, checks {frames, grid_worst_seconds, copied_packets_equal, frames_decoded_equal, time_base}, time_base}`: only the partial GOPs at the cut points are re-encoded (libx264 matched to the source's profile, level, pixel format, reorder depth, size, SAR and colour tags), the rest is the source's packets, and the output is checked against the source before it is moved into place. When it cannot be made or does not verify: `{applied: false, reason, reason_code}`, `mode: accurate`, the whole cut re-encoded |
| `keyframes` | `probe.py --keyframes-near T[,T...]` | per time `{at, window, keyframes, before, after}`: the video keyframes within `--keyframe-window` seconds, and the nearest of those at or before / at or after it (`null` when none is within the window; widen `--keyframe-window`). A failed keyframe read fails the run (kind `ffmpeg`) |

Keys added after 3.8.20, additive (#519):

| key | tool | what it holds |
|---|---|---|
| `picture` | `fit.py` with `--aspect`, `--width` or `--height` (not under `--dry-run`) | where the picture sits in the frame written, measured, not judged: `{measured, x, y, width, height, frame_width, frame_height, frame_share, scale, cropped {left, right, top, bottom}}`. ffmpeg runs the frame's own filters (the scale and pad, the blur graph with its background drawn black, or the scale and crop) on one white and one black frame of the source's displayed size and pixel format, ending in the written file's pixel format, and the picture is the rectangle where the two differ; no frame of the source is decoded, and `frame_width`/`frame_height` are the written file's. `frame_share`: the picture's area over the frame's (1.0 for `--fit crop`). `scale`: the picture's width over the source's displayed width (for `--fit crop`, the width it was scaled to before the crop), with a note when it is below 1 and no `--width`/`--height` was given. `cropped`: source pixels `--fit crop` cut on each side, each axis at its own scale (all 0 otherwise). `{measured: false, reason}` and a note when the measurement gave no frame of the written size. `subject_framing` stays in `unverified`: whether the subject is in the rectangle is still a look |

`export.py` emits the same `picture` object when a real export scales into a preset's fixed width and
height. `render.py` carries the fit and export reports in `stage_pictures` keyed by stage and exposes
the last sizing stage's report as `picture` when available. Each report's crop margins refer to that
stage's input. A cache entry replays geometry when it recorded a report. Dry runs omit both fields.
For these export and render results, `unverified` still includes `picture_content` and `subject_framing`.

`fit.py --fit crop` also reports `crop_check` after writing a crop with a discarded
margin. Its `basis` is `luma_motion_proxy`. The `verdict` is `ok`, `review`, or
`unmeasured`. The verdict is `review` when the aggregate or an individual sampled
point crosses the motion or detail threshold. The `crop_content_off_centre` warning
includes the affected axis, suggested anchor and `review_points`. `kept.start` and
`kept.end` are fractions of the displayed source along that axis.

Keys added after 4.8.0, additive (#547):

| key | tool | what it holds |
|---|---|---|
| `placement` | `caption.py --mode burn`, `overlay.py`, `graphics.py` (not under `--dry-run`) | where what the run drew landed in the frame it wrote, measured: `{measured, x, y, width, height, frame_width, frame_height, touches_edge, samples}`. The run's own filter graph is rendered over a black and a white frame of the written size at the instants the layer is on screen, and the box is the rectangle of the pixels the layer changed (outline, box and any opacity above a few percent included). One box per run: the union of the cues (`caption.py`, sampled at each cue's middle, at most 12 cues and always the longest) or of the template's four instants (`graphics.py`); the end of the fade-in for `overlay.py`. `touches_edge` lists the frame edges the box reaches: a layer cut by the frame and one flush with it look the same in the pixels, so it says where, not why. `{measured: false, reason}` and a note when no frame came back. A measured box removes `rendered_placement` from `unverified` (`legibility` stays); `render.py` does not pass it on and keeps `rendered_placement` |

Each `review_points` entry has `source_time` (the sample seek time in seconds),
`output_time_estimate` (the corresponding seek after trimming and retiming, or
`null` when the output frame rate or length is uncertain or the seek would fall after
the last frame's start), `signal` (`motion` or `detail`),
`motion_outside`, `detail_outside`, `centroid` and `suggested_anchor`. The times
are review positions for `look.py --at`. A sampling timeout counts as `unmeasured`.
`subject_framing` remains in `unverified`.

Keys added after 4.14.0, additive (#647):

| key | tool | what it holds |
|---|---|---|
| `zoom` | `fit.py --zoom in\|out` | the timed move as run: `{direction, from, to, start, end, anchor {x, y}, frame {width, height}}`, times in output seconds. After a real run, `check` compares the output's packets with the source's: `{measured: true, source_frames, output_frames, max_timestamp_drift, source_duration, output_duration, source_fps, output_fps, frames_match, timestamps_match, duration_match, fps_match}`, or `{measured: false, reason}` when the frame times could not be read or the run also trims, retimes or regrids the picture (`--duration` that changes the length, `--fps`, a variable-rate conform) |

Keys added for the alpha path beyond `export.py` (additive; the `alpha` step on an alpha source without `--keep-alpha` is the one change to an existing run, see below):

| key | tool | what it holds |
|---|---|---|
| `alpha_codec`, `alpha_mode`; step `alpha` (and, for `color.py --source-alpha-mode`, `source_alpha_mode` on the result and on the step: `straight` or `premultiplied`, #453) | `color.py --correct/--lut --keep-alpha`, `graphics.py --keep-alpha`, `overlay.py --keep-alpha`, `background.py --transparent` | `alpha_codec`: the alpha line written (`--alpha-codec prores4444` (default), `qtrle`, `png`, `vp9`; the output must be a container that holds it, `.mov`/`.mkv`, `.mov` for qtrle, `.webm`/`.mkv` for vp9). `alpha_mode`: `straight` or `premultiplied` (`--alpha-mode`). The line keeps the source's colour tags and converts no matrix, as `--codec prores` does (an RGB source that is neither HDR nor BT.2020, on a `prores4444`/`vp9` line has no matrix to keep: it is converted to BT.709 and tagged so; an HDR or BT.2020 one is not: FFmpeg's own conversion makes its YUV, as before); `--codec` and `--keep-alpha` together are refused, and `--hw` leaves the line on the CPU. `alpha` step: `written {codec, pix_fmt, alpha_plane}` read back, `frames {expected, measured}`. `color.py`: the alpha is split off before the grade and merged back, so the written alpha must equal the source's frame by frame within 2 of 255 (`comparison {ok, paired, worst_delta, worst_frame}`). `graphics.py`/`overlay.py` (`property: alpha_at_least_source`): drawn layers add coverage, so every written frame's alpha must be at or above the source's within 2 of 255, the stream must store an alpha plane, and the output must not have turned opaque in every frame the source was transparent in (`reason`: `alpha_below_source`, `no_alpha_plane`, `opaque_everywhere`). `background.py --transparent`: every frame's alpha read back as 0 (`provenance: specification`). `--keep-alpha` on a source with no alpha plane is refused (`kind: input`) |
| `alpha_dropped`; step `alpha` with `reason: alpha_dropped` | `color.py --correct/--lut/--to-sdr` (and `--retag` when its copy falls back to a re-encode), `graphics.py`, `overlay.py` without `--keep-alpha` | on a source whose alpha is used (a frame below opaque; measured, streamed frame by frame, only when the source stores an alpha plane or a palette, so an opaque source runs and reports exactly as before; a stored plane whose alpha cannot be read counts as used and a kept step on it fails with `reason: source_alpha_unmeasured`; a VP9 source or layer with alpha needs the libvpx-vp9 decoder, `error.reason: decoder_missing` without it): the output's opaque line drops it, so the `alpha` step fails (`attribution: artifact`, a `hint`, an `alpha_dropped` warning) and `verified` is false. `--drop-alpha` says an opaque output is wanted: no step, `alpha_dropped: true` and a note. An `overlay.py --video` layer with alpha keeps it: a VP9 one is decoded with libvpx-vp9, an RGB one (qtrle, PNG) is converted to BT.709 with its alpha plane |

Per-tool keys added after 2.10.11 ("nothing happens silently"), all additive:

| key | tool | what it holds |
|---|---|---|
| `font_used` | `overlay.py --text`, `graphics.py`, `caption.py` burn mode, `grid.py --label auto` | the font face the text was drawn with: `{asked, file, family, how, substituted, via?, fonts_dir?}`. `file` and `family` name that one face: drawtext (`overlay.py`, `graphics.py`, `grid.py`) draws every glyph from it (a glyph it lacks is its missing-glyph box), while libass (`caption.py`) draws a glyph it lacks from another face, which is not recorded. `how`: `font_file` (the caller's file), `script` (picked to cover the text's script), `resolved` (the asked family resolved to a file by `fc-match` or the Windows Fonts folder; for libass, the file fontconfig picks for the family), `by_name` (no file resolved: ffmpeg or libass look the family up themselves, `file` null), `fonts_dir` (`caption.py`: `--fonts-dir` is searched for the asked family, read with `fc-scan` among the folder's own files, not its subfolders, only faces with `%{outline}` true are candidates (a missing or unreadable field names no file), matched as libass matches a name: the family (name ID 1), or the full name of a TrueType face or the PostScript name of a CFF or Type 1 one. `file` names the folder's face in exactly the asked style (upright, weight 400, or 700 with `--bold`), or the face whose full or PostScript name was asked: libass takes such a face first, and an installed copy that ties is the same family and style, so the face drawn may be that installed copy. `file` is null, with a note, when the folder holds the family only in other styles (libass picks among those and the installed faces by its own scoring; not measured) or when the folder could not be read. A literal miss also reports `file: null`, `how: fonts_dir` and the family as asked: libass may select a directory face through a fontconfig alias, so the face is not established (`substituted: false` is not a measured absence of substitution)), `ass_styles` (`caption.py --ass`: the file's own styles name the fonts). `substituted: true` -- the file is not the asked family (a Windows machine without it gets a CJK system font or Arial; fontconfig answers every name) -- is also a `font_substituted` fallback; `false` when the file is the asked family; `null` wherever `file` is null (no face was established, so nothing was measured: `by_name`, `ass_styles`, an unresolved `--fonts-dir`) |
| `windows`, `windows_failed` | `cropdetect.py` | the sampled windows and how many ffmpeg could not decode (skipped; a `cropdetect_windows_failed` warning when above 0). Every window failing stays a `kind: ffmpeg` failure |
| `drift_skipped_reason` | `sync.py --fix-drift` (top level for one SOURCE, and in each `sources` entry) | why the drift correction was not applied: `too_short` (no tail window far enough from the head) or `low_confidence` (the tail did not correlate); `null` when it was. Also a `drift_correction_skipped` entry under `diagnostics.skipped` |
| `ass_shifted`, `ass_unshifted`, `ass_malformed` | `caption.py --ass` (inside `caption`) | with `--offset`: the Dialogue lines moved, and those whose timestamps could not be read (copied as they were); every run: Dialogue lines that could not be read (too few fields, an unreadable start/end) and are not counted as cues. A count above 0 is a warning |
| `matched_untimed`, `matched_too_long` | `silence.py --filler` (inside `filler`) | listed words that were not cut: no usable timing in the transcript (also a `filler_words_untimed` warning), or longer than a filler (`FILLER_MAX_WORD`, a held vowel) |

`caption.py --transcribe` and `silence.py --transcribe` (with `--filler` or a sentence flag): when a local speech engine ran
and produced no cue (for `--filler`: a Whisper transcript with no text at all; text without word
timings is a build without them, refused as such), the refusal is `"<engine> found no speech in
<input>"` with `kind: input`, `reason: "no_speech"` and `engine` in the failure document (the
three ASR reasons below are in `error.reason` too, with `error.details`) — distinct from the "no local
speech-to-text engine found" refusal, which now only means no engine was found. When `--engine
auto` found engines and none transcribed, the refusal is `kind: input` with `reason:
"engine_failed"` (one ran and failed) or `"english_only"` (the only engines found were Parakeet
engines auto passed over for a language that is not English), `engine` (the first one it names)
and `engines: [{engine, reason, detail}]`, where `detail` carries an engine's own error line. A
named `--engine` that is not installed is `kind: missing_tool`; one that is installed and failed
is `kind: input`, `reason: "engine_failed"`, with `engine` and `detail`. Since 3.1.0 the "no local
speech-to-text engine found" refusal itself is `kind: missing_tool` with `reason:
"asr_engine_missing"` (it was `kind: input`): a missing dependency, like a named engine that is
not installed.

An ffmpeg run that fails keeps `kind: ffmpeg` and exit code 1, and since 3.1.0 carries
`error.reason` and a `hint` when ffmpeg's own message names a cause a caller can act on
(`_common.runner.FFMPEG_FAILURE_CLASSES`): `disk_full` ("No space left on device"),
`encoder_missing` and `filter_missing` (`details.name`; the build lacks it, `doctor` says how to
get one that has it), `input_incomplete` ("moov atom not found", "File ended prematurely", or
MOV/MP4's offset-specific "partial file", even with exit 0; missing media cannot be rebuilt)
and `input_unreadable`. Explicit copy repair still measures damage without this refusal and
writes the available part for editing if the input's index survives.
After 3.8.4 an ffmpeg
command a tool runs through `run()` that names an encoder (`-c:v`/`-c:a`/`-c:s` and their
spellings, after the last input, for a stream kind the output keeps: not one `-an`/`-vn`/`-sn`
drops or no input file carries) or a filter (`-vf`, `-af`, `-filter:v`, `-filter:a`,
`-filter_complex`, `-lavfi`) the build's own list lacks is refused with that same `kind`, `reason`
and `details.name` before ffmpeg runs, under `--dry-run` too
(`_common.runner._check_build_components()`). Not checked: a measurement pass run through
`run_analysis()` (`loudness.measure()` and its loudnorm filter, for one: a pass that reports its
own failure carries ffmpeg's `reason` after the run, `ffmpeg_failure_extra()`), a VideoToolbox or NVENC encoder,
a `-filter_complex_script` or lavfi input, an explicit `-map` selection, and any command when the
list could not be read (that refuses nothing). A tool that copies the
source's subtitle and data streams retried the whole encode without them after any failure; it
now retries only when the source has such a stream and the failure is none of these.

`check.py` also gains an informational `subtitles` row on **every** platform:
`PASS` when every soft subtitle stream carries a language tag, `WARN` when one
does not (or when there are none). Like `channels` and `chapters` it is never
counted in `failed` — no platform refuses a delivery over it.

The MCP `audio` tool publishes `voice` as `{"type": "string", "enum": ["light",
"medium", "strong"]}`. A client that still sends the 1.12 boolean `{"voice":
true}` keeps working: `true` emits the bare `--voice`, which is `medium` — the
chain the flag has always produced. Send the string when you can; the boolean
is accepted at runtime and means `medium`.

Success (`exit 0`): one document matching `output_schema`, always with
`status: "completed"`, `output`, `dry_run`, `commands`, and `probe` of the output when a
file was written. `probe` prints its measurement document directly.

Every writing tool also reports what it verified itself (1.7): `verification` lists the
steps (`{"step": "probe", "ok": true}`; `loudness` with the measured and target values for
`loudness.py` and the platform presets of `export.py`; `check` with the platform for
`render.py`; `color_tags` with the tags ffprobe read back for `color.py --retag`, which fails
with `kind: verification` when they are not the requested ones), and `verified` is `true` only when the artifact was written, probed and every
listed step met its target. A `--dry-run` document has `verified: false` and an empty list.
`export.py` whose written file misses the platform's loudness spec stays `completed` (the
file is valid) with `verified: false` and the fix in `notes`, so a caller keys on one field.

Success is decided by `verify_output` in `_common` (`scripts/_common/probe.py`), not by the
ffmpeg exit code alone:
the file must exist, be non-empty and give ffprobe at least one stream. A tool that ran
ffmpeg successfully but has no usable artifact fails with `kind: output` (a 0-byte file is
removed so a later step cannot mistake it for a result).

Failure (non-zero exit; 127 when ffmpeg/ffprobe is missing, 2 for a command line argparse
refuses, whose usage text and `try:` line stay on stderr): the message on stderr as
before, and, when `--json` was given, on stdout:

```json
{"status": "failed", "exit_code": 1,
 "error": {"kind": "input | ffmpeg | output | missing_tool | timeout | verification | interrupted | internal", "message": "...",
           "code": "INPUT_INVALID | DEPENDENCY_MISSING | FFMPEG_EXECUTION_FAILED | OUTPUT_INVALID | TIMEOUT | VERIFICATION_FAILED | INTERRUPTED | INTERNAL_ERROR",
           "retryable": false,
           "hint": "optional: what to change", "reason": "optional, on a refusal: a code from error_reasons",
           "details": {"path": "optional, with reason: the facts the message is written from"}},
 "commands": ["ffmpeg ..."]}
```

`message` carries the script's own reason (missing input, ffprobe failure, the last
stderr lines of ffmpeg, the verification that failed); an optional `error.hint` names the
flag change that would make a retry meaningful (never a diagnosis of the media); `commands` lists what was planned
or run so the caller can retry or report without re-deriving the command (a line that names a file
the tool wrote for the run and removed when it exited, such as a concat list, is a record of it); `kind: ffmpeg`
failures add `ffmpeg_returncode` (ffmpeg's own exit code; the process exits 1). `kind: internal`
is a defect in the tool, an exception it did not catch: the message names the exception and the
files the run wrote and left on disk, the traceback is on stderr, and the process exits 1. `code` is a
purely additive, statically-mapped relabelling of `kind` (never a new distinction `kind`
doesn't already make) for a caller that wants a stable enum instead of matching `kind`
strings. `retryable` is currently always `false`: none of the kinds are distinguishable
today from a deterministic failure that would fail identically on a blind retry, so nothing
here claims otherwise until real exit-code/stderr sniffing exists to back that up.

For single-file video delivery presets other than GIF, `export.py` exits nonzero if an
expected A/V stream is missing or the expected video codec (for an editing master also its
profile and pixel format), enabled preset dimensions, fixed
preset fps, preset duration cap or `--max-mb` limit fails verification. The JSON result reports
`kind: verification`, `verified: false`, the retained file and the failed steps. Plain mode
reports the error on stderr. A failed loudness step is advisory for export and sets
`verified: false` in JSON. Dry runs finish without post-export assertions.

What a post-export check does when the written file does not match the request (#620), by
property. A check fails (`verified: false`; `export.py` and `join.py --copy` also exit 1 with
`kind: verification`, the file kept) when the property is one the caller named or the tool planned
and it can state: the streams present, the video codec, a fixed frame rate, the frame size, a
duration cap or `--max-mb`, a copy's length against the span its keyframes allow. It warns (a
`notes` line or a `diagnostics.warnings` code, `verified` unchanged) when the file is what was
planned but not what was asked: a copy's in or out moved more than 0.25 s from the request
(`copy_drift_large`). A loudness miss is the one advisory step that still sets `verified: false`
(`export.py`, exit 0).

| Tool and mode | Duration is judged against | A miss |
|---|---|---|
| `cut.py` stream copy, one range or `--segments`/`--remove` of video | the sum of the keyframe-derived spans (`snapped_segments`), one frame plus the source's reorder depth per part (`copy_span`); a `--segments` total is also held to the request within `--tolerance` (`cut_total_duration`) | `verified: false`, exit 0, file kept (the file is valid and `--accurate` is named); a single copy past `--tolerance` of the request is still re-encoded before it is judged |
| `cut.py` audio-only `--segments` copy | the requested length, within `--tolerance` (`cut_total_duration` only) | `verified: false`, exit 0, note |
| `join.py --copy` | the clips' summed lengths, `0.05 s` per clip plus one frame, and every video packet counted | exit 1, `kind: verification`, `error.hint` drops `--copy` |
| `export.py --preset copy` | the preset's own maximum only (a copy has no `--start`; `--duration S` ends on a packet at or after S and is not judged) | exit 1 only for a missing stream, codec or cap |

`fit.py --duration` refuses an implicit speed factor above 1.15 or below 1/1.15
with `error.reason: fit_method_required`. Choose `--method speed` to retime or
`--method trim` to trim. For stretching, `--smooth blend` and `--smooth interpolate`
also express a choice to retime. A large retime that proceeds reports
`large_speed_change` in `diagnostics.warnings`. The warning and refusal details
carry `factor`, `threshold`, `source_duration` and `target_duration` (seconds).
These rules also apply to dry runs with a known source duration. A pending source
is checked when its duration can be read.

A refusal also carries `error.reason`, a stable snake_case code for *why*
(`contract --json` → `json_output.error_reasons` lists them: `output_exists`, `output_is_input`,
`output_is_directory`, `output_dir_missing`, `output_dir_not_writable`, `output_locked`,
`output_container_codecs` (a `.webm` or `.mxf` output for an H.264/HEVC or AAC encode, which those containers cannot hold, an `.mpg`/`.mpeg` output for an AAC encode, which MPEG-PS cannot hold, an `.avi`, `.wmv` or `.asf` output for an H.264/HEVC encode or a stream copy of B-frame video, whose presentation times they do not store, or an `.flv` one, where a seek to the start of B-frame video fails),
`media_path_is_url` (`subfile,...:` included), `media_path_is_playlist` (an HLS, DASH, IMF or ffconcat playlist given as media, DASH and IMF told by content whatever the file is called), `media_path_has_line_break` (a path with a line break, which a concat list cannot hold), `path_outside_roots` (an input or output outside the directories `FFMPEG_SKILL_ROOTS` names, see [Invocation](#invocation)),
`output_looks_like_option` (an output starting with `-`, other than `-` for stdout), `output_extension_missing` (a media output with no file extension, which leaves ffmpeg no container to choose), `output_extension_unknown` (a media output whose extension this ffmpeg build maps to no muxer, such as `out.xyz`, with no `-f`), `output_extension_unsupported` (a `.wma` output the run would encode into; `.wma` is written only as a stream copy of WMA sound), `output_extension_audio_only` (an audio-only extension such as `.wav` or `.m4a` for a run that writes a picture), `output_path_taken` (two files one run writes share a path), `media_path_not_a_file` (a FIFO or device as input), `input_is_directory`, `input_empty` (0 bytes), `input_not_media` (ffprobe cannot read it as media) and `input_permission_denied` (the file, or a directory on the way to it, is not readable by the user; a path that is not there stays "input not found"), `still_unreadable` (a file with an image name that ffmpeg cannot decode as one; for `sequence.py`, a frame of the sequence that does not decode, when its decode check completes; when the check cannot be made a note says so and the encode runs), `silence.py --timemap`'s `timemap_path_taken`, `join.py --copy`'s `join_copy_mismatch`,
`render.py`'s `plan_*` reasons, `--codec av1`/`prores`'s `encoder_missing` and
`encoder_list_unreadable`, and `--transcribe`'s `asr_engine_missing`, `no_speech`, `engine_failed`
and `english_only`), and `error.details`, the facts the message is written from, so a
caller never parses the prose:

```
"error": {"kind": "input", "message": "refusing to overwrite existing output 'out.mp4': ...",
          "code": "INPUT_INVALID", "retryable": false, "hint": "pass --overwrite, or choose another -o path",
          "reason": "output_exists",
          "details": {"outputs": [{"path": "out.mp4", "resolved": "/abs/out.mp4", "size": 48213, "mtime_ns": 1729660000000000000}]}}
```

A tool that runs another (`render.py` stages and plans) forwards the child's `reason` and
`details` in its own `error`. Both are absent on a failure that is not a refusal, like `hint`.

A `timeout` or `interrupted` failure exits 124, or 130/143, whether the tool or a child tool it ran
was stopped (`export.py --normalize`'s loudness pass, `render.py`'s stages, check, executed plan and
pack destinations, `waveform.py`'s title and captions pass the child's code on). Its message ends "nothing was written" only when
that is so: once a tool has written its deliverable and runs a further step on it
(`export.py --normalize`, `render.py`'s chapters and check stages), the message names the file,
says it is kept without the step that was stopped, and the document carries it as `output`
(3.1.6, #415).

**Source carry-over.** Every tool that writes a media file compares what its first input carried
besides the picture and the sound with the file it wrote, and says so in `source_carry:
{kept: [...], dropped: [...]}`. The items are `subtitles`, `chapters`, `cover_art`,
`audio_channels` (a surround source only: more than two), `attachments` (Matroska attached files,
such as the fonts of a subtitle track; only a Matroska output holds them), `video_streams` (a
source with more than one playable picture: the tools write one), `creation_time`,
`audio_language` and `timecode`. A timecode is compared by its value: it is kept when the written start timecode
labels the frame the output starts on, which is the source's own label or, where the tool moved
the picture's start (`cut` from a later frame, `fit --method trim`, `sync --trim-second`, a
`render.py` clip with an `in`), the label of the source frame the output now starts on. A join of
several ranges (`cut --segments`, `--remove` leaving two or more) writes no start timecode, since
no single start labels the frames after the first join. The key is present only when the source
had at least one of them, so a result for a plain source is unchanged. It is absent under `--dry-run`, for a still or GIF output, and when two
or more inputs have a picture or sound (which one's items the output should carry is the tool's
choice); a subtitle track of an input whose picture such an output shows (`sync`, `multicam`, `grid`, a render of
several clips) is still said, by the `source_items_dropped` warning with the inputs it was in as `paths`. `render.py`, whose stages run as their own tools, compares a project whose clips are all
one file, with no music, replacement or effects track and no video layer, with that file; its
timecode counts as kept when every stage that compared it kept it. An item bound to a stream the output does not have at all is not compared (a sound-only
extract has no subtitle track to lose). It is a report, not a check: `verified` does not depend on
it. A dropped `subtitles`, `chapters`, `cover_art`, `audio_channels`, `attachments` or
`video_streams` also records one
`source_items_dropped` warning and a notes line; a subtitle track the tool already reports through
`dropped_non_av_streams` is not warned about twice, and a lost tag is listed without a warning.

**Diagnostics.** What a run decided on its own -- a warning, a fallback it took, a step it
skipped -- is recorded as it happens (a stderr line too) and lands in the document as
`diagnostics: {warnings, fallbacks, skipped}`, each entry `{code, message, ...facts}`; it is
present on success and failure documents alike, only when one list is not empty, and an entry a
`render.py` stage reported carries `stage`. `contract --json` → `json_output.diagnostic_codes`
lists every code with its bucket and meaning (a test reads every `warn()`/`record_fallback()`/
`record_skip()` call against it). Among them: the runner's `odd_dimensions_scaled_even` (an encode
re-run with an even scale, or broll.py's odd-sized A-roll scaled even up front; the frame loses a
row or column), `non_av_streams_dropped` (with the
failed attempt's error and `dropped`, the stream types the retry leaves out, beside `dropped_non_av_streams`), `measurement_input_pending` (skipped: a
dry-run measurement of an earlier stage's output), `ffmpeg_list_unreadable` (`ffmpeg -encoders` or
`-bsfs` could not be read; what needed it names the read failure, not a missing encoder) and
`timeout_env_invalid` (an `FFMPEG_SKILL_TIMEOUT` that is not a number, read as the 1800 s default, or is
negative or above 500000 s, read as 0, no limit; a negative or too-long `--timeout` is refused instead, `kind: input`);
`av1_encoder_libaom` and `crf_clamped`; `font_substituted` (with `font_used`); `drift_correction_skipped`
(with `drift_skipped_reason`); `cropdetect_windows_failed` (with `windows_failed`);
`ass_lines_unshifted` / `ass_lines_malformed`; `timeline_parse_failed`; and every `warning:` line a
tool used to print to stderr only (emoji fallbacks, silent or short inputs, memory-heavy jobs,
`--strip-dovi` without Dolby Vision, `render.py`'s frame-from-preset and `--normalize` defaults).
`render.py`'s plan, check and cache records (`check_dry_run`, `check_output_unparsed`, `cache_entry_damaged`, ...),
`export.py`'s `loudness_not_measured`, `loudness_outside_spec`, `colour_not_converted`, `size_over_limit` and `repair_incomplete`, `export.py` and `fit.py`'s `picture_small_in_frame`, `color.py`'s `legalize_residual`, `multicam.py`'s
`camera_not_started`, `report.py`'s `report_section_missing` and `batch.py`'s cache records
(`batch_cache_reset`, `batch_cache_output_changed`, ...) are listed there too. Every one of them
still prints its stderr line; the record is additive.

**A result that is not the one asked for says so.** `verified` is the conjunction of every
`verification` step, and a tool that runs others counts theirs: `render.py` lists each stage's own
steps beyond its intermediate's probe, tagged with `stage` (a cached stage's as the cache recorded
them), and its `notes` carry each stage's notes prefixed with the stage's tool, so an export that
missed its platform loudness leaves the render `verified: false`. A step that could not be
measured is a failing step with a `reason`, never an absent one: `export.py`'s unreadable loudness
is `{step: loudness, ok: false, reason: not_measured}` with `loudness.measured: false`, and
`report.py` lists each section it built (`loudness`, `compliance` with `passed`,
`contact_sheet`), one it could not with `ok: false` and the child's `reason`/`message`. A
deliberate change of result is a field: `export.py`'s `trimmed: {from, to}` when a platform
maximum cut the clip, `multicam.py`'s `cuts` naming the camera rendered (camera 0 where the one
asked for had not started, with a `camera_not_started` fallback). `batch.py` keeps `ok` as "every
step completed" (a spec miss is `completed` + `verified: false`, not a failure) and adds `verified`
and `unverified: [{step, tool, failed}]` to each row, one `item` verification step per row, a
failed row's `error: {step, tool, kind, message, code, reason, details, hint, exit_code}` from the
failing step's own document, and `cache_miss` when a cache entry was not served because its output
changed or could not be checked; an interrupted batch has a row for every input
(`interrupted: true`, or `skipped: "interrupted"` when it had not started) and `total` counts them
all; under `--watch` a source that has not settled since the previous poll is `skipped: "settling"`
(`ok: false`, not cached) and processed on a later pass. `verify.py`'s steps keep the tool's `kind`, `reason`, `message` and `exit_code`, and the steps
that do not apply are listed under each file's `skipped` with a reason.

**Audit log.** Events a later reader must be able to reconstruct are appended as JSON lines,
`{ts, tool, event, pid, plan_sha256, details}` (`plan_sha256` on plan events): `plan_rejected`,
`lock_takeover`, `output_unlocked`, `output_is_input_refused` when a log was named,
`cache_entry_damaged` (`render.py --cache`) and `batch_cache_reset`. The file
is `render.py --audit-log FILE` when given; otherwise a refused plan's `<plan>.audit.jsonl` next
to the plan, a lock event's hidden `.<output>.ffskill-audit.jsonl` beside the output, and a cache
event's `.ffskill-audit.jsonl` in the cache directory or the batch's `output_dir`. Nothing
is appended under `--dry-run`. A record that cannot be written is a `diagnostics.warnings` entry
(`audit_log_unwritable`) and never fails or blocks the run; the refusal's `details.audit_log`
says `{path, written}` either way.

**Usage record (#689).** A separate, local, opt-in record of how the tools are used
(`execution.usage_record`). `FFMPEG_SKILL_USAGE_LOG` unset, empty or `0` (the default) writes
nothing anywhere; `1` appends to `ffmpeg-skill/usage.jsonl` under `$XDG_STATE_HOME` (default
`~/.local/state`; `%LOCALAPPDATA%` on Windows); an absolute path appends to that file. Every run of
every tool appends one JSON line at exit, dry runs, refusals and argument errors included, with
exactly `{tool, version, status, kind, reason, flags, seconds, ffmpeg_major}`: `status` is
`completed` or `failed`, `kind` and `reason` are the failure's `error.kind` and `error.reason`
(`kind: usage` for a command line argparse refused, `internal` for a traceback), `flags` the option
names given as the tool defines them (an abbreviation as the option it stands for, an unknown
option left out), sorted, and `ffmpeg_major` the FFmpeg major the run read (`null` when it read
none). No value, positional, path, file name or text is ever in it. A log path that is not
absolute, is outside `FFMPEG_SKILL_ROOTS` when that is set, is a path the command line names, or
is not a regular file is judged before the run and not written: a `diagnostics.warnings` entry
(`usage_record_refused`, `why` the code). An append that fails at exit, or a log that turns out to
be a file the run read or wrote, is one stderr line starting `usage record:`, since the document
is already printed. Either way the run's document and exit code are unchanged. `python3 scripts/_contract.py doctor --usage` prints the counts as JSON (the file's
path on stderr only). Nothing is sent anywhere. The audit log above is a different file and is
unchanged.

## MCP relationship

`mcp/server.py` is a transport. It holds no tool table and no schema of its own:

```
argparse parser  →  ToolSpec.input_schema  →  contract  →  MCP tools/list inputSchema
```

At start-up the server builds the ToolSpecs (`_contract.build(detect=False)`) and
derives each `tools/list` entry with `_contract.mcp_tool`: the name is the ToolSpec
name, `description` is the ToolSpec's own one-line description (unchanged from the
CLI's `--help` first line), the order is the contract's sorted order, and `inputSchema` is
`_contract.mcp_input_schema(ToolSpec)`. The structured-arguments note that explains how to
call a tool (`_contract.MCP_STRUCTURED_NOTE`) is server-wide, not per-tool: it is sent once,
in `initialize`'s `instructions` field, rather than appended to every description (1.20.0).
`tools/call` maps structured arguments to
argv with the ToolSpec's `mcp.positional` and `mcp.argument_exceptions`. A new
public script, a removed one, or a changed parser therefore changes the MCP surface
with no edit to `mcp/`; `tests/test_contract.py` proves this by copying the skill,
adding, removing and editing scripts, and reading `tools/list` again.

A `tools/call` request can opt in with `params._meta.progressToken` (string or
integer). `notifications/progress` echoes the token and carries a strictly
increasing notification count as `progress`. Its `message` reports the current
FFmpeg step's percent and estimated time remaining when the step knows its
duration, or media seconds processed otherwise. Each step has its own clock, so
the server omits an overall `total`. Updates arrive before the final response,
at most twice a second. Dry runs and calls without a token have no updates.

### Translation, and what JSON Schema cannot say

| ToolSpec.input_schema | MCP inputSchema |
|---|---|
| `properties.<dest>.type / enum / default / description / items` | copied as is |
| `properties.<dest>.cli`, `.common` | dropped (ffmpeg-skill-only keys) |
| `positional` | same properties, passed by name; description gets a `(positional N)` prefix |
| `required` | `required` of the structured branch |
| `mutually_exclusive` groups | `allOf: [{not: {required: [a, b]}} …]` for every pair |
| `one_of_required` groups | `anyOf: [{required: [a]}, …]` |
| raw `argv` compatibility | an `argv` array property; top-level `anyOf: [{required: [argv]}, <structured branch>]` |
| `additionalProperties: false` | kept |

Two things are documented rather than encoded, because JSON Schema has no way to
express them: when `argv` is present every other key is ignored (stated in the `argv`
description), and MCP has no notion of positional order, so positionals are named
properties whose order is only informative. `%(default)s` help interpolation is
already applied when the ToolSpec is built.

The `tools/list` document is deterministic (byte-identical across processes and
identical to the translation of `contract --json`), which the tests check.

No `inputSchema` lists `json` or `progress`: they are transport flags `mcp/server.py` sets
itself -- it appends `--json` for every tool but `look` and `probe` -- rather than arguments a
caller chooses. 1.10.0-1.26 listed them unless `FFMPEG_SKILL_MCP_LEAN=1`; 2.0 leaves them out for
good (see "What 2.0 changed"). A client that still sends either is not refused: the server maps
it like any other key.

### Annotations: read-only means it writes no file

Each `tools/list` entry carries MCP `annotations` (`_contract.mcp_annotations`). `readOnlyHint` is
true for the three tools that write no artifact: `probe`, `check` and `cropdetect`. On the CLI
they still take `--plan FILE` and `--overwrite` like every tool. Over MCP the two property names
stay in their `inputSchema` (3.x removes no property) with descriptions that say they are refused
or have no effect (`_contract.MCP_READ_ONLY_REFUSED`), and the server runs these three tools
with `FFMPEG_SKILL_READ_ONLY=1`. With that variable set, `--plan` is refused after argparse,
however a raw `argv` spells it (`kind: input`, `error.reason: read_only_plan_refused`), and no
file is written. Every other tool is annotated `destructiveHint: true`: none edits its input,
but with `overwrite` it replaces an existing file at its output or plan path, which MCP does not
count as an additive update. The hints are hints: a client must not treat them as a security
boundary.

### Default `tools/list` surface: core 12, opt-in for all 41

By default `tools/list` returns only the core dozen in `_contract.MCP_CORE_TOOLS` (`render`,
`look`, `caption`, `export`, `check`, `fit`, `cut`, `audio`, `loudness`, `graphics`, `silence`,
`probe`) rather than all 41, so a session doesn't pay context for 29 schemas it is unlikely to ever call
directly -- the set is the tools eval iterations 17-20's ground-truth `expect` lists actually name
most often across the corpus in `evals/agent_prompts*.json`. Every tool -- including the other 29
and the `crop` alias -- is still callable by name through `tools/call` regardless of what `tools/list` advertised; the
contract (`ffmpeg-skill contract --json`) still describes all 41 and the alias unconditionally. Set
`FFMPEG_SKILL_MCP_FULL=1` (anything but "" or `0`) in the server's environment to make `tools/list`
return all 41 (every tool but an alias), as every version before 1.18.3 returned every tool.

Set `FFMPEG_SKILL_MCP_TOOLS=probe,cut,fit,export,check` to advertise a named subset.
The server trims whitespace, ignores duplicate names and preserves contract order.
A blank value uses the default list. An unknown name or a nonblank list with no names
returns a `tools/list` error naming the setting. The full-catalogue setting takes
precedence. The same selection applies to `mcp/server.py --list`, which exits 2 for an
invalid selection. `tools/call` and `prompts/list` keep their existing behavior.

### `prompts` capability: five workflow recipes

Roadmap 1.20.0 "agent ergonomics": the server advertises `capabilities.prompts` in `initialize`
and answers `prompts/list` / `prompts/get` with five canned workflows an agent can ask for by
name instead of composing the individual tool calls itself: `reel`, `podcast`, `multicam`,
`delivery_check`, `hdr`. `prompts/list` returns each one's `name`, `description` and `arguments`
(from `_contract.MCP_PROMPTS`); `prompts/get {name, arguments}` fills the matching template and
returns one user-role text message naming the actual command lines to run and what to check
afterward -- the same facts SKILL.md's own request table states, addressed by workflow instead of
by request phrasing. A missing required argument is a JSON-RPC error (`prompts/get` never guesses
a path or a platform); an unknown prompt name is a JSON-RPC error too, distinct from "method not
found" since `prompts/get` itself is a real method.

A line on stdin that is not JSON is answered with a JSON-RPC parse error (`-32700`, `id: null`)
rather than dropped, so a client whose request was mangled does not wait for an answer that
never comes; a JSON value that is not an object, and a notification, still get no response.
An unknown method is `-32601`, any other handler error `-32000`. These are recipes, not new tool calls: every
command line a prompt names is one `tools/call` (or the CLI) can already run.

## Consuming the contract from an agent

A planning agent (for example video-production-agent's SkillRegistry) can:

1. run `ffmpeg-skill contract --json` once and register the skill by `skill.id` and the
   tools by `id`;
2. resolve `capabilities.required` against `capabilities.available` before planning;
3. pick a tool by `role`, `inputs`/`outputs`, `video_required` and `audio_only`;
4. build the call from `input_schema` and the argument mapping, plan with `--dry-run`;
5. run, parse `output_schema`, then run `verification.tools`, adding `look` when
   `requires_visual_verification` is true and the output has a video stream. The flag is
   per tool, not per call: an audio-only `join` and `render --template podcast` write no
   picture, and `look` is skipped for them (`Look: not needed`).

The measurement documents (`probe`, `check`, `scenes`, `sync`) are ffmpeg-skill's own
shapes, not another system's Observation model; convert them in the agent's adapter.
ffmpeg-skill contains no agent-specific code.

## Where things live

- `scripts/_platforms.py`: the delivery table (destinations, specs, safe zones) read by check/export/render/caption/graphics/look
- `templates/*.json`: the shipped delivery templates `render.py --template NAME` fills
- `scripts/_contract.py`: the generator (`--json`, `--static`, `doctor`)
- `bin/install.js`: `ffmpeg-skill contract` and `ffmpeg-skill doctor`
- `tests/test_contract.py`: schema, consistency (scripts = MCP = installer), MCP inputSchema derived from the contract (equality, determinism, drift, round trips), dry-run, JSON shapes, verification policy, real-media run
- `evals/contract/`: questions an agent must answer from the contract alone, with the expected answers checked against the live contract
- `tests/release_check.sh`: runs the contract from the packed and installed copies before a release

### Pacing profiles and the independent master gate

```sh
python3 scripts/silence.py reference-a.mp4 --extract-profile --references reference-b.mov -o editor.json
python3 scripts/silence.py interview.mp4 --profile editor.json --protect-ranges keep.json --dry-run
python3 scripts/silence.py interview.mp4 --profile editor.json --protect-ranges keep.json -o tight.mkv
python3 scripts/verify.py tight.mkv --source interview.mp4 --profile editor.json --protect-ranges keep.json --json
```

The profile file is a standalone `pacing-profile@1` object. Standard output includes it under
`profile`. For a preset, replace the path with `sns-short`, `youtube-talk` or `podcast-natural`.
Their target/maximum interior pauses are 90/180, 240/400 and 500/950 ms respectively.
`keep.json` is an array such as `[{"start_ms":1240,"end_ms":1510,"reason":"breath before answer"}]`.
Times always refer to the original input. Use the same ranges to allow intentional long pauses
during verification. A dry run decodes media, returns the full cut plan and leaves the destination untouched.
To save the reviewed cuts for execution, use
`silence.py interview.mp4 --profile editor.json -o tight.mkv --plan edit.json`, then
`render.py edit.json`. Replay checks the input fingerprints and the regenerated frame/sample map.
The apply report includes exclusive frame/sample ranges, durations before and after editing, time
saved, removal count and candidates for human review. Verification recomputes the plan from the
source rather than trusting the apply report. Apply runs this independent gate on a staged master before publishing it. A failed gate exits nonzero and leaves the destination untouched.

Analysis uses per-channel RMS in 10 ms windows after a speech-band filter, using the loudest
channel. The floor is the 10th percentile, bounded at −120 dBFS. The threshold is the floor
plus an offset estimated as one third of the gap from the floor to the 75th-percentile RMS, bounded to 6–18 dB (12 dB in the presets). The threshold is capped at −20 dBFS. Interior pauses supply the target median and maximum
p95. Each reference has equal weight: the final value is the median of the per-reference
estimates. The profile retains their medians, p95s, and ranges. Missing pauses fall back to
the talk policy and are labelled in `probe_meta.fallback_fields`. Continuous sound/high room
tone can resemble a music bed. The reasons and low confidence flag qualify the estimates.
`scdet` and integrated loudness are descriptive measurements. Unmeasurable loudness is null.
Removed source material, original join processing and asymmetric speech margins cannot be
observed in a finished reference. The profile identifies its policy fields, including the
one-third/two-thirds padding split. Editing does not normalize gain or introduce scene cuts.

The edit accepts one video and one audio stream. Times are relative to the first picture.
Common nonzero timestamps are rebased; earlier audio is trimmed and later audio padded on
that clock. Verification stages FFV1 + 32-bit PCM in Matroska. Request `.mkv` to keep that
master or `.mp4` for delivery, in the format an ordinary cut of the source gets: H.264 4:2:0 tagged
BT.709, or HEVC Main10 with the source's own tags for an HDR source, and AAC, at x264's own default
rate (CRF 23; HDR 25) on the CPU encoder. Before publication the MP4 is checked for codecs, pixel format,
dimensions, frame count and presentation times, channel count, sample rate and A/V duration.
Standalone MP4 verification reconstructs the master and compares decoded content with a
fresh delivery encode; use the same FFmpeg build and encoder for this check. An MP4 that 4.40.43 or
earlier wrote from a 4:4:4, 4:2:2, RGB, HDR or BT.601 source kept that format and does not match: make it again.
An odd-sized source has no 4:2:0 MP4: make it even first, or write the `.mkv` master.
Measurements use temporary disk for decoded PCM.
Picture cuts snap inside detected silence on actual presentation timestamps, including VFR.
Short speech islands are kept. `merge_gap_below_ms` suppresses a neighboring removal when a
merge would swallow speech. The target padding is distributed according to the before/after
ratio. Frame granularity can prevent a requested silence limit; the gate reports the failure.

A zero-cross shift moves both audio boundaries by the same number of samples, minimizing the
worst channel jump within the search radius and preferring zero crossings on ties.
Micro-fades act on each side of internal joins only. The gate compares decoded frames and
PCM, measures silence and the loudest adjacent-sample change within ±2 ms of every join,
checks individual frame timestamps and the audio sample clock (1.01 ms container tolerance).
`max_boundary_sample_delta` uses full-scale units (opposite rails differ by approximately 2).
The click check is conservative and may flag a real transient. Review it before delivery.
