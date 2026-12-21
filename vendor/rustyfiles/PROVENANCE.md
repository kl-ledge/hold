# rustyfiles, copied into Hold

| | |
|---|---|
| Upstream | <https://github.com/gelenmedya/rustyfiles> |
| Commit | `00303a5d993a9e5fdd12c38e1c9b4f15ec70c2a9` (main, 2026-12-21, version 1.3.2) |
| License | MIT, © 2026 Özer Güzel (gelenmedya): [`LICENSE`](LICENSE) |
| Copied on | 2026-12-21, with `tools/sync-rustyfiles.sh` |

The files here are upstream's, **unchanged**. Hold's own changes never go into this folder: code that Hold adapts is copied out into Hold's crates, keeps the MIT notice at its top, and says which upstream file it came from (see [ADR 0002](../../docs/adr/0002-reuse-rustyfiles.md)).

This folder is not part of a build. Its crates use upstream's workspace (`workspace = true` dependencies), whose manifest is kept here as `Cargo.upstream.toml` for reference, under another name so that cargo does not take it for a workspace.

## What was copied

| Crate | What it holds upstream | Why Hold wants it |
|---|---|---|
| `rf-core` | The shared model: locations, history, entries, sorting, formats, bulk rename, transfer queue model, recycle bin, tags, the shelf, tree and pane compare | The core of every pane: listing model, sort keys, history, rename, compare |
| `rf-win` | Everything that talks to Windows: the file operation engine (copy, move, delete), shell icons and thumbnails, context menu, drag and drop, drives, clipboard, the name index, default file manager | The copy engine, icons, context menu, drives, index |
| `rf-shellguard` | Watches the Explorer replacement (a dependency of `rf-win`) | Needed to build `rf-win` |
| `rf-archive` | Browse, extract, create and edit ZIP, 7z, RAR, tar, ISO | Archives opened like folders, Alt F5 / Alt F9 |
| `rf-convert`, `rf-jxl` | The converter's core and its JPEG XL writer | Right-click › Convert, later lot |
| `rf-player`, `rustdecoder` | DirectLook's video and audio player, and its own video engine | Video in the quick view, later lot |
| `rf-elevate` | The helper that asks for administrator rights for one operation | Copies into protected folders |
| `rf-glass` | Window materials (Mica, acrylic) | Matching Berth's translucent surfaces |
| `rf-dialog` | The DLL that puts the file manager in other programs' Open and Save dialogs | Later lot, optional |

Also kept: `docs/design/` (folder tree, preview pane, property columns, recycle bin, rustdecoder), upstream's design notes for those parts.

## What was left out

| Upstream part | Why |
|---|---|
| `rf-app` | The GPUI interface. Hold's interface is Tauri and React, in Berth's design system ([ADR 0001](../../docs/adr/0001-stack.md)). Read upstream when porting a behaviour; nothing of it is copied as is. |
| `rf-mac`, `macos/`, `rf-linux` | Hold is Windows only |
| `rf-nearby` (Ferry) | Not planned |
| `rf-launcher`, `rf-startup`, `vendor/velopack` | Hold is installed and updated like Berth (NSIS, Tauri updater) |
| `rf-i18n`, locales, READMEs, themes, add-ons list | Hold is in French, with Berth's themes |

## Updating

```sh
tools/sync-rustyfiles.sh <commit>
```

It replaces this folder with the listed crates at that commit and rewrites the commit above. Review the diff, then say in the commit which upstream changes matter to Hold.
