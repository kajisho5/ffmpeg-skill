## After 4.31.0 — a crop window that moves over time: `fit.py --crop-path` (#803)

- **The path reaches ffmpeg as a `sendcmd` command file, for every length, not as an expression.**
  `crop`'s `x` and `y` are expressions evaluated per frame, and `sendcmd` can set them at a time, so
  one line per point (`T crop x 656, crop y 0;`) moves the window with no limit on the point count
  beyond `--crop-path`'s own (100000). A piecewise `if(lt(t,..),..)` expression is O(points) long
  on each axis and one argument of the command line: at 3600 points (a 30-minute talk at 2 points
  a second) it would be some hundreds of KB (estimated, not built), over Linux's 128 KB per
  argument, and a Windows command line is 32 KB in all. Two ways in, a short expression and a file past some length, would be
  two code paths that give the same picture, one of them tested only by a long path; there is one,
  and the dry run's command line is `sendcmd=f=FILE,crop=W:H:X0:Y0,scale=...`, the same for 2 points
  and 5000. The file is a temp file written before the run and removed at exit, a dry run's included
  (the command it prints names a file that is gone; `crop_path` and the path file are the record).
  Code: `fit.crop_path_commands()`, `fit.main()`. Test:
  `test_a_dry_run_reports_the_path_without_decoding_and_a_long_path_is_not_one_expression`.
- **`step` writes the point; `linear` writes an expression of the frame's time, per segment.** The
  segment from point i to point i+1 is one line at point i's time: the constant for `step`, and
  `2*round((x_i+slope*(t-t_i))/2)` for `linear`, kept even so 4:2:0 never rounds it again (`crop`
  floors an odd offset to the chroma grid, which drew the window a pixel off, #512). The window on a
  frame is the last point at or before that frame's time (`sendcmd` applies a line to the frame
  whose time reaches it), so a point on the frame grid is exact on that frame. Before the first
  point the window is the first point (`crop`'s own start value); after the last the segment is a
  constant. A short path is said in `notes` when the held part is more than a frame of the clip.
  Test: `test_step_holds_each_point_and_a_repeated_time_is_a_cut`,
  `test_a_path_shorter_than_the_clip_holds_its_ends_and_says_so`.
- **A jump is a cut on one frame, never a slide.** Two points at one time: the earlier one has no
  line (a segment of no length), the later is the window from that time, so the earlier is reached
  by the slide toward it and left at once. A `detection-skill/reframe@1` window whose `shot` differs
  from the one before it is a cut the same way: the segment into it is the earlier point held, so
  the window stays on the last window of the shot before until the new shot's first window's time.
  Tests: `test_linear_moves_between_points_and_never_slides_into_a_jump`,
  `test_a_reframe_document_cuts_at_a_shot_boundary_and_says_its_schema`.
- **A window the picture cannot take is refused before ffmpeg runs, never clamped**, so
  `crop_path.clamped_points` is always 0 and says that no point was moved. Refused (`kind: input`,
  `crop_path_window`): an odd size, x or y (even for every pixel format: the output is 4:2:0 and a
  half-sample offset is not one window), a window outside the displayed frame at any point (linear
  between two inside points stays inside), a size that is not `--aspect` (a side may be 1 px off,
  as an even window of 9:16 is 608x1080, not 607.5), a reframe@1 `frame_size` that is not the input's
  displayed size, a window of another size inside one document. `crop_path_invalid`: the file is not
  there or not a regular file, over 32 MB, not JSON, not an object, no point, over 100000 points, an
  entry without numeric t, x and y, x or y not whole pixels, a time before 0 or before the one
  before it. The path is read like every other input file: `read_json` (roots guard, plan input,
  nesting bound), and it may not be the output (`output_is_input`, a dry run's included).
  Test: `test_a_path_that_cannot_be_followed_is_refused_before_ffmpeg_runs`,
  `test_the_path_is_not_the_output_and_options_that_place_the_window_are_refused`.
- **Not supported, refused with the option named (run it as a second `fit.py` step):** `--crop-x` and
  `--crop-y` (given at all, 0.5 included: they start unset in `main()` so the default cannot hide
  them), `--rect`, `--zoom`, `--duration` (a trim or a retime moves the clock the points are on),
  `--rotate` and `--flip` (they change the frame x/y are in), and a `--fit` other than `crop` or no
  `--aspect` (the aspect is the window's shape). `--fps`, `--width`, `--height` and the fades are
  allowed: the regrid and the sizing come before `sendcmd` and `scale`, the fades after. A source
  with rotation metadata or non-square pixels is taken in its displayed frame, as `--fit crop` takes
  it (the window is checked against that frame).
- **`crop`, `picture` and `crop_check` are not reported with a path.** They describe one rectangle
  (#519, #570, #581) and a moving window is not one; `crop_path` is the report (`source`, `schema`,
  `points`, `interpolation`, `window`, `first_t`, `last_t`, `clamped_points`), and `picture` for a
  path would be a measurement of one frame. A reframe@1 document's `subject_inside` is not copied
  in. `schema` is `detection-skill/reframe@1` for a document with `windows` (a different `schema`
  string is refused) and `plain` for `points`. The reader takes `frame_size` as `{width, height}` or
  `[width, height]`; `window` as `{width, height}`, else the first window's own size.
- **`t` is the clock the filter sees, which is the input's clock when nothing trims it.** ffmpeg
  starts a file's clock at its earliest stream, so a picture that starts later than the sound is
  found at its own first time, as `cut.py --start` counts it. Not measured on an input whose first
  frame is not at its file's start, or on a variable-frame-rate source beyond the conform the other
  crops use.
