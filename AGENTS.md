# AGENTS.md — Wispr Free

Start with [`docs/agent-context/STATUS.md`](docs/agent-context/STATUS.md): the current state, the next step and the working agreement.

For issue triage, specs, implementation handoffs, and PRs, follow [CONTRIBUTING.md](CONTRIBUTING.md).

## Branches

- **`develop`** is the development branch. Start every change from it, on its own `feature/`, `fix/` or `chore/` branch, and open the PR against `develop`.
- **`main`** is the stable upstream. It only receives PRs from `develop`, once a version works on a real phone. Never commit to it directly.
- Squash-merge into `develop`. Merge `develop` into `main` with a **merge commit**; a squash would make the two branches conflict later.
- Merge only when CI is green. Merging into `main` needs the maintainer's OK each time.
- Merging releases nothing. A release starts with a `v*` tag on `main`: see [`docs/release.md`](docs/release.md).

## Checks

Build and test commands are in [`android/README.md`](android/README.md) and [`README.md`](README.md). After any dependency change, run `node scripts/licenses.mjs`.
