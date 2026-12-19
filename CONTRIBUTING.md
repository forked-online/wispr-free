# Contributing to Wispr Free

Changes follow **Issue → Spec → PR**. The issue records the problem. The spec records the agreed behavior. The PR shows what changed and how it was verified. Everyone follows the [Code of Conduct](CODE_OF_CONDUCT.md).

## 1. Open or find an issue

[Search existing issues](https://github.com/forked-online/wispr-free/issues) before opening a [bug report or feature request](https://github.com/forked-online/wispr-free/issues/new/choose). Describe **what** happens or should happen and **why** it matters. For a bug, include steps to reproduce it, expected behavior, and the app build, device and Android version where known. Use test text and redact private information from evidence.

## 2. Agree on a spec

Use the [spec template](docs/agent-context/plans/SPEC-TEMPLATE.md). Start by tracing the current behavior and its callers. Record the user-visible result, proposed approach, scope, edge cases, acceptance criteria, and how to verify the result. Include the issue link.

For a small, unambiguous fix, put those essentials in the issue before editing. For features, changes across multiple files, or changes that affect privacy or stored data, save a self-contained spec in `docs/agent-context/plans/`. Share the draft in the issue or link a branch that contains it, then record the maintainer’s approval before implementation. Return to the spec if evidence changes the agreed behavior or scope.

## 3. Implement and open a PR

- Branch from `develop` using `feature/`, `fix/`, or `chore/`. Target `develop` with the PR. Keep it scoped to the agreed issue.
- For behavior changes, run the failing test or reproducer first and record what failed. Apply the fix, rerun it, then run the relevant full checks. Exercise changed user-facing behavior through its normal entry point. Record Android device checks separately from JVM tests and build results.
- Use the [PR template](.github/pull_request_template.md). Link the issue and spec. Include exact verification commands and results, device details where relevant, and pending checks. See [build and test commands](README.md#build-and-test) and the [Android guide](android/README.md). Obtain maintainer approval before adding a dependency and run `node scripts/licenses.mjs` after dependency changes.
- The reviewer checks the diff and acceptance criteria against the spec and verifies the important behavior independently. Squash into `develop` when CI is green and review findings are resolved. Close the issue when its acceptance criteria have evidence. An issue that still needs phone QA stays open.
- Stable promotion is a separate merge-commit PR from `develop` to `main`, with real-device evidence, green CI, and the maintainer’s approval. Follow the [release guide](docs/release.md) for signing, tagging, and publishing.

## Humans and agents

- The maintainer owns product decisions, scope approval, dependency approvals, and release decisions. The contributor owns the work they submit, including checking any changes produced with an agent.
- The implementing agent starts from the approved issue and spec. It keeps edits within the assigned checkout and hands off the issue and spec links, branch or commit, changed behavior, verification output, and unresolved questions. Follow the [current working agreement](docs/agent-context/STATUS.md) for worker assignments and review ownership.
- A reviewer checks the implementation against the spec independently. Agents post publicly, commit, or merge only when authorized for the task. The maintainer owns publication and release credentials. For a durable decision or blocker, update the appropriate record under `docs/agent-context/` so the next person or agent can resume from the repo.
