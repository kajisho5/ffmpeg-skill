### Fixed

- `batch.py`: a recipe step writes only inside the batch. Only the step's script name was
  checked, so a recipe someone else wrote could point a side file or an output (`--edl`,
  `--timemap`, `--write-srt`, `--plan`, `-o`) at `../` or an absolute path and write or replace a
  file anywhere the user can write. Such a path is now refused before anything is written, dry
  runs included (`kind: input`, `error.reason: output_outside_batch`): a step writes under the
  input folder, the output directory, the work directory or the system temp directory, symlinks
  followed. A nested `batch.py` step keeps the outer batch's directories, and the audit record of
  a plan `render.py` refuses is not written beside a plan outside them. A recipe that wrote a side
  file elsewhere on purpose names a path under `output_dir` instead (GHSA-vp73-3mwv-x47j,
  reported by kasparovabi).
