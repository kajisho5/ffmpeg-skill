### Changed

- `caption.py`, `graphics.py` and `overlay.py` copy AAC sound into an MP4, MOV or MKV output instead of encoding it again, since they draw on the picture and leave the sound alone. A render no longer adds one AAC generation per drawing stage (seven at 192k measured 6.4 dB more noise than one). Other codecs are encoded to AAC as before.
