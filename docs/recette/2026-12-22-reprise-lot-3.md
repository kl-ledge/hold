# Reprise des lots 2 et 3, état au 2026-12-22

Une note pour reprendre le travail sur un autre poste ou dans une autre session. Les branches sont à jour sur origin.

## Ce qui est fait

- **Lot 2** (le travail à deux volets) : construit sur `feat/lot-2`, avec le filtre rapide (Ctrl S) et Espace qui marque sans bouger le curseur, demandés par le propriétaire. PR #7 `feat/lot-2` → `main`, ouverte, pas fusionnée. Recette : [`2026-12-21-lot-2.md`](2026-12-21-lot-2.md), passée en partie par un script ; les lignes vides restent à voir.
- **Lot 3** (les opérations) : les tâches 1 à 9 du [plan](../plans/2026-12-21-hold-lot-3.md) sont faites sur `feat/lot-3`, partie de `feat/lot-2` et qui la contient. Copier, déplacer, dupliquer, renommer, créer, supprimer, la corbeille, le presse-papiers, la file avec sa fenêtre et son indicateur, les conflits, annuler et rétablir, l'élévation par Windows, la liste qui suit le disque, les tailles gardées, le menu contextuel. La CI et la CI Windows sont au vert ; les tests de Windows (copie, corbeille, presse-papiers, menus en données) sont verts sur le PC du propriétaire.
- Les captures des fenêtres du lot 3 contre la maquette : rien à corriger (voir la fiche).
- L'installeur du lot 3 : artefact `hold-d7e86b5-setup` du [run 50931975907 de « Build Windows »](https://github.com/kl-ledge/hold/actions/runs/50931975907), avec les corrections de la revue avant release (branche `build/lot-3`, gardé 14 jours).

## Ce qui reste

1. La recette du lot 3 par le propriétaire, sur l'installeur de `build/lot-3` : la fiche [`2026-12-21-lot-3.md`](2026-12-21-lot-3.md) (parcours, points M1 à M15 laissés à la main par les tâches, mesures). Rien du lot 3 n'a encore tourné dans la vraie fenêtre.
2. Les PR, sur le go du propriétaire : d'abord #7 (`feat/lot-2` → `main`), puis une PR `feat/lot-3` → `main`.
3. La fusion, puis la release v0.2.0 (`pnpm release-version 0.2.0`, PR `chore: release v0.2.0`, tag `v0.2.0` sur `main` ; voir [`2026-12-21-reprise.md`](2026-12-21-reprise.md), « Publier une version »). Ce sera aussi le premier essai de la mise à jour automatique depuis la 0.1.0.
4. Le lot 4 (aperçu et archives) n'est pas commencé : ni spec, ni plan.

## Les décisions prises pour le propriétaire

Il a demandé « tout comme recommandé » pour les lots 2 et 3. Ce qui a été choisi sans question, à confirmer à la recette :

- **Lot 2** : les treize choix (R) de sa fiche (« Décisions à confirmer »), plus le filtre rapide (un mode du badge du saut rapide, Ctrl S) et Espace qui marque sans bouger le curseur (ces deux-là demandés par lui).
- **Lot 3** : les vingt-trois choix (R) de la spec, repris dans sa fiche, et la réponse aux trois questions de la spec :
  1. le fichier remplacé va à la corbeille : gardé ;
  2. les marques cachées par le filtre rapide sont ignorées par les opérations, et restent : gardé ;
  3. sans l'Explorateur, l'élévation et le moteur de Windows finissent en erreur : accepté, Berth tourne normalement avec l'Explorateur.
- Les textes que la spec ne donnait pas et que les agents ont écrits (tâches 5 et 6) sont listés dans la fiche du lot 3.

## Deux mesures du lot 2 au-dessus de leur cible

- La mémoire au repos : **196 Mo** pour 150 (`hold.exe` 21 Mo, le reste aux six processus WebView2).
- Une touche jusqu'à l'instantané, 95e centile : **26 ms** pour 16, tiré par les entrées de dossier ; les flèches restent sous la milliseconde.

Rien n'a été fait pour elles ; elles sont à remesurer pendant la recette du lot 3.

## Les branches

| Branche | Ce qu'elle porte |
|---|---|
| `feat/lot-2` | le lot 2 (PR #7) |
| `feat/lot-3` | le lot 3, contient `feat/lot-2` |
| `feat/lot-3-task-3`, `feat/lot-3-task-4`, `feat/lot-3-task-7` | tâches faites en parallèle, déjà fusionnées dans `feat/lot-3` ; à supprimer après la fusion dans `main` |
| `build/lot-2`, `build/lot-3` | les commits poussés pour le workflow « Build Windows » (installeurs) |

## Construire et tester

- Sous WSL, pas de Rust Windows : `cargo` passe par `tools/win/hold-build cargo …`, qui copie l'arbre dans `%USERPROFILE%\Workspace\hold` et y lance la commande (cible dans `%TEMP%\hold-target`). Un worktree pose son propre miroir dans un `.hold-build.env` non suivi.
- **Un seul build Windows à la fois** : deux `hold-build` (ou `cargo`, `tauri`) en même temps se marchent dessus.
- Les portes avant un commit de code : `tools/win/hold-build cargo fmt --all -- --check`, `… cargo clippy --workspace --all-targets -- -D warnings`, `… cargo test --workspace`, puis `pnpm -r exec tsc --noEmit`, `pnpm exec eslint .`, `pnpm format:check`, `pnpm -r test`.
- Les captures contre la maquette : `pnpm --filter @hold/app build`, puis `node tools/render/{window,mockup,compare}.cjs docs/recette/captures/lot-3 dark` (et `light` pour `window.cjs`).
- L'installeur : `git push origin feat/lot-3:build/lot-3`, puis l'artefact `hold-<sha>-setup` du run « Build Windows ».
