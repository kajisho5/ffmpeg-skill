### Fixed

- README.md and README.ja.md say plainly in Requirements, and at the top of the GPU entry, that ffmpeg-skill ships no language model and needs no GPU or VRAM: FFmpeg runs on the CPU by default, `--hw` is the opt-in, and the calling agent may be a cloud service or a local model (#897).
