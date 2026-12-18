---
name: primus-branch-isolation
description: Keep PRIMUS subsystems isolated and integrate only reviewed changes.
---
# Branch isolation

1. Keep `main` release-only and use `develop` as the integration target.
2. Create a narrowly scoped `feature/*` branch from the current `develop` head.
3. Do not mix unrelated subsystems or rebase/force-push public history.
4. Open a pull request into `develop` with scope, tests, limitations, and rollback notes.
5. Integrate only after diff review and required CI checks pass.
6. Never promote `develop` to `main` without the project owner's release approval.
