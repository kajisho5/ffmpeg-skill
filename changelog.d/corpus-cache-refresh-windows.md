### Fixed

- The corpus downloader can refresh an existing cache on Windows, including
  `--force` downloads and replacement of truncated files. The downloaded size
  and any pinned digest are checked before replacing the cached file.
