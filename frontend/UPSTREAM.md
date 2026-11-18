# Art Design Pro Import

- Source: https://github.com/Daymychen/art-design-pro
- Commit: `f3aaf58eec1a0e988f162352c33862327a484f95`
- Verified: 2026-11-02
- Stable release recorded at the 2026-11-02 verification: `v3.0.2`, published 2026-03-15.
- Initial import: Gitee `6b6d781a63eb51782841ac9c29c2bb42a23911f2`, 2026-11-01.
- License: [MIT](LICENSE), copyright 2025 SuperManTT.

The Art Design Pro router, menu, table, search, theme, types and supporting
components originate from these revisions. The official main branch differs from
the initial import only in the sidebar collapse fix. That fix is merged while
retaining the LabOS mobile breakpoint and active-detail navigation.

The initial migration did not register demo views, but still contained unused
demo route modules, Mock files, notification/chat components and links. These
were removed on 2026-11-02. The earlier statement that there were no imported
demo files was too broad. Shared assets and reusable form/chart components
remain; they are not business records.

LabOS-specific files and modifications remain in this repository. The original
Gitee clone, official GitHub clone and the user's lite-test copy are unchanged.
The official reference runs independently; its external demo services must never
receive real LabOS credentials.

This frontend has its own package and lockfile. It does not change the four
backend runtime dependencies, database schema or business HTTP API. Native Art
pages, buttons and navigation now cover the existing LabOS modules; the original
UI source remains for contract and regression reference. Actual coverage and
remaining MVP parameter gaps are documented in the capability matrix and handoff.
An isolated Windows test package was built on 2026-11-17, but this remains a
development candidate, not a formal public release or an accepted NAS deployment.
Do not run the upstream destructive cleanup script against this frontend.
