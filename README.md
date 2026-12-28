# Hold

Hold is a file manager for Windows 11, made for [Berth](https://github.com/kl-ledge/berth). In a ship, the hold is where the cargo is stowed; in Berth, it is where your files are. It takes what makes [rustyfiles](https://github.com/gelenmedya/rustyfiles) fast (listing, copies and previews that never wait on the window) and what makes [Total Commander](https://www.ghisler.com) quick to drive (two panes, function keys, marking, a command line), in Berth's look.

**Status: lots 1 to 5 released (0.5.0), then 0.6.0 (letters filter the pane, Ctrl F searches the open folder first), 0.7.0 (one Hold window, that Berth can open on a folder or a file), 0.8.0 (lot 6, part one: the Paramètres window, the interface's size, the copies' speed and check), 0.8.1 (its columns, files' colours and keyboard shortcuts, and a fix for files of one name moved together), 0.8.2 (the narrow layout: Hold in a narrow or low window, as on a small screen at 175 or 200 %; and agents, part one of three: Claude Code and other MCP clients read through the open Hold with `hold-mcp.exe`), 0.9.0 (agents act on files, under the person's eye, with Hold open or closed, and the installer brings `hold-mcp.exe`), 0.9.1 (what is copied as a path lights up, and settings that cannot be saved are said), 0.9.2 (Paramètres keeps Berth's defaults when Berth's file cannot be read, and « Restaurer » counts only what differs), 0.9.3 (Windows shutting down during a copy: it asks first, and no cut file of Hold's looks whole), 0.9.4 (the « Agents » panel shows each agent by its logo, its lines by urgency), 0.9.5 (the sidebar is back, and Ctrl M renames several files at once), 0.9.6 (lot 8, part one: Comparer and Synchroniser, the disk usage, links, Ctrl V of a text or a picture, the mouse's side buttons and drag to select, cut copies resumed), 0.9.7 (drag and drop, in Hold and with the Explorer, and video and sound in the preview), 0.9.8 (the duplicates in the disk usage, a zip, 7z or tar changed in place, and Ctrl Z after a copy leaves what was changed since), 0.9.9 (« Rechercher » an update in Paramètres › À propos, and a text or a picture dropped from a browser) 0.9.10 (« Comparer deux fichiers par contenu », colour tags and « Regrouper par », the Git state in the panes), 0.9.11 (a copy into a share never opened asks for the account, and a move that would lose files' extra data asks first), and 0.9.13 (the command palette, Ctrl K; the disk usage of a whole drive, opened in the other pane; the SMB, SFTP, FTP and S3 connections; 0.9.12 was not published), the acceptance of lots 2 to 5 still to do. Lot 5 (search): Ctrl F finds a file by its name in the open folder, or with Tab on every drive at once, through an index Hold keeps of the drives; Alt F7 searches by name, content, size and date, inside archives too, and puts its results in a tab where the file keys work. It was tested on Linux with fake drives and its search on a real Windows, not yet tried in the window nor measured on Windows, and its [acceptance](docs/recette/2026-12-23-lot-5.md) comes after. Lot 4 (preview and archives): files previewed, archives entered like folders and read only, whole archives made, extracted and tested. It was released without a try by the owner (their decision, 2026-12-23): the built app, compressing, extracting, testing and a name conflict included, was only driven by a script on a CI runner (Windows Server 2025), and the owner's [acceptance](docs/recette/2026-12-22-lot-4.md) comes after.** Agents: [how to set them up](docs/agents.md) (French), and their [acceptance](docs/recette/2026-12-24-agents.md) to do. Lot 1 lists folders; lot 2 adds two panes, marking, the command line and favourites; lot 3 the file operations (copy, move, delete, the queue, undo, the clipboard, the context menu); lot 4 the preview (Ctrl Q, F3, F4) and archives; lot 5 the search (Ctrl F, then Alt F7). The [plan](docs/plans/2026-12-21-hold-roadmap.md) has the lots that follow.

The UI is in French; code and code docs are in English, as in Berth.

## What it will be

- One folder on screen, two with one key (Ctrl F11) or the « Deux volets » button; tabs in each pane.
- Total Commander's keyboard: F3 to F8, Space and Insert to mark, Tab to switch panes, Ctrl Q for the quick view, letters into the command line. Every shortcut can be changed.
- rustyfiles' engine: folders listed off the window's thread, its copy engine, archives (ZIP, 7z, RAR, tar, ISO) opened like folders, previews, a name index of the drives for instant search.
- Copies in the background: a window first, folded into a small indicator in the title bar, never a bar that shifts the panes.
- Berth's design system (Ledge, palette « Établi »), and Berth's « Fichiers » dock slot opening Hold.
- Claude Code and other MCP clients working through Hold, on Windows or in WSL, in the background; nothing replaced nor deleted for good without your answer.

The full list, with where each feature comes from: [docs/features.md](docs/features.md).

## Documents

| | |
|---|---|
| Design spec | [`docs/specs/2026-12-21-hold-design.md`](docs/specs/2026-12-21-hold-design.md) |
| Features | [`docs/features.md`](docs/features.md) |
| Keyboard shortcuts | [`docs/shortcuts.md`](docs/shortcuts.md) |
| Hold for agents: set up, limits | [`docs/agents.md`](docs/agents.md) |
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
docs/shortcuts.md    the 131 actions and their default keys
docs/agents.md       Hold for Claude Code and other MCP clients (French)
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
