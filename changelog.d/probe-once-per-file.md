### Changed

- A tool reads an unchanged file with ffprobe once per run instead of once per question: `fit.py --aspect 9:16 --fit crop` read its input 9 times (once per crop sample) and now reads it once, 30 ffmpeg/ffprobe calls down to 20 and 3.76 s down to 2.95 s on a 3 s 720p clip. A file that is rewritten during the run (a new inode, size or modification time) is read again.
