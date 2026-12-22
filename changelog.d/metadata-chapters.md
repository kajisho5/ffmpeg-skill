### Fixed

- `metadata.py` refuses any two of `--chapters`, `--chapter`, `--auto-chapters` and `--clear-chapters` before it writes anything (a `--chapter` beside another was dropped, or failed after the write), and a refused `--chapter` is named as typed, not as a line of a temporary file.
- `metadata.py --chapters-out` writes milliseconds, so feeding the file back puts every marker where it was; whole seconds moved one up to a second early.
