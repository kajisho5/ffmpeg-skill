# For agents working on this repository

Runtime use of the skill is in `SKILL.md`; this file is for reviewing, auditing or changing the
repository. Scope, commands and PR expectations are in `CONTRIBUTING.md`.

## Sources of truth

- The contract (`python3 scripts/_contract.py --json`, `docs/contract.md`) decides tool names, flags,
  dry-run semantics and error kinds. README and SKILL.md restate it and are tested against it.
- **Before reporting a defect, search the design decisions for it**: `grep -rn WORD
  docs/design-decisions.md docs/design-decisions.d/` with the tool, flag or behaviour (the first is
  about 690 KB, too large to read whole). They list behaviours that look like bugs but are decisions,
  each with its rationale and the test that pins it. Report one only if the rationale no longer
  holds, and say which sentence is wrong.
- Verify a finding against the tree at the commit you are reviewing, not against a summary. The same
  goes for what a review bot or another agent reports: reproduce it, then decide for yourself. An
  objection you have checked and found wrong does not stop the work; say why in the reply.

## How much to check

- While working, run the test or group for what you changed (`python3 tests/test_editing.py
  Class.test_name`). Before the PR, run the full suite once (`npm test`). Don't rerun a passing
  suite unless the code it covers changed; rerun a failure alone before judging it.
- These are part of the work, not extra checks: the sibling sweep, the test that fails without the
  fix, and `.github/scripts/revert_proof.py`.
- Check as much as you need to for a change to a shared step (`scripts/_common/`), to how an output
  is written or replaced, or for a fault that comes and goes.
- Don't benchmark or compare old and new unless the change claims speed or changes the picture or sound.
- Stay on what was asked. Siblings of the reported defect are in scope; list anything else at the
  end of the PR body and leave it alone.

## Fixing a defect

- **Sweep before the fix, and before the first reply to an outside report or PR.** One report names
  one tool and one input; the same thing usually happens elsewhere. Name the class without naming the
  tool, run `python3 tests/sweep.py INPUT --baseline PLAIN` and the path-parity checks in
  `.claude/skills/sibling-sweep/SKILL.md`, then fix the shared cause or file the siblings in one
  issue. The PR's `## Siblings` section names the command and what it showed
  (`.github/scripts/siblings_section.py` fails an empty one).
- **A fix changes a mechanism, not only a line (#632).** Each adds one file to `docs/defect-ledger/`
  (#678; its README has the format): the class, why the existing checks let it through, and what now
  stops it recurring (a shared step, a type, generated text, a test over every tool). Patching the
  reported place alone is allowed once per class, with the reason; the second time, rebuild the
  mechanism. `revert_proof.py` and `test_every_defect_names_its_class_...` enforce it.
- **A class with three or more ledger entries needs a guard**: `docs/defect-guards.json` names it, and
  `tests/test_guards.py` runs every tool and fails wherever the class shows. A fix of a class whose
  guard is `pending` writes the guard in the same PR or before it. Where the class can be seen while a
  tool runs, detect it in the common result writer and make the tool declare what it did
  (`runner.declare_time_map` is the pattern). The entry's `mechanism` names the guard.

## Before a push

- Record the change as a fragment, `changelog.d/<slug>.md` (format in `changelog.d/README.md`), never
  as lines under `## Unreleased`.
- Go through the twenty questions in `.claude/skills/code-review/references/reviewer-findings.md`
  once for the change. A finding that fits none of them adds a question in the PR that answers it.

## Looking for defects nobody reported

Before a tool moves from beta to stable, run both; also run the first after adding or renaming an
option, and the second after adding a numeric one.

- `.claude/skills/first-try-probe/SKILL.md`: a fresh agent writes calls from each tool's name alone,
  and each miss becomes a line of `docs/stumbles.jsonl` that the tests replay.
- `.claude/skills/edge-probe/SKILL.md`: every numeric option gets a zero, a negative and a huge value.
