# Check Mandarin production terms

Save the spellings used in the project in a UTF-8 text file, one term per line.

```text
口播素材
改到滿意
剪接師=剪輯師
```

```sh
ffmpeg-skill review talk.mp4 --language zh --glossary terms.txt
ffmpeg-skill make short talk.mp4 --language zh --glossary terms.txt --sentences --json
```

For an existing transcript, add `--captions draft.srt` or `--captions draft.vtt`.
Without one, install a local speech model first. Check **Source** to hear the original,
then **Apply** only if that spelling fits. For example, 素菜 can mean a vegetable dish.
Undo reverses the change. Save the edit and reuse the same recording, transcript or
model, language and listening range on reopening. The saved corrections use source
time and no longer need the vocabulary file. Run a command copied from live
`review` in the directory where you started it. For an exported `make short --page`
HTML file, run the command in the HTML directory. Replace each `<PATH_TO:name>`
marker with the local source, caption file or model directory. Keep any original
word-timing file (such as `draft.words.json`) beside its matching subtitle file.
When moving the HTML, keep its relative inputs in the same layout or update their
paths in the copied command.

For corrections made against a full speech transcript, the page saves
`full_transcript: true` with the edit. This reuses the full listening range even
after selecting a shorter clip. A cache miss can require listening to the entire
recording again. A page originally created with a limited listening range can
still have different word timings if you change that range. For reliable replay
across different models or ranges, use the same timed subtitle file and check
the exported captions against the original audio.

## What gets suggested

- Review and make short compare the original words after recognition. They never
  feed this list back into the recognizer. The separate `caption --split` workflow
  can use vocabulary as a recognition hint.
- For Mandarin (`zh`), a phrase of 3–32 Han characters must differ in exactly one
  character and have matching pinyin without tones. This uses a dictionary's first
  reading per character. Multiple readings, accents, large errors, missing words
  and mixed scripts can prevent a match. Keep Traditional and Simplified forms
  separate. There is no automatic script conversion.
- A literal `HEARD=RIGHT` pair can match a complete transcript word in any language.
  Within Chinese text or across several Chinese words it requires the same number
  of characters. Both sides are limited to 32 characters. Blank lines and lines
  starting with `# ` are ignored.
- Phrase matching stops at a sentence, cue boundary, punctuation or a gap over
  0.6 seconds. A correction needs a timestamp that identifies the original word.
  Ambiguous timings can suppress a suggestion. Check the recording manually.
- With the option enabled, `--sentences --json` and `--details --json` include
  `suggestions` against the original transcript. Each has a one-based sentence,
  zero-based word range `[from, to)`, source word times in seconds, heard and
  suggested text, a basis (`alias` or `pinyin`) and proposed `fix` pairs.
  These are alternatives. Never apply the list in bulk. The page hides suggestions
  touching removed or corrected words. A report can still describe those words.
  [Check what a shared page contains](../PRIVACY.md).

## Measure the recognizer separately

Use a short recording you have permission to process and a verified plain-text
reference without timestamps. The example requires both terms once in the reference.
Keep the report private. It includes transcript words, their source times,
confidence scores and model file hashes.

```sh
python3 benchmarks/mandarin.py target/release/ffmpeg-skill /path/to/whisper-small \
  talk.mp4 reference.txt 口播素材 改到滿意 > private-results.json
```

The test runs the local model twice, once with automatic language detection and
once with explicit `zh`. It records the actual language and model. Character error
rate is the character edit distance divided by the reference length after NFC
normalization and removal of whitespace and punctuation. It can exceed 100%.
Exact term counts are separate. The test uses `make short --sentences --json --raw-words` to bypass the
ordinary transcript cache and score the recognizer's words before filler removal,
correction or line wrapping. Suggestion indices refer to the review transcript,
which omits fillers. Use source times to compare it with the raw words. Listen at each occurrence to verify context.
A fixture with supplied subtitles tests the correction workflow only.
