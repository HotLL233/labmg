# LabOS Art Frontend

The upstream revisions verified on 2026-11-02 are recorded in `upstream.json`.
Since 2026-11-14, LabOS uses native Art pages, buttons and navigation for material
workflows, records, management, auditing, trash and backup tools. The earlier
read-only migration phases no longer describe the current scope. See
[`UI_ART_NATIVE_CAPABILITIES.md`](../docs/UI_ART_NATIVE_CAPABILITIES.md) for the
implemented actions, validation evidence and remaining limitations; original MVP
parameter gaps remain listed in the development handoff.

```pwsh
pnpm install --frozen-lockfile --ignore-scripts
# Point LABOS_API_PROXY_URL at an isolated LabOS API.
pnpm dev
pnpm build
```

Open `http://localhost:3006/next/`. The dev server is loopback-only. Paths outside
`/next/` are proxied to the configured isolated LabOS backend, keeping existing
HttpOnly cookie sessions on the same origin;
there is no demo login, frontend password storage or mock API.

Historical isolated preview addresses are recorded in the migration documents;
do not assume those processes are running or reuse their database without an
identity check. A fresh isolated database starts at the real administrator setup
screen, not a pre-filled demo account. Upstream references must run separately;
never enter real LabOS credentials in their external demo services.
The isolated backend sets `LABOS_SEED_DEMO=0` so empty legacy tables do not
regenerate example records after restart. This opt-out does not erase stored data.

Do not run the upstream cleanup command against this frontend. The reviewed
cleanup is already applied, while the untouched upstream and user's lite-test
copy are preserved separately.

The production build goes to `frontend/dist/`, which is ignored by Git.
Deployment must copy that build to `src/public/next/` alongside the existing API.
When its index exists, the backend root also selects Art; legacy source remains
for regression reference, not as an Art business-action fallback. The dedicated
Windows packaging script performs this copy. Existing Docker/release scripts do
not assemble Art automatically. Windows rebuilds additionally require the fixed
runtime archives, notices and Windows tools listed in the handoff; cloning alone
does not provide those local inputs. This remains a development candidate, not a
formal release or a NAS deployment.
