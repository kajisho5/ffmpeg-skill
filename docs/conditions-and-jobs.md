# Conditions and one-call jobs (draft for 5.0)

Step 5 of [plan-5.0.md](plan-5.0.md). A draft: names are settled when it is built.

## 1. Conditions: say what the result must be

Today `check --platform reels` judges a file by a table, and what the caller asked for in words
("under a minute", "nothing cut off by the buttons") lives only in the agent's head. In 5.0 it is
written down once and everything reads it.

```json
{
  "for": "reels",
  "frame": "9:16",
  "max_seconds": 60,
  "loudness": -14,
  "captions": "clear of the app's buttons",
  "no": ["black", "frozen", "silence over 1 s"]
}
```

- `for` names a destination and brings its requirements (codec, frame, loudness, safe area). Its
  limits that are only guidance are reported and never fail. Everything else in the file was stated
  by the caller, so missing it fails.
- The same words work as options (`--for reels --max-seconds 60`), for a request with one or two.
- An unknown key is refused with the near one named. A condition nothing can check is refused too:
  accepting it would read as a promise.

`check OUT --want want.json` answers, one line per condition:

```json
{
  "passed": false,
  "conditions": [
    {"name": "frame", "want": "9:16", "got": "9:16", "result": "pass"},
    {"name": "max_seconds", "want": 60, "got": 74.2, "result": "fail", "over": 14.2,
     "needs": "a choice: what to leave out"},
    {"name": "loudness", "want": -14, "got": -19.6, "result": "fail",
     "fix": ["loudness", "OUT", "-I", "-14"]},
    {"name": "captions", "want": "clear of the app's buttons", "got": null, "result": "not measured",
     "why": "the captions are burned in and no cue file was given"}
  ]
}
```

- `result` is `pass`, `fail` or `not measured`. `passed` is true only when every condition passed;
  a condition that was not measured never counts as passed.
- A failure carries either `fix`, a call that is ready to run, or `needs`, the choice only a person
  or the agent can make. Nothing carries both.
- Values are numbers in one unit per name, so an agent compares them and does not parse text.

What exists: `check`'s rows, `verify`, the platform table and its safe areas, the measured box of a
caption or a layer (`placement`). New: reading the file, the three results, `fix` as arguments,
`needs`, and checking burned captions against the safe area from the run that drew them.

## 2. Jobs: one call for work that is always the same steps

`render --template shorts` already frames, titles, sets loudness, exports and checks. It does not
take out pauses, make the captions, or put right what its own check finds, and an agent has to know
that. A job is a template that does.

```
ffmpeg-skill make short talk.mp4 --max-seconds 60 -o short.mp4
```

| Job | From | What it does |
|---|---|---|
| `short` | someone talking | pauses out, vertical frame, captions, loudness, export, conditions checked |
| `clean` | a phone clip or a recorded meeting | upright, noise and hum down, pauses out, loudness |
| `episode` | a podcast recording | noise down, loudness, chapters, the audio file and an audiogram |
| `everywhere` | one finished master | one file per destination named, each framed and checked for it |

- **It ends with the conditions of part 1**, the destination's and the caller's. What has a `fix` is
  put right and checked again, at most twice; the result says what was put right.
- **It never decides content.** Over the length, it writes nothing final and answers `needs` with how
  much is over and the pieces it could leave out, with their times and words, so the next call names
  them.
- **What it could not do is said first**: no speech engine and no cue file means no captions, and
  `captions` comes back as not done, not left out in silence.
- `--dry-run` shows the steps and the time each works on. `--keep-project` writes the project, so
  one step can be changed and the rest reused.
- The source is never written to.

## 3. How it is judged

`benchmarks/` gets a second set beside the 24 ordinary requests: whole jobs in a person's words,
each with conditions a script can measure ("make this a Reel under a minute, take out the pauses,
put captions on it"). The same requests go to 5.0, the last 4.x and ffmpeg alone.

## Settled

The owner left these open on 2026-12-22 and they go as recommended; each can still be changed.

1. A video over the stated length: the job stops and offers pieces to leave out. It does not choose.
2. No speech engine installed: the job goes on without captions and says so.
3. `short` comes first, then `clean`; `episode` and `everywhere` after those two have been measured.
