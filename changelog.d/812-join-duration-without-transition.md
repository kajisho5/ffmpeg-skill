### Fixed

- `join.py` accepts `--duration` with `--transition none` again: `0` agrees with no transition, and any other value is ignored with a note in the result naming it, instead of the refusal 4.26.0 added. Callers that always pass both flags (an explicit "no transition" form) work again (#812).
