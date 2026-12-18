### Changed

- CI: `tests/run_parallel.py` balances its three parts on durations measured on 2026-12-18 instead of the 3.0.0 figures. `test_contract`, `test_audio` and `test_guards` now run as shards, so no part waits on a single 24-minute module.
