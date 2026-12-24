# Lot 6 (Paramètres) : note de reprise

Le 2026-12-24 à 14 h 05, le travail du lot 6 a été gelé et poussé sur `origin`, pour que le propriétaire le reprenne sur un autre PC. Aucune PR n'est ouverte, rien n'est fusionné. Cette note est écrite par le coordinateur, à partir de l'historique de l'équipe et de l'état des branches sur `origin`.

La spec et la maquette sont validées par le propriétaire, ainsi que tous les textes des PR 3 à 12. Le plan découpe le lot en 12 PR empilées : `docs/plans/2026-12-24-hold-lot-6.md` (branche `docs/lot-6`).

## Branches et empilement

| Branche | Commit | Part de | PR du plan | État |
|---|---|---|---|---|
| `docs/lot-6-spec` | 6999194 | `main` | 1 (spec, maquette `docs/mockups/lot-6/`) | Validée par le propriétaire, compléments des PR 3 à 12 compris |
| `docs/lot-6` | cc8445e | `main` | 1 (plan) | Plan des 12 PR accepté |
| `docs/lot-6-etude` | c7f44f7 | `main` | 1 (étude technique) | Faite |
| `feat/lot-6-store` | 312c46c | `docs/lot-6` | 2 : le magasin des réglages | Acceptée en revue (Linux) |
| `feat/lot-6-window` | 38dd9af | `feat/lot-6-store` | 3 : fenêtre, Général, Volets, Ligne de commande | Acceptée en revue ; mineurs 6 à 9 encore ouverts |
| `feat/lot-6-prefs` | 9eb1de4 | `feat/lot-6-window` | 4 : Favoris, Copies, Recherche, Archives, Visionneuse | Acceptée en revue |
| `feat/lot-6-window-views` | a511353 | `feat/lot-6-prefs` | 5 : la fenêtre Paramètres (vues) | Constats de revue corrigés, **verdict final pas rendu** |
| `feat/lot-6-copies` | 2b485f2 | `feat/lot-6-prefs` | 6 : vitesse et vérification des copies (back) | Livrée en revue : **5 constats moyens à corriger** |
| `feat/lot-6-copies-views` | e4013c7 | `feat/lot-6-window-views` | 6 : vues de Copies (front) | **WIP** : 2 commits `wip:` |
| `feat/lot-6-columns` | 0b735d2 | `feat/lot-6-copies` | 7 : les colonnes (back) | **WIP** : 1 commit `wip:` |
| `fix/hold-build-exit-code` | b510623 | `main` | hors plan | Acceptée : `hold-build` sort en erreur quand cargo ou `hold.exe` manque, plus `tools/check-msvc.sh` |

Pas commencées : PR 7 (vues), PR 8 (couleurs), PR 9 (modèle des raccourcis), PR 10 (écran Raccourcis clavier), PR 11 (import Total Commander), PR 12 (import à l'écran).

`feat/lot-6-copies-views` contient aussi 9f9a40d, le commit 2b485f2 de `feat/lot-6-copies` repris sur la PR 5.

## Ce qui reste ouvert

- **PR 5** : review-qa n'a pas rendu son verdict sur a511353. Il a vu 451 tests et le lint verts, et les rendus corrigés. Le constat important de sa revue (le glisser-déposer des Favoris sans `disable_drag_drop_handler`, inopérant sous WebView2) est corrigé, mais cette ligne **n'a été compilée par personne pour Windows**.
- **PR 6** : 5 constats moyens de review-qa, non corrigés, dont « Vérifier » qui saute la vérification d'un déplacement dont la source ne se relit pas, et la pause à plusieurs copies. dev-back avait préparé un script de correctifs, **jamais appliqué ni testé** : `fix6.py`, dans ce dossier. Il s'applique à la racine du dépôt sur `feat/lot-6-copies` (remplacements textuels, il s'arrête si un passage a changé).
- **PR 3** : mineurs 6 à 9 de la revue, non bloquants, à solder avant la fin du lot.
- **PR 6 (vues)** : il reste à lancer `tools/check.sh` en entier, à regrouper les commits `wip:` et à faire relire.
- **PR 7 (back)** : le message du commit `wip:` dit ce qui manque.
- Le `wincmd.ini` réel du propriétaire sera nécessaire pour la PR 11.

## Pas vérifié

- **Rien du lot 6 n'a tourné sous Windows** : ni la fenêtre, ni le sélecteur de dossiers, ni le glisser-déposer, ni la compilation msvc des derniers commits. Les tests passent sous Linux (WSL).
- Rien n'a été mesuré ni essayé par le propriétaire.

## Par où reprendre

1. Récupérer les branches : `git fetch origin`.
2. Faire compiler et tourner la PR 5 sous Windows (`tools/win/hold-build tauri dev`), en vérifiant le glisser-déposer des Favoris.
3. Corriger les 5 constats de la PR 6, avec `fix6.py` comme point de départ.
4. Finir les PR 6 (vues) et 7, puis les PR 8 à 12, dans l'ordre du plan.
5. Ouvrir les PR dans l'ordre de l'empilement, en commençant par `docs/lot-6-spec`, `docs/lot-6` et `feat/lot-6-store`.
