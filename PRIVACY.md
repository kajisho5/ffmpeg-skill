# Privacy

The built-in editor, face tracking and speech recognition process media locally.
The program sends no usage telemetry to the project. Files, transcripts, metadata,
paths and thumbnails may appear in command results. The agent or MCP client that
requested the work can receive those results and may send them to its own service.

## Network access and sharing

- npm and plugin installation contact their respective hosts. `setup` can call the system
  package manager to install FFmpeg. Use `--no-ffmpeg` to skip that step. `setup speech`
  downloads the selected speech model from Hugging Face, `setup lyrics` the models that follow a song.
- `update` asks GitHub for the newest release and downloads it. It does so only when you run it, or about once a day after
  `update --auto on`. Nothing about you, your machine or your files is sent, beyond what any download shows a server. The
  archive must have the checksum that was published with it. Both come from the same release over HTTPS: this finds a damaged
  download, and is no signature.
- Optional listeners, workers, compatibility providers and renderer projects run separate
  code with their own data policies. Review them before use. For confidential jobs, use
  trusted local tools, preinstall assets and enforce network isolation outside the program.
- `review` serves the local browser on loopback. An HTML file from `make short --page`
  may contain a preview of the **full source**, including discarded audio and video.
  Check `page_media.embedded` with `--json`. For sources over 300 seconds or a failed
  preview, playback requires the original at the reported location. The finished
  export is always a separate file. Even a page without video can disclose the
  transcript, local file paths and edit decisions. With `--glossary`, matched
  suggestions can appear in JSON and the HTML, including for discarded material.
  The dictionary stays local. Review and make short compare it after transcription. Send only the rendered clip
  if a recipient should see just the approved cut.
- [Isolate untrusted media before inspection](https://github.com/kajisho5/ffmpeg-skill/blob/main/SECURITY.md#untrusted-uploads).

## What is kept on your machine

The analysis cache can contain words with timestamps, face locations, cuts and encoded
video fragments. The default directory depends on the system.

| System | Default cache directory |
|---|---|
| Linux | `~/.cache/ffmpeg-skill/senses` or `$XDG_CACHE_HOME/ffmpeg-skill/senses` |
| macOS | `~/Library/Caches/ffmpeg-skill/senses` |
| Windows | `%LOCALAPPDATA%\ffmpeg-skill\senses` |

- `FFMPEG_SKILL_CACHE` selects a directory directly. Use a dedicated private directory.
  Set it to `off` to disable this persistent cache for future calls. `make short --no-cache`
  applies to one call. Neither setting removes earlier entries, exported files or logs.
- Cleanup runs during use. Analysis entries older than 30 days are eligible for deletion.
  Video fragment cleanup trims entries older than seven days or beyond 1 GiB.
  There is no background expiration service. To remove existing entries, stop any running
  jobs and remove only the dedicated cache contents. On Windows the parent directory
  can also contain your program and speech models.
- Preview removal with `ffmpeg-skill setup --uninstall --dry-run --json`. A full uninstall
  removes selected skill folders, the managed executable and the default model directory
  when no custom model path is configured. With `FFMPEG_SKILL_MODELS` set, use 5.6.5 or
  later to preserve the custom directory. Uninstall does not clear caches or usage logs.
- **A record of use, only if you turn it on.** `FFMPEG_SKILL_USAGE_LOG=1` adds one line for each run to
  `~/.local/state/ffmpeg-skill/usage.jsonl` (or under `XDG_STATE_HOME`, Windows: `%LOCALAPPDATA%\ffmpeg-skill\usage.jsonl`); an absolute path names another
  file. A line holds the command's name and version, whether it completed, the kind of the failure, the *names* of the options
  given, how long it took and FFmpeg's major version:
  `{"ffmpeg_major":8,"flags":["--end","--start","-o"],"kind":null,"reason":null,"seconds":0.81,"status":"completed","tool":"cut","version":"5.0.0"}`.
  It never holds the value of an option, a path, a file's name, a text, anything out of your media, a time of day, or a name of you
  or your machine. `ffmpeg-skill doctor --usage` counts it, without the file's place, in case you want to put it into an issue.

Questions: https://github.com/kajisho5/ffmpeg-skill/issues.
