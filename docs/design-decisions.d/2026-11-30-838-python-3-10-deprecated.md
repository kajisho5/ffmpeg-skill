## After 4.37.3 — Python 3.10 is deprecated for 5.0 (#838)

- **The route Python 3.9 took for 3.0.** Upstream CPython support for 3.10 ended in October 2026,
  so 4.38.0 deprecates it and 5.0.0 raises `requirements.python` to 3.11. Until then the floor stays
  3.10: no tool refuses it, `doctor`'s `ok` and `unsupported` do not change, and the installer's probe
  still accepts it. The only signs are the `deprecated` entry in `contract --json` and one stderr line
  from `doctor` and from the `npx` installer after an install, the same text in both
  (`_contract.PYTHON_DEPRECATED`, `bin/install.js`'s `PYTHON_DEPRECATED`). As with 3.9 in 2.10.9, the
  line is not a key in `doctor --json`: the machine-readable form is `deprecated`.
- **Step 2 of the deprecation policy applies:** 5.0.0 ships no earlier than two further minors and 90
  days after 4.38.0, unless a waiver is written into `docs/contract.md` as 2.0.0's and 3.0.0's were
  (`test_major_release_waits_for_the_deprecation_window`).
- Code: `_contract.python_deprecated()`, `_contract.DEPRECATED`, the doctor stderr loop in
  `_contract.main()`, `bin/install.js`'s `warnMissingPython()`. Test:
  `test_python_3_10_is_deprecated_on_every_surface_and_still_works`.
