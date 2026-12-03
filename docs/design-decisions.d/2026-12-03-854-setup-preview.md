## After 4.39.1 — setup's preview shows the plan, not readiness (#854)

- **The npm installer owns the preview.** `setup --preview` leaves skill files and package
  managers untouched and does not run doctor. It shares setup's destination selection and
  FFmpeg action, using the same `ffmpeg -version` probe so an executable that cannot run does not
  count as installed. A successful preview means a plan was printed, not that the machine is ready.
- **The 4.x setup default is unchanged.** `--no-ffmpeg` still suppresses only the package manager.
  The preview does not change the media tools' `--dry-run` or their result schemas.
- Code: `bin/install.js`. Tests: `test_setup_preview_leaves_agent_homes_unchanged` and
  `test_setup_installs_for_the_agents_found_and_only_runs_a_named_package_manager`.
