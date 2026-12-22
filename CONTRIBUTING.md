# Contributing to ffmpeg-skill

Thanks for considering a contribution. This project has one job: execute explicit,
agent-given FFmpeg operations deterministically, safely, and verifiably. Read
`SKILL.md`'s "What this skill does and does not decide" before proposing anything —
it defines the boundary this project holds deliberately (no content understanding, no
creative judgement, no AI/LLM integration, no cloud dependency).

## Before you start

This project follows the [Contributor Covenant](CODE_OF_CONDUCT.md).

- **Read `docs/contract.md` and `scripts/_contract.py` first.** The capability
  contract (`contract --json`) is the single source of truth for tool schemas,
  verification policy, and capability detection — every surface (MCP, installer,
  docs, tests) is generated from or checked against it. Don't hand-duplicate a
  schema; extend the generator.
- **Small, hardening-focused changes are the easiest to land.** Bug fixes,
  cross-platform correctness, test coverage for an edge case, and documentation
  drift fixes are always welcome. New tools or features are a much higher bar —
  see "Scope" below.
- **A bug fix sweeps for siblings first.** Before fixing a reported defect, name its class and
  check which other tools meet the same thing: `python3 tests/sweep.py INPUT --baseline PLAIN`
  runs one input through the 31 single-input tools (`cut` twice, plain and `--accurate`) and prints
  the rows that differ from a plain clip's; the tools that need a second file or a project are
  named in its docstring and are swept by hand. The full procedure is `.claude/skills/sibling-sweep/SKILL.md`; the PR template's
  "Siblings" section records what was swept.
- **Every change needs a reproduction.** If you're fixing a bug, show the failing
  case before your fix and the passing case after — either as a new test or a
  documented manual repro in the PR description.

## Scope

This project intentionally does **not**:
- add AI/LLM-based scene understanding, highlight detection, or content judgement
- fall back to raw `ffmpeg`/`ffprobe` shell invocations outside `scripts/*.py`
- depend on cloud services or require API keys
- mutate input files
- make creative or compositional decisions on the calling agent's behalf

If your idea needs one of these, it likely belongs in a different, complementary
skill (see `README.md`'s "Standalone, and in an ecosystem" section) rather than
this one. Open an issue to discuss before writing code for anything larger than a
bug fix — it saves everyone a wasted PR.

## Development

```bash
git clone https://github.com/kajisho5/ffmpeg-skill
cd ffmpeg-skill
npm run test:fast           # tests/test_contract.py only: contract, docs, dry runs (~3-4 min)
npm test                    # everything: real encodes (test_all.py's modules, run in parallel by tests/run_parallel.py; about 21 min on 4 cores, 35 serially) + contract
python3 tests/run_parallel.py --part 1/3   # one of CI's three machines' share (test_contract included); about a third of the time
python3 tests/run_parallel.py --first git:origin/main   # the same run, the tests of the files you changed starting first
npm run release-check       # packaging + installer + MCP + doctor + full suite
python3 scripts/_contract.py doctor   # what this machine can actually run
```

Python 3.10+ standard library only — no new runtime dependencies. 3.10 is the floor CI runs
(3.0.0 removed 3.9), so code must keep working on it, and on FFmpeg 6.1, the oldest FFmpeg CI
runs. Every script must keep working with nothing beyond `ffmpeg`/`ffprobe` on `PATH`.

## Tests

For a quick offline check against real footage, run
`python3 tests/corpus.py --reference --expect --verify --quick`. This checks the
digest and stream properties of the maintainer's re-encoded phone clip
(`demos/footage/real_sea.mp4`), then exercises the editing commands. To include
the same check in a local release run, use `npm run release-check -- --reference`.
A manual run of the **tests** workflow saves its output as `corpus-reference.log`
in the `ffmpeg-listings-ubuntu-latest-py3.10-1` artifact.

For variable frame rate coverage, cache the existing Android sample once with
`python3 tests/corpus.py --fetch --only android_screen`. Then run
`python3 tests/corpus.py --reference-vfr --expect --verify --quick` offline,
or include that command in a local release check with `--reference-vfr`. The
sample stays in the local cache. The check verifies its digest and measures
decoded frame intervals before exercising the edit commands.

`npm run release-check -- --corpus` checks every sample of `tests/corpus.py`, and
`-- --corpus gopro_hero,android_screen` the ones named. A sample that is not cached
fails it, and the `samples:` line gives each ID as measured, missing or failed. The
last line of a release check says which real footage it read, or that it read none.
To look at part of the cache, run `python3 tests/corpus.py --expect` by itself: it
passes with samples missing and names them.

- `tests/test_contract.py` — contract ↔ implementation ↔ MCP ↔ installer ↔ docs
  consistency, JSON/error-shape correctness, dry-run guarantees, capability
  detection.
- `tests/test_all.py` — real-media conformance across codecs, containers, VFR,
  HDR, multi-track audio, and every tool's actual ffmpeg invocation.
  It only imports nine group modules (`test_analysis`, `test_editing`, `test_audio`,
  `test_picture`, `test_delivery`, `test_orchestration`, `test_accel`, `test_asr`,
  `test_cut_copy`); while working on one tool, run its group alone, e.g.
  `python3 tests/test_editing.py`, or one case with
  `python3 tests/test_editing.py EditingTests.test_silence_removal`.

Add a test alongside any behavioral change. A fix without a regression test that
would have caught the original bug isn't done yet.

## Pull requests

- **Keep shipped code small.** CI writes each pull request's change to `scripts/` and `mcp/`
  (non-blank, non-comment Python lines) to the job summary (`.github/scripts/code_size.py`); it is
  reported, not enforced (the ceiling it replaced, retired 2026-12-18, was raised 77 times in a
  month). Prefer the fix that adds least: a refusal over a new behaviour, a shared helper over a
  copy, deleting a mode over guarding it.

- Keep PRs focused — one fix or one small feature per PR.
- Run `npm test` locally before opening; CI runs on Linux, macOS, and Windows, and
  all three must pass. On a pull request macOS and Windows start only after the Linux jobs pass
  (#680), so a Linux failure is the first thing to fix.
- Explain *why*, not just *what*, in the PR description — the reasoning is what
  future maintainers (human or agent) need most.
- A `feat` PR updates every place the feature is stated: `README.md` (the tool
  table, the contract table, gotchas), `SKILL.md`, `references/scripts.md`,
  `docs/contract.md` and a changelog fragment. The README is read by people who never
  open SKILL.md, so a feature that only SKILL.md knows about is half shipped.
- **A change adds a fragment file, not lines under `## Unreleased`** (#678): `changelog.d/<slug>.md`,
  starting with `### Fixed`, `### Added` or `### Changed`, then its bullets (format in
  `changelog.d/README.md`). Two open PRs then never conflict in `CHANGELOG.md`; the release folds
  the fragments into the new version's section and deletes them.
- **A new design decision is a file, not a section at the end of `docs/design-decisions.md`**:
  `docs/design-decisions.d/<yyyy-mm-dd>-<slug>.md`, starting with its one `## After X.Y.Z — topic`
  heading (format in `docs/design-decisions.d/README.md`). No contents line is added by hand; the
  file's own list stops at its last section, and a section appended there fails
  `test_design_decisions_contents_list_is_current_and_release_renames_unreleased`. A decision that
  changes is edited where it is, in the file or in the directory. A branch opened before the split
  that appended a section converts it, then merges main:

  ```bash
  git show origin/main:.github/scripts/move_decisions.py > /tmp/move_decisions.py
  python3 /tmp/move_decisions.py --dry-run   # what moves: the new `## ` sections after the base's last one
  python3 /tmp/move_decisions.py             # writes docs/design-decisions.d/<today>-<slug>.md, drops their contents lines
  git add -A docs/design-decisions.md docs/design-decisions.d && git commit -m "docs: one file per decision"
  git merge origin/main
  ```

  Edits the branch made to older sections stay where they are. A new heading that is not at the
  end is reported and left in place; when the base's last section was renamed, nothing is written.
- `SKILL.md` must stay under **16,000 bytes and 180 lines** — it is loaded into every session.
  Since 1.15 this is a test
  (`tests/test_contract.py::test_skill_md_stays_under_its_byte_budget`,
  `tests/test_orchestration.py::test_skill_md_stays_within_the_agent_reading_budget`), not a
  convention: adding a line there means trimming one, and the PR says which. Its request table
  keeps only the rows whose command is not the obvious one; every request is in
  `references/requests.md` (#687).
- A `feat` PR adds at least one before/after demo to `demos/build.py` and
  `docs/demos.md` (the page is generated: add the demo to the table in
  `demos/build.py`, then run `python3 demos/build.py --docs`). A feature nobody
  can see working is hard to review and harder to trust; the demo also runs the
  new tool end to end, so a broken flag fails the build instead of the reader.
  Every script under `scripts/` must appear in some demo's command line — a test
  asserts it. The only exception is a tool whose entire output is a table, a JSON
  document or an HTML file: add it to `INSPECTION` in `demos/build.py` instead and
  it gets a command and a sentence in the gallery's Inspection section.
- A release PR moves `docs/roadmap.md`'s "the released version today is ..." line in the **same
  PR as the version bump**, so the roadmap never describes a version that is already out as
  planned. An automatic release (release.yml's auto-bump) moves only the version number and
  keeps the hand-written prose, marked with the version it describes
  (`.github/scripts/bump_roadmap_md.py`); the next hand-written release PR replaces the sentence.
  The same bump moves both `version` fields in `server.json` (`.github/scripts/bump_server_json.py`).
- When a release changes tool discovery or host descriptions, read the live GitHub About text with
  `gh repo view kajisho5/ffmpeg-skill --json description --jq .description`. Keep it count-neutral.
  After publication, check the Codex description in `ffmpeg-skill/.codex-plugin/plugin.json` on the
  `plugin` branch. Any stated count must match the released contract's non-alias tools.

- Every release also commits the installable plugin tree to the `plugin` branch
  (`.github/scripts/publish_plugin_branch.sh`): the npm tarball's contents plus the plugin
  manifest and `skills/`, under `ffmpeg-skill/` on that branch (a `git-subdir` marketplace source names
  that directory). Never commit to that branch by hand and never force-push it; hosts
  fast-forward it. `bash .github/scripts/publish_plugin_branch.sh --tree-only DIR` builds the
  tree locally without touching git.
- A release whose npm publish failed keeps its tag, and a re-run skips the publish. Finish it by
  dispatching `release.yml` on the tag: `gh workflow run release.yml --ref vX.Y.Z -f version=X.Y.Z`.
  Its `recover` job refuses a version npm already has, a missing tag and a run on any other commit,
  publishes with provenance (`latest` only when the version is above every stable one on npm, else `backport`), and
  then publishes the plugin branch only when its tip is an older version and the MCP Registry
  entry only for a `latest` version: a backport fills in neither. A tag from before the job
  existed (up to v3.6.3) cannot be recovered this way. Do not
  publish by hand: a local publish has no provenance and, without `--tag`, moves `latest`. The
  job's comments say why it is built this way.

## Releasing

A merge to `main` that changes what a user gets is released by `.github/workflows/release.yml`, the
version number included. A PR does not touch `package.json` or the version in `docs/contract.md`.

- **The version comes from what the merge changed.** Only what a user does not get (CI, tests, demos,
  `docs/`, the READMEs): no release. A new name in the contract (a tool, an option, a result key) or
  an `### Added` fragment in `changelog.d/`: a minor. Anything else: a patch.
  A label a person sets on the PR (`patch`, `minor`, `chore`, ...) still counts. The rules in full are
  in the docstring of `.github/scripts/resolve_version.py`.
- **A major is never chosen automatically.** The workflow refuses to cross one: it is a hand bump of
  `package.json` in a PR, which may also write its own `CHANGELOG.md` section; the automation fills in
  only what nobody wrote. Nobody tags or runs `npm publish` by hand.
- **The bump commit** moves `package.json`, `.claude-plugin/plugin.json`, `docs/contract.md` and the
  roadmap's released-version sentence, folds `changelog.d/` into `CHANGELOG.md` with one line per
  merged PR, and is pushed to `main`. A PR that closes an issue names it in its fragment
  (`test_changelog_mentions_every_closed_issue_since_last_tag`). When another PR merged meanwhile the
  push is refused and that run releases nothing: the newer merge's run, queued behind it, releases
  both.
- **Then** the `vX.Y.Z` tag, the GitHub Release (notes from `CHANGELOG.md`), npm through trusted
  publishing (no stored token), the `plugin` branch, the MCP Registry entry and a rebuild of the site.
  If npm refuses, the tag and the release stay: finish that version with the `recover` job above. A
  push with nothing to release publishes nothing; it only fills in a registry entry that is missing
  for a version npm already has.

## Documentation size pilot

Run `python3 .github/scripts/docs_size.py --base origin/main` and include the category
totals and relevant file deltas in the PR test plan when moving or expanding user-facing
docs. Stage newly added Markdown first so it is measured. For an exact comparison of
committed bytes regardless of checkout line endings, add `--head HEAD`. Both references
must be available locally; the report does not fetch them.

The report counts raw bytes, not characters or installed skill size. Its tracked inputs are:

- **Maintained:** `README.md`, `SKILL.md`, and Markdown recursively under `docs/` and
  `references/` except the categories below. Moving a guide within these paths still
  counts it.
- **Translations:** translated READMEs and Markdown with a locale suffix such as
  `.ja.md` or `.zh-Hans.md` under those same directories.
- **Generated:** the benchmark and demo pages and the generated plugin SKILL copy.
- **History:** `CHANGELOG.md`, changelog fragments, design decisions, and the defect
  ledger.

Media, non-Markdown data, untracked files, build outputs, and Markdown outside those
inputs (such as contributor instructions, test fixtures, and source examples) are
excluded. That keeps generated assets and repository operations out of the user-doc
measure. The v4.39.0 baseline at `e710a9a822c13cba25374fc2529f2322eeab501b` is
782,124 maintained bytes, 160,790 translated bytes, 71,293 generated bytes, and
1,385,953 historical bytes.

This pilot is reporting only. Explain a justified increase in the PR, for example a
new tested example or missing translation; reviewers can compare it against the
before/after totals rather than impose an arbitrary reduction. The existing
`SKILL.md` budget and release rules are unchanged.

## Publishing the MCP listing

The MCP Registry entry is published by CI: since 3.5.0 `release.yml` publishes `server.json` after
the npm publish of every release, signed in through GitHub's OIDC token (no stored secret), and a
re-run fills in a version the registry does not list yet. Step 1 below is the manual fallback for
when that step fails; steps 2 to 4 are manual and nothing in CI does them.

The registry checks the **already published** npm package. `mcpName` in `package.json` has to
equal `server.json`'s `name` (`io.github.kajisho5/ffmpeg-skill`) at that exact version, so publish
npm first (the release workflow does) and only then the registry. Clients run
`npx -y ffmpeg-skill mcp`, which is `python3 mcp/server.py` on stdio.

1. Only when the workflow's "Publish to the MCP Registry" step failed and a re-run does not fix
   it: install [`mcp-publisher`](https://modelcontextprotocol.io/registry/quickstart) and run
   `mcp-publisher login github` as **kajisho5** (GitHub auth only allows the `io.github.kajisho5/`
   namespace). `mcp-publisher validate`, then `mcp-publisher publish`.
2. Smithery: nothing to run. Its API, CLI and SDKs stopped working on 2026-10-31
   (smithery.ai/future); the site remains a curated directory and documents no way to submit a
   server, so this repository ships no `smithery.yaml` and no `.mcpb` bundle.
3. Glama: submit the GitHub repo, then claim it. `glama.json` lists maintainer `kajisho5`.
   Claiming again is what picks up a change to that file.
4. Scorecard uploads SARIF to code scanning. That upload needs code scanning enabled on the
   repository. The badge in the README fills in after a scan with `publish_results` has run.

## Reporting issues

Read [docs/design-decisions.md](docs/design-decisions.md) and the files in
[docs/design-decisions.d/](docs/design-decisions.d/) first: they list behaviours that look like
bugs but are decisions, with the reason and the test that pins each one. If your report is about
one of them, say which sentence there no longer holds.

Bug reports should include: the exact command run, the actual vs. expected
output/behavior, and `python3 scripts/_contract.py doctor --json` if the issue
might be capability-related. See existing issues for the level of detail that's
useful here — a concrete reproduction beats a description of a hunch.

## Reviewing upload guidance

Platform duration and file-size numbers in `scripts/_platforms.py` are project
delivery guidance, not guaranteed upload limits. The table's decision date is not
a source verification date. Maintainers can check each field's provenance from
a checkout without installing FFmpeg or making a network request:

```sh
python3 .github/scripts/upload_guidance_report.py --as-of 2026-12-03
```

Omit `--as-of` for today's UTC date. At release review, revisit any row marked
`unknown` or `stale` (90 days since verification), and recheck the relevant row
when a provider changes its guidance or a user reports a mismatch. In
`.github/upload-guidance.json`, update only the field you independently checked:
save the official source, the exact published unit or limit, the check date,
and any account, region or upload-route qualifications. Leave the date and
published value `null` when you cannot substantiate that limit; a related link
may remain as context. Do not copy dates to other destinations or read any
provider limits into codec, loudness, or media pass/fail decisions. YouTube's HDR
and AV1 variants share the YouTube row; they are export presets, not providers.
Address any changes to the stable delivery verdict or schema separately through
the contract process.
