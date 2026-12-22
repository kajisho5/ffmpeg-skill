### Fixed

- The release check says what real footage it read. `npm run release-check -- --corpus` fails when a sample it should check is not cached, and lists each one as measured, missing or failed; it passed on whatever happened to be there. `--corpus ID,ID` checks the samples named, and a mistyped flag is refused before the first step (#851).
