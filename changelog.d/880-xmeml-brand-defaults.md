### Fixed

- `render.py --export-timeline edit.xml`: with a brand file, an overlay that writes out a logo's position `top-right`, opacity `1` or a margin of `24` is placed with the brand's values, as the render places it; a video layer with no frames in its window is still checked before it is left out (follow-up to #880, #849).
