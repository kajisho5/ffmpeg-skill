### Fixed

- `caption.py` shapes a Thai, Lao, Khmer, Myanmar or Indic word in a caption that is mainly in another script: 4.40.12 looked at the caption's main script, so a Thai word in a Japanese cue still lost or misplaced its marks. A dry run of `--transcribe --lang th` shows the filter the run will use, and one without `--lang` says that it depends on the words. A build without the `ass` filter is refused before the `.ass` file is written (#877).
