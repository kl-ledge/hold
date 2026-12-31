# Changelog

Newest first. `pnpm release-version <x.y.z>` adds a section from the Conventional Commit subjects since the last tag; it takes the introduction of `Unreleased` with it. Edit it before the release commit if a line needs it, and move the lists of `Unreleased` into it.

## 0.14.4 - 2026-12-31

« Inverser la sélection » takes the folders too, and the sidebar remembers the groups of favourites you unfolded.

Tried: the tests on Linux and on Windows. Not tried by hand in Hold's window.

### Fixes

- the groups of favourites unfolded in the sidebar are still unfolded at the next start, where they all folded
- « Inverser la sélection » (`*` on the numeric keypad) inverts the folders too, where they stayed as they were: with 3 folders marked out of 10, the 7 others are

## 0.14.3 - 2026-12-30

The sidebar remembers the folders of connections you folded. They are all unfolded at the first start of this version: fold them once more.

Tried: the tests on Linux and on Windows. Not tried by hand in Hold's window.

### Fixes

- the folders of connections folded in the sidebar are still folded at the next start, where they all unfolded

## 0.14.2 - 2026-12-30

Dragging files out of Hold works even when their folder changes at that very moment.

Tried: 447 drags to the Desktop on eight Windows machines, each just after a change in the folder: all of them left, where about 1 in 17 did nothing before. Not tried by hand in Hold's window.

### Fixes

- dragging files out of a folder that changes at that very moment (a download, a copy) could do nothing: they leave now

## 0.14.1 - 2026-12-29

The clips of « Quoi de neuf » play on more graphics cards. If you closed the page in 0.14.0, « Revoir » in Paramètres › À propos opens it again.

Tried: the four clips play to their end in Edge, on a graphics card that fails on the former ones. Not tried by hand in Hold's window on that card.

### Fixes

- « Quoi de neuf »: the clips play on graphics cards that fail on their former format (VP9), where the page said « La vidéo ne se lit pas ». They are in VP8 now

## 0.14.0 - 2026-12-29

After an update, Hold shows what is new in short clips. Ctrl B shows the files of a folder and of all its subfolders in one list. The settings are laid out anew, connections are kept in nested folders, S3 and FTP connections can go through an SSH bastion, FTP through the PC's proxy too, and agents compare folders and synchronise them with your yes, find duplicates, test archives and use the colour tags.

Tried: the tests on Linux and on Windows, some of them on a real disk. S3 and FTP through a real OpenSSH bastion, in containers. Not tried with a real agent, on a real WSL folder, nor with OneDrive; nor a bucket or an FTP server behind a bastion or a proxy by hand in Hold's window. The new settings and connections were compared with their mockup in pictures of the built views, not used by hand in Hold's window. « Quoi de neuf » was opened and played by the smoke test, not by hand. The Ctrl B list was not tried by hand either, nor on OneDrive or a slow share.

### Features

- « Quoi de neuf »: at the first start after an update, a page shows one short clip for each new feature, once. « Revoir » in Paramètres › À propos opens it again. Never at a first install; the clips are in Hold, nothing is downloaded
- Ctrl B gathers in one list the files of a folder and of all its subfolders, with their path; Ctrl B again goes back to the folder
- F5 and F6 from that list can keep the subfolders, with one Ctrl Z for the whole; Ctrl M renames files of different folders together, each in its own
- Paramètres: the sections are grouped by family, and the settings of a page sit in cards. No setting changes
- Paramètres › Connexions: a list over the whole width, filtered as you type, and a page for each connection
- connections are kept in folders and subfolders: « Nouveau dossier », a folder's menu, or dragging. Removing a folder removes no connection: what it holds goes up one level. The connections' folders show in the drives' menu and the sidebar too
- « Bastion » replaces « Passer par »: one field, where you pick a bastion or type `utilisateur@serveur` to make one. The bastions have their own tab
- « Bastion » in an S3 connection: a bucket that only a private network reaches opens through one of the bastions of Paramètres › Connexions. Every request to the service goes through it, never directly nor through the PC's proxy; signing in to an AWS account (SSO) goes as before. The secret key kept stays kept when the bastion changes
- « Bastion » in an FTP connection too: its commands and its files go through the bastion, in passive mode
- « Proxy » in an FTP connection: « Celui du PC » goes through the HTTP proxy of `HTTPS_PROXY`. Many proxies let the connection through and not the transfers, whose ports change: Hold tries one as it connects, and says so
- agents: `compare_folders` compares two folders, by size and date, or by contents if asked; `find_duplicates` finds the files with the same content and the room to gain, and removes nothing. Both go on in Hold when they last longer than a call. An agent already open must be started again after the update
- agents: `test_archive` reads a whole archive and says whether it is good, or what the format does not let it prove; `tags` reads the colour tags, and adds or takes them off when asked
- agents: `sync_folders` brings a folder up to date from another, one way, both ways or as a mirror. Hold compares, then shows the whole plan in one window: nothing changes before your yes, and « Annuler » takes it back where there is a recycle bin; without one, the window says which old versions are erased

### Fixes

- `hold-mcp.exe` and `hold-s3.exe` no longer look like `hold.exe` in a list: their small icons are drawn anew
- comparing folders (Maj F2) tells `a` from `A` in WSL: a file missing on one side could pass for its twin. « Par contenu » reads `a.txt.` itself, and no longer `a.txt` in its place

### Known limits

- a copy from the Ctrl B list that was cut goes on with the subfolder it was in only: press F5 again for the next ones
- SMB goes through no bastion; a `ProxyJump` of `~/.ssh/config` is not followed for S3 nor FTP: the bastion is chosen in the connection
- agents: a tag an agent changes is not undone by Ctrl Z nor in the « Agents » panel; the agent is told the tags before
- agents: the symbolic links of WSL may not be known as links when two folders are compared

## 0.13.0 - 2026-12-29

A bastion or an SFTP server that `ssh` reaches through a company's proxy opens in Hold too, and agents can rename many entries at once and see what takes room in a folder.

Tried: the tests on Linux and on Windows in CI, and the release workflow's smoke test; on a real Windows PC, a small program using Hold's SSH code signed in to a real bastion through `connect.exe` and an HTTP proxy; on GitHub's machines, Hold closed and opened again some 4,900 times without staying behind. Not tried by hand in Hold's window: neither a `ProxyCommand`, nor the two new tools with a real agent, nor the new icons on an installed Hold.

### Features

- the `ProxyCommand` of `~/.ssh/config` is followed, for a bastion and for an SFTP server; it was ignored, and the host reached directly. Hold starts the program written there, as `ssh` does, and the form names it. Give the host by its name in that file, not by its address
- agents: `rename_many` renames entries of one folder in one operation, with one undo; if one name is refused or taken, nothing is renamed. `folder_sizes` gives what a folder takes and its biggest entries
- `hold-mcp.exe` and `hold-s3.exe` have an icon and a name of their own in Explorer and the Task Manager

### Fixes

- Hold could, rarely, stay running without its window after it was closed, and then not open again, without a word: it now ends at once
- Ctrl M: a name that does not change no longer blocks the others. In WSL, `a` can no longer become `A` when `A` is there, and names that differ only by case are renamed in a safe order

### Known limits

- a `ProxyCommand` that needs a shell (a pipe, a redirection, a `.bat` file) is refused; the host was tried directly before
- an agent's session started before the update must be started again: `hold-mcp.exe` and `hold.exe` have to be of the same version
- `folder_sizes` gives the first level only when the disk stops answering, and does not say so

## 0.12.1 - 2026-12-29

Hold's icon is easier to see.

Tried: the new icon compared with the old one at every size on a dark and a light background, and the release's checks in CI, its smoke test included. Not looked at on an installed Hold.

### Fixes

- the app icon looked small beside the others and its tile was pale: the drawing is larger, on an almost black tile without the light border. Windows may keep showing the old one for a while, until it refreshes its icons


## 0.12.0 - 2026-12-29

An SFTP connection can go through an SSH bastion, and folders and files can be compared with a server.

Tried: the tests on Linux and on Windows in CI, and the release workflow's smoke test; SFTP through a real OpenSSH bastion, in a container. Not tried by hand in Hold's window: neither the bastions, nor Ctrl Alt T with Windows' own `ssh.exe` through one, nor a comparison with a real server.

### Features

- bastions: Paramètres › Connexions has their list, which folds. « Passer par » in an SFTP connection chooses one, or adds one without leaving the form. « Tester » on a bastion shows the key to check and asks for its passphrase or password
- when a bastion is chosen, Hold never connects directly: if the bastion is gone, refuses or does not answer, the connection stops and the message says which of the two failed
- a `ProxyJump` of `~/.ssh/config` is followed when no bastion is chosen; it was ignored, and the server was reached directly
- Ctrl Alt T goes through the same bastion
- « Comparer les dossiers » and « Comparer les fichiers » read SFTP, FTP and S3 too: a disk and a server, or two servers. The connection must be open in a pane. Nothing is written to a server, and « Par contenu » says how much it will download before it does

### Fixes

- « Oublier le mot de passe » could, rarely, leave the password in Windows' Credential Manager without saying so; a password just kept could be lost the same way
- an attempt to connect given up with « Annuler », and which succeeded late, could replace the connection opened since

### Known limits

- bastions are for SFTP only: FTP, S3 and SMB connect without them
- one bastion, not a chain of them; a `ProxyJump` under `Match` or in an `Include` is not read, and the server is then tried directly
- a bastion that asks for a one-time code is not taken
- a host already behind a `ProxyJump` is asked for its kept password once more: a kept password now belongs to the way it was typed for
- a host behind a chain of jumps, or behind a `Host *` jump that also matches the bastion itself, is now refused; it was tried directly
- a comparison with a server does not synchronise: use « Marquer dans les volets », then F5. A file sent to S3 by Hold does not carry its date, so it is compared by its size

## 0.11.2 - 2026-12-29

0.11.1 was tagged but never published: this version is the first with what follows.

S3 connections open behind a company's proxy.

Tried: the tests on Linux and on Windows in CI, and the release workflow's smoke test; on a real Windows PC behind a proxy, a small program using Hold's S3 code opened an Amazon bucket with an SSO profile. Not tried by hand in Hold's window.

### Fixes

- S3, the sign-in of an AWS profile on SSO and the region asked for a pasted `s3://` bucket go through the proxy of `HTTPS_PROXY` (else `ALL_PROXY`), except for the hosts of `NO_PROXY`. Where the network lets nothing out directly, the connection was refused, often with « Le profil … n'a pas donné de clés » although the profile was right. The PC itself and services at an `http://` address are still reached directly
- « Tester » on a connection not created yet, when the server's key or certificate has never been seen, says to create the connection first, then to open it in the pane; it named « Ouvrir dans le volet », greyed until « Créer »

### Known limits

- only a proxy at an `http://` address is used; Windows' own proxy settings and its automatic script (PAC) are not read
- when the proxy itself refuses, the message still speaks of the profile or of the service

## 0.11.0 - 2026-12-28

A toolbar under the title bar holds your shortcuts: Hold's functions and the programs of your PC, one click away.

Tried: the tests on Linux and on Windows in CI, and the release workflow's smoke test. Not tried by hand in Hold's window: a real program launched from the bar, its icon, and a program dropped from the Explorer.

### Features

- the toolbar: add a shortcut with « + », by dropping a program on the bar, or with « Ajouter aux raccourcis… » in a program's right-click menu; drag a button to move it, right-click it to change it, take it out, add a separator or show the names. What does not fit goes under « » »
- a program receives what you choose: nothing, the open folder, the marked entries (or the one under the cursor), the folders of both panes, or a line of your own; the window shows the command as it would run. In an archive or on a server, a program that wants a folder or files is greyed and says why
- a program that is no longer there is marked on the bar; a click offers to find it again or to take the shortcut out
- the command palette (Ctrl K) finds the programs of the bar by their name
- Paramètres › Volets et onglets › « Barre de raccourcis » hides the bar; it is shown at first, even empty

## 0.10.0 - 2026-12-28

The sidebar's « Connexions » shows the connections under their groups, which fold with a click.

Tried: the tests on Linux and on Windows in CI, and the release workflow's smoke test. The groups in the sidebar were not tried by hand in Hold's window.

### Features

- the sidebar's « Connexions »: the connections without a group first, then each group of Paramètres › Connexions, in the order of the drives' window; a click on a group folds it. Folded, it is lit when the active pane is on one of its connections. Groups are unfolded again each time the bar shows

## 0.9.13 - 2026-12-28

S3 connections work from the installed Hold: the installer brings `hold-s3.exe`, which 0.9.12 left out.

Tried: the tests on Linux and on Windows in CI, and the release workflow, which now stops when the installer lacks `hold-s3.exe` or `hold-mcp.exe`. Not tried by hand.

### Fixes

- the installer now brings `hold-s3.exe`; 0.9.12 left it out, so S3 showed as not installed. An update closes a `hold-s3.exe` still running before it replaces it

## 0.9.12 - 2026-12-28

Ctrl K opens the command palette: a piece of a function's name finds it and runs it, with its key of the moment beside it. A function that can do nothing where you are is greyed and says why.

« Utilisation du disque » measures a whole drive or share, from the first row of its root, and opens what it shows in the other pane.

Remote connections are offered. Paramètres › Connexions saves SMB, SFTP, FTP/FTPS and S3 connections (S3 also with compatible services such as MinIO), and a pane opens them like a folder: browse, copy, move, rename and delete, and F5 or F6 between the PC and a server or between two servers. A certificate or a host key never seen asks first, with its fingerprint, before « Faire confiance ». Passwords and keys are kept in Windows' credential store, each bound to its server.

Tried: the tests on Linux and on Windows in CI; the remote tests against Samba, OpenSSH, proftpd and vsftpd (FTPS) and MinIO and Versity containers; the release workflow's smoke test. By hand in Hold's window on a real Windows PC (a debug build of the evening's main, not the installer): the connections' forms and « Tester », SMB, SFTP, passive FTP and FTPS, S3 on MinIO, with keys and with AWS profiles from a test .aws (a bucket of 41,000 objects, a bucket with versions), and a public Amazon bucket's region, browsing, F5, F6, renaming, deleting, a connection cut and « Reconnecter », the trust of a new host key and certificate, and an SFTP send cut halfway (the original stays whole). What it found was fixed and tried again before this release, or is written below as a limit. Not tried by hand, among others: Enter, F3 and F4 (with its sending back) on a server's files, the measures of a server, active FTP, the SSH agent, and a send cut between its two renames.

### Features

- the command palette (Ctrl K, Ctrl Maj P): the words in any order, without case or accents; the last five functions used first; Entrée or a click runs the function on the pane as it was
- the first row of a drive's, a share's or a Linux distribution's root is the root itself: Ctrl Maj U on it measures all of it, « Chercher les doublons » too
- a row of the measure, a cell of its map or a copy among the duplicates opens in the other pane: the button on the row, right-click, Ctrl PgPréc, or Ctrl ↑ for a new tab
- Paramètres › Connexions, with « Tester »; the sidebar's « Connexions » section and « Nouvelle connexion… » in the drives' window
- F4 on a server's file edits a copy on the PC and sends it back when it is saved (« Renvoyer »); Paramètres › « Modifications non renvoyées » lists the copies not sent back yet, to send back, open or abandon; the old files kept beside on servers are listed in the copies' window and can be deleted
- SFTP: a password or a key, « Retenir le mot de passe », and the hosts already trusted; replacing a file keeps the old one beside it under a hidden name, where the server renames safely
- FTP and FTPS: explicit or implicit FTPS (port 21 or 990 unless one is written, and an unwritten port follows the encryption), « Anonyme », « Passif » or « Actif »; an FTP connection that is not anonymous asks for a user
- S3: the account from the AWS profiles or from keys, a bucket and its region (the region of a pasted `s3://` bucket is asked from Amazon), compatible services by their address; prefixes are shown as folders. A connection limited to one bucket opens it from its root, and an account that may not list the buckets says to name the bucket in the connection. An S3 folder does not rename: Shift F6 says to copy it under the new name, then delete the old one. `hold-s3.exe` is always installed with Hold
- « Remplacer » toward a server that cannot rename without overwriting says so under « Si un fichier existe » and asks before replacing; whether the server can is tried once per session, when the Copy or Move window first opens toward it, never while browsing
- « Remplacer sur vps-prod »: before replacing files on a server that cannot promise it (SFTP or FTP whose rename overwrites a name taken, S3 that neither replaces on condition nor keeps versions), Hold names them and asks once, « Remplacer », « Garder les deux » or « Annuler »; on S3 the object is read again just before it is written, and asked again if it changed
- deleting on a server (F8) reads everything first: if part of it cannot be read, nothing is deleted and the card says which
- a copy or a move that keeps its sources on a server keeps its card until « Fermer », with « Supprimer les sources sur … »
- Ctrl C and Ctrl X on a server's files say to copy them to the other pane, and leave the clipboard as it was; a port outside 1 to 65535 is refused under « Adresse »
- F5 and F6 toward a server's pane propose its address (`sftp://…`). A connection no pane has opened is refused with « Ouvrez d'abord vps-prod dans un volet pour y copier. » (« y déplacer » for F6); when several saved connections answer the same address: « vps-prod et vps-preprod répondent à cette adresse : ouvrez celle que vous voulez dans un volet, puis copiez. »
- moving files to a server that cannot keep their extra data (NTFS streams) asks « Données annexes perdues » first, as for FAT32 or exFAT, naming the connection; a copy there says in the alert line what it left behind, and an agent's move is refused (#6)
- a refused certificate lists its names and then its addresses; « Noms illisibles » is shown in the normal font and the secondary ink
- « Comparer deux fichiers par contenu » takes a key again in Paramètres › Raccourcis, and is found with Ctrl K

### Fixes

- Paramètres › Affichage › Étiquettes lists and renames the tags (the window was not allowed to ask since 0.9.10)

### Known limits

- an address typed as the destination of F5 or F6 does not open a server by itself: open it in a pane first
- files copied to or from S3 do not keep their original modification date yet: they carry the time of the copy; SFTP and FTP keep it where the server allows
- F5 from inside an archive to a server's pane ends in an error on the card (« impossible sur ce serveur »): extract it to the PC first
- a copy to an SFTP or FTP server whose connection is lost ends in error after three tries instead of waiting « en pause » for the server; when the server opens again, an old file put aside by the cut is put back under its name, but if the cut came during the last rename, the old file stays beside under its hidden name (`.<name>.hold-…-ancien`) and Hold says nothing yet
- after a rename on S3, the new name shows after a refresh (Ctrl R), and the alert that says the old object is kept has no « Supprimer l'ancien… » button yet
- on S3, Annuler does not stop the rename of an object over 5 GiB once its copy has started
- on S3, renaming only the case of a name (`été` to `Été`) on a service without If-Match keeps both objects without saying so; other renames there say that the old one is kept
- the refusal of an AWS profile's key shows the path in the text's font, not in Geist Mono
- in Paramètres › « Anciens fichiers gardés », the address of an old file from a connection opened by a typed address shows the host only, without the user nor the port
- a copy to an SFTP or FTP server cut while it sends leaves its temporary file on the server, without a word
- for an FTPS certificate seen for the first time, the note under « Faire confiance » still speaks of a change
- after « Faire confiance » to an FTPS certificate, the password may be asked again
- a port out of bounds in a `settings.json` edited by hand is replaced by the default one without a word
- when Hold is already connected to an SMB server with another account, « Tester » says so, but without the « Fermer cet accès » button
- if an S3 service stops answering during an upload, the card can stay at the same percentage with 0 B/s for up to about 30 minutes before it shows an error, and copies queued after it wait meanwhile; Cancel stops it
- an S3 connection is never said lost: when the service stops answering, each listing fails with « … ne répond pas. » and each operation with « connexion perdue » on its card, with no « hors ligne » nor « Reconnecter »; if `hold-s3.exe` has stopped, close the connection and open it again. Nothing is lost

## 0.9.11 - 2026-12-28

Network shares say more: opening a server shows the steps on the way, and a copy into a share never opened asks for the account instead of failing. Moving files to a disk that would lose part of their data asks first.

Prepared, not visible yet: the remote connections (SMB, SFTP, FTP, S3).

Tried: the tests on Linux and on Windows in CI, and the release workflow's smoke test. Not tried by hand in Hold's window on Windows.

### Features

- moving files to a disk that cannot keep the extra data other programs added to them (FAT32, exFAT, some shares; not WSL, which writes it to a file beside): « Données annexes perdues » asks first, « Annuler » or « Déplacer quand même »; a copy there says in the alert line that they are without it, and an agent's move is refused with the reason. The mark « came from the Internet » alone is not told
- a copy or a move into a share never opened, that refuses the Windows session's account, opens « Se connecter à … » and goes on once the account is taken; it failed with « Accès refusé »
- opening a server that takes time shows « Connexion à … » in the pane, with the step it is at
- when a server already has another account open, the account window says whether Hold or another program holds it, and offers what can be done

### Fixes

- an item that is gone when Windows' own engine sends the others to the Recycle Bin is named, and they go: the whole batch stopped, without saying which
- Ctrl Z undoes the move or the copy of a file that Windows' own engine made after Hold was refused (another program had it open for a moment), when it replaced nothing: the file stayed in its new place
- a file replaced where there is no Recycle Bin while another program, such as an antivirus, reads the old one: Hold tries again for a moment, where Windows asked its own question again at once after « Remplacer »; it still does when the file stays open and cannot be replaced so

## 0.9.10 - 2026-12-26

Two files can be compared by their content: « Comparer deux fichiers par contenu » (no key by default, as in Total Commander) opens the two files marked in the active pane, or the file under each pane's cursor, side by side, their differences lit. A block is taken from one side to the other, a side can be edited, saved with Ctrl S, undone with Ctrl Z, and Échap asks « Enregistrer les changements ? » when something changed. In « Comparer les dossiers », Entrée on a file present on both sides opens the same screen.

Files can carry colour tags and a list can be grouped: right-click › « Étiquette » puts a coloured dot before a file's name, in Details and in Icons, and the tags' names are changed in Paramètres. Right-click › « Regrouper par » groups the list by type, date, size, tag or Git state, under headers that a click folds; in Icons the groups are bands.

In a folder tracked by Git, the pane says the branch and how far ahead or behind it is, and a « Git » column (right-click on the header › « Git ») gives each file's state: « modifié », « nouveau », « ignoré »… Hold only reads, through the user's own `git`.

Prepared, not visible yet: the flat view (Ctrl B) and the remote connections.

Tried: the tests on Linux and on Windows in CI, and the release workflow's smoke test. The tries by hand in Hold's window on Windows are put off until the weekly quota comes back: « Comparer deux fichiers », the tags, « Regrouper par » and the Git column were not tried with real keys or clicks, nor Windows' own menu on screen.

### Features

- « Comparer deux fichiers par contenu »: the two files side by side, read off the window, their differences; take a block, edit a side, save, undo, and the question before closing. Entrée in « Comparer les dossiers » opens it
- colour tags: « Étiquette » in Windows' menu, a dot per tag before the name in Details and Icons, the tags' names in Paramètres; « Étiquette » is an action to give a key
- « Regrouper par » type, date, size, tag or Git state, with headers that fold; bands in Icons; the cursor moves from group to group
- the Git state: the branch and its lead in the pane, and the « Git » column, hidden at first, from the header's menu

### Fixes

- an item that is gone when Windows' own engine takes its turn is named, and the others are copied or moved: the whole batch stopped, without saying which
- a file or a folder whose name ends in a dot or a space (made by WSL, Git or a network share: `photos.`) is itself, and no longer the one beside it (`photos`): it is copied, moved, replaced, sent to the Recycle Bin, deleted for good and brought back by Ctrl Z, where a delete for good could take `photos` instead. When only Windows' own engine could do it, the item is left where it is and named, and the others go on
- a tag's name with « & » or a tab reads as typed in Windows' menu
- a test of the kept secrets no longer shares its place with another test running at the same time

## 0.9.9 - 2026-12-26

Hold can be asked for an update: Paramètres › À propos shows the version installed, and « Rechercher » looks for a newer one at once instead of waiting for the next automatic look. When one is ready, the button becomes « Installer x.y.z ».

A text or a picture dragged from a browser is dropped in a folder, where it becomes a file, as Ctrl V does.

Prepared, not visible yet: the Git state of the files, the colour tags and « Regrouper par » (« Étiquette » and « Regrouper par » are greyed in Paramètres › Raccourcis), the flat view (Ctrl B), and the remote connections kept in the settings.

Tried: the tests on Linux and on Windows, and the smoke test on Windows, with a text dropped from another program. Not tried by hand in Hold's window on Windows: « Rechercher » and « Installer » in Paramètres › À propos with a real update (the next version will be the first it can find), a drop from a real browser, « Remplacer » with a real antivirus.

### Features

- Paramètres › À propos: Hold's version, and « Rechercher » looks for an update at once; when one is ready the button becomes « Installer x.y.z », as « Mise à jour prête » in the title bar. If copies are going on, Hold's question before the install is asked in the files window, which comes to the front
- a text or a picture dragged from a browser or another program is written in the folder aimed at (« Coller dans Projets »), as Ctrl V does, and can be renamed at once when that folder is the open one. An attachment or a file of a zip dragged from another program is still refused
- agents: `search_files` gives the paths alone, and sizes and dates when asked for (`details`) or when it searches by them

### Fixes

- a window that nobody opened keeps its last place, maximized or not, when an agent's Hold closes by itself just as the taskbar opens it
- a « Remplacer » waits a moment for an antivirus that has the file open, instead of letting Windows ask again

### Changes

- docs: the « Comparer deux fichiers » read-failure example, the resizable panes in the « arborescence » work, the remote sources' decisions

## 0.9.8 - 2026-12-26

Duplicates can be found and cleared: in the disk usage (Ctrl Maj U), « Chercher les doublons » lists the files of the folder measured that have the same content, by groups, the biggest first; Espace marks a copy, F8 sends the marks to the Recycle Bin through the usual Supprimer window, Échap gives the map back.

A zip, 7z or tar Hold can change is changed in place: inside it, F7 makes a folder, F2 and Maj F6 rename, F8 and Maj Suppr delete (always asked, never to the Recycle Bin), and F5 or a drop copies into it from the other pane. Each change is a « Mise à jour de photos.zip » in the copies' queue; Ctrl Z does not undo it.

Ctrl Z after a copy now leaves what was changed since: a file changed while the others were still coming, or what was changed or added in a copied folder.

Prepared, not visible yet: the remote sources' core (connections, their secrets in Windows' Credential Manager, a lane in the queue for each).

Tried: the tests on Linux and on Windows, and the smoke test on Windows with the archive's gestures (a zip changed in place, F7 and F8 inside it: 107 steps passed, none failed). Not tried by hand in Hold's window on Windows: the duplicates of a big real disk, the archive's gestures on big or odd archives (7z, tar), Ctrl Z after the copy of a real folder changed meanwhile, the Recycle Bin of a person's own drive (the bin's reading was measured on a test drive).

### Features

- « Chercher les doublons » in the disk usage pane (Ctrl Maj U): the files of the folder measured with the same content (decision 31), by groups from the biggest, filled while the search goes on; « Taille minimale » leaves the small files out, « Arrêter » closes the list and gives the map back. ↑ ↓ (PgPréc, PgSuiv, Début, Fin) go from one copy to the next through the groups, Espace marks or unmarks, F8 sends the marks to the Recycle Bin through the usual Supprimer window, Échap closes the list, a second Échap the measure. A copy's folder too long for its column is cut by the middle, the drive and the last folders kept (decision 253); the whole path is its tip. It has no key by default; one can be given in Paramètres
- the gestures inside a zip, 7z or tar Hold can change (decisions 221 to 226): F7, F2 and Maj F6, F8 and Maj Suppr, F5 into the archive open in the other pane (the window keeps the destination it proposes) and a drop each start one operation of the copies' queue, « Mise à jour de photos.zip », its card « Mis à jour : photos.zip ». F8 and Maj Suppr always ask « Supprimer 3 éléments de photos.zip ? Ils ne vont pas à la corbeille. ». What is not one of these gestures says « Pas dans une archive. », a read-only archive still « Cette archive est en lecture seule. », and an archive extracted into itself « Une archive ne s'extrait pas dans elle-même. ». Ctrl Z does not undo a change of an archive; agents cannot change one. A hidden file left by a Hold that ended badly is removed at the next start, and only the ones it noted

### Fixes

- Ctrl Z after a copy or a move leaves a file changed while the others were still coming: it went to the Recycle Bin, or back, with the change
- Ctrl Z after the copy of a folder leaves what was changed or added in it since: it went to the Recycle Bin with the folder
- the temporary file of a copy that did not end, held by another program at that moment, is removed once the program lets it go, for 2 seconds after the copies

### Changes

- copies run from the oldest file to the newest
- an agent's Recycle reads what the bin holds once for its checks, instead of three times, and keeps it while the bin's folder does not change (about 1 s instead of 2.4 s for 10,400 items on a test drive)
- a 7z decoder test is given a minute on a busy machine
- docs: the « Comparer deux fichiers » mockup, spec and plan (lot 8, decisions 227 to 241), the « vue à plat » (Ctrl B) mockup, spec and plan, the « arborescence » (Ctrl F8) mockup, spec and plan, the remote sources' decisions 34 to 48

## 0.9.7 - 2026-12-26

Files can be dragged and dropped: between the two panes, onto a folder, a tab, a drive or a favourite, and to or from the Explorer, the Desktop or any program that takes files. As in the Explorer, the same drive moves and another drive copies; Ctrl copies, Maj moves, Alt makes shortcuts. The folder aimed at takes a coral border and the dragged picture says what the drop will do, or why it is refused. The drop goes through the copies' queue and Ctrl Z undoes it; with the right button, a menu asks what to do; Échap cancels.

The preview plays videos and sounds, in the quick preview and in the viewer: Espace plays and pauses, ← and → go back and forward 5 seconds, M cuts the sound. Nothing starts by itself, and a format the WebView cannot read is said.

Prepared, not visible yet: adding, deleting, renaming and making folders inside an archive; still the duplicates.

Tried: the tests on Linux and on Windows, and the release's smoke test on Windows. Not tried by hand in Hold's window on Windows: a real OLE drag outside the test machine (with the Explorer, the Desktop, a mail), the right button's menu and Alt with a real mouse, video and sound playback outside the test machine.

### Features

- drag and drop, in Hold and with other programs: one or several entries (the marks when the dragged entry is one of them, otherwise itself alone) to the other pane, a folder of a pane, a tab, or a drive or favourite of the sidebar; out to the Explorer, the Desktop, a mail or any program that takes files, and in from them. The rule is the Explorer's: the same drive moves, another drive copies; Ctrl copies, Maj moves, Alt makes `.lnk` shortcuts. The dragged picture says « Copier dans Projets », « Déplacer dans Projets » or « Créer des raccourcis dans Projets », and the folder aimed at takes a coral border; a folder into itself, a read-only archive and search results are refused with the reason. The drop goes straight to the copies' queue, without F5's window; conflicts ask as usual, and Ctrl Z undoes it. With the right button, the drop opens « Copier ici », « Déplacer ici », « Créer des raccourcis ici », « Annuler », the left button's choice in bold. Échap cancels the drag
- a video or a sound in the quick preview (Ctrl Q) and in the viewer (F3) has a player: Espace plays and pauses, ← and → go back and forward 5 seconds, M cuts and gives back the sound; there, they go to the player before scrolling or the next file, and ↑ ↓ still change files in the viewer. The preview opens paused on the first picture. A codec the WebView lacks shows the file as a format not read

### Changes

- the reading threads are asked their priority, so an archive test no longer fails on a busy machine
- docs: the remote sources plan and ADR 0008; lot 8's tab sets, detached tabs and conversion become later ideas

## 0.9.6 - 2026-12-26

Two folders can be compared and made the same: Maj F2 or Ctrl Maj S opens « Comparer les dossiers » on the two panes' folders, a line per name with the way each file would go, and « Synchroniser… » copies through the copies' queue, Ctrl Z included. Ctrl Maj U measures a folder in the other pane: a map of the sizes and the list from the biggest down, filled while the walk goes on. Ctrl Maj F5 makes links: shortcuts, symbolic links, junctions or hard links, each greyed with its reason when Windows would refuse it.

Ctrl V in a folder writes a copied text or picture as a new file; Maj F7 makes a new file, as Maj F4 still does; the mouse's side buttons go back and forward, and a drag from the list's background selects. A copy cut short by a crash, a power cut or Hold closed comes back at the next start, as a card to resume or to discard.

Prepared, not visible yet: drag and drop, video and sound in the preview, and the duplicates.

Tried: the tests on Linux and on Windows, and the release's smoke test on Windows. Not tried by hand in Hold's window on Windows: Comparer and Synchroniser on a real disk, the measure of a big drive, the four kinds of link (a symbolic link with and without the developer mode), Ctrl V with a real clipboard, the mouse's side buttons, a copy resumed after a real crash.

### Features

- « Comparer les dossiers » (Maj F2, Ctrl Maj S) on the two panes' folders: « Sous-dossiers », « Par contenu (plus lent) », « Ignorer la date » and « Asymétrique » (unchecked at each opening); a line per name, left and right face to face, with `→`, `←`, `≠` (a click chooses a way), `=` and, asymmetric, `×`; the lines by name, both sides interleaved, folders first, numbers read as numbers; filters that show or hide; the summary at the bottom. « Synchroniser… » lists what will be copied each way and what goes to the recycle bin, then copies through the copies' queue; Ctrl Z undoes it. « Marquer dans les volets » marks what would be copied; F3 opens a line's files in the viewer
- « Utilisation du disque » (Ctrl Maj U) measures the folder under the cursor in the other pane, as the quick preview does: the path, the total and the counts, a map of the sizes coloured by type, and the list from the biggest down with its share. The walk runs apart, at low priority, with « Arrêter »; junctions and symbolic links are not followed, an unreadable folder counts for 0 and is said. Tab gives it the keyboard, as a click in it does; Entrée enters a folder, Retour arrière goes up to the folder measured, Échap or Ctrl Maj U closes it
- « Créer un lien » (Ctrl Maj F5) makes, in the other pane's folder, a shortcut (.lnk, by default), a symbolic link, a junction or a hard link of the marked entries; what Windows would refuse is greyed with its reason, a name already taken is refused on its line, Ctrl Z removes them. Hold never asks for elevation
- Ctrl V in a folder, when the clipboard holds a text or a picture and no files: « Texte collé 2026-12-26 11-40.txt » (UTF-8) or « Image collée … .png », opened for renaming; the menu says « Coller le texte » or « Coller l'image »; Ctrl Z sends it to the recycle bin
- copies cut short by a crash, a power cut or Hold closed come back at the next start: the copies window opens with a card for each, « 812 sur 1 248 fichiers · coupée le 25/12 à 10:58 », « Reprendre » (the choices already made kept, each file checked at the end) or « Abandonner » (what is copied stays, the temporary files go). A drive that is not plugged greys « Reprendre » and says so. Nothing starts again by itself
- the mouse's side buttons go back and forward in the pane under the mouse, which becomes the active one; a drag of the left button from an unselected entry or from the list's background selects the entries it crosses (with Ctrl, it adds to the selection; Num / gives back the one before)
- Maj F7 makes a new text file too; Maj F4 still does

### Changes

- agents: what Claude Code reads of Hold's tools as it starts is shorter

## 0.9.5 - 2026-12-25

The sidebar is back, shown by default: the favourites, Windows' own folders at their real place (OneDrive included), the drives with their free space, and the recent folders for those who want them. A click opens a folder in the active pane. What it shows, in which order, on which side and how wide is set in place or in Paramètres › Barre latérale; the « Barre latérale » button or Ctrl Maj B hides it. Connexions comes with the remote sources.

Ctrl M renames several files at once, with Total Commander's masks, the new names shown before anything is done and each refusal on its line: one refusal and nothing is renamed, and Ctrl Z undoes the whole renaming. Agents can sort a folder into several folders in one call, and undo several operations.

Tried: the tests on Linux and on Windows, and the release's smoke test on Windows, which drives the « Agents » panel. The multiple renaming (Ctrl M) was only tried by the tests, on Linux and on Windows CI, not in a real Hold on Windows. Not tried by hand either: the sidebar in Hold's window (the mouse, a real PC's folders and drives, a network drive), `organize` with a real agent.

### Features

- the sidebar, the whole height between the title bar and the function keys, on the left or the right: Favoris (its groups fold), Dossiers (Bureau, Documents and Téléchargements; Images, Musique and Vidéos to choose), Lecteurs (their free space as a gauge and figures, as figures, or not at all) and Récents (the last 5, 10 or 15 folders, unchecked at first). A click opens in the active pane, a Ctrl click or the middle button in a new tab; its menu also opens in the other pane and adds to or removes from the favourites. The line of the active pane's folder is lit. A click on a title folds its section; « ⋯ » on a title, or a right click, moves the sections, shows or hides them, changes the side and hides the bar. Its edge is dragged from 160 to 360 px; a double click puts back 220
- « Renommage multiple » (Ctrl M) renames the marked entries, or the one under the cursor: masks for the name and the extension (`[N]`, `[N1-3]`, `[E]`, `[C]`, `[P]`, `[A]`, `[M]`, `[J]`), « Chercher » and « Remplacer par » (a regular expression if wanted), the case, the counter. The list shows each old and new name, and a refusal on its line; with one refusal nothing is renamed. Ctrl Z undoes the whole renaming. Not in an archive nor in search results
- agents: `organize` sorts a folder into several folders in one call, by rules or by names: it makes the missing folders, moves, and gives what is left and what undoes it all
- agents: `undo` takes several operations, in turn

### Changes

- Paramètres › Barre latérale and Ctrl Maj B now act on the sidebar in the window; they only kept its settings until now
- agents: Claude Code loads `organize`, `list_folder` and `undo` as it starts, without searching for them
- agents: `search_names` says what the index leaves out, so that the disk is not walked again
- the « Agents » panel tells a permanent deletion by its kind, not by its words: nothing changes on screen

### Fixes

- a ZIP with a single encrypted member (ZipCrypto) took a wrong password for the right one about once in 256 archives, and then said « Cette archive est abîmée ou incomplète »: it now says « Mot de passe incorrect ». The same archive, damaged and opened with the right password, also says « Mot de passe incorrect » now: with one member, the two cannot be told apart. With two encrypted members or more, nothing changes

## 0.9.4 - 2026-12-25

The « Agents » panel shows at a glance which agent does what, and where, and what waits for an answer: each agent is shown by its harness's logo instead of its name. A permanent deletion always shows its whole path.

Agents can also copy or move the files of a folder by a rule, such as every `*.jpg`, and Hold's answers to them are shorter: counts rather than every path.

Paramètres › Barre latérale sets the sidebar that comes in a later version: what is chosen there is kept, but nothing shows in the window yet.

Tried with a real Claude Code on Windows, on a development build of Hold (`docs/recette/agents-visuel.md`): a copy, a permanent deletion refused then allowed, an undo, in dark and light, at 1180 and 720 px, the logos at 100, 125 and 150 % of the interface's size. The whole path of a finished deletion, the rules and the shorter answers came after that try. Not tried yet: Codex, Cursor, Claude Desktop, a screen reader.

### Features

- the « Agents » panel puts its lines in three groups, the most urgent first: « À vous de répondre », « En cours » and « Terminé », each with its count; what ended last comes first. Each line shows the agent's logo with a badge for its state, what it does, and from which folder to which (the whole path in its tooltip; a permanent deletion shows its whole path, cut at its start when too long). Ended lines say how long ago, with « Montrer dans Hold » and « Annuler ». At the top, the agents who came, with a dot for those connected
- the indicator in the title bar shows the logos of the agents concerned: « 1 demande », « 62 % » with a small bar, « 2 en cours », the logos alone when nothing is under way; under 800 px, the logos, a sign and the number. An agent Hold has no logo for (Claude Code, Codex, Cursor and OMP have one) shows its initials; a second session of the same agent, its number
- the windows of an agent's request (a permanent deletion, a name taken, not enough room) name the agent as its logo does, « Claude Code », not the raw name its client gave; the deletion window shows its logo
- agents: `copy` and `move` take the files of a folder by a rule (`*.jpg`), or by their names, without their whole paths; a rule leaves folders and hidden files, and says how many it took and left

### Changes

- the indicator, and what a screen reader says of it, read « demande » where they said « question »
- Paramètres › Barre latérale, for the sidebar to come: whether it shows, on which side, its sections, which to show and in which order (drag a row, or Alt ↑ and Alt ↓; a drag is one change, that « Annuler » takes back whole). Nothing shows in the window yet
- agents: a tool that acts answers once its operation is over, or after 10 s with its number, and gives counts rather than every path; `list_folder` gives names, the sizes and dates with `details`

## 0.9.3 - 2026-12-25

Windows shutting down, restarting or logging off during a copy no longer cuts Hold's own copies into files that look whole: Windows' screen says that operations are under way, and if the person goes on, Hold stops them and removes what is not whole.

Known limits: a file under 256 KB, or one that Windows' own engine copies (links, special folders, files that Hold was refused), can still be cut and keep its name if Hold is killed or does not stop within 4 s; a power cut can damage a file copied in the last seconds; a `.holdpart` may be left beside a copy, to delete by hand. When Hold has no window, at work for an agent, Windows does not let it ask: the operations stop.

Before updating to this version from 0.8.2 or older, let the copies under way end: these versions do not ask before they update.

Tested on a Windows 11 PC and on CI machines (Windows Server 2025), where Hold was sent the messages of a shutdown. Not tried yet: a real shutdown of Windows.

### Changes

- the settings of a sidebar to come are read and kept, with a key to show or hide it (Ctrl Maj B): nothing changes on screen yet, the sidebar itself comes in a later version

### Fixes

- Windows shutting down, restarting or logging off during a copy left a file cut short that looked whole. Windows' own screen now says « Des opérations sont en cours. Si vous arrêtez maintenant, elles resteront incomplètes. »; if the person goes on, or if Hold has no window, Hold has 4 s to stop its operations and to remove what is not whole
- a new file of 256 KB or more is copied as `.<name>.<number>.holdpart` and gets its name once whole: if Hold is ended before it could remove it, or in a folder where nothing may be deleted, such a file is left, to delete by hand. Not so for smaller files, nor for those that Windows' own engine copies (links, special folders, files that Hold was refused): one of these cut in the middle keeps its name

## 0.9.2 - 2026-12-25

Paramètres falls back on Berth's defaults when Berth's own file cannot be read, « Restaurer » counts and lists only what differs from the defaults shown, and Tab stays in the title bar's menu.

Tested on Linux and on CI machines (Windows Server 2025), not yet tried by hand in the window on Windows.

### Fixes

- the Settings window: a Berth file that cannot be read keeps "Like Berth" with Berth's defaults; "Restore" counts and lists only what differs from what is shown by default; Tab stays in the title bar's menu

## 0.9.1 - 2026-12-25

What was just copied as a path or a name lights up in green, Paramètres says when the settings cannot be saved, and an older settings file is brought up to date once.

Tested on Linux and on CI machines (Windows Server 2025), not yet tried by hand in the window on Windows.

### Fixes

- copying a path (Ctrl Maj C, « Copier le chemin ») or names (Ctrl Alt C) lights the rows up in green for a moment, once the clipboard has them; the path line, when it is the open folder's. When the clipboard refuses, the alert line says so. Nothing showed either
- a `settings.json` of an older version is now written once at launch at the current version, as the lot 6 spec says: until then it stayed at its version, and a `"letters": "commandLine"` put back by hand, as 0.6.0 told whoever wanted it, was taken away again at each launch. Only `version` and what the migration changes differ; the file as it was is kept beside it as `settings.json.v2` (or `.v1`)
- Paramètres now shows the banner that says the settings cannot be saved, with « Réessayer » and « Ouvrir le dossier »: the notes of 0.9.0 announced it, but it was not in that version
- in a narrow Paramètres window, the buttons of a banner go under its text

### Changes

- the import of Total Commander's settings (`wincmd.ini`), announced for lot 6, is dropped at the owner's request: it will not be made, not even later. Paramètres no longer mentions it

## 0.9.0 - 2026-12-25

AI agents (Claude Code and other MCP clients, on Windows or in WSL) can now act on files through Hold, with `hold-mcp.exe`, which the installer brings: copy, move, rename, pack, extract, put in the recycle bin, with Hold open or closed. Nothing is replaced or deleted for good without an answer in Hold, and the « Agents » panel shows, stops and undoes what they do. How to connect one: `docs/agents.md` (French).

**The agents' access is on by default.** Paramètres › Général › « Accès des agents » turns it off at once. With no agent connected, it changes nothing.

Known limits: the answers asked in Hold protect from an agent's mistakes, not from a malicious one, which can delete with its own shell; WSL folders, network shares and USB drives have no recycle bin, so every deletion there asks, and undoing a copy there fails; an agent over SSH or in a Windows service cannot start Hold; an agent never gets administrator rights.

Before updating to this version, let the copies under way end: the Hold already installed (0.8.2 and before) starts the update, and does not ask. From this version on, Hold asks. Shutting Windows down still cuts a copy without asking.

Driven by a script on CI machines (Windows Server 2025), installing, updating and uninstalling with an agent connected included; a build of it was tried by the owner. Not tried yet: a real update from the title bar.

### Features

- an agent that calls while Hold is closed starts it, without its window: nothing shows, the keyboard stays where it is, and the person's tabs and window come back as they left them. Hold then closes by itself 5 minutes after the last agent left, never during an operation or a question. A question brings its button in the taskbar, which flashes, and Hold still closes by itself if the question goes and nobody opened the window; once the window is open, by the person or by an agent that shows a file, Hold stays. The desktop starts it, the `hold.exe` beside `hold-mcp.exe` and no other: Hold has the person's rights and environment, not the agent's. With « Accès des agents » off, a `settings.json` that cannot be used, or no desktop to start it on, the agent is told what the person has to do. A call that had not reached Hold when its client cancelled it, or within a minute, is never carried out later
- the installer brings `hold-mcp.exe`, beside `hold.exe` in `%LOCALAPPDATA%\Hold`: an update from an earlier Hold adds it, with nothing to do by hand. Installing, updating and uninstalling end the `hold-mcp.exe` that agents have open, even if their client starts it again at once; the client then has to connect again. The installer first looks for a file it cannot replace and for a disk nearly full: it then stops before it changes anything and says why, and if that was an update, the old Hold opens again. What goes wrong later, while it writes its files, can leave the installation half done: run it again. How to declare it to Claude Code, on Windows or in WSL, and what agents can and cannot do: docs/agents.md
- agents also act on files through Hold, with `hold-mcp.exe`: they copy (out of an archive too), move, rename, make folders, pack, extract and put in the recycle bin, in the same queue as the person's operations, then follow, stop and undo what they started. Nothing is ever replaced, nor deleted for good, without the person's answer in Hold, and Windows opens no window for them: what it refuses fails with its reason
- the « Agents » panel: once an agent came, an indicator at the left of « Deux volets » says « Agents », « 1 en cours » or « 1 question », and opens the panel, as Ctrl Maj J does (« Afficher le panneau des agents » in Raccourcis clavier, where it can be changed). It lists what each agent did since Hold opened, with « Répondre », « Montrer », « Arrêter », « Annuler » and « Détails » (what was not done, and the links left out). It closes when the person goes back to a pane. Its lines move as operations start and end: « Arrêter » and « Annuler » ignore a press made within half a second of taking another button's place, and a double click on what closes the panel or an agent's question opens nothing in the pane behind
- an agent's question (a name taken, not enough room, a permanent deletion) opens only from the panel, never over what the person does; « Plus tard » or Échap leaves it waiting, the indicator keeps showing it, and Hold's taskbar button flashes, when Hold is not in front, until the person comes to it. The deletion window names who asks and every path, characters that could disguise a name written out (`[U+202E]`), and says which are folders, that go with all they hold; Entrée refuses, and deleting takes a click or Tab to the red button, which waits half a second. Until the answer, no agent can write into, move or rename what the question names
- Paramètres › Général: « Accès des agents », on by default. It applies at once, and turning it on also ends the « off » of a run whose settings file could not be used, and while `settings.json` does not read the switch holds for the run. « Rétablir cette rubrique » leaves it as it is
- a copy of the person's that waits behind an agent's operation says so: « après une opération d'un agent »
- the title bar takes less room under 800 px: the update's pill keeps the version alone, the copies' indicator loses its bar
- Paramètres says when the settings cannot be saved, after about 5 s of failures: why, which file, with « Réessayer » and « Ouvrir le dossier »; they hold until Hold closes. The banner goes at the first save that works
- Paramètres › Ligne de commande hidden: the files window no longer draws the command line, and the letters meant for it filter the pane; what was typed is kept for when the line comes back

### Changes

- Raccourcis clavier in a narrow window: an empty second combination reads « ou — », where to click to add one
- the button « Supprimer définitivement » of Maj Suppr is a darker red, easier to read

### Fixes

- keys and clicks that follow each other closely act in the order they were made: two could be swapped on their way to Hold's state (0.8.2 and before), which left the quick filter without its last letter, or could have an action done on the row before the one just reached. And an answer lost on its way back no longer makes a key or a click act twice
- updating, reinstalling or uninstalling ends Hold and `hold-mcp.exe` alone: every program that had `hold.exe` open was ended with it, up to the terminal it ran in or Explorer (0.8.2 and before). Such a program is now waited for, 10 s at most; if it keeps the file, the installer gives up and says so, and the old Hold stays
- « Mise à jour prête » no longer cuts a copy in the middle, which left a part-written file under its final name: with operations under way, the person's or an agent's, « Des copies sont en cours » asks first (« Installer quand même », « Continuer les copies »), then the installer starts only once they have all stopped; if one does not within a minute, nothing is installed, the update stays offered and the alert line says why. An installer that does not start brings Hold back
- after a `settings.json` that did not read and was set aside, « Accès des agents » is off until the person turns it on again, and Paramètres › Général says so: the defaults written in its place let agents in at the next start, even when the file said `"agents": false`
- a name taken: « Remplacer » waits half a second once its window is drawn, so that the second click of a double click no longer replaces a file; the keyboard does not wait, but for an agent's question, and a key held down answers nothing
- while a window waits for an answer, no key reaches the panes behind it, even after a click on the window's text
- two archives of one name from two folders, extracted together (from search results, for example), are both extracted: the second was dropped without a word
- moving to another disk: a file changed after it was copied and before the original is removed, or that a program still has open to write, keeps its original and is named; the change was lost with the original
- moving to another disk: an original that Windows does not let Hold delete (a read-only share, a write-protected stick) is named, with Windows' reason, and undo no longer takes it for moved; the move was told as done
- from a results tab, copying files into the folder they are in makes copies beside them, and moving them there is refused with « Ces éléments sont déjà dans ce dossier. »: the move did nothing, without a word
- Ctrl Y of a copy, a move or an extraction answered « Remplacer » asks again about a file that is no longer the one the answer was for (changed since, or another under its name); « Faire de même » follows the same rule file by file. The same goes for « remplacer » chosen beforehand in the window. It was replaced without a question. What did not change is replaced as before
- copying or moving onto a cloned disk: a file or a folder that looks like the one of its name there (same number, as when the same place is reached by another path) is left where it is, and the copies' card now says so and names it, instead of « Copié »

## 0.8.2 - 2026-12-24

Two subjects: the narrow layout that 0.8.1 announced and did not have, and agents that read through Hold, the first of three parts. The narrow layout: Hold in a narrow or low window, as on a small screen with the interface at 175 or 200 %, down to the window's least size (720 × 420 at 100 %). Tested on Linux, its renders at the spec's widths and heights included, and tried in a Windows window (WebView2) before its last two fixes to the dialogs (docs/specs/2026-12-24-hold-0.8.1-etroit-design.md). The agents: tested on Windows before the last merge of main, and driven over MCP from WSL on a debug build before the last fixes; not tried with Claude Code itself as the client (docs/specs/2026-12-24-hold-agents-design.md). Neither is tried by the owner yet.

### Features

- Paramètres in a narrow window: under 1040 px a row's label goes above its setting (a switch alone stays on its label's line), the lists take the page's width, and the bottom line's message wraps on two lines; under 840 px the sections' column and the page's margins tighten; a choice wider than its place, as « À l'ouverture », puts its options one per line. Nothing scrolls sideways any more, at 175 or 200 % either
- Raccourcis clavier in a narrow window: the search takes its own line, the categories become a list (« Tout 130 ▾ »), and each action is on two lines, its name above, its combinations below (« ou » before the second)
- the function-key bar: under 1080 px a short label, « F7 Dossier »; under 700 px the keys alone. The tooltip then gives the whole label, and a screen reader always reads it whole
- two panes in a narrow window: Nom keeps at least 120 px, and Attr., Ext., Modifié then Taille step aside, in that order, behind « ⋯ n » at the end of the header, whose tooltip says which and how to get them back (a wider window, or one pane with Ctrl F11). They stay ticked in Affichage › Colonnes, and come back with their width as the room comes back; Ext. aside puts the extension back in the name. In a search's results Dossier never goes: it shrinks down to 96 px, its path cut in the middle
- a low window: under 560 px of height the function-key bar folds (its keys still work) and the copies card follows the bottom; under 480 px the panes' status lines fold, and the active pane's shows at the right of the command line, giving way to what is typed
- Paramètres under 560 px of height: the section's head scrolls with its page, the sections' column scrolls, and Raccourcis clavier opens scrolled to its search
- dialogs are never taller than the window less 32 px (in Paramètres at every height, in the files window under 560 px): their content scrolls and their buttons stay in view. Couleurs des fichiers' rule dialog scrolls one body at every height, so its preview no longer loses its rows
- agents (Claude Code and other MCP clients, on Windows or in WSL) read through the open Hold with `hold-mcp.exe` and its five tools: `status`, `list_folder`, `search_names`, `search_files` and `show`. They talk to Hold over a pipe kept to the Windows account; nothing moves on screen, except when an agent shows a folder or a file. `"agents": false` in `settings.json` turns it off at once, and ends the connections under way; written there, any value other than `true` turns it off

### Known limits

- the agents' access is on by default, and Paramètres has no switch for it yet (it comes with the agents' second part). While Hold is open, any program run under the same Windows account, in WSL too, can connect through `hold-mcp.exe` and read the names, sizes and dates of the files and folders that account can read, archives' content included, which files hold a given text, the drives, the folder of each pane and the entries marked, and bring Hold's window to the front; the content of a file is never given. No other account can connect. To turn it off, write `"agents": false` in `%APPDATA%\Hold\settings.json` (any value other than `true` turns it off): it takes effect at once, and ends the connections under way
- the installer does not bring `hold-mcp.exe` yet
- from a `/mnt/c` folder in WSL, `hold-mcp.exe` needs `--distro <name>`
- `search_files` cannot take a least and a greatest size together, nor « modified before »: Alt F7's rules do not carry them
- when `settings.json` cannot be used at launch, the agents stay off for that run
- a move from two drives, when the second folder holds a junction: Windows moves it and may ask its own question about a file just moved. « Remplacer » there can lose that file

## 0.8.1 - 2026-12-24

A fix for files of one name moved or copied together, one of which could be lost, and lot 6, part two: the columns, the files' colours and the keyboard shortcuts. Tested on Linux and Windows; not yet tried by the owner.

### Fixes

- files of one name from several folders, copied or moved together (from search results, for example) onto a file of that name, each keep their own answer: the first one's answer served them all, so that « Ignorer » then « Remplacer » left the second file out without a word. The same with Ctrl Y, also for a move from two drives and for several archives extracted together: an answer serves the file it was given for and no other, and a file that had none is asked about again, or follows the rule chosen
- a move that takes two files of one name from two drives, onto a drive one of them is on, no longer replaces the file it has just moved with the other: the second goes beside it, as « nom (2) », without a question (for a folder that holds a link, Windows may still ask its own). The first one ended in the recycle bin, or was lost where there is none (a network share, a USB key)
- a change of the settings that cannot be written to `settings.json` (a file held by another program, a full disk) is kept and tried again each second; it was lost without a word

### Features

- Affichage › Colonnes: which columns the Details view shows, and their order; their width is pulled with the mouse in the list, and there is a new Attributs column. Nom always shows
- Affichage › Couleurs des fichiers: rules, by name (`*.exe *.msi`) or by attribute, that give the files' names a colour in the list
- Raccourcis clavier: the keys can be changed. Search by action or by key, the Hold and Explorateur schemes, « Tout rétablir », export to a file and import with a preview. The entries of `keymap` that Hold does not understand are named, and can be taken out
- Ctrl =, Ctrl - and Ctrl 0 change the interface's size in Paramètres too

### Known limits

- the narrow layout announced for 0.8.1 is not in it: on a narrow screen with the interface at 175 or 200 %, some rows of Paramètres still scroll sideways, and at the window's least width the F7 key of the function-key bar is cut
- a move from two drives, when the second folder holds a junction: Windows moves it and may ask its own question about a file just moved. « Remplacer » there can lose that file

## 0.8.0 - 2026-12-24

Lot 6, part one: the Paramètres window, the size of the interface, and the copies' speed and check. Tested on Linux and Windows; the interface's size tried on a real Windows at 100 to 200 %; not yet tried by the owner. The columns, the files' colours, the keyboard shortcuts and the import from Total Commander come with the next releases.

### Features

- a Paramètres window, opened by the gear of the title bar or Ctrl ,: Général, Affichage, Volets et onglets, Favoris, Copies, Recherche et index, Ligne de commande, Archives and Visionneuse. Each change is saved at once and applies without restarting Hold; the bottom line says the last one and undoes it, and « Rétablir cette rubrique » puts a section back to its defaults. « Chercher un réglage » filters the sections and their rows
- Général: the theme (Comme Berth when Berth is installed, Comme Windows, Clair, Sombre) and the accent; what opens at start (the last tabs or one tab on the home folder) and one or two panes
- « Taille de l'interface » from 100 to 200 % in steps of 25 % replaces « Taille du texte »: it scales the whole files window, its title bar included, and Paramètres; Ctrl =, Ctrl - and Ctrl 0 change it in the files window, and the windows' least size grows with it. An existing `textSize` is taken over (Petite and Normale 100 %, Grande 125 %)
- Volets et onglets: the view, sort and place of a new tab, the function-key bar, and what a letter typed alone does
- Favoris: groups and favourites in a tree, moved by dragging or with Alt and the arrows, renamed and removed, a folder added from Windows' picker or from the active pane
- Copies: a speed limit in MB/s (of 1,048,576 bytes), which a copy under way follows at once; « Vérifier après la copie » reads each copied file again and compares it, and a file that differs is listed with the copy's other failures
- Recherche et index: the indexed drives (a removable one too) and the folders left out of the index
- Ligne de commande: the command line shown or not, and the terminal of Ctrl Alt T (Windows Terminal or the console; PowerShell 7, Windows PowerShell, the Command Prompt or a WSL distribution). One gone since opens the default, and Hold says so once a session
- Archives and Visionneuse: what Entrée does on an archive, Alt F5's format and level, the archives' passwords, F3's wrap, line numbers and encoding, and F4's editor
- `settings.json` edited by hand while Hold runs is read again and applied; Hold writes over the file as it was read, its unknown keys, order and layout kept, and writes nothing until it has read it. A file that no longer reads is never overwritten
- the title bar no longer repeats the active folder's path, which the pane's path line shows; the search field is in the middle of the window

### Fixes

- with Ctrl, a digit is the main keys' one only: Ctrl and the keypad's 0 leave the interface's size alone
- Ctrl Alt T and Ctrl , held down act once
- a `;` in a path given to Windows Terminal is escaped

### Known limits

- on a narrow screen with the interface at 175 or 200 %, some rows of Paramètres (Taille de l'interface, Affichage) overflow and scroll sideways, and at the window's least width the F7 key of the function-key bar is cut; a narrow layout comes in 0.8.1
- Ctrl =, Ctrl - and Ctrl 0 work in the files window only, not yet in Paramètres (0.8.1)

## 0.7.0 - 2026-12-24

One Hold window, that Berth and any other program can open on a folder or a file. Tested on Linux and Windows, and in the built app driven by a script on a CI runner; not yet tried by the owner (docs/recette/2026-12-24-lot-7.md).

### Features

- one Hold window: starting Hold again brings the open one to the front; started while Hold closes, it waits for its end, then opens (nothing shows meanwhile, a minute at most when a copy has to stop)
- `hold.exe "<dossier>"` opens a tab in the active pane, or takes the one already on that folder
- `hold.exe --select "<chemin>"` opens the folder with the cursor on the file, and says so when the file is gone or hidden
- a folder or a file asked while a window waits for an answer (a copy, a password, Alt F7) opens once that window closes

### Known limits

- after an update, Hold starts again with its first command line: a folder or a file asked then is asked again
- two Hold windows can no longer be open at once

## 0.6.0 - 2026-12-24

The keyboard: typing filters, Ctrl F starts with the open folder, Ctrl W closes a pane. Tested on Linux and Windows, and in the built app driven by a script on a CI runner; not yet tried by the owner, nor on a real share or USB key.

### Features

- letters typed in a pane filter it, as Ctrl S then these letters; Ctrl / goes to the command line. `letters` in `settings.json` still sends them to the command line (`"commandLine"`) or the quick jump. The change applies once to existing settings too: whoever chose `"commandLine"` on purpose writes it again
- with two panes, closing the only tab of a pane closes the pane; Ctrl F11 brings it back on the right with its tab
- Ctrl F searches the open folder and its subfolders first; Tab goes to every indexed drive and back, the text kept, and a pill in the field says which. Escape alone gives the keyboard back. A folder the index does not hold (a share, a USB key, `node_modules`) is walked, its results coming as they are found

### Fixes

- Alt F7 on a folder of a drive whose index is still being built walks the folder instead of answering from the part already indexed

### Known limits

- from an indexed folder, Ctrl F does not search the folders the index leaves out (`node_modules`, `AppData`, `.git`…); opened, they are searched
- each letter starts the walk of a folder that is not indexed again: on a share that no longer answers, walks may pile up (not measured yet)
- closing a pane whose only tab runs an Alt F7 search leaves the search running, hidden, as Ctrl F11 does

## 0.5.0 - 2026-12-23

Lot 5, PR 3: the advanced search and the results tab. Tested on Linux with fake drives, the search's Windows tests run on a real PC; not yet tried in the window nor measured on Windows (docs/recette/2026-12-23-lot-5.md).

### Features

- Alt F7 opens « Recherche avancée »: the name, where to look (folders separated by `;`, or all the indexed drives for a name alone), the content with case, whole words or a regular expression, the size, the date, the names inside archives; « Dans » offers the indexed drives, the drives, the other pane and the selected folders, « Parcourir… » Windows' folder picker, and « Rechercher » the last 20 names; Alt Maj F7 opens it with the cursor in Contenu
- the content is read by Hold itself, file by file, its encoding found alone (UTF-8, UTF-16, Windows-1252); an online-only file or archive is never downloaded, it is counted with the refused and locked files, never an error that stops the search
- the results fill a tab of the active pane while the search runs, with a Dossier column; Échap stops it, the status line counts the files read and found, and a search stops at 10,000 results (« Les 10 000 premiers résultats : précisez la recherche. »)
- the file keys work on the results (F3, F4, Ctrl Q, F5, F6, F8, Maj F6, the context menu); Entrée opens as everywhere, Ctrl PgPréc goes to the result's folder and Retour arrière comes back, Ctrl ← and Ctrl → open it in the left or right pane; Ctrl R runs the search again, Alt F7 reopens it filled
- Maj Entrée in Ctrl F's list puts all its results in a results tab; when nothing is found, « Chercher aussi dans le contenu (Alt Maj F7) »
- F2 renames, in folders and in the results tab, as a second key of Maj F6; Refresh keeps Ctrl R alone, and F2 in the Copy window still queues
- F5 toward a results tab proposes the folder it was on before the search; F5 on results of several archives, or of several folders of one archive, says why it cannot copy them

### Fixes

- a file held a moment as it goes to the Recycle Bin (an antivirus reading a file just written) is tried again, after the others and after a short wait if it is still held, instead of being handed to the shell's engine (#24, #25)

### Known limits

- with several folders searched through the index, the first 10,000 results come from the first folders
- Espace on a folder found in an archive does not give its size
- a content search by regular expression may count found a match longer than 1 MiB that a final `$` or `\b` undoes afterwards
- the results tab is not kept in the session (by design): after a restart it is the folder it was on before
- « Tous les lecteurs indexés » says nothing of a drive whose index is still being built: for the 20 to 40 s of the first build, the results come from the other drives and the part already walked, or none, without Ctrl F's « Index en construction » line
- Refresh no longer has F2: a keymap that gave Ctrl R to another action leaves Refresh without a key
- a file in UTF-16 without a byte order mark is told only when its text is mostly Latin letters; in Greek, Cyrillic or CJK it is read as Windows-1252 and its content is not found (Windows writes the mark)

## 0.4.0 - 2026-12-23

Lot 5, PR 2: search by name. Tested on Linux with fake drives; not yet tried in the window nor measured on Windows (docs/recette/2026-12-23-lot-5.md).

### Features

- Ctrl F puts the cursor in « Rechercher partout », in the title bar: results at each letter from a name index of the drives, words in any order, `*` and `?`, accents and ligatures ignored, a `\` word searched in the path
- Entrée opens the result's folder with the cursor on it, Ctrl Entrée in the other pane; recent searches when the field is empty, Suppr forgets one
- the name index is built without administrator rights and kept up to date by the NTFS/ReFS change journal; other volumes by a watcher, shares and cloud drives walked again every 30 minutes; it is saved and answers at once after a restart, and searches already answer while the first walk runs
- internal fixed SSDs are indexed by default; « Indexer E: » adds a USB key, a hard disk or a share; AppData, node_modules and .git are left out
- walks that can wait run only when the PC has been idle for a minute, at low priority

### Known limits

- no content search nor results tab yet (Alt F7, PR 3)
- shares and cloud drives are only as fresh as their last walk and their watcher
- an absent share keeps its old index until « Réessayer »

## 0.3.2 - 2026-12-23

Signing in to a server. The window was seen by the owner as a picture before the release; signing in to a real server with a real account was not tried.

### Features

- a server or a share that refuses the Windows account opens « Se connecter à … »: the account goes to Windows, which keeps the password if « Retenir » is checked, and the folder is read again (#18)

### Known limits

- Windows takes one account a server: when it is connected with another one, Hold says so and does not offer to switch yet
- the user typed is proposed again only until Hold closes
- a copy to a share never opened does not ask for an account: open it in a pane first

## 0.3.1 - 2026-12-23

Network addresses. The lists of shares and of distributions were read on a real PC by the tests; the window itself was not tried before the release.

### Fixes

- a server typed alone (`\\nas`) lists its shares instead of « Ce chemin n'est pas valide »; Ctrl H shows the hidden ones, Retour arrière on a share comes back to the list (#16)
- `\\wsl.localhost` and `\\wsl$` list the Linux distributions, and the drives popup has a « Linux (WSL) » row (#16)

### Known limits

- Hold does not ask for an account yet: a server that refuses its list says to type `\\server\share`, or connect to it in Explorer first
- no context menu nor properties on a share

## 0.3.0 - 2026-12-23

Released without a try by the owner (their decision, 2026-12-23). The built app was driven by a script on a CI runner (Windows Server 2025): previews, archives entered and extracted, compressing, testing, a name conflict, undo. Its acceptance on a real PC is still to do: docs/recette/2026-12-22-lot-4.md.

### Features

- quick view on Ctrl Q: the file under the cursor shown in place of the other pane, following the cursor; Tab gives it the keyboard to scroll
- viewer on F3: the file in large with its details, ↑ ↓ for the next file, zoom on images and PDFs, Entrée to open it
- previews of text and code, images and PDFs without opening them; the details for everything else, and an online-only file is never downloaded
- editor on F4, and on a file just made with Maj F4: Notepad, or the program named by `"editor"` in settings.json
- archives (zip, 7z, RAR, tar and its compressed forms, gz, xz, zst, bz2, ISO) entered and browsed like folders, read only; Ctrl PgSuiv enters a docx or a jar too
- files of an archive previewed (Ctrl Q, F3) and opened with Entrée; a program or a script is never run from an archive
- F5 extracts the selection through the queue, with conflicts, pause, cancel and undo; the Internet mark of the archive goes to what comes out
- passwords of protected archives asked when needed and kept until Hold closes
- Alt F5 makes an archive (zip, 7z, tar.gz, tar.zst) of the selection and never replaces a file; a file that cannot be read is named and the rest is packed
- Alt F9 extracts whole archives, into a folder of their name when they have several items at their root
- Alt Maj F9 tests archives without writing anything; the result stays until closed
- the installer ships LICENSE, NOTICE and the third-party notices

### Fixes

- the first window fits a small screen, and the window opens where it was closed on a screen at another scaling
- the first icons asked at start all come
- a long path keeps its last part in sight
- a folder change never scrolls the list back
- an undo cancelled while it waits can be asked again, and undos cancelled while they wait keep their order
- an undo leaves alone a file edited while the others go to the bin, and what was put in a new folder since
- replacing a file that another program uses opens no window of Windows: the file is named on the card, the others go on
- the scroll bars of the copies window and of the lists of names follow the theme

### Known limits

- Ctrl Z of a copied folder sends the whole copy to the recycle bin, with what was added to it since; everything can be restored from there
- on a FAT drive and some network shares, files extracted from a downloaded archive do not get the Internet mark
- not tried on Windows 11, nor with a screen scaled to 125 or 150 %

## 0.2.0 - 2026-12-22

### Features

- two panes: Tab, Ctrl U, Ctrl ← →, Ctrl F11, command line and function key bar (#7)
- marking with Space and Insert, masks and the marked summary; Space marks without moving the cursor (#7)
- folder sizes on demand, kept from one launch to the next (#7, #8)
- favourites menu with nested groups, folder history popup and quick jump by typing (#7)
- quick filter on Ctrl S: shows only the entries that contain the typed text (#7)
- copy and move (F5, F6), duplicate and rename (Maj F5, Maj F6), new folder and file (F7, Maj F4), recycle bin and delete (F8, Maj Suppr) (#8)
- a queue with a copies window, a title bar indicator, conflict and room windows (#8)
- undo and redo (Ctrl Z, Ctrl Y) of Hold's own operations, never a permanent delete (#8)
- Explorer's clipboard both ways, Windows' context menu with Hold's rows, Alt Entrée (#8)
- the list follows changes made on disk by other programs (#8)
- the filing-tray logo and app icon (#6)

### Fixes

- an item copied or moved under its own name in another case is renamed, never deleted (#8)
- « Remplacer » keeps the old file when the move onto it fails (#8)
- a move to another drive that cannot land goes back where it was (#8)
- undo leaves alone an item changed since, and a folder the shell merged into (#8)
- the Delete window never deletes for good what it did not show (#8)
- closing waits for copies still running (#8)

## 0.1.0 - 2026-12-21

### Features

- a window that lists: tabs, path line with clickable segments and Ctrl L, drives popup (Alt F1, Alt F2), Details and Icons views with the shell's icons and thumbnails (#2)
- off-thread listing in batches: a 100 000-file folder shows its first rows in under 0.1 s (#2)
- Total Commander navigation keys, configurable in settings.json (#2)
- signed self-update: « Mise à jour prête » in the title bar (#3)
