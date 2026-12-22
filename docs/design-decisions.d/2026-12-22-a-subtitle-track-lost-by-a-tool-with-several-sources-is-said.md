## After 4.40.43 — a subtitle track lost by a tool with several sources is said

- **`source_carry` stays absent for several sources, and the subtitle track alone is still said.** Which source's
  chapters, tags or channels a mixed output should carry is the tool's choice, so those are not compared. Whether a
  picture's subtitles came along is not a choice a caller can see: the rule that a dropped track is reported (above:
  "both cases report") had no one to state it for `sync.py`, `multicam.py`, `grid.py` and a render of several clips. The common
  writer now looks for the track in the inputs whose picture the output shows (`picture_from`, which the tool gives;
  the first input otherwise) and records `source_items_dropped` with their `paths`. An input read only for its sound
  or as the reference of a measurement (`sync.py --trim-second`'s REFERENCE) is not one of them. Code:
  `emit._report_lost_subtitles()`. Test: `test_a_lost_subtitle_track_is_said_whatever_the_number_of_sources`.
- **`sync.py --replace-audio` says it and does not carry the track yet**, though its picture is copied unmoved.
- **`reverse.py` without sound and `sync.py --trim-second` of a moved picture drop the track.** Both left the choice of
  streams to ffmpeg, which takes a text track along and leaves its cues at the source's times: the cues at 0.5 s and
  3 s of a reversed 6 s clip stayed there. A picture that moves leaves the track behind, as `speedramp.py` and a
  re-encoded cut do; an offset of exactly 0 keeps it. Test: `test_no_tool_leaves_the_choice_of_streams_to_ffmpeg`.
