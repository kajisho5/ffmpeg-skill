## After 4.26.5 — one file per decision

- **A new decision is a file in `docs/design-decisions.d/`, and `docs/design-decisions.md` keeps
  what it holds.** Every PR appended a `## After X.Y.Z — ...` section to the end of the file and a
  line to its generated contents list, so each merge made every other open PR conflict in both
  places, and each re-merge cost a full CI run. The changelog (`changelog.d/`, #678) and the
  defect ledger (`docs/defect-ledger/`) had already been split the same way. The file's sections
  were not moved: a PR that edits one of them would conflict with the move. Its last section is
  pinned (`design_decisions_index.LAST_SECTION`), and a heading after it fails the contract test
  with the command that moves it. Nothing lists the directory by hand, since a hand-kept list
  would be the shared line again: on GitHub its listing is the contents, and the site's page for
  it is built from the files by `build_pages.py`. Unlike changelog fragments, the files are not
  folded into one document at release: a decision is edited where it is, and a fold would turn
  each such edit after a release into a conflict with the file's deletion.
  Code: `.github/scripts/design_decisions_index.py` (`problems()`, `page()`),
  `.github/scripts/move_decisions.py`. Tests:
  `test_design_decisions_contents_list_is_current_and_release_renames_unreleased`,
  `test_two_decisions_add_files_without_a_conflict`.
- **`.github/code-budget.json` stays one file.** Its `raised` sentence and its
  `feature_freeze_named` list grow with most features, so they conflict the same way. But a
  raise moves `max_lines` by definition, and the four latest changes that added to
  `feature_freeze_named` (#768, #769, #783, #785) moved it too; with `max_lines` one number, two
  such PRs would still conflict on that line after a split.
