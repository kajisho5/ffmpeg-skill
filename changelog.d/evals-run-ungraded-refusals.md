### Fixed

- `evals/run.py` no longer passes a prompt it has nothing to check: a refusal or must-fail prompt with no `expect` slot and no grader regex is listed as `SKIP` (not graded), so a transcript claiming to have blurred every face automatically no longer passes `r01-face`. The summary reads passed/graded, and `--json` adds `graded`.
