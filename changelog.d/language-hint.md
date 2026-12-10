### Fixed

- A language code that is not one is refused wherever it is read. Before, it was checked only as a mux track's tag. `caption.py --language X` outside `--mode mux` and `graphics.py --lang 'XYZ!'` were taken, and silently meant "no hint" to the font pick and the line breaker. The locale form `ja_JP` stays accepted as a hint.
