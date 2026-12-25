# Hold, plan par lots

Date : 2026-12-21 · Spec : [`docs/specs/2026-12-21-hold-design.md`](../specs/2026-12-21-hold-design.md)

Chaque lot se termine par une version installable, essayée sur la machine du propriétaire, avec ses notes de recette dans `docs/recette/`. Un lot ne commence que quand le précédent est accepté. Chaque lot aura son plan détaillé dans ce dossier, écrit au moment de le commencer.

## Lot 0, conception (fait)

- Maquette : fenêtre en un et deux volets, aperçu et copies, paramètres des raccourcis ; prototype cliquable avec une fausse arborescence.
- Spec, liste des fonctionnalités, liste des raccourcis, ADR 0001 à 0004.
- Copie figée de rustyfiles dans `vendor/rustyfiles/`.

## Lot 1, une fenêtre qui liste

Spec : [`2026-12-21-hold-lot-1-design.md`](../specs/2026-12-21-hold-lot-1-design.md) · Plan : [`2026-12-21-hold-lot-1.md`](2026-12-21-hold-lot-1.md) · ADR [0005](../adr/0005-listing-protocol.md).

- Squelette Tauri 2 + React, jetons de Ledge, Geist, thèmes clair et sombre, fenêtre opaque.
- `hold-engine` : listage hors du fil de la fenêtre, par morceaux, repris de `rf-win/src/listing.rs` et `rf-core` (entrées, tri, formats).
- Un volet : onglets, ligne du chemin, colonnes Nom, Ext., Taille, Modifié, tri, curseur, résumé.
- Navigation : Entrée, Retour arrière, historique, Ctrl \, Début, Fin, pages, segments cliquables du chemin, Ctrl L.
- Pas de barre latérale : les lecteurs dans une fenêtre sous la puce du lecteur de la ligne du chemin, avec leur espace libre ; `Alt F1` l'ouvre pour le volet gauche, `Alt F2` pour le volet droit (avec un seul volet, les deux l'ouvrent sur ce volet). Une lettre ou les flèches puis Entrée choisissent ; le lecteur s'ouvre dans ce volet.
- Banc : dossier de 100 000 fichiers ; décision sur l'ADR 0001 si la cible n'est pas tenue.

Accepté quand : on parcourt tout son disque au clavier, et le banc tient la cible.

## Lot 2, le travail à deux volets

Spec : [`2026-12-21-hold-lot-2-design.md`](../specs/2026-12-21-hold-lot-2-design.md) · Plan : [`2026-12-21-hold-lot-2.md`](2026-12-21-hold-lot-2.md). Fusionné (PR #7) et sorti dans la 0.2.0 ; recette du propriétaire à faire ([`../recette/2026-12-21-lot-2.md`](../recette/2026-12-21-lot-2.md)).

- Deux volets, Tab, Ctrl U, Ctrl →, Ctrl F11.
- Marquage : Espace, Inser, Maj flèches, Ctrl A, *, Alt +, masques ; taille des dossiers à la demande.
- Ligne de commande et barre des touches de fonction.
- Favoris en arborescence (bouton étoile de la ligne du chemin et Ctrl D), historique (Alt ↓), saut rapide.
- `Ctrl D` ouvre le menu des dossiers favoris sur le volet actif. Choisir un favori l'ouvre dans ce volet. Le menu commence par « Ajouter le dossier courant ».
- Une ligne de favori à la fois dossier et groupe ouvre le dossier au clic, et son sous-menu avec → ou au survol (décision du 2026-12-21).

## Lot 3, les opérations

Spec : [`2026-12-21-hold-lot-3-design.md`](../specs/2026-12-21-hold-lot-3-design.md) · Plan : [`2026-12-21-hold-lot-3.md`](2026-12-21-hold-lot-3.md). Commencé le 2026-12-21 sur la demande du propriétaire, avant l'acceptation du lot 2, sur `feat/lot-3` partie de `feat/lot-2`. **Fusionné (PR #8) et sorti dans la 0.2.0 le 2026-12-22 ; recette du propriétaire à faire** ([`../recette/2026-12-21-lot-3.md`](../recette/2026-12-21-lot-3.md)). La spec corrige ce qui suit : `rf-core/src/history.rs` est l'historique Précédent et Suivant et `transfer.rs` la vitesse des copies ; l'annulation de rustyfiles vit dans `rf-app` (non copié) et Hold écrit la sienne ; l'élévation passe par le moteur de Windows, pas par `rf-elevate`.

- Copier, déplacer, dupliquer, renommer, nouveau dossier, nouveau fichier : moteur de `rf-win` (`fastcopy.rs`, `fileops.rs`).
- File d'attente, fenêtre de copie et indicateur de la barre de titre.
- Surveillance du dossier ouvert : la liste suit les changements faits par Hold et par les autres programmes (`rf-win/src/watch.rs`).
- Conflits de noms, corbeille (`fastrecycle.rs`), annuler et rétablir (`rf-core/src/history.rs`, `transfer.rs`).
- Presse-papiers avec les autres programmes ; élévation pour une opération (par le moteur de Windows, pas `rf-elevate` : voir la spec du lot 3).
- Clic droit : menu contextuel de l'Explorateur (`rf-win/src/ctxmenu.rs`), avec les articles de Hold ; Couper, Copier, Coller, Supprimer, Renommer et Nouveau dossier passent par les opérations de Hold. « Affichage ▸ » est fait par Hold (`ExtraItem` étendu dans sa copie) ; ordre de la maquette, « N éléments » en tête ; libellé « Propriétés » (décisions du 2026-12-21).

## Lot 4, aperçu et archives

Spec : [`2026-12-22-hold-lot-4-design.md`](../specs/2026-12-22-hold-lot-4-design.md) · Plan : [`2026-12-22-hold-lot-4.md`](2026-12-22-hold-lot-4.md). Commencé le 2026-12-22 sur la demande du propriétaire, avant la recette des lots 2 et 3. Archives en lecture seule ; l'aperçu d'abord, puis les archives, en PR empilées. **Fusionné (PR #10 à #13) et sorti dans la 0.3.0 le 2026-12-23 : l'aperçu, les archives parcourues, vues, ouvertes et extraites, puis compresser, extraire et tester une archive entière. Le propriétaire a décidé ce jour-là de le publier sans essai de sa part. L'application construite a été pilotée par un script sur une machine de la CI (Windows Server 2025), y compris pour compresser, extraire, tester et résoudre un conflit ; ce n'est pas la recette du propriétaire, qui reste à faire** ([`../recette/2026-12-22-lot-4.md`](../recette/2026-12-22-lot-4.md)).

- Ctrl Q à la place de l'autre volet, F3 visionneuse, F4 éditeur.
- Texte et code, images, PDF.
- Archives comme des dossiers (`rf-archive`), Alt F5, Alt F9, Alt Maj F9.

## Lot 5, recherche

Spec : [`2026-12-23-hold-lot-5-design.md`](../specs/2026-12-23-hold-lot-5-design.md) · Plan : [`2026-12-23-hold-lot-5.md`](2026-12-23-hold-lot-5.md). **L'index des noms et Ctrl F (PR 2) sont sortis dans la 0.4.0. Alt F7 et l'onglet de résultats (PR 3, `feat/lot-5-advanced`) sont codés et testés sous Linux, la recherche aussi sous Windows ; rien n'a tourné dans la fenêtre, et la recette du propriétaire reste à faire** ([`../recette/2026-12-23-lot-5.md`](../recette/2026-12-23-lot-5.md)).

- Index des noms (`rf-win/src/nameindex.rs`, `mft.rs`, `usn.rs`), champ de recherche, Ctrl F.
- Recherche avancée Alt F7, résultats dans un volet.

## Lot 6, paramètres

- Fenêtre Paramètres et ses rubriques.
- Raccourcis clavier modifiables, schémas Hold et Explorateur, import et export.
- ~~Import de `wincmd.ini` : raccourcis, favoris et sous-menus, onglets, colonnes, couleurs.~~ Retiré le 2026-12-25 à la demande du propriétaire : ne se fera pas.

## Lot 7, avec Berth

Spec : [`2026-12-24-hold-lot-7-design.md`](../specs/2026-12-24-hold-lot-7-design.md) · Plan : [`2026-12-24-hold-lot-7.md`](2026-12-24-hold-lot-7.md). Commencé le 2026-12-24 en parallèle du lot 6, à la demande du propriétaire. Fiche : [`../recette/2026-12-24-lot-7.md`](../recette/2026-12-24-lot-7.md).

- Genre `hold` dans le réglage `fileManager` de Berth (dans le dépôt de Berth), ouverture et « afficher dans le dossier » par `hold.exe`.
- Thème et accent de Berth : après le lot 6, qui apporte le choix du thème.
- Installateur NSIS par utilisateur, comme Berth. Les mises à jour signées sont avancées avant la 0.1.0 (ADR 0006, reprise de l'ADR 0014 de Berth) : il ne reste ici que leur passage sur le banc avec Berth.

## Agents, à côté des lots 6 et 7

Guide : [`../agents.md`](../agents.md) · Spec : [`2026-12-24-hold-agents-design.md`](../specs/2026-12-24-hold-agents-design.md) · Plan : [`2026-12-24-hold-agents.md`](2026-12-24-hold-agents.md) · Fiche : [`../recette/2026-12-24-agents.md`](../recette/2026-12-24-agents.md). Claude Code et les autres clients MCP rangent des fichiers par Hold, sous Windows ou dans WSL. Trois parties :

- Lire et montrer, par le Hold ouvert : sorti en 0.8.2.
- Agir, le panneau « Agents », les questions et l'interrupteur de Paramètres : sorti en 0.9.0.
- Hold démarré par un agent quand il est fermé, `hold-mcp.exe` installé avec Hold, le guide : sorti en 0.9.0.

## Barre latérale

Spec : [`2026-12-25-hold-barre-laterale-design.md`](../specs/2026-12-25-hold-barre-laterale-design.md) · Maquette : [`docs/mockups/barre-laterale/`](../mockups/barre-laterale/). Demandée et validée par le propriétaire le 2026-12-25 : affichée par défaut, réglable, à masquer. Sa section Connexions arrive avec les sources distantes.

## Sources distantes (après le lot 7)

Spec : [`2026-12-23-hold-sources-distantes-design.md`](../specs/2026-12-23-hold-sources-distantes-design.md) · Maquettes : [`docs/mockups/sources-distantes/`](../mockups/sources-distantes/). Décidé par le propriétaire le 2026-12-23 : un lot à part, sans renuméroter les autres ; d'abord prévu juste après le lot 4, il passe après les lots 5, 6 et 7 (décision du 2026-12-23, 12:41). Quatre PR, SMB d'abord.

- SMB : partages ouverts par leur adresse (`\\serveur`, `\\serveur\partage` ; la liste des partages d'un serveur et les distributions WSL sont déjà sorties en 0.3.1), identifiants demandés et retenus par Windows ; connexions enregistrées.
- SFTP, puis S3, puis FTP et FTPS : connexions, copies avec reprise, garanties de remplacement de la spec.
- Paramètres › Connexions (gérer, ranger, créer par le type d'abord) : la fenêtre Paramètres arrive avant, au lot 6 ; ce lot y ajoute la rubrique « Connexions ».

## Lot 8, plus tard

Transparence (flou Windows derrière la barre de titre), si le besoin se confirme. Renommage multiple, comparer et synchroniser les volets, glisser-déposer, vidéo et son dans l'aperçu, conversion, utilisation du disque, onglets détachés et sessions, gestionnaire par défaut de Windows, boîtes Ouvrir et Enregistrer.
