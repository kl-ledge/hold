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
2. Open the pull request `chore: release vX.Y.Z` from a branch `chore/release-vX.Y.Z`. It runs the smoke test too (`Build Windows`: the installer, installed and driven). Once all its checks pass, merge it with `pnpm release-merge <number>`, not with GitHub's button: it merges only if the smoke test, CI and CI Windows ran on the very tree the merge makes, without which nothing can be published. If it refuses because `main` moved, merge `main` into the release branch and wait for the checks again.
3. Only if this prints something, the release's own tools changed since the last version, and are tried before the tag:

   ```sh
   git switch main && git pull
   git diff --stat "$(git describe --tags --abbrev=0)" -- .github/workflows/release.yml tools/release
   ```

   Run `gh workflow run release.yml --ref main` and wait for it to pass. It signs the installer with the real key and publishes nothing. If it fails, do not tag: fix it in a pull request from a branch `chore/release-vX.Y.Z-fix`, which runs the smoke test like step 2, merge it the same way, and rehearse again.

4. Tag the merge commit, without waiting for `main`'s checks:

   ```sh
   git switch main && git pull
   git tag -a vX.Y.Z -m "Hold X.Y.Z" && git push origin vX.Y.Z
   ```

[`release.yml`](.github/workflows/release.yml) checks the smoke test, CI and CI Windows of that commit, and, if all three passed, signs and publishes the installer the smoke test drove: nothing is built again. The smoke test is taken from the release pull request alone; CI and CI Windows from it too when it tested the same tree, or else from `main`. If one failed for a passing reason, run it again, then the failed job of the release; otherwise fix it and release the next version. Never move a tag already pushed.

## License

By sending a pull request you agree that your contribution is licensed under the [Apache License 2.0](LICENSE), like the rest of Hold. Code you bring from another project must come with its license and notice, and that license must allow it.
