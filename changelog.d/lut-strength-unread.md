### Fixed

- `color.py --lut-strength` without `--lut` is refused instead of ignored. The check that finds an option one mode reads and another drops now tries a value inside each option's stated range, so it sees options like this one.
