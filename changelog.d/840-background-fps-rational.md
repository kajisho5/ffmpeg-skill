### Fixed

- `background.py --fps` takes a rational (`30000/1001`, `24000/1001`, `60000/1001`) as well as a number, and writes the canvas at exactly that rate: the rate was written with `:g`, so an NTSC rate came out as 29.97 and read back as 2997/100, on a different time grid from the programme the canvas is drawn to lie over. The result now reports the written rate as `r_frame_rate` (#840).
