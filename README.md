# Hold

Hold is a file manager for Windows 11, made for [Berth](https://github.com/kl-ledge/berth). In a ship, the hold is where the cargo is stowed; in Berth, it is where your files are. It takes what makes [rustyfiles](https://github.com/gelenmedya/rustyfiles) fast (listing, copies and previews that never wait on the window) and what makes [Total Commander](https://www.ghisler.com) quick to drive (two panes, function keys, marking, a command line), in Berth's look.

**Status: lots 1 to 3 released (0.2.0), the acceptance of lots 2 and 3 still to do. Lot 4 (preview and archives) is built: files previewed, archives entered like folders and read only, whole archives made, extracted and tested. It will be released as 0.3.0 without a try by the owner (their decision, 2026-12-23): the built app was only driven by a script on a CI runner, and the owner's acceptance comes after. Alt F5, Alt F9 and Alt Maj F9 count as driven only if the last green run named in the [acceptance sheet](docs/recette/2026-12-22-lot-4.md) has them; until then they have only passed automatic tests, without a window.** Lot 1 lists folders; lot 2 adds two panes, marking, the command line and favourites; lot 3 the file operations (copy, move, delete, the queue, undo, the clipboard, the context menu); lot 4 the preview (Ctrl Q, F3, F4) and archives. The [plan](docs/plans/2026-12-21-hold-roadmap.md) has the lots that follow.

The UI is in French; code and code docs are in English, as in Berth.

## What it will be

- One folder on screen, two with one key (Ctrl F11) or the « Deux volets » button; tabs in each pane.
- Total Commander's keyboard: F3 to F8, Space and Insert to mark, Tab to switch panes, Ctrl Q for the quick view, letters into the command line. Every shortcut can be changed, and Total Commander's own settings (`wincmd.ini`) can be imported.
- rustyfiles' engine: folders listed off the window's thread, its copy engine, archives (ZIP, 7z, RAR, tar, ISO) opened like folders, previews, a name index of the drives for instant search.
- Copies in the background: a window first, folded into a small indicator in the title bar, never a bar that shifts the panes.
- Berth's design system (Ledge, palette « Établi »), and Berth's « Fichiers » dock slot opening Hold.

The full list, with where each feature comes from: [docs/features.md](docs/features.md).

## Documents

| | |
|---|---|
| Design spec | [`docs/specs/2026-12-21-hold-design.md`](docs/specs/2026-12-21-hold-design.md) |
| Features | [`docs/features.md`](docs/features.md) |
| Keyboard shortcuts | [`docs/shortcuts.md`](docs/shortcuts.md) |
| Plan, in lots | [`docs/plans/2026-12-21-hold-roadmap.md`](docs/plans/2026-12-21-hold-roadmap.md) |
| Decisions (ADRs) | [`docs/adr/`](docs/adr/) |
| Mockups and the clickable prototype | [`docs/mockups/`](docs/mockups/) |
| The rustyfiles code, and where it comes from | [`vendor/rustyfiles/PROVENANCE.md`](vendor/rustyfiles/PROVENANCE.md) |

## Repository layout

```
docs/specs/          the design spec (French)
docs/plans/          the plan, one lot after another (French)
docs/adr/            decisions already taken
docs/mockups/        the design canvas: four screens, one of them a working prototype
docs/features.md     every feature, with its source and its lot
docs/shortcuts.md    the 117 actions and their default keys
crates/              Hold's Rust: core, engine, archives, Win32
apps/hold/           the Tauri app and its React views
vendor/rustyfiles/   rustyfiles' engine crates at commit 00303a5, unchanged, MIT
tools/               sync-rustyfiles.sh: refresh the copy from upstream; smoke/: the built app driven on a CI runner
```

## License

Hold is licensed under the [Apache License 2.0](LICENSE).

The code under [`vendor/rustyfiles/`](vendor/rustyfiles/) is © 2026 Özer Güzel (gelenmedya) and stays under its own [MIT license](vendor/rustyfiles/LICENSE). Code taken from it into Hold keeps that notice; see [NOTICE](NOTICE), which also holds the notices of the libraries the archive reader adds. The installer ships `LICENSE` and `NOTICE`.

## Legal

Hold isn't endorsed by or affiliated with rustyfiles or its author, nor with Christian Ghisler or Total Commander. Total Commander is a trademark of Christian Ghisler. Windows is a trademark of Microsoft Corporation.
