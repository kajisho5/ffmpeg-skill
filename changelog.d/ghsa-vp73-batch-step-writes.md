### Fixed

- `batch.py`: a recipe step writes only inside the batch. Only the step's script name was
  checked, so a recipe someone else wrote could point a side file or an output (`--edl`,
  `--timemap`, `--write-srt`, `--plan`, `-o`) at `../` or an absolute path and write or replace a
  file anywhere the user can write. Such a path is now refused before anything is written, dry
  runs included (`kind: input`, `error.reason: output_outside_batch`): a step writes under the
  input folder, the output directory, the work directory or the system temp directory, symlinks
  followed. A nested `batch.py` step stays inside the inner batch and the outer one, and the audit
  record of a plan `render.py` refuses is not written beside a plan outside them. A side file
  named `-` is checked as the file of that name in the working directory, which is what gets
  written (under `FFMPEG_SKILL_ROOTS` too), and so is a `--work` or `--cache` directory named
  like a stream (`pipe:w`) for `batch.py` and `render.py`. Only `-`, the null device and `pipe:` with
  a number are streams to the directory guards; `pipe:x.json` is a file. A written path with `..`
  is held to the allowed directories at each point before a `..` and in its lexical form too, so
  `link/../x` and `missing/../../x` cannot create a directory, a lock or a log outside them; with
  `FFMPEG_SKILL_ROOTS` set, an output given as `../x` from a working directory outside the roots
  is refused even where it ends inside them (give it as an absolute path). The folder an output's
  name is in is held to them as well: a name that was a link outside them pointing in had its
  lock and staging file made beside it, and was replaced by the written file there. A recipe's `suffix` and `ext` are parts of the
  delivered file's name and are refused with a path separator: `"suffix": "/../../x"` had the
  result delivered outside `output_dir`. A recipe that wrote a side file elsewhere on purpose
  names a path under `output_dir` instead (GHSA-vp73-3mwv-x47j, reported by kasparovabi).
