### Fixed

- `speedramp.py` names the seconds that a last segment ending before the clip leaves out.
- `speedramp.py`, `deinterlace.py --mode field`, `fit.py --smooth` and `multicam.py` keep a 30000/1001 source at 30000/1001 (60000/1001 for fields), not 2997/100, a difference `join.py --copy` refuses the file for beside its source.
