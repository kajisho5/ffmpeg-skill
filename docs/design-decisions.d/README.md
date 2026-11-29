# Design decisions, one file each

Behaviours that look like bugs but are decisions, with the reason and the test that pins each
one, recorded after the last section of [../design-decisions.md](../design-decisions.md). Read
both before reporting a defect; `grep -rn WORD docs/design-decisions.md docs/design-decisions.d/`
searches them together.

One file per decision, so two open PRs never edit the same lines: every PR used to append a
section to the end of `design-decisions.md` and a line to its contents list, and each merge made
every other open PR conflict there.

`docs/design-decisions.d/<yyyy-mm-dd>-<slug>.md`, for example
`2026-11-28-one-file-per-decision.md`. The date is the day the file was added, so the listing is
in the order the decisions were made. The file starts with its one `## ` heading, written as the
sections of `design-decisions.md` are (`## After X.Y.Z — topic (#issue)`, where X.Y.Z is the
version on main when it was written), and uses `### ` for anything inside it:

```markdown
## After 4.26.5 — a topic in a few words (#123)

- **The behaviour, in one sentence.** Why. Code: `module.function()`. Test: `test_name`.
```

Nothing lists these files by hand: this directory's listing is the contents, and the site's page
for it is generated from the files (`.github/scripts/design_decisions_index.py`, `page()`).
`tests/test_contract.py` checks each file's name and heading, and that no heading repeats one in
`design-decisions.md` or another file. A decision that changes is edited in the file that holds
it, here or in `design-decisions.md`.

A branch opened before this directory existed moves the sections it appended to
`design-decisions.md` with `python3 .github/scripts/move_decisions.py` (CONTRIBUTING.md).
