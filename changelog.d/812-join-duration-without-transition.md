### Fixed

- `join.py` accepts `--duration` with `--transition none` again: `0` agrees with no transition, and a non-zero value is ignored with a note in the result naming it (negative and non-finite values are still refused), instead of the refusal 4.26.0 added. Callers that always pass both flags (an explicit "no transition" form) work again; a `--duration` with no `--transition` at all is still refused, as #681 decided (#812).
