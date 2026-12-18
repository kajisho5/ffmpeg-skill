### Changed

- Development: the shipped-code ceiling in `.github/code-budget.json` is retired. It was raised 77 times in a month, from 33,187 to 38,137 lines. Each pull request's change is now reported in the CI job summary instead (`.github/scripts/code_size.py`). The fix-size limit and the feature freeze are unchanged. `AGENTS.md` now asks for a search of the design decisions before a defect report instead of a read of all 690 KB.
