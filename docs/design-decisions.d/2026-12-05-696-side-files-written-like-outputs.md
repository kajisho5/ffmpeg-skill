## After 4.40.6 — a side file a tool writes itself is rechecked like an output (#696, #743)

- **An existing side file is written in place.** An EDL, SRT, ASS, chapter list, project file or
  report that a caller named is written by `runner.write_sidecar()`: under the path's output lock, and
  only after `refuse_changed_output()` finds the file the output check decided about. Writing in place
  keeps its inode, mode, hard links and any symlink it is. The trade: a write that fails part way (a full
  disk, a stop) can leave that file cut short. It is not staged and swapped, which would replace the file
  with a new one that loses its links and permissions.
- **A new side file is staged and installed whole.** It is written to a hidden sibling and linked into
  place with `os.link()`, which refuses a file another process created at the path meanwhile
  (`kind: input`, `reason: output_exists`, the other file left as it was). A failed write leaves nothing.
- **The identity is recorded after the text is on disk**, so the same run may write the file again
  without `--overwrite`, and batch.py's ownership report holds the file's real size.
- Work files a tool makes for itself (concat lists, render.py's `work/` files and cache, metadata.py's
  ffmetadata temp, verify.py's sample cues) stay plain writes.
- Pinned by `test_a_side_file_is_rechecked_and_written_like_an_output_743` and
  `test_every_side_file_a_tool_names_goes_through_write_sidecar_743` (tests/test_contract.py).
