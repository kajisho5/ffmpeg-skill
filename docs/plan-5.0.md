# Plan for 5.0

Decided by the owner on 2026-12-22: ffmpeg-skill 5.0 ships from this repository's Rust tools. The
Python version stays on 4.x and gets fixes only. This file says what 5.0 is, in what order the
work goes, and what has to be true before it is released.

## What 5.0 is for

"Ask once, and a video that passes comes back."

The last measurement (ffmpeg-skill `docs/benchmark.md`, 2026-11-21, three small models, one run
per task) shows why names and speed alone are not enough: 71 of 72 ordinary requests were right
with the skill and 66 of 72 with ffmpeg alone, and on nine requests in an editor's words it was
20 of 27 against 21 of 27.

1. **The conditions a result must meet can be stated.** One file or one set of options says, for
   example, 9:16, at most 60 s, captions clear of the app's buttons, -14 LUFS. Every condition
   comes back as pass, fail or not measured, with the value measured and the call that fixes it.
2. **A common job is one call.** A talking video becomes a finished vertical clip (pauses out,
   captions, frame, loudness, export, checked) without the caller planning the stages.
3. **No Python.** One program per operating system. A tool starts in about 4 ms instead of about
   137 ms.
4. **Hard to use wrongly.** The breaking changes below.

## Breaking changes

From the review of 4.40.43 (174 findings, each checked by a second reader).

The full list, old call beside new: [changes-5.0.md](changes-5.0.md). In short:

- One meaning per option: `redact --rect` reads X:Y:W:H where `fit` and `crop` read W:H:X:Y, and blurs
  another box without an error, so it is refused with the right call written out;
  `audio --denoise-strength` becomes a noise floor by name, since a higher value removes less; every
  time option takes the same forms.
- A limit the caller states fails when it is missed. `check` has no platform until one is named.
- `export --preset` does not cut the end of a video at a platform's guidance length; it says so.
- One shape per fact in the result: `null` for not measured, numbers as numbers, one key per
  value, one record of what the output lost, one shape for an offset.
- Arguments that do nothing go. A project names its destination once, and a project value nothing
  reads is refused.
- Saved plans and the batch cache carry the version that made them.

Kept, because removing them helps no caller: `crop`, the second spellings of options, `error.code`.
Not planned: merging tools (no routing failure was found that a merge would fix), and a new unit
for `caption --font-size`.

## Order, and where it stands (2026-12-24)

1. **Finish the port**: done. Every tool with every mode, and the fixes released in 4.x since v4.40.43.
2. **Every operating system**: it builds for Linux, macOS and Windows, one program with a subcommand per
   tool. The comparison on macOS and Windows waits for CI.
3. **The surface**: done. `tools --json`, the MCP server, `doctor`, the review page, the installer and the npm
   package.
4. **The breaking changes**: done, each with its own test. `tests/compare.py` reads 4.x through them.
5. **Conditions and one-call jobs**: done as `edit`, `make short` and the limits `check` takes. A file of
   conditions (`check --want`) was left out: the same limits are options, and nothing asked for more.
6. **Review everything**: several readers go through all code and wording, a second reader checks every
   finding, and the confirmed ones are fixed.
7. **Measure, then release.** Measuring comes after the review's fixes, so what is measured is what
   ships.

## Before it is released

- The same requests are run with 5.0, with the last 4.x and with ffmpeg alone, at least three runs
  each, on ordinary requests and on whole jobs. 5.0 is clearly ahead of both, or it is not ready.
- Every test and comparison passes on the three systems, and the release waits for them.
- No confirmed finding of the full review is open, unless the owner decided to leave it.
- A page lists each breaking change with the old call and the new one.

## Moving into ffmpeg-skill

5.0 becomes `main` of kajisho5/ffmpeg-skill, so the name on npm, the links, the stars and the website stay.

1. The last 4.x is kept on a branch of its own, `4.x`, for fixes.
2. One pull request puts this tree in the place of the Python one, its workflows included: 4.x's own `release.yml` would
   go on making 4.x releases. `CHANGELOG.md` stays, with 5.0.0 on top. The last commit of the pull request sets the
   version, so `main` never tells of a 5.0 that npm does not have for longer than the release takes, and the
   website follows once the release is out. The commit names the authors of the outside pull requests 5.0 takes over (#936, #947, #951, #895, #892,
   #879) as co-authors.
3. The release job builds five programs (Linux x64 and arm64, macOS arm64 and x64, Windows x64, which Windows on
   ARM runs too), runs the tests on the system each is for, packs them with `npm/build.py`, publishes to npm and
   attaches the same programs with their checksums to the GitHub release. Whole or not at all.
4. A plugin installed from git, without npm, holds only the page `skill/SKILL.md`: it starts the very version it was
   written for with `npx`, which fetches it once. A new release reaches it with the plugin's own update, not in the
   middle of somebody's work.
5. A release can be taken back. `npm dist-tag add ffmpeg-skill@BEFORE latest`, by the owner, gives everybody who asks by
   name the version before it, within minutes; `npm deprecate` tells whoever has the bad one. The branch `plugin` only
   moves forward: it gets one more commit with the tree of the release before. Nothing is ever deleted from npm.
