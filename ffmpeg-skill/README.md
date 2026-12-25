# ffmpeg-skill, as a plugin

The skill in `skills/ffmpeg-skill/SKILL.md`, by which an agent edits video and sound on your machine. The program is not in here:
the skill starts the version it was written for with `npx`, which needs Node.js 18 or newer and fetches it from npm
once; from then on it works without a network. It also needs
[FFmpeg](https://ffmpeg.org/download.html); `npx -y ffmpeg-skill setup` gets that too, and puts the program on PATH.

Every release writes this branch anew. The source, the changelog and the documentation: https://github.com/kajisho5/ffmpeg-skill
