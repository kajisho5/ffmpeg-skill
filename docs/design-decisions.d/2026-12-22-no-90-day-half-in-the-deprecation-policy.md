## After 4.40.43 — the deprecation window is two minor releases

- **A deprecated form is kept for at least two further minor releases; there is no number of days.**
  `docs/contract.md` used to add "or 90 days, whichever is longer". The owner had not agreed to that
  half, and 2.0.0 and 3.0.0 were both released without it, each with a written waiver. The policy now
  says what the releases did. The two minor releases are counted from CHANGELOG.md, and a major that
  still lists an entry it should have removed is refused as before. Test:
  `test_major_release_waits_for_the_deprecation_window`.
