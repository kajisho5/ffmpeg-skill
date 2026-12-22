### Fixed

- `overlay.py --position top-right`, `--opacity 1`, `--margin 24` and `--font "DejaVu Sans"` are obeyed with a `--brand` file (and `--margin 24` with `--platform`), as the documentation says. Each equals its default and was read as not given, so the brand's value was drawn. The same holds for an `overlays[]` entry of a `render.py` project and its timeline export. Left out, they are the brand's as before.
- `render.py --template NAME --logo FILE` draws the logo 160 px wide, or as wide as the `--brand` file's `logo_scale`, as `overlay.py --logo` does. It was drawn at the file's own width, so a large file covered most of the frame. `"scale"` in the `--write-project` file sets another width.
