## After 4.40.43 — loudness.py reports null for a file that does not exist yet

- **`loudness.py --dry-run` on an input that does not exist yet reports null.** The planned second pass needs numbers in
  its command, so the stand-ins stay there and a `notes` line says that they are; the `measured` block and
  `loudnorm_mode` are null and no `measured:` line is printed, in every mode. A file that exists is measured, as before.
  Code: `loudness.reported()`. Test: `test_loudness_reports_null_for_an_input_that_does_not_exist_yet`.
