# Privacy

ffmpeg-skill runs on your own machine. This page says what it does with data, as of the version it comes with.

- **Nothing is collected.** No telemetry, no analytics, no account. The project runs no server that could receive anything.
- **Your media stays where it is.** Files are read from and written to the paths you give. Nothing is uploaded, and no API key is
  read. What somebody says in a video is written down on your machine, by a model that lies on your machine.
- **Two commands fetch something, and only when you run them.** `ffmpeg-skill setup` gets FFmpeg with your system's package
  manager when it is missing (`--no-ffmpeg` leaves that out). `ffmpeg-skill setup speech` fetches a speech model from Hugging Face.
  Everything else works with the network off.
- **`ffmpeg-skill review`** shows its page to the browser on your machine and to nobody else, and the page loads nothing from
  anywhere. A page made with `--page` holds a small copy of the video: whoever you send it to can watch it.
- **Installing** with npm, or as a plugin from GitHub, is a download from that service, under that service's policy.

## What is kept on your machine

- **What was heard and seen**: the words of a clip with their times, where the faces are, where the cuts are. It is kept so that
  changing a title does not mean listening again, in `~/.cache/ffmpeg-skill` (macOS: `~/Library/Caches/ffmpeg-skill`, Windows:
  `%LOCALAPPDATA%\ffmpeg-skill`, or the folder `FFMPEG_SKILL_CACHE` names), readable by you alone. An answer nobody asks for again
  in 30 days is deleted. Delete the folder whenever you like. `FFMPEG_SKILL_CACHE=off` keeps nothing, and
  `make short --no-cache` does so for one call.
- **The program, its skill and the speech model**, where `setup` puts them. `ffmpeg-skill setup --uninstall` takes them away again.
- **A record of use, only if you turn it on.** `FFMPEG_SKILL_USAGE_LOG=1` adds one line for each run to
  `~/.local/state/ffmpeg-skill/usage.jsonl` (Windows: `%LOCALAPPDATA%\ffmpeg-skill\usage.jsonl`); an absolute path names another
  file. A line holds the command's name and version, whether it completed, the kind of the failure, the *names* of the options
  given, how long it took and FFmpeg's major version:
  `{"ffmpeg_major":8,"flags":["--end","--start","-o"],"kind":null,"reason":null,"seconds":0.81,"status":"completed","tool":"cut","version":"5.0.0"}`.
  It never holds the value of an option, a path, a file's name, a text, anything out of your media, a time of day, or a name of you
  or your machine. `ffmpeg-skill doctor --usage` counts it, without the file's place, in case you want to put it into an issue.

Questions: https://github.com/kajisho5/ffmpeg-skill/issues.
