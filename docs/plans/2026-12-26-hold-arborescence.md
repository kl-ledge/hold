# Hold, arborescence (Ctrl F8) : plan de développement

> **Pour un agent :** ce plan se lit avec la spec et la maquette. La maquette fait foi pour les textes, les mesures et les comportements. Ce plan dit comment la réaliser et dans quel ordre, et il tranche ce que la spec laisse à l'équipe. Les règles d'`AGENTS.md` valent partout.

**But :** `Ctrl F8` remplace la liste du volet actif par l'arbre des dossiers de son lecteur, déplié jusqu'au dossier ouvert. On s'y déplace au clavier, on ouvre un dossier, et on agit sur lui par les chemins habituels.

**Spec :** [`2026-12-26-hold-arborescence-design.md`](../specs/2026-12-26-hold-arborescence-design.md) · **Maquette :** [`docs/mockups/arborescence/index.html`](../mockups/arborescence/index.html).

**Hors du lot 8.** Les décisions de ce travail sont numérotées depuis 1 dans la spec, et une décision prise en codant s'ajoute à leur suite. Les développeurs commencent après la v0.9.7 (pilot-lead).

## Contraintes du travail

- **Une seule source de vérité pour les dossiers.** L'arbre lit chaque niveau par le lister des volets (`hold-engine/src/lister.rs`), avec les mêmes règles pour les cachés (`Ctrl H`) et les mêmes erreurs. Il se tient à jour par la surveillance de la liste (`hold-engine/src/watcher`), étendue aux dossiers dépliés. Écarté : un catalogue de dossiers propre à l'arbre, ou l'index de recherche, qui peut être en retard.
- **Les actions restent celles de la liste.** F5, F6, F8, F2 et F7 dans l'arbre construisent les mêmes `Work` que sur un dossier de la liste, avec la même source, la même fenêtre et la même file. Seule la cible change : le dossier sous le curseur de l'arbre.
- **Rien sur le fil de la fenêtre.** Chaque niveau se lit dans le moteur. Un niveau lent n'arrête que lui-même.

## Les portes

Les mêmes qu'au lot 8 :
- `tools/check.sh` en entier avant chaque commit ;
- `cargo test -p hold-core` **et** `-p hold-engine` dès que `hold-core` change ;
- `pnpm --filter @hold/app test <fichier>`, puis `format:check` sur tout le dépôt ;
- le rendu des états (`tools/render`) pour la PR front.

## Les PR

| PR | Branche | Qui | Contenu | Dépend de |
|---|---|---|---|---|
| 1 | `docs/arborescence` | design-ux | La maquette, la spec, ce plan, le README des maquettes | — |
| 2 | `feat/tree-view-core` | back | L'état « arbre » d'un onglet ; `Action::TreeView` codée (`is_coded`) ; entrer, `Entrée`, `Échap`, `Ctrl F8` ; les flèches, `Début`, `Fin`, les pages, les lettres ; `Ctrl H` ; les refus ; les actions F5, F6, F8, F2, F7 sur le dossier sous le curseur ; le contexte de touches propre à l'arbre (F3, F4, sélection sans effet) | 1 |
| 3 | `feat/tree-view-load` | back | La lecture par niveau dans le moteur, « Lecture… » au-delà d'un délai, l'abandon et la relecture, les dossiers illisibles, les jonctions (cible, dépli à la demande, boucle), la surveillance des dossiers dépliés | 2 |
| 4 | `feat/tree-view-view` | front | L'arbre dans le volet : lignes, triangle, point du dossier du volet, pastille, ligne grise, indicateur, cachés plus pâles, menu contextuel, accès (`tree`, `treeitem`), animations réduites | 2, 3 |

| 5 | `feat/pane-split-core` | back | La largeur des volets (spec, « La largeur des volets », décisions 6 à 11) : la proportion dans `settings.json` (par exemple `panes.split`, de 0 à 100, 50 au départ), gardée et relue ; les actions « Élargir le volet gauche » (`Ctrl Maj →`), « Élargir le volet droit » (`Ctrl Maj ←`) et « Volets à parts égales » (sans touche), codées (`is_coded`) ; le pas de 5 points avec l'arrêt à 50 ; `Ctrl U` qui emporte la proportion ; la proportion dans l'instantané | 1 |
| 6 | `feat/pane-split-view` | front | La séparation : zone de 8 px, pointeur ↔, trait corail, info-bulle, tirer, double-clic ; le minimum de 240 px et la moitié chacun quand la place manque, sans réécrire la proportion ; la barre latérale, le volet seul ; `separator` et l'annonce dans la région d'état | 5 |

**En parallèle :** après la PR 2, les PR 3 et 4 avancent en même temps. La PR 4 peut commencer avec de faux niveaux servis par l'instantané. Les PR 5 et 6 ne dépendent pas de l'arbre : elles peuvent passer avant ou après les PR 2 à 4. Les développeurs passent après Comparer et la vue à plat (pilot-lead).

## Ce que je tranche pour l'équipe

Pilot-lead confirme chaque point ou le fait trancher.

1. **L'état.** Un `Tab::tree: Option<Box<Tree>>` garde :
   - le lecteur ;
   - les dossiers dépliés ;
   - le curseur ;
   - pour chaque dossier lu, ses sous-dossiers (nom, caché, cible d'un lien) ;
   - les dossiers en lecture, abandonnés ou illisibles.

   L'instantané envoie seulement les lignes visibles, aplaties, avec leur profondeur. L'arbre n'est pas gardé dans la session.
2. **Le délai de « Lecture… ».** Il est de 300 ms, comme l'indicateur des volets pour un dossier lent. En deçà, rien ne s'affiche.
3. **La boucle.** Une jonction n'est pas dépliée quand sa cible résolue (`GetFinalPathNameByHandleW`) est déjà dépliée parmi ses ancêtres. La comparaison se fait sans tenir compte de la casse.
4. **L'ouverture.** `Entrée` et `Ctrl F8` passent par le changement de dossier existant (`Navigate`). L'historique, le verrou de l'onglet et la surveillance suivent ainsi d'eux-mêmes.
5. **`docs/shortcuts.md`.** La ligne « Arborescence » existe déjà. La PR 2 rend l'action codée et ajoute, sous la table, une phrase sur les touches de l'arbre : les flèches, `Entrée`, `Échap`, `Ctrl F8`, F7, F5, F6, F8 et F2 sur le dossier sous le curseur. La phrase est en prose, sans nouvelle action dans la table.
6. **La proportion pendant qu'on tire.** Le front montre la séparation qui suit la souris, et n'envoie la proportion au moteur qu'au relâché. Le moteur l'écrit alors dans `settings.json`, une fois. Au clavier, chaque pas est une action du moteur. Écarté : une écriture des réglages à chaque mouvement de la souris.
7. **`docs/shortcuts.md` pour la largeur.** La PR 1 décrit les deux touches en prose, sous la table Navigation. La PR 5 ajoute les trois actions à la table, avec leurs touches, et retire la phrase « prévues ». Elle lance `cargo test -p hold-core` comme toute PR qui change ce fichier.

## Tests

- **Sous Linux (CI) :**
  - entrer, ouvrir, `Échap` et l'historique, qui ne change qu'à l'ouverture ;
  - `→` et `←` dans tous les cas, et les lettres ;
  - `Ctrl H` et le curseur qui remonte ;
  - un faux lecteur lent, avec l'abandon puis la relecture ;
  - une jonction qui boucle, sur de faux arbres ;
  - F7 et le curseur sur le nouveau dossier ;
  - les refus dans une archive, une source distante et des résultats.
- **Front :** le rendu des états des scènes de la maquette, en sombre et en clair : les 8 de l'arbre, plus les 3 de la largeur des volets.
- **La largeur des volets, sous Linux :** le pas et l'arrêt à 50 ; les bornes ; `Ctrl U` qui inverse la proportion ; la relecture de `settings.json`, y compris sans la clé (50) ou avec une valeur hors bornes (ignorée et notée).
- **La largeur des volets, sous Windows :** tirer à la souris, le double-clic, une fenêtre agrandie puis rétrécie, la barre latérale ouverte à 360 px dans une fenêtre de 800 px.
- **Sous Windows :**
  - un vrai lecteur `C:` déplié jusqu'à un dossier profond ;
  - une jonction de profil (`Application Data`) qui boucle sur elle-même ;
  - un partage réseau coupé pendant une lecture ;
  - un dossier `accès refusé`.
