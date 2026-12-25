# Contributing to Hold

Hold is at the design stage: the most useful contributions today are comments on the [spec](docs/specs/2026-12-21-hold-design.md) and its open questions, in an issue.

- **One change per pull request**, with what was wrong, what changed, and how you tried it.
- **Commits** follow Conventional Commits, in English, under 72 characters.
- **Interface texts** are French; code and code comments are English.
- **Never edit `vendor/rustyfiles/`**: see [AGENTS.md](AGENTS.md) for how code from rustyfiles is reused.
- **Keyboard**: a change to a default shortcut updates [docs/shortcuts.md](docs/shortcuts.md) in the same pull request.

## Releasing

Anyone who can push to `main` and push tags does it the same way:

1. On a branch from `main`: `pnpm release-version X.Y.Z`. Rewrite the new section of `CHANGELOG.md` for the people who use Hold: it becomes the release notes.
2. Open the pull request `chore: release vX.Y.Z` from a branch `chore/release-vX.Y.Z`. It runs the smoke test too (`Build Windows`: the installer, installed and driven, about 15 min). Merge it once all its checks pass, smoke test included, and while it is up to date with `main`: a release whose merged tree the smoke test did not run on publishes nothing. If `main` moved since its last smoke test, merge `main` into the release branch first and wait for the smoke test again.
3. Tag the merge commit at once, without waiting for `main`'s checks:

   ```sh
   git switch main && git pull
   git tag -a vX.Y.Z -m "Hold X.Y.Z" && git push origin vX.Y.Z
   ```

[`release.yml`](.github/workflows/release.yml) builds and signs the installer while it checks the smoke test, CI and CI Windows of that commit, and publishes only if all three passed. The smoke test is taken from the release pull request alone; CI and CI Windows from it too when it tested the same tree, or else from `main`. If one failed for a passing reason, run it again, then the failed job of the release; otherwise fix it and release the next version. Never move a tag already pushed.

## License

By sending a pull request you agree that your contribution is licensed under the [Apache License 2.0](LICENSE), like the rest of Hold. Code you bring from another project must come with its license and notice, and that license must allow it.
