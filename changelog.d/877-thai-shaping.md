### Fixed

- `caption.py` draws Thai, Lao, Khmer, Myanmar and Indic cues through the generated ASS with
  `shaping=complex`: the `subtitles=` filter shapes simply and silently dropped Thai tone marks
  above upper vowels (`ที่` came out `ที`) (#877).
