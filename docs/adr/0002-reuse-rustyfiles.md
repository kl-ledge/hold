# ADR 0002 : reprendre le code de rustyfiles, en copie figée

Date : 2026-12-21 · État : proposé

## Contexte

rustyfiles (MIT) a déjà ce dont Hold a besoin sous l'interface : un listage qui ne bloque pas, un moteur de copie mesuré 17 fois plus rapide que l'Explorateur sur les petits fichiers, les archives lues comme des dossiers, l'index des noms, le menu contextuel complet de l'Explorateur, la corbeille. Il bouge vite (des correctifs chaque jour) et ses crates ne sont pas publiées sur crates.io (`publish = false`).

## Décision

1. Une copie figée des crates utiles vit dans `vendor/rustyfiles/`, à un commit nommé dans `PROVENANCE.md`, **sans aucune modification**. `tools/sync-rustyfiles.sh` la remplace par un autre commit.
2. Hold ne compile pas ce dossier tel quel. Quand un lot a besoin d'un morceau, il est copié dans une crate de Hold (`crates/hold-engine`, `crates/hold-win`…), adapté, et garde en tête la mention MIT de rustyfiles et le chemin du fichier d'origine.
3. Une reprise en dépendance git (`rf-core = { git = …, rev = … }`) reste possible pour une crate qui se compile seule et qu'on n'a pas besoin de changer (`rf-archive` en est la candidate) ; elle se décide dans le lot qui en a besoin.

## Pourquoi pas un fork

Un fork garderait l'interface GPUI, que Hold ne prend pas (ADR 0001), et ferait de chaque mise à jour une fusion. La copie figée rend visible ce qui vient d'en haut et ce que Hold a changé.

## Conséquences

- La licence MIT de rustyfiles est respectée : `vendor/rustyfiles/LICENSE`, le fichier `NOTICE`, et la mention en tête de chaque fichier repris.
- Suivre rustyfiles est un travail volontaire : relancer le script, lire le diff, reporter ce qui compte.
- Un correctif trouvé par Hold dans du code repris est proposé en amont, par une pull request qui suit les règles de rustyfiles (`AGENTS.md` de rustyfiles).
