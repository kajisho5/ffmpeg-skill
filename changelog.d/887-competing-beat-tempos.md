### Added

- `scenes.py --beats` lists what else the audio repeats at in `beat_grid.alternatives`, up to five as `{tempo_bpm, phase, strength}`, strongest first: other tempos, and the chosen tempo on another phase. On real music the tempo chosen can be a half, a double or 4:3 of the beat, or sit on the off-beat, and the result gave no way to see it. `beats` and `cut.py --snap beats` keep the grid they had (#887).
