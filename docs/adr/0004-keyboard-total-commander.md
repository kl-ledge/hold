# ADR 0004 : le clavier de Total Commander par défaut

Date : 2026-12-21 · État : décidé par le propriétaire

## Contexte

Le propriétaire utilise Total Commander tous les jours. rustyfiles suit plutôt les touches de l'Explorateur (Espace ouvre l'aperçu, F2 renomme, F6 change de volet). Les deux ne peuvent pas cohabiter sur les mêmes touches.

## Décision

- Le schéma par défaut est celui de Total Commander : Espace et Inser marquent, Ctrl Q ouvre l'aperçu, F2 actualise, Maj F6 renomme, F5 copie et F6 déplace vers l'autre volet, Tab change de volet. La liste complète est dans [`docs/shortcuts.md`](../shortcuts.md).
- Deux autres schémas sont livrés : « Explorateur » et un import des réglages de Total Commander (`wincmd.ini`, section des raccourcis).
  - **Modifié le 2026-12-25 :** l'import de Total Commander est retiré à la demande du propriétaire (retrait, pas report). Il reste un seul autre schéma, « Explorateur ».
- Chaque action prend jusqu'à deux combinaisons, toutes modifiables ; un conflit est signalé à la saisie.
- Les lettres tapées seules vont dans la ligne de commande, comme dans Total Commander ; un réglage les envoie au saut rapide par nom.

## Conséquences

- Un utilisateur venu de l'Explorateur choisit son schéma au premier lancement (une question, pas une page de réglages).
- Les touches réservées par Windows (Alt F4, Win+…) ne sont pas proposées à l'attribution.

**Mise à jour du 2026-12-23 (lot 5).** F2 renomme, comme Maj F6, à la demande du propriétaire ; Actualiser garde Ctrl R seul. La décision ci-dessus n'est pas réécrite ; la liste à jour est dans [`docs/shortcuts.md`](../shortcuts.md).

**Mise à jour du 2026-12-24.** À la demande du propriétaire, les lettres tapées seules filtrent le volet (Ctrl S) et Ctrl / va à la ligne de commande ; `letters` garde les deux autres choix. Spec : [`2026-12-24-hold-clavier-recherche-volets-design.md`](../specs/2026-12-24-hold-clavier-recherche-volets-design.md).
