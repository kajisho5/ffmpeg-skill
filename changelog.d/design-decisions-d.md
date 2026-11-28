### Changed

- **A new design decision is a file in `docs/design-decisions.d/`**, one per decision, so two open
  PRs no longer conflict at the end of `docs/design-decisions.md` and in its contents list. The
  file keeps its sections and points to the directory; the site builds the directory's page from
  the files. `.github/scripts/move_decisions.py` converts a branch that appended a section.
