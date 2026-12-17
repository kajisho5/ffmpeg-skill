### Changed

- `references/gotchas.md` says what to do when a source already has burned-in subtitles before a reframe and new captions (#902). They survive the reframe, no check sees them, and the same line ends up shown twice. Look at a frame first, then crop the band away or cover a known box with `redact.py`, then caption.
