# Security Policy

## Reporting a problem

Please report it privately with GitHub's
[Report a vulnerability](https://github.com/kajisho5/ffmpeg-skill/security/advisories/new) form (Security tab, Advisories)
and not in a public issue or pull request. Only the maintainers see it until a fix is out.

What helps: the version (`ffmpeg-skill --version`), the call and the input that show it, and what somebody could do with it.

Only the newest version is supported.

## What you install, and what it touches

- **What is installed.** One program for your system, and the skill file that tells your agent about it. `npx ffmpeg-skill setup`
  also runs `brew`, `winget` or `apt-get` to get FFmpeg when `ffmpeg` does not run (`--no-ffmpeg` leaves that out).
- **What it reads and writes.** The files you name, and what the answer says it wrote beside them (`make short` writes a
  picture, and with `--page` a page). While it works it uses the system's folder for temporary files, and a hidden
  `.NAME.ffskill-PID` file beside an output it replaces. What it heard and saw in a clip is kept in your cache folder
  (`FFMPEG_SKILL_CACHE`, or `ffmpeg-skill` in the system's own), for you alone to read, so the next call need not listen again;
  `FFMPEG_SKILL_CACHE=off` keeps nothing.
- **What it starts.** `ffmpeg` and `ffprobe`, never through a shell; for `setup speech` also `curl`, `wget` or PowerShell; for
  `review` your browser.
- **What it refuses.** An input that FFmpeg would open as an address (`http:`, `tcp:`, `subfile,` and the like); a playlist
  (HLS, DASH, IMF, ffconcat, by name or by content); a pipe or a device; an output that is one of the inputs; a file that is
  already there, unless you say `--overwrite`. Every input is handed to FFmpeg with `-protocol_whitelist file`, so a file named
  inside another file is opened as a local file or not at all. `tests/edit.py` checks both.
- **Network.** None, but for `setup speech`, which fetches a speech model from Hugging Face at one fixed revision and compares
  its SHA-256. Nothing you edit ever leaves your machine.
- **`review`** answers on 127.0.0.1 only, under an address that is made up anew each time, and ends when the page is closed.

## Keeping it in bounds

- `FFMPEG_SKILL_ROOTS`: folders, separated by `:` (`;` on Windows). Everything that is read or written has to lie in one of
  them once links are followed; anything else is refused before FFmpeg starts. The system's folder for temporary files stays allowed. A font
  you name for a caption is not checked.
- `FFMPEG_SKILL_READ_ONLY=1`: `probe`, `check` and `cropdetect` write nothing at all.
- A container gives the strongest bound: only the folder with the clips, and no network
  (`docker run --network none -v "$PWD:/work" ...`).
