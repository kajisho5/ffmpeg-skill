### Fixed

- `caption.py --transcribe --karaoke` asks whisper.cpp, faster-whisper and openai-whisper for word timings and the highlight follows them; `--karaoke` also reads a whisper.cpp `--output-json-full` file beside the SRT. A cue without word timings is timed by an estimate, as before, and `notes` now says how many cues that is.
- `graphics.py` draws an emoji PNG as long and as strong as its text: in a lower third it went out and came back twice, and in `hook`, `meme` and `countdown` it faded in beside text that does not.
- Subtitle tracks without `--track-title` are titled Español, Português, Français, Türkçe, Čeština and Tiếng Việt, and Greek, Hungarian, Romanian, Bulgarian, Catalan, Persian, Tamil, Bengali, Malay and Filipino by name instead of by code.
