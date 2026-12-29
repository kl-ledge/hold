# Hold

A file manager for Windows 11, made for Berth (`kl-ledge/berth`): rustyfiles' engine, Total Commander's keyboard, Berth's look. Licensed Apache-2.0.

**Status: lots 1 to 4 merged and released (0.3.0), then the shares of a server and the WSL distributions (0.3.1, PR #16) and the account a server asks for (0.3.2, PR #18); lot 5 (search) is specified and validated by the owner (2026-12-23); its PR 2 (the name index and Ctrl F) is released (0.4.0); its PR 3 (Alt F7, the results tab, `feat/lot-5-advanced`) is coded and tested on Linux, its search's Windows tests run on a real PC; neither is tried in the window nor measured on Windows yet (`docs/recette/2026-12-23-lot-5.md`).** The owner's acceptance of lots 2, 3 and 4 is still to do, on the released version (`docs/recette/2026-12-21-lot-2.md`, `docs/recette/2026-12-21-lot-3.md`, `docs/recette/2026-12-22-lot-4.md`); lot 4 was merged and released on 2026-12-23 after a CI run of the built app (`tools/smoke/`), not an owner's try. The owner decided on 2026-12-23 that the next lot is lot 5, search (`docs/plans/2026-12-21-hold-roadmap.md`), then lots 6 and 7, and that remote sources (SMB, SFTP, S3, FTP; spec `docs/specs/2026-12-23-hold-sources-distantes-design.md`, mockups `docs/mockups/sources-distantes/`, issue #15) come after lot 7.

Lot 6 (the settings) is released in part (0.8.0): the Paramètres window and its sections, the interface's size, the copies' speed and check; then 0.8.1: the columns, the files' colours and the keyboard shortcuts (its PR 7 to 10); then 0.8.2: the narrow layout, in width and in height (PR #56, `docs/specs/2026-12-24-hold-0.8.1-etroit-design.md`). The Total Commander import (`wincmd.ini`) was dropped on 2026-12-25 at the owner's request: it will not be made, not even later. Not yet tried by the owner.

Agents (Claude Code and other MCP clients, on Windows or in WSL) are released (0.8.2, part one of three, PR #47; 0.9.0, parts two and three, PR #62 and #64; `docs/specs/2026-12-24-hold-agents-design.md`): they read through the open Hold with `hold-mcp.exe` (`status`, `list_folder`, `search_names`, `search_files`, `show`), over a pipe kept to the Windows account; on by default, `"agents": false` in `settings.json` turns it off. The person's guide is `docs/agents.md`: a change to the tools, their limits or their messages changes it too. Part two lets them act, shows what they do in the « Agents » panel (`apps/hold/src/views/AgentsPanel.tsx`, `crates/hold-core/src/state/agent_panel.rs`), where the person answers their questions, and brings the switch « Accès des agents » in Paramètres › Général; part three starts Hold without its window when an agent calls while it is closed (`hold.exe --background`, `apps/hold/src-tauri/src/{instance,window}.rs`; the desktop starts it, `crates/hold-win/src/desktop.rs`; it closes by itself 5 minutes after the last agent), and installs `hold-mcp.exe` beside `hold.exe` (`tauri.bundle.conf.json`, `installer/hooks.nsh`). The owner tried a build of it on 2026-12-25; the acceptance sheet (`docs/recette/2026-12-24-agents.md`) is still to do. `rename_many` and `folder_sizes` came after (`docs/specs/2026-12-29-hold-agents-renommer-mesurer-design.md`), then `compare_folders` and `find_duplicates` (`docs/specs/2026-12-29-hold-agents-comparer-doublons-design.md`), `test_archive` and `tags` (`docs/specs/2026-12-29-hold-agents-archives-etiquettes-design.md`), then `sync_folders`, which only the person's yes starts (`docs/specs/2026-12-29-hold-agents-synchroniser-design.md`); not tried by the owner yet.

Lot 7 (Hold opened by Berth) goes on beside lot 6: its PR A (the command line, one window) is released (0.7.0), driven by a script on a CI runner and not tried by the owner yet; its PR B is in Berth (kl-ledge/berth#163), merged after 0.7.0 (`docs/recette/2026-12-24-lot-7.md`); its theme part waits for lot 6.

Read before any work: the spec (`docs/specs/2026-12-21-hold-design.md`), the ADRs in `docs/adr/`, and for anything visible the mockups in `docs/mockups/`.

## Rules

- Code, identifiers and doc comments are English. Strings a person sees are French. Specs, plans, ADRs and acceptance notes are French.
- One Rust process owns the state. Views render a typed snapshot and send intents back (Berth's rule).
- Nothing that touches the disk, the shell or the network runs on the window's thread.
- All `unsafe` and Win32 live in `crates/hold-win` once it exists.
- Default keys follow Total Commander. Changing one means changing `docs/shortcuts.md` in the same commit.
- A feature a person sees brings its clip of « Quoi de neuf » in the same pull request, in the next version's folder, `apps/hold/whats-new/<x.y.z>/`: invented data only, three version folders at most; a fix has none ([how](CONTRIBUTING.md#whats-new-clips)). `pnpm release-version` refuses a final version whose features have none.

## Anonymize everything

This repository is public, and its history is forever. Nothing in it may name a real place, machine, company or person.

- **What is never written:**
  - a real server, host or machine name;
  - a real domain or network share;
  - a company, client or employer name;
  - a person's name, account or e-mail;
  - an IP address, or a path under a real user folder;
  - anything copied from a real network.
- **Where the rule applies:** code, tests and fixtures, specs, plans, ADRs, acceptance notes, mockups and their screenshots, logs, commit messages, branch names, pull requests, issues and comments.
- **What to use instead:** made-up stand-ins.
  - hosts: `srv.exemple.lan`, `vps-prod.exemple.fr`;
  - shares: `\\srv.exemple.lan\depot`;
  - people: `Alice`, `Bob`;
  - e-mail: `alice@exemple.fr`;
  - addresses: `192.0.2.x`, `198.51.100.x`, `203.0.113.x` (the ranges reserved for documentation).

  A screenshot is taken from a mockup or a test setup with those names, never from a real machine.
- **Before every commit and push:** read the diff and the commit message for real names. A name seen on your own PC, in a terminal or in an error message is real, even if it looks harmless.
- **If one is found:**
  1. Stop: push nothing and open nothing.
  2. Tell the owner.
  3. Only the owner decides whether to rewrite history. A later commit that removes the name does not remove it from the history.

  Never write the real name in the report, the issue or the fix: say where it is (file and line), not what it is.
- **Commit authorship is the exception:** the owner signs commits with their own name and e-mail, and the owner has allowed this. A commit's author and committer fields are not a finding: do not report them, do not ask to change them, and do not rewrite them. The rule above covers everything else, commit messages included.

## Layout and building

```
crates/hold-core     model and state; neither Windows nor Tauri: tested on Linux
crates/hold-engine   worker threads (listing, drives, icons, operations, previews, archive tables, passwords, temporary copies, the name index and its indexer, the advanced search (finder) and the results tab's listing); tested on Linux with fake sources
crates/hold-archive  reading, extracting, checking and making archives, taken from rustyfiles' rf-archive; tested on Linux, its Win32 calls are hold-win's
crates/hold-mcp      hold-mcp.exe, the MCP server agents launch: passes their calls to the Hold that runs, or that it starts, over its named pipe, translates the paths of WSL; tested on Linux, but for the pipe
crates/hold-win      Win32, all the unsafe; empty off Windows
apps/hold/src-tauri  the Tauri app (window, thin commands, the agents' pipe opened or closed as `agents` says)
apps/hold/src        React views (Vite, port 1421: Berth's dev server keeps 1420)
```

| What | Where it runs |
|---|---|
| `cargo test -p hold-core -p hold-engine -p hold-archive -p hold-mcp`, `cargo clippy` of the same | WSL or Linux, and `.github/workflows/ci.yml` |
| `pnpm -r exec tsc --noEmit`, `pnpm exec eslint .`, `pnpm format:check`, `pnpm -r test` | WSL or Linux, and `ci.yml` |
| `cargo clippy --workspace`, `cargo test --workspace` (hold-win, the app) | Windows only: `tools/win/hold-build cargo …` or `.github/workflows/ci-windows.yml`. On a PC whose Windows has no linker, build from WSL: `CARGO_TARGET_DIR=target/xwin cargo xwin clippy --target x86_64-pc-windows-msvc --workspace`, the same with `cargo xwin test --no-run`, then run the test `.exe` files it names from WSL `hold-build cargo test` runs each test program through `tools/win/run-test.ps1`: a crash of AMD's `atidxx64.dll` as a program exits, all its tests passed, is said and is not a failure |
| `CARGO_TARGET_DIR=target/xwin cargo xwin check --target x86_64-pc-windows-msvc` | WSL with the msvc rust-std, as a quick check without linking. Plain `cargo check` cannot do it: `zstd` (hold-archive) compiles C and finds no `lib.exe` |
| `tools/check-msvc.sh` | WSL, no Windows linker nor C compiler needed: `cargo clippy -D warnings` for `x86_64-pc-windows-msvc` on the whole workspace, the app included (`check` for `cargo check`). Types and lints only: nothing linked, no test run; its header says what it stands in for |
| The window | `tools/win/hold-build tauri dev` (Windows) |
| The installer | `cargo build --release --locked -p hold-mcp`, then in `apps/hold` `pnpm tauri build --bundles nsis --config src-tauri/tauri.bundle.conf.json` (`build-windows.yml` builds the programs side by side, then runs `tauri bundle`). That file wants `target/release/hold-mcp.exe`: `tools/win/hold-build` has its cargo target elsewhere |
| An agent on the development Hold | `tools/win/hold-build cargo build -p hold-mcp`, then `hold-mcp.exe --dev` (from cargo's target, under `debug`) as a stdio MCP server; `--distro <name>` when it is not launched from a folder of the WSL distribution. Without `--dev` it speaks to the installed Hold |
| The built app, installed and driven by key presses, with pictures, and an agent on it | `tools/smoke/smoke.ps1`, on a CI runner only: job `smoke` of `.github/workflows/build-windows.yml`, by a push on `build/**`, and on every release pull request (`chore/release-v*`): the release pull request passes the smoke test, or `release.yml` publishes nothing; it publishes the installer tested there, and `pnpm release-merge` merges that pull request. It takes the keyboard and the screen: never on a PC in use |
| A clip of « Quoi de neuf » | `pnpm --filter @hold/app build`, then `pnpm whats-new:record <x.y.z> <id>`: WSL or Linux, with `ffmpeg` and `ffprobe`; not in CI |
| The views against the mockup | `pnpm --filter @hold/app build`, then `node tools/render/{mockup,window,compare}.cjs docs/recette/captures/lot-4 dark` (one folder per lot, lot 3's is `lot-3`; PNGs, not committed; the `hold-icon` pictures are painted as the mockup draws its rows, `tools/render/fixtures.cjs`; the states are in `tools/render/states.cjs`, those of lots 2 to 4 against `lot-1/Window.dc.html` or, dark only, the canvas mockups) |

`tools/win/hold-build` mirrors the tree to `%USERPROFILE%\Workspace\hold` and runs there, with cargo's target in `%TEMP%\hold-target`; overrides go in an untracked `.hold-build.env`. `tools/check.sh` runs the whole gate. On a PC without Rust on the Windows side, `hold-build cargo` stops with code 127 (« cargo is not installed on the Windows side »), and so does `check.sh`; `HOLD_SKIP_WINDOWS=1 tools/check.sh` runs the rest and ends by saying the Windows lines were not run. Never install GTK in WSL to build the app on Linux.

Git hooks are opt-in: `git config core.hooksPath .githooks` (lefthook, Berth's setup).

## vendor/rustyfiles

- A frozen copy of `gelenmedya/rustyfiles` (MIT). **Never edit files there.** `tools/sync-rustyfiles.sh <commit>` replaces it; `vendor/rustyfiles/PROVENANCE.md` says which commit and what was copied.
- It is not built. To use code from it, copy the file into a Hold crate, keep the MIT notice at the top, and name the upstream path and commit on the line under it:

  ```rust
  // Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
  // From rustyfiles crates/rf-win/src/fastcopy.rs at 00303a5, adapted for Hold.
  ```

- A bug found in copied code is proposed upstream too, following rustyfiles' own `AGENTS.md`.
- Code copied from Berth (`kl-ledge/berth`, MIT) keeps Berth's notice the same way:

  ```rust
  // Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.
  // From Berth crates/berth-core/src/settings/store.rs at fde6d58, adapted for Hold.
  ```

## Releasing

The steps are in [CONTRIBUTING.md](CONTRIBUTING.md#releasing): follow them in order. A pushed final tag is the deployment: `release.yml` signs the installer that the release pull request tested and publishes it, and every installed Hold is offered it.

- Merge the release pull request with `pnpm release-merge <number>`, never with GitHub's button or `gh pr merge`. If it refuses, do what it says: do not go around it.
- Merge nothing else into `main` from the moment the release pull request's checks start until it is merged: they would have to run again.
- Rehearse `release.yml` before the tag when it or `tools/release/` changed since the last release.
- Never move or delete a tag already pushed. A release that failed for good is replaced by the next version.

## Commits

Conventional Commits (`feat:`, `fix:`, `docs:`, `chore:`), subject under 72 characters, in English.
