### Fixed

- A merge that changes only CI, tests or documents no longer publishes a new version, and one whose changelog says something was added is a minor: the version no longer depends on PR labels, which stopped being set on 2026-12-02.
- A change to `README.ja.md` or an architecture page republishes the website.
