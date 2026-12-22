### Fixed

- The maintainer report on upload guidance (`.github/scripts/upload_guidance_report.py`) refuses a blank value in any evidence field (source, published limit, verification date, scope) and names the field. A published limit of one space counted as evidence and the row was reported as fresh; a blank scope passed too (#937).
