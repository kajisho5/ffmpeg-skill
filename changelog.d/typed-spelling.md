### Fixed

- A refusal names an option the way the caller typed it. `freeze.py --duration 0` used to say `--hold must be > 0`. `cropdetect.py`/`verify.py --duration` said `--seconds`, `straighten.py --angle` said `--degrees`, and `loop.py --count` said `--times`. The same holds for every option with two spellings, in every error message and hint.
