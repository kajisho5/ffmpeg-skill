# Another program that listens

ffmpeg-skill brings its own listener (`ffmpeg-skill setup speech`, once), and nothing else is needed. Where another one suits
you better, for its language, its speed on your graphics card or because it is new, put its command line into
`FFMPEG_SKILL_LISTENER`. Then `edit`, `make short`, `caption` and `silence` all hear with it.

| In the line | What stands there |
|---|---|
| `{wav}` | the sound, 16 kHz, one channel, 16 bits |
| `{out}` | a path without an ending, for a program that adds one |
| `{folder}` | a folder of its own, for a program that wants one |
| `{language}` | the language, where one is given; otherwise this and the option before it are left out |
| `{language:auto}` | the language, or `auto` |

The transcript is read from a `.json`, `.srt` or `.vtt` in that folder, or from what the program prints. The JSON may be that of
whisper, whisper.cpp, faster-whisper or parakeet-mlx, or simply

```json
{"language": "en", "words": [{"word": "Hello", "start": 0.2, "end": 0.6}]}
```

## Lines to start from

```sh
# whisper.cpp
export FFMPEG_SKILL_LISTENER='whisper-cli -m ggml-small.bin -ojf -of {out} -l {language:auto} -f {wav}'
# openai-whisper
export FFMPEG_SKILL_LISTENER='whisper {wav} --model small --language {language} --word_timestamps True --output_format json --output_dir {folder}'
# parakeet-mlx (Mac)
export FFMPEG_SKILL_LISTENER='parakeet-mlx {wav} --output-format json --output-dir {folder}'
# anything with a few lines of Python around it
export FFMPEG_SKILL_LISTENER='python listen.py {wav} {language:auto}'
```

`listen.py` for faster-whisper:

```python
import json, sys
from faster_whisper import WhisperModel

wav, language = sys.argv[1:3]
model = WhisperModel("small", compute_type="int8")
segments, info = model.transcribe(wav, language=None if language == "auto" else language, word_timestamps=True)
words = [{"word": w.word, "start": w.start, "end": w.end, "probability": w.probability} for s in segments for w in s.words]
print(json.dumps({"language": info.language, "words": words}))
```

Run with a real clip: faster-whisper, the last one. The other three are read from samples of what they write.

## Good to know

- Where an "um" is cut, how lines are broken and how the frame moves is the same whoever listens. Most programs leave an "um"
  out and stretch the word beside it over its place; there it stays in, because no heard word is cut into. The listener of
  ffmpeg-skill is asked for every "um".
- What was heard is kept, and a file is not listened to twice. A program or a script that the line names counts with what is
  in it: change it, and it listens again. What it calls in its turn cannot be seen from here, a model it loads by a name of its
  own for one. After changing that, name it in the line, or begin with an empty `FFMPEG_SKILL_CACHE`.
- `--model NAME` in a call means a model of ffmpeg-skill, and it listens then.
- A transcript you already have needs no listener: `edit --captions talk.srt`.
- The line is a setting of yours. No call can change it, and the MCP server does not offer it.
