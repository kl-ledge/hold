# Hold

A file manager for Windows 11, made for Berth (`kl-ledge/berth`): rustyfiles' engine, Total Commander's keyboard, Berth's look. Licensed Apache-2.0.

**Status: lots 1 to 3 merged and released (0.2.0).** The owner's acceptance of lots 2 and 3 is still to do (`docs/recette/2026-12-21-lot-2.md`, `docs/recette/2026-12-21-lot-3.md`); the owner chose on 2026-12-22 to start lot 4 before it. **Lot 4 (preview and archives): built, on three stacked branches: the preview (`feat/lot-4-preview`), archives entered, browsed, seen into, opened and extracted, read only (`feat/lot-4-archives`), and whole archives made, extracted and tested (`feat/lot-4-pack`). The owner decided on 2026-12-23 that the lot is merged and released (0.3.0) once finished, without a try of theirs. The built app was started and driven on a CI runner (Windows Server 2025, `tools/smoke/`), which is not the owner's acceptance: that stays to do, on the released version (`docs/recette/2026-12-22-lot-4.md`). Alt F5, Alt F9 and Alt Maj F9 count as driven only if the last green run named in the acceptance sheet has them; until then they have only passed automatic tests, without a window.** (`docs/specs/2026-12-22-hold-lot-4-design.md`, `docs/plans/2026-12-22-hold-lot-4.md`).

Read before any work: the spec (`docs/specs/2026-12-21-hold-design.md`), the ADRs in `docs/adr/`, and for anything visible the mockups in `docs/mockups/`.

## Rules

- Code, identifiers and doc comments are English. Strings a person sees are French. Specs, plans, ADRs and acceptance notes are French.
- One Rust process owns the state. Views render a typed snapshot and send intents back (Berth's rule).
- Nothing that touches the disk, the shell or the network runs on the window's thread.
- All `unsafe` and Win32 live in `crates/hold-win` once it exists.
- Default keys follow Total Commander. Changing one means changing `docs/shortcuts.md` in the same commit.

## Layout and building

```
crates/hold-core     model and state; neither Windows nor Tauri: tested on Linux
crates/hold-engine   worker threads (listing, drives, icons, operations, previews, archive tables, passwords, temporary copies); tested on Linux with fake sources
crates/hold-archive  reading, extracting, checking and making archives, taken from rustyfiles' rf-archive; tested on Linux, its Win32 calls are hold-win's
crates/hold-win      Win32, all the unsafe; empty off Windows
apps/hold/src-tauri  the Tauri app (window, thin commands)
apps/hold/src        React views (Vite, port 1421: Berth's dev server keeps 1420)
```

| What | Where it runs |
|---|---|
| `cargo test -p hold-core -p hold-engine -p hold-archive`, `cargo clippy` of the same | WSL or Linux, and `.github/workflows/ci.yml` |
| `pnpm -r exec tsc --noEmit`, `pnpm exec eslint .`, `pnpm format:check`, `pnpm -r test` | WSL or Linux, and `ci.yml` |
| `cargo clippy --workspace`, `cargo test --workspace` (hold-win, the app) | Windows only: `tools/win/hold-build cargo …` or `.github/workflows/ci-windows.yml`. On a PC whose Windows has no linker, build from WSL: `CARGO_TARGET_DIR=target/xwin cargo xwin clippy --target x86_64-pc-windows-msvc --workspace`, the same with `cargo xwin test --no-run`, then run the test `.exe` files it names from WSL |
| `CARGO_TARGET_DIR=target/xwin cargo xwin check --target x86_64-pc-windows-msvc` | WSL with the msvc rust-std, as a quick check without linking. Plain `cargo check` cannot do it: `zstd` (hold-archive) compiles C and finds no `lib.exe` |
| The window | `tools/win/hold-build tauri dev` (Windows) |
| The built app, installed and driven by key presses, with pictures | `tools/smoke/smoke.ps1`, on a CI runner only: job `smoke` of `.github/workflows/build-windows.yml`, by a push on `build/**`. It takes the keyboard and the screen: never on a PC in use |
| The views against the mockup | `pnpm --filter @hold/app build`, then `node tools/render/{mockup,window,compare}.cjs docs/recette/captures/lot-4 dark` (one folder per lot, lot 3's is `lot-3`; PNGs, not committed; the `hold-icon` pictures are painted as the mockup draws its rows, `tools/render/fixtures.cjs`; the states are in `tools/render/states.cjs`, those of lots 2 to 4 against `lot-1/Window.dc.html` or, dark only, the canvas mockups) |

`tools/win/hold-build` mirrors the tree to `%USERPROFILE%\Workspace\hold` and runs there, with cargo's target in `%TEMP%\hold-target`; overrides go in an untracked `.hold-build.env`. `tools/check.sh` runs the whole gate. Never install GTK in WSL to build the app on Linux.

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

## Commits

Conventional Commits (`feat:`, `fix:`, `docs:`, `chore:`), subject under 72 characters, in English.
