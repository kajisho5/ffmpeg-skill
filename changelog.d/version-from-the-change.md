### Fixed

- A merge that changes only CI, tests or documents no longer publishes a new version, and one whose changelog says something was added is a minor: the version no longer depends on PR labels, which stopped being set on 2026-12-02.
- A change to `README.ja.md` or an architecture page republishes the website.
- A published GitHub release stays published: the job that kept a draft of the next release turned v4.40.44 back into a draft one second after it went out, and is removed.
