### Fixed

- `overlay.py --video` says when the layer has sound that the output leaves out (`audio_tracks_dropped`), and names `audio.py --replace` or `--music` to put it in. Before, the run completed with nothing in the result. `grid.py` without `--pad` adds a note when it cuts the longer cells at the shortest clip's length, naming `--pad`. Both were logged as `silent_wrong_result` in `docs/stumbles.jsonl`.
