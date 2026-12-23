# ADR 0007 : les archives par une copie de rf-archive, le PDF par Windows

Date : 2026-12-22 · État : proposé

## Contexte

Le lot 4 montre un fichier sans l'ouvrir et entre dans une archive comme dans un dossier (`docs/specs/2026-12-22-hold-lot-4-design.md`). Il lui faut un moyen de dessiner un PDF, et de quoi lire et écrire les archives. La spec demandait de lever deux risques avant de copier le code des archives : `zstd` compile du C, et l'ISO repose sur les crates `hadris`, en version candidate.

## Décision

### Le PDF : `Windows.Data.Pdf`

- Les pages sont dessinées par Windows, par la crate `windows` déjà présente (`hold-win/src/pdf.rs`), et arrivent à la vue comme des images. Le clavier reste à Hold.
- Écartés : la visionneuse de WebView2 (elle prend le clavier, a sa barre d'outils et ouvre la CSP) et pdf.js (une grosse dépendance JS, plus de mémoire).
- Ni sélection ni recherche de texte ; un PDF protégé montre sa fiche.
- **Limite connue** : le PDF est lu dans le processus de Hold. Hold peut cesser d'attendre un PDF piégé ou abîmé, il ne peut pas arrêter le travail de Windows sur lui. Seul un processus à part le pourrait.

### Les archives : la crate `hold-archive`

- Une copie adaptée de `rf-archive` (rustyfiles, commit `00303a5`), selon l'ADR 0002, plutôt qu'une dépendance git : Hold en change les textes, les erreurs, les chemins et l'extraction.
- Les erreurs sont typées (`ArchiveError`), leurs textes français dans `messages.rs`. Tout chemin absolu, sans `..`, est donné à Windows sous la forme `\\?\`.
- Laissés : l'édition, la conversion, la création de RAR, la traduction du turc.
- Aucun appel direct à Windows dans la crate : ils sont dans `hold-win`, derrière des fonctions sûres. La crate se teste sous Linux.

## Les deux risques

Vérifiés le 2026-12-22 avec une crate jetable qui compresse et relit du `zstd`, puis écrit et relit une image ISO 9660 et une image UDF. Versions résolues : `zstd` 0.14.5 (zstd 1.6.0), `hadris-iso`, `hadris-udf`, `hadris-fs`, `hadris-io`, `hadris-storage` 3.0.0-rc.5.

| | Linux | `cargo check --target x86_64-pc-windows-msvc` depuis WSL | `cargo xwin` depuis WSL |
|---|---|---|---|
| `zstd` | construit, marche | **échoue** : `zstd-sys` ne trouve pas `lib.exe` | `check` et `build` passent, l'`.exe` marche sous Windows |
| `hadris` (ISO, UDF) | construit, marche | non atteint : `zstd-sys` arrête la vérification avant la fin | `check` et `build` passent, l'`.exe` marche sous Windows |

- **`zstd` est gardé.** Pour une crate qui en dépend, la vérification croisée se fait avec `cargo xwin check --target x86_64-pc-windows-msvc`. `AGENTS.md` le dit.
- **L'ISO est gardé.** `hadris` reste une version candidate : `Cargo.lock` fixe la rc.5 (rustyfiles demande au moins la rc.3), et en changer est un choix à revoir avec les tests d'images.

## La licence de bzip2

`rarchive` 0.1.2 (MIT), le lecteur RAR, zip et 7z de rustyfiles, dépend toujours de `bzip2` 0.6, qui dépend de `libbz2-rs-sys` 0.2.8, sous licence `bzip2-1.0.6`. Aucune version publiée de `rarchive` ne s'en passe, et `bzip2` sert aussi aux `.bz2` et `.tar.bz2`. C'est une licence permissive, proche de BSD ; rustyfiles la permet dans son propre `deny.toml`.

**Décidé par le propriétaire le 2026-12-22** : `deny.toml` la permet, par une exception pour `libbz2-rs-sys` seulement ; le texte de la licence est dans `NOTICE`. Toutes les autres dépendances ajoutées ont une licence déjà permise.

Écartés : copier `rarchive` dans Hold sans bzip2 (environ 10 000 lignes à suivre ; plus de `.bz2`, ni de zip ou 7z compressés en bzip2), et se passer de `rarchive` (plus de RAR). Seuls `own.rs` et `rar.rs` l'appellent : s'en passer reste possible.
