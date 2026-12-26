# Arborescence (Ctrl F8)

Date : 2026-12-26 · État : **maquette remise à coord pour la propriétaire ; décisions 1 à 4 retenues par pilot-lead le 2026-12-26 à 10:59Z**. Mise à jour du 2026-12-26 : la propriétaire a validé la v2, avec les lignes de l'arbre, à 11:57Z. Elle a demandé en même temps la largeur réglable des volets ; les décisions 6 à 11 sont à trancher par pilot-lead. Ce travail est hors du lot 8 : il a sa spec, son plan et ses décisions, numérotées depuis 1. La propriétaire autorise le push, la PR, le merge et la release pour ce travail (2026-12-26 à 10:25Z, via coord).

La maquette fait foi pour les textes, les mesures et les comportements : [`docs/mockups/arborescence/index.html`](../mockups/arborescence/index.html). Elle s'ouvre dans un navigateur et tout s'y clique. Ses captures claires et sombres sont dans [`captures/`](../mockups/arborescence/captures/).

## Intention

Juste après la vue à plat, la propriétaire a demandé, le 2026-12-26 : « Lance aussi la vue arborescence s'il te plait ». Elle veut, comme avec `Ctrl F8` dans Total Commander, voir l'arbre des dossiers d'un lecteur dans le volet, s'y déplacer au clavier et ouvrir un dossier.

## Objectifs

- Voir où l'on est dans le lecteur : l'arbre est déplié jusqu'au dossier ouvert.
- Aller vite à un autre dossier du lecteur, au clavier ou à la souris.
- Créer, copier, déplacer, renommer ou supprimer un dossier depuis l'arbre.

## Hors du travail, idées pour plus tard

- L'arbre fixe à côté des deux volets, l'option « arbre séparé » de Total Commander.
- L'arbre de l'intérieur d'une archive et celui d'une source distante.
- Un arbre dans la barre latérale : elle garde ses favoris, ses dossiers et ses lecteurs, sans arbre.

## À éviter

- Une seconde source de vérité pour les dossiers. L'arbre lit les dossiers comme la liste les lit, avec le même lecteur, les mêmes règles pour les cachés et la même surveillance ; il ne tient pas son propre catalogue.
- Un lecteur réseau lent qui fige l'arbre ou le volet.
- Suivre une jonction en boucle.
- Remplir l'historique du volet à chaque flèche.

## Approches

| | Approche | Pour | Contre |
|---|---|---|---|
| **A (retenue)** | L'arbre prend la place de la liste dans le volet actif | Comme Total Commander ; rien à placer, à un ou deux volets | On ne voit pas l'arbre et la liste à la fois |
| B | Un arbre fixe à côté des volets | L'arbre et la liste à la fois | Une troisième colonne, déjà prise par la barre latérale ; idée pour plus tard |
| C | Un arbre dans la barre latérale | Rien de nouveau à placer | La barre deviendrait une seconde source de vérité ; écartée par la spec de la barre latérale |

## Comportement

**Entrer et sortir.**
- `Ctrl F8` remplace la liste du volet actif par l'arbre de son lecteur. L'arbre est déplié jusqu'au dossier ouvert, le curseur dessus.
- `Entrée`, `Ctrl F8` ou un double-clic ouvrent dans la liste le dossier sous le curseur ; c'est un changement de dossier ordinaire, qui entre dans l'historique.
- `Échap` revient à la liste sans changer de dossier (décision 1).
- L'autre volet n'est pas touché.

**Le chemin.** Le fil d'Ariane suit le curseur de l'arbre. Il est précédé de la pastille « Arborescence », dont l'info-bulle dit « Arborescence (Ctrl F8) ». Le masque n'est pas affiché. L'onglet garde le nom du dossier du volet. La ligne grise dit « Arborescence de D: · Entrée ouvre · Échap revient à « berth » ». Le pied du volet dit « 9 dossiers affichés », avec « · cachés montrés » sous `Ctrl H`. L'invite de la ligne de commande reste celle du dossier du volet.

**L'arbre.**
- La racine est le lecteur (`D:\`), et chaque niveau est décalé de 16 px.
- Une ligne fait 28 px, comme la liste. Elle porte un triangle quand le dossier a des sous-dossiers ou n'a pas encore été lu, l'icône de dossier et le nom.
- Les lignes de l'arbre relient chaque dossier à son parent, comme dans `tree` (ajouté le 2026-12-26 à la demande de la propriétaire) :
  - le trait vertical d'un niveau part sous le triangle du parent, dans sa colonne, et continue tant que ce parent a d'autres sous-dossiers plus bas ;
  - un coude `├` mène à chaque sous-dossier, et `└` au dernier ; le coude s'arrête avant le triangle, ou avant l'icône quand il n'y a pas de triangle ;
  - « Lecture… » est relié comme un dernier sous-dossier ;
  - les traits font 1 px, de la couleur des filets forts du thème (`--at-line3`), en sombre comme en clair. Ils sont dessinés, et non écrits avec des caractères ;
  - ils tiennent dans l'indentation de 16 px, et la hauteur des lignes ne change pas. Ils restent visibles sous le curseur et au survol.
- Le dossier du volet est en gras, suivi d'un point corail (« Le dossier du volet »).
- Le curseur a l'allure du curseur de la liste.
- Les sous-dossiers sont triés par nom, comme dans la liste triée par nom, quel que soit le tri du volet.

**Se déplacer.**
- `↑` et `↓` passent d'un dossier visible à l'autre. `Début` et `Fin` vont au premier et au dernier, `PgPréc` et `PgSuiv` d'une page.
- `→` déplie un dossier replié ; sur un dossier déplié, il descend au premier sous-dossier.
- `←` replie un dossier déplié ; sur un dossier replié, il remonte au parent.
- Taper des lettres saute au dossier visible suivant qui commence ainsi. Les lettres tapées vite s'enchaînent, comme dans la liste.
- Un clic place le curseur, et un clic sur le triangle déplie ou replie.

**Le chargement.**
- Il se fait niveau par niveau, quand on déplie. Seuls les dossiers jusqu'au dossier ouvert sont lus à l'ouverture.
- La lecture se fait à part. Un dossier qui tarde affiche « Lecture… Échap abandonne » sous lui, avec un petit indicateur. La ligne grise dit « Z:\Photos ne répond pas encore · Échap abandonne ce dossier ». Le reste de l'arbre répond.
- `Échap` pendant une lecture abandonne ce dossier, sans quitter l'arbre. Le dossier dit alors « non lu · → relit », et `→` le relit.
- Un dossier illisible ne se déplie pas. La ligne d'alerte dit « « Scans privés » : accès refusé. ».
- Un dossier créé, renommé ou supprimé, par Hold ou hors de Hold, se met à jour dans l'arbre par la surveillance qui sert déjà la liste, pour les dossiers dépliés.

**Liens et cachés.**
- Une jonction ou un lien symbolique vers un dossier est affiché avec l'icône de lien et sa cible en Geist Mono (« → E:\Archives\Projets »).
- Il ne se déplie jamais tout seul, même sur le chemin du dossier ouvert ; `→` le déplie à la demande, un niveau à la fois (décision 3).
- Un dossier déjà déplié plus haut dans la même branche n'est pas redéplié sous un lien. La ligne d'alerte dit « « Anciens » mène à un dossier déjà ouvert plus haut. ».
- Les dossiers cachés et système suivent `Ctrl H`, comme la liste : masqués, ils ne sont pas dans l'arbre ; montrés, ils sont plus pâles, à leur place. Si le curseur était sur un dossier caché qu'on masque, il remonte au premier parent visible.

**Agir sur un dossier.**
- `F7` ouvre la fenêtre habituelle « Nouveau dossier » (lot 3) pour le dossier sous le curseur, avec la ligne « Dans D:\Projets\2026\berth\ ». Ses refus et `a\b\c` sont ceux de la liste. Le nouveau dossier apparaît sous le curseur, déplié, et le curseur se place dessus (décision 4).
- `F5` et `F6` copient ou déplacent le dossier sous le curseur vers l'autre volet, avec leur fenêtre habituelle. `F8` et `Maj Suppr` le suppriment, avec leur confirmation. `F2` et `Maj F6` le renomment, dans la fenêtre de renommage puisque l'arbre n'a pas de renommage sur place.
- Tout passe par la file des copies, et `Ctrl Z` défait comme ailleurs.
- `F3`, `F4`, `Maj F4`, `Ctrl M`, la sélection (`Espace`, `Inser`) et le filtre rapide n'ont pas de sens dans l'arbre. Ils sont sans effet, et la barre des touches grise F3 et F4.
- Le menu contextuel d'un dossier est celui de la liste : un clic droit sur une ligne de l'arbre l'ouvre.

**Ce qui n'a pas d'arbre.** Dans une archive, une source distante ou un onglet de résultats, `Ctrl F8` est refusé dans la ligne d'alerte : « L'arborescence montre les dossiers d'un lecteur. ». Un partage `\\serveur\partage` ouvert comme un dossier a son arbre, dont la racine est le partage.

**Accès.**
- L'arbre est un `tree` dont chaque ligne est un `treeitem` avec `aria-level`, `aria-expanded` et `aria-selected`.
- Le nom lu dit « jonction vers … », « caché » et « dossier du volet ».
- La fin d'une lecture lente s'annonce dans la région d'état.
- L'animation de l'indicateur et du triangle s'arrête sous « réduire les animations ».

### La largeur des volets

Ajouté le 2026-12-26, à la demande de la propriétaire (11:57Z, via coord) : « peux-tu ajuster avec ceci la possibilité de resize un volet ? Ex de config : Arborescence à gauche et on réduit la taille de sa fenêtre pour avoir plus de place sur le volet droit ». Cette partie vaut pour toutes les vues des volets, pas seulement pour l'arbre. Décisions 6 à 11.

**À la souris.**
- La séparation entre les deux volets est l'espace de 6 px qui les sépare. Le pointeur la saisit sur 8 px et prend la forme ↔.
- Au survol et pendant qu'on la tire, un trait corail de 2 px la marque. L'info-bulle dit « Tirer pour changer la largeur · double-clic : 50/50 », suivie de la proportion, par exemple « 30 / 70 ».
- On la tire ; un double-clic remet 50 / 50.
- Ce sont le geste et la poignée du bord de la barre latérale.

**Au clavier.**
- `Ctrl Maj ←` et `Ctrl Maj →` déplacent la séparation de 5 points. En chemin, elle s'arrête une fois à 50 / 50.
- « Volets à parts égales » est une action sans touche par défaut, à attribuer dans Paramètres.
- La séparation n'est pas dans l'ordre de `Tab`, qui passe d'un volet à l'autre.

**Les limites.**
- Chaque volet garde au moins 240 px CSS, taille de l'interface comprise.
- Un volet réduit prend la disposition étroite de la 0.8.1, sans règle nouvelle. Ses colonnes s'effacent et l'en-tête finit par « ⋯ n ». À 240 px, une liste montre Nom seul.
- La maquette montre une liste à 26 %, avec Nom, Taille et « ⋯ 2 ».

**La mémoire.**
- Hold garde la proportion du volet gauche en pourcentage dans `settings.json`, et la retrouve au lancement. Au départ, elle vaut 50.
- Quand la fenêtre change de taille, les deux volets gardent leur proportion.
- La proportion affichée respecte les 240 px. La proportion gardée n'est jamais réécrite pour autant, comme les largeurs de colonnes de la 0.8.1. Elle revient dès que la place revient.

**`Ctrl U`.** La proportion suit les volets échangés : 30 / 70 devient 70 / 30. L'arbre étroit reste donc étroit, de l'autre côté.

**Un volet, la barre latérale, la fenêtre étroite.**
- À un volet, il n'y a pas de séparation. La proportion reste gardée pour le retour à deux volets (`Ctrl F11`).
- La proportion s'applique à la place laissée par la barre latérale. Tirer le bord de la barre change la largeur des deux volets dans la même proportion.
- Sous 800 px, la barre s'ouvre par-dessus les volets et ne leur prend pas de place.
- Quand la place ne permet pas deux fois 240 px, les deux volets prennent chacun la moitié, et la proportion gardée ne change pas. Cela n'arrive qu'avec la barre latérale ouverte et large près de 800 px : 800 − 360 − 18 ≈ 422 px pour les volets, marges et séparation comprises. Sans la barre, la fenêtre la plus étroite (680 px) en laisse 662.

**Accès.**
- La séparation est un `separator` vertical. Elle porte `aria-valuenow` (la proportion du volet gauche), `aria-valuemin` et `aria-valuemax`.
- La nouvelle proportion s'annonce dans la région d'état : « Volets à 30 / 70 ».

## Décisions prises par Ledge

Retenues par pilot-lead le 2026-12-26 à 10:59Z, comme Ledge les recommandait ; la maquette les montre. La décision 1 ajuste le point 3 de la demande de coord (« le dossier choisi dans l'arbre suit le volet ») : le volet ne change de dossier qu'avec `Entrée` ou `Ctrl F8`. pilot-lead l'a signalé à coord.

1. **`Échap` revient au dossier de départ ; `Entrée` et `Ctrl F8` ouvrent le dossier choisi.** Le volet ne change de dossier qu'à l'ouverture : parcourir l'arbre ne remplit pas l'historique, et `Échap` annule comme partout dans Hold. Écarté : le dossier du volet qui suit chaque flèche, comme dans Total Commander, ce qui lirait chaque dossier traversé et remplirait l'historique.
2. **L'arbre prend la place de la liste, dans le volet.** C'est la demande. L'arbre séparé reste une idée pour plus tard, et la barre latérale ne reçoit pas d'arbre.
3. **Une jonction se déplie à la demande, un niveau à la fois.** Elle ne se déplie jamais toute seule, et jamais en suivant une boucle. Écarté : ne jamais déplier un lien, ce qui forcerait à ouvrir la liste pour voir ce qu'il contient.
4. **`F7` garde la fenêtre « Nouveau dossier ».** On ne tape pas le nom dans l'arbre : la fenêtre, ses refus et `a\b\c` sont ceux de la liste. Écarté : un champ dans une ligne de l'arbre, un second chemin de création avec ses propres refus.
5. **La forme des lignes de l'arbre** (Ledge, 2026-12-26, à confirmer ; pilot-lead a fixé les traits fins, l'indentation et la hauteur inchangées, et des traits visibles sous le curseur). Les traits prennent `--at-line3`, qui se lit d'un coup d'œil sur quatre ou cinq niveaux. `--at-line2`, essayé, reste visible mais plus pâle, surtout en sombre : c'est l'autre choix si les traits paraissent trop présents. Les triangles et la jonction ne changent pas : la jonction se reconnaît à son icône et à sa cible, et ses sous-dossiers ont les mêmes traits que les autres. Écarté : des traits en pointillé sous une jonction, un signe de plus pour une chose déjà marquée.

Les décisions 6 à 11 portent sur la largeur des volets. Ce sont les recommandations de Ledge du 2026-12-26 ; pilot-lead les tranche, et la maquette les montre.

6. **La poignée est la séparation de 6 px, avec le geste de la barre latérale.** Zone de 8 px, pointeur ↔, trait corail au survol et pendant qu'on tire, double-clic pour 50 / 50 : Hold n'a ainsi qu'une seule façon de tirer un bord. Écarté : une poignée dessinée au milieu de la séparation, qui est un signe de plus sur un bord qu'on trouve déjà.
7. **Au moins 240 px par volet.** À 240 px, la liste montre Nom seul. Dans l'arbre, un nom au quatrième niveau garde environ 110 px, et c'est l'arbre qu'on réduit le plus souvent. Écarté : laisser réduire un volet jusqu'à zéro. Pour n'avoir qu'un volet, il y a `Ctrl F11`.
8. **`Ctrl Maj ←` et `Ctrl Maj →`, par 5 points, avec un arrêt à 50 / 50.** Ces deux touches sont libres dans `docs/shortcuts.md` et dans les tables de `keymap`. La flèche dit le sens où va la séparation. Grâce à l'arrêt, « Volets à parts égales » n'a pas besoin d'une touche à elle ; l'action existe quand même, sans touche par défaut. Je n'ai pas vérifié quel est l'équivalent dans Total Commander. Écarté : une touche par défaut pour 50 / 50, parce qu'aucune touche libre ne se lit comme « milieu ».
9. **La proportion est gardée en pourcentage, et n'est jamais réécrite par les limites.** Elle suit la taille de la fenêtre et se retrouve au lancement. Écarté : une largeur en pixels, qui serait fausse dès qu'on agrandit la fenêtre.
10. **`Ctrl U` emporte la proportion avec les volets.** Ce qu'on a réduit, c'est un volet et ce qu'il montre : l'arbre réduit à gauche reste réduit quand il passe à droite. Écarté : une proportion attachée au côté de la fenêtre, qui donnerait à l'arbre la place large après l'échange.
11. **Quand la place manque, chaque volet prend la moitié, sans réécrire la proportion.** À un volet, il n'y a pas de séparation, et la proportion est gardée pour le retour à deux volets. La barre latérale prend sa place d'abord, et la proportion porte sur le reste. Écarté : fermer un volet faute de place, ce qui surprendrait.

## Laissé à l'équipe

La forme de l'état dans l'instantané, la lecture par niveau, le découpage exact en PR et les tests. Les règles d'`AGENTS.md` valent : l'état est dans le processus Rust, et le fil de la fenêtre ne fait ni disque ni réseau.

## Fini quand

- Tout ce que la maquette montre marche dans la fenêtre, en sombre et en clair, à un et deux volets.
- Un lecteur réseau qui ne répond pas ne fige ni l'arbre ni le volet, et `Échap` abandonne sa lecture tout de suite.
- Une jonction qui boucle ne se déplie pas sans fin.
- `F7`, `F5`, `F6`, `F8` et `F2` agissent sur le dossier sous le curseur par les chemins habituels, `Ctrl Z` compris.
- `Action::TreeView` est codée (`is_coded`), et `docs/shortcuts.md` et Raccourcis clavier la montrent.
