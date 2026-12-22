### Fixed

- Help texts say what the options do: `loudness.py --sample-rate` defaults to the source's rate, `audio.py --music-volume` and `--effects-volume` are a gain on the file, `color.py --retag` re-encodes where a stream copy cannot carry the tags, `render.py --work` names a new directory for each run and `--init` writes plain JSON, and `--dry-run` writes no output (`verify.py` ignores it).
- `cut.py`'s note on a copy whose picture and sound start apart says to drop `--no-edit-list`; it advised `--edit-list`, which is refused beside it.
- `contract --json` no longer lists `filter:eq` and `--fit blur` for `export.py`, which has no `--fit blur`.
- `references/workflow.md` no longer tells an agent to speed a clip up to reach a length: choose what to keep, trim, and retime only when asked, as SKILL.md says.
- `references/scripts.md` has the current safe zones of the delivery templates, the sizes `check.py --change-grid` needs, `scenes.py`'s default threshold and `join.py --copy`'s AAC rule, lists every key of a `render.py` project and every tool in its contents. Tests hold those lists to the code.
- README and `docs/contract.md`: tools probe their own input, so an agent does not start with `probe.py`; the `deprecated` list, the size of the contract, the writing systems `doctor` reports and the install sizes are current; `$S` is set before its first use.
- The demos "Lossless cut vs. accurate cut" and "Lossless cut that starts where asked" use `--no-edit-list` for the side that starts at the keyframe; since 3.0.0 both sides had been the same file.
