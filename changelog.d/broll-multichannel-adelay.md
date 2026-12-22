### Fixed

- `broll.py` delays every channel of a cutaway's audio on multichannel A-rolls (`> 2` channels) by keeping `silence_filter()`'s `adelay=<ms>:all=1` instead of rewriting it to stereo-only `adelay=<ms>|<ms>`.
