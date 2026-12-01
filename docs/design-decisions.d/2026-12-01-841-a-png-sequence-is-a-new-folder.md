## After 4.38.2 — a PNG sequence is a new folder, written beside it first (#841)

- **`-o` names a folder that does not exist or is empty.** The frames are named by the tool,
  `<stem>_000001.png` ... (the input's stem, with any character outside `[A-Za-z0-9_.-]` made `_`, since the
  frames are read back through a glob), never by a pattern the caller passes: `output_extension_unsupported` still
  refuses `-o frame%03d.png` on every tool (#562). A folder that holds anything is refused (`output_exists`),
  `--overwrite` or not: replacing a folder of someone's frames one name at a time is the overwrite #562 closed.
- **ffmpeg writes only into a folder this run made.** `tempfile.mkdtemp()` creates a hidden sibling, the run
  records it in `STATE.written`, and `runner._check_output_path()` lets a numbered pattern through only into a
  folder in that set. After the check the folder is renamed into place; on any failure it is removed, so a
  failed run leaves no partial sequence.
- **RGBA, or `rgba64be` for a source deeper than 8 bits** (a pixel format ending in 9 to 16 bits, or 64): a
  10-bit ProRes 4444 keeps its depth, an 8-bit qtrle writes 8. No sound is written, and a note says so.
- **The check is the frame count and every frame's alpha**, paired frame by frame with the source's
  (`alpha_compare`), and every file is hashed into `manifest.json`. A failed check dies with `kind: verification`,
  the folder kept, as the other alpha presets do.
- **A dry run creates nothing** and records the command as the real run would write it (into the folder asked
  for), since the runner's guard would refuse the pattern into a folder that does not exist yet.
- Code: `export._png_sequence()`, `runner._check_output_path()`. Test:
  `test_export_png_sequence_keeps_alpha_frame_by_frame_in_a_new_folder`.
