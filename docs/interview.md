# One camera, two people

Mark where each person sits and when they speak. Run the plan locally without a speech model.

```json
{
  "clock": "source",
  "speakers": {"A": "left", "B": "right"},
  "turns": [
    {"start": 0, "end": 2, "speaker_id": "A"},
    {"start": 2, "end": 4, "speaker_id": "B"},
    {"start": 4, "end": 5, "speaker_id": "A"}
  ],
  "fallback": "wide"
}
```

Save this as `turns.json`. Replace the example turns with your own, or use the
`start`, `end` and `speaker_id` fields of a reviewed diarization result.
Audio labels alone cannot tell which side of the frame to show. Bare face tracking,
including the timed `--focus speaker@2` alias, uses visual evidence only.

```sh
ffmpeg-skill edit interview.mp4 --frame 9:16 --speaker-plan turns.json --dry-run --json -o preview.mp4
ffmpeg-skill edit interview.mp4 --frame 9:16 --speaker-plan turns.json --focus all@3-4 --captions words.srt --caption-clock source --captions-to out.srt --json -o out.mp4
```

A narrower frame is required. Review the `speaker_plan` intervals, in output seconds.
To override a mapping after a change of seats, give a turn its own `"focus":"30%"`
or a point such as `"focus":"720,270"`. Timed manual focus wins. The plan never
tries to identify somebody by appearance.

- `minimum` in output seconds suppresses short switches, and pauses and overlaps shorter than it stay on the speaker. Adjacent turns with the same view count as one shot. A delayed switch takes effect as soon as the hold ends if enough time remains. The default is zero.
- `min_confidence` is a value from zero to one. With a positive threshold, a turn
  with no confidence goes to the fallback.
- Silence, overlaps, unknown labels and low confidence use `wide` by default.
  Choose `hold` to keep the previous position, or `review` to require an explicit
  override before encoding. A preview still lists the uncertain intervals.
- Supply `speaker_plan`, `frame`, `caption_clock` and `json: true` in MCP edit wishes
  to request the same plan. Input files must be readable by the local host.

## Suggest switches from a previous diarization run

Save the complete JSON output of `diarization/infer` as `voices.json`. Use this
plan in place of the first example. Replace A and B with the actual labels and
check their positions in the picture. Run the same preview command before encoding.

```json
{
  "clock": "source",
  "speakers": {"A": "left", "B": "right"},
  "diarization": "voices.json",
  "minimum": 0.5
}
```

Paths are relative to the working directory. Use exactly one of `turns` or
`diarization`. The edit reads the saved result locally. It never invokes an
inference engine. The `evidence` field shows which timeline was used. When
available, `regular` preserves overlaps. An `exclusive` timeline alone cannot
show simultaneous speech. The worker triples carry no confidence score, so a
positive `min_confidence` sends them to the fallback. Supply reviewed `turns`
to add explicit confidence or per-turn positions.

## Clocks

Use `source` for the unedited files placed end to end in input order. A repeated file
occupies its full duration each time. The edit maps intervals through the kept pieces,
joins, speed change and crossfades. Use `output` for times measured on the finished cut.
Turn plans always declare a clock. External SRT and WebVTT files default to source time
with one input or output time with several. Set `--caption-clock` explicitly to change it.

`caption_reports` lists each external file, clock, cue counts and losses. Each loss
carries the original time range, one-based cue number and file identifier when present.
`outside_output` often means the captions were timed before editing. `source_removed`
means source time was excluded from the edit. `outside_source` marks a cue extending beyond the uncut inputs. Empty text and fragments of 20 ms or less
are also reported. For burned captions, `burned_cues` counts pages drawn for at least one
frame. Picture losses include `row_capacity` when the picture is full, `frame_rounding`
when the cue covers no frame and `row_overlap` when a previous cue occupies some
or all of its frames. A requested sidecar or subtitle track still receives those cues. Automatic captions are timed from the audio.
