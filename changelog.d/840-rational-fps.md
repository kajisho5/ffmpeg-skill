### Fixed

- `--fps` takes a rational such as `30000/1001` as well as a number, in every tool that has the option, and the rate is written exactly. Before, `--fps 29.97002997` was written as `29.97`, which reads back as `2997/100`: a `background.py` canvas, or a clip conformed by `fit`, `grid`, `insert` or any tool's constant-rate output, was off an NTSC programme's time grid (#840; first reported and fixed for `background.py` by dgtlchika in #843).
