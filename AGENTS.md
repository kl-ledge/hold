# Hold

A file manager for Windows 11, made for Berth (`kl-ledge/berth`): rustyfiles' engine, Total Commander's keyboard, Berth's look. Licensed Apache-2.0.

**Status: design only.** No application code yet. Lot 1 of `docs/plans/2026-12-21-hold-roadmap.md` creates it.

Read before any work: the spec (`docs/specs/2026-12-21-hold-design.md`), the ADRs in `docs/adr/`, and for anything visible the mockups in `docs/mockups/`.

## Rules

- Code, identifiers and doc comments are English. Strings a person sees are French. Specs, plans, ADRs and acceptance notes are French.
- One Rust process owns the state. Views render a typed snapshot and send intents back (Berth's rule).
- Nothing that touches the disk, the shell or the network runs on the window's thread.
- All `unsafe` and Win32 live in `crates/hold-win` once it exists.
- Default keys follow Total Commander. Changing one means changing `docs/shortcuts.md` in the same commit.

## vendor/rustyfiles

- A frozen copy of `gelenmedya/rustyfiles` (MIT). **Never edit files there.** `tools/sync-rustyfiles.sh <commit>` replaces it; `vendor/rustyfiles/PROVENANCE.md` says which commit and what was copied.
- It is not built. To use code from it, copy the file into a Hold crate, keep the MIT notice at the top, and name the upstream path and commit on the line under it:

  ```rust
  // Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
  // From rustyfiles crates/rf-win/src/fastcopy.rs at 00303a5, adapted for Hold.
  ```

- A bug found in copied code is proposed upstream too, following rustyfiles' own `AGENTS.md`.

## Commits

Conventional Commits (`feat:`, `fix:`, `docs:`, `chore:`), subject under 72 characters, in English.
