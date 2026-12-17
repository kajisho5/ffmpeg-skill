### Fixed

- `render.py --export-timeline edit.xml`: an overlay with a `platform` and a written `margin` of `24` keeps the destination's safe margins, as the render does. `overlay.py` and the export now read a layer's default position, opacity, margin and width through one function (#849).
