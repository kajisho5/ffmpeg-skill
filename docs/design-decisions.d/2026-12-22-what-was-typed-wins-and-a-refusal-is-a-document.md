## After 4.40.43 — what was typed wins, and a usage error is a document

- **A value typed at its default is a stated value.** `overlay.py --position top-right`, `--opacity 1`,
  `--margin 24` and `--font "DejaVu Sans"` win over a `--brand` file (and the margin over `--platform`),
  as any other value does. The parser cannot tell a typed default from an option left out, so the
  command line is asked (`runner.given_options()`); the published defaults stay as they are. The
  XMEML export reads a project's keys the same way: a key the project has is stated, one it lacks
  is the brand's. Code: `decision.layer_defaults()`. Tests:
  `test_a_value_typed_at_its_default_wins_over_the_brand_and_the_platform`,
  `test_xmeml_overlay_takes_what_the_project_states_over_the_brand_like_the_render`.
- **Under `--json` argparse's own refusals print the failure document.** `kind: input`, exit code 2, the
  taught answer in `error.hint`; the usage text and the `try:` line stay on stderr word for word, for a
  caller that reads them there. There is no `error.reason`: a reason is a contract addition and the
  freeze holds. The usage record still says `kind: usage`. For the same freeze `export.py --list
  --json` carries its lines in `notes`, a key it has, not in a list of its own. Code:
  `runner.add_common()`. Test: `DocumentGuard`.
- **A pacing MP4 takes the format of an ordinary cut and keeps its own rate.** `silence.py --profile -o
  out.mp4` writes 4:2:0 H.264 tagged BT.709, or HEVC Main10 for an HDR source, at CRF 23 (HDR 25) and the
  AAC encoder's own bitrate, where an ordinary cut is CRF 18 and 192k. The rate is what the mode has
  always written; a new one would make `verify.py --profile`, which encodes the master again and
  compares, fail every MP4 made before. `$FFMPEG_SKILL_ENCODE` and `--hw` do not reach it for the same
  reason. Code: `pacing_edit.encode_delivery()`. Test:
  `test_mp4_delivery_is_the_line_an_ordinary_cut_gets`.
- **A `.flv` copied with its B-frame H.264 is `verified: false`.** The decode step reads the head as a
  player that seeks does, and that read decodes no picture there (#762), as in an `.avi` copy (#754).
  Before, such a file was not probed at all.
- **A delivery template's `--logo` is as wide as `overlay.py --logo` draws it:** 160 px, or the `--brand`
  file's `logo_scale`. A brand file's own logo is still drawn only when `--logo` is given. Code:
  `render.template_project()`. Test: `test_template_logo_is_as_wide_as_overlay_draws_a_brand_logo`.
