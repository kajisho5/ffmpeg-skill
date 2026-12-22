### Fixed

- `broll.py --audio mix` and `--audio b` on an A-roll with more than two channels (5.1, 7.1, quad, 2.1) start the cutaway's sound at `--at` on every channel. Only the first two waited; the others, among them the centre that a mono voice is put on, played at the start of the film with `verified: true` (#947).
