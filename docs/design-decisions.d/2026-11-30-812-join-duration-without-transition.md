## After 4.37.0 — join.py: --duration is refused with no --transition, and ignored with --transition none named (#812)

The owner's decision of 2026-11-30 on #812, in the review of #826: the pair is treated by
whether the caller named the transition.

- **With no --transition, --duration is still refused.** That is the case #681 decided: a
  caller that wrote `join.py a b --duration 1` meant the crossfade that --duration used to
  size, and the join must not come back as a silent end-to-end join with `verified: true`.
  The refusal is `kind: input`, and its hint names `--transition fade`.
- **With --transition none named, --duration is ignored, as it was before 4.26.0.** `0`
  says "no transition length", which agrees with none, and is silent. A non-zero value is
  named in the result's `notes` (`--duration 1 is a transition's length and this join has
  none (--transition none): it is ignored`), and the note rides the `--dry-run` result and
  the audio-only path as well, so a caller that meant a crossfade can see its length went
  unused on every surface.
- **The reason is a compatibility break in a minor release, not a general rule.** 4.26.0
  began refusing the pair and broke callers that always pass both flags (an explicit
  "no transition" form). Other tools refuse a flag whose governing option is off on
  purpose -- `audio.py`'s `--gain-interpolation` without `--gain-envelope`, for one --
  because the refusal is how a caller finds out a flag did nothing; nothing here states a
  rule for them.
- Code: `join.py` (`args.transition_given`, the refusal and the note after
  `apply_common`). Test: `test_join_default_is_end_to_end_and_a_crossfade_is_asked_for`
  (tests/test_editing.py): --duration alone (0 and 1) is refused with `kind: input`;
  --transition none with --duration 0 and 1 completes as the plain join, decoded streams
  identical, the note on the non-zero run only.
