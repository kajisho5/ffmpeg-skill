### Fixed

- `loudness.py --measure-only --bands` with an `--end` past the end of the sound measured nothing (`--end 100000`: every band null) or failed in ffmpeg (`--end 1000000000`), because the measuring blocks were sized from the requested end. The window now ends with the sound, as `--end 1000` already did, and a `--start` at or after the end says so in `notes` instead of "the window is shorter than one block" (#805).
