### Fixed

- An option given an empty value (`--end ""`, an unset shell variable) is refused instead of read as left out, on every tool; an option whose help says what empty means (`metadata.py --title ""` clears the tag) keeps it.
- A negative time is refused by every tool that reads a time or a length (`look.py --at -1` wrote a frame stamped `-1:59:59.000`; `graphics.py` and `overlay.py --start/--end -1` were planned); `caption.py --offset` and a `cut.py --remove` range still take one.
- 0 is refused where it meant nothing: `insert.py --width/--height`, `join.py --width/--height/--sample-rate`, `multicam.py --auto/--max-offset/--analyze-seconds/--width/--height`, `grid.py --font-size`, `sync.py --drift-window`.
- `look.py --tiles`, `fit.py --aspect`, `overlay.py --position` and `check.py --expect-changed`'s rectangle read plain whole numbers (`1_0x1` was a 10x1 sheet, `+16:9` an aspect), and `fit.py --aspect 0:9` is refused (it gave `--width 200` a 200x200 frame).
- `fit.py --rect` refuses another option whose value is the word `crop` (only `--fit crop` goes with it); `speedramp.py --speed --end 0.00001` is refused as a span that holds no frame, not as an unreadable `0.0-1e-05:2`.
- `sync.py`, `join.py`, `multicam.py`, `grid.py`, `probe.py` and `verify.py` read their inputs around an option placed between them (`sync.py a b --json c` refused `c`).
- `cropdetect.py --dry-run` and `insert.py --dry-run` plan on an input an earlier stage writes, as `scenes.py` does, instead of failing in ffmpeg or calling it a video.
