# Lot 8 de Hold

Date : 2026-12-25 · État : **en cours d'écriture**. Le propriétaire a délégué les décisions de ce lot à Ledge (coord) : « Développe tout en toute autonomie, que ledge prenne les décisions à ma place et fournis ces décisions dans le livrable ». Les maquettes lui sont montrées au fur et à mesure, sans bloquer le travail : s'il réagit, sa remarque passe avant le code de l'écran concerné.

**Maquettes :** [`docs/mockups/lot-8/index.html`](../mockups/lot-8/index.html), qui s'ouvre dans un navigateur, avec les captures claires dans [`docs/mockups/lot-8/captures/`](../mockups/lot-8/captures/).

**Sources :**
- feuille de route, section « Lot 8, plus tard » ;
- les renvois des lots 3, 4 et 5 ;
- les lignes de coord : 1f2e37f7 (la demande), 206efa0e (le périmètre), 563ab52f (les retraits et la règle), 903d86cb (les maquettes montrées).

## Périmètre

**Dans le lot :**
- le renommage multiple (Ctrl M) ;
- comparer et synchroniser les volets ;
- le glisser-déposer, dans Hold et avec l'Explorateur ;
- la vidéo et le son dans l'aperçu ;
- la conversion ;
- l'utilisation du disque ;
- les onglets détachés et les sessions ;
- créer un lien (Ctrl Maj F5) ;
- la reprise d'une copie coupée ;
- coller une image ou un texte comme fichier ;
- modifier une archive ;
- les doublons.

**Hors du lot :**
- la transparence ;
- le gestionnaire par défaut de Windows ;
- les boîtes Ouvrir et Enregistrer ;
- les sources distantes, qui forment un lot à part ;
- l'import `wcx_ftp.ini`.

**Règle pour tout le lot :** Hold n'écrit rien dans le registre Windows ni dans le shell. Cela exclut l'enregistrement d'extensions, les menus contextuels et les associations de fichiers.

## Première fournée de maquettes (2026-12-25)

Elle compte quatre écrans, dont le comportement est décrit sur la page des maquettes :
- **Renommage multiple :** Ctrl M ouvre une fenêtre, avec les masques de Total Commander, l'aperçu des nouveaux noms et les refus ligne à ligne. Un seul refus suffit pour que rien ne soit renommé. Ctrl Z défait tout le renommage.
- **Comparer :** Maj F2 marque ce qui manque en face ou y est plus ancien, avec une ligne d'explication sous les volets.
- **Synchroniser :** Ctrl Maj S montre une ligne par différence, avec le sens de la copie, qu'un clic change. La synchronisation ne supprime jamais rien.
- **Utilisation du disque :** Ctrl Maj U ouvre, dans l'autre volet, une carte des tailles et une liste triée.

## Deuxième fournée de maquettes (2026-12-25)

- **Glisser-déposer :** entre les volets, vers l'Explorateur et depuis lui. La règle est celle de l'Explorateur : sur le même lecteur, on déplace ; vers un autre, on copie. Ctrl force la copie, Maj le déplacement, Alt crée des raccourcis. Le dossier visé prend un bord corail, et l'image glissée dit ce que fera le lâcher. Avec le bouton droit, un menu demande quoi faire.
- **Créer un lien :** Ctrl Maj F5 crée, dans le dossier de l'autre volet, un raccourci vers chaque élément. Lien symbolique, jonction et lien physique sont dans la même fenêtre ; ceux que Windows refuse sont grisés, avec la raison.
- **Coller une image ou un texte :** Ctrl V, quand le presse-papiers n'a pas de fichiers, écrit un PNG ou un `.txt`. Son nom est proposé et prêt à être changé.
- **Reprendre une copie coupée :** au démarrage qui suit un arrêt brutal, la fenêtre des copies montre les copies coupées, avec « Reprendre » et « Abandonner ».

rustyfiles a déjà ce qu'il faut pour tout cela, sans rien écrire dans le registre ni dans le shell :
- `dnd.rs` : le glisser vers l'extérieur par `SHDoDragDrop`, et la règle copier ou déplacer ;
- `shortcut.rs` : les raccourcis `.lnk` ;
- `clipboard.rs` : l'image et le texte du presse-papiers ;
- `fastcopy.rs` : le journal, avec `interrupted`, `resume` et `discard`.

Le comportement détaillé, les textes, les erreurs Windows, la table des coûts et ce qui se vérifie sous Linux ou sous Windows viennent dans la suite de cette spec.

## Décisions prises par Ledge à la place du propriétaire

Pour chacune : le choix, la raison, les options écartées et comment revenir dessus. Cette section est tenue à jour PR par PR.

| # | Décision | Qui | Raison | Écarté | Revenir dessus |
|---|---|---|---|---|---|
| 1 | Le lot 8 comprend tout, sauf la transparence | Propriétaire (206efa0e) | Sa demande | Le classement A/B/C de coord | Le propriétaire retire une fonction |
| 2 | Le gestionnaire par défaut de Windows est retiré, et non reporté | Propriétaire (25/12, 10:43Z) | « trop risqué de modifier le registre windows surtout si utilisé sur pc du boulot » | Une option à activer | Le propriétaire le redemande |
| 3 | Les boîtes Ouvrir et Enregistrer sont retirées | Coord (563ab52f) | Les remplacer demande d'enregistrer Hold dans le shell ou le registre | Les garder comme option à activer | Le propriétaire les redemande |
| 4 | Hold n'écrit rien dans le registre ni dans le shell | Coord (563ab52f) | Le même risque, sur un PC de travail | — | Le propriétaire lève la règle |
| 5 | Ordre : l'usage quotidien d'abord, puis l'aperçu, les sessions, les doublons, la modification d'archive et les onglets détachés | Coord (1f2e37f7, revu par 563ab52f) | Ce qui sert tous les jours avant le reste | L'intégration à Windows en dernier, qui est retirée | Coord change l'ordre |
| 6 | L'import `wcx_ftp.ini` est retiré | Coord (25/12) | La même raison que l'import Total Commander | — | Le propriétaire le redemande |
| 7 | La transparence est retirée | Propriétaire (206efa0e) | « si le besoin se confirme », et rien ne l'a confirmé | — | Le propriétaire la redemande |
| 8 | Le renommage multiple est une fenêtre, et non un mode de la liste | Ledge (design-ux, maquette) | Voir tous les nouveaux noms et les refus avant de valider | Renommer dans la liste, ligne à ligne | Remarque du propriétaire sur la maquette |
| 9 | Les masques sont ceux de Total Commander : `[N]`, `[N1-3]`, `[E]`, `[C]`, `[P]`, et la date en `[A]`, `[M]`, `[J]` | Ledge (maquette) | Les touches et les usages suivent TC. La date prend les initiales françaises (année, mois, jour). `[Y]` et `[D]` de TC sont acceptés en silence (pilot-lead, 2026-12-25 11:06Z, comme recommandé) | Les lettres anglaises seules | Remarque du propriétaire |
| 10 | Un seul nom refusé empêche tout le renommage | Ledge (maquette) | Ne jamais faire un renommage à moitié | Renommer ce qui passe et signaler le reste | Remarque du propriétaire |
| 11 | F2 et Maj F6 renomment toujours l'entrée du curseur, même avec des marques | Ledge | Garder la règle du lot 3 ; le renommage de plusieurs fichiers a sa propre touche | F2 ouvre le renommage multiple quand il y a des marques | Remarque du propriétaire |
| 12 | ~~Comparer (Maj F2) ne fait que marquer ; synchroniser (Ctrl Maj S) est une fenêtre à part~~ **Remplacée par 18** (2026-12-25) ; « Marquer dans les volets » reste dans B | Ledge (maquette) | Comme Total Commander, et les marques servent ensuite à F5 | Une seule fenêtre pour les deux | Remarque du propriétaire |
| 13 | ~~La synchronisation copie et ne supprime jamais~~ **Remplacée par 18 et 19** (2026-12-25) | Ledge (maquette) | Une suppression par erreur ne se rattrape pas sur une sauvegarde | Une case « Supprimer ce qui manque en face » | Le propriétaire la demande : ce serait une case décochée, avec confirmation |
| 14 | Un fichier de même date mais de taille différente n'est jamais copié tout seul : sa ligne demande un sens (« ? ») | Ledge (maquette) | Aucun des deux n'est sûrement le bon | Copier le plus gros | Remarque du propriétaire |
| 15 | L'utilisation du disque s'ouvre dans l'autre volet, comme l'aperçu rapide : une carte des tailles, puis la liste triée | Ledge (maquette) | Elle reste à côté du dossier qu'on mesure, sans fenêtre de plus | Une fenêtre à part ; la liste seule | Remarque du propriétaire |
| 16 | Ctrl Maj U ouvre l'utilisation du disque (touche nouvelle, libre) | Ledge | Total Commander n'a pas de touche pour cela ; « U » comme utilisation. Confirmé par pilot-lead (2026-12-25 11:06Z, comme recommandé). Elle entre dans `docs/shortcuts.md` avec la PR qui la code, car le test `shortcuts_md_counts_its_actions` compte les lignes de ce fichier contre les actions du code | Pas de touche | Elle se change dans Raccourcis clavier |
| 17 | Conversion : périmètre à proposer | Ledge propose, coord tranche | — | — | À venir dans cette spec |
| 18 | Comparer, variante B : une seule fenêtre « Comparer les dossiers », sur le modèle de « Synchroniser les dossiers » de Total Commander. Les deux côtés se font face, le signe (→ ← ≠ = ×) est au milieu, avec des filtres et « Synchroniser… ». Maj F2 et Ctrl Maj S ouvrent la même fenêtre. « Marquer dans les volets » garde le geste de A | **Validée par la propriétaire le 2026-12-25** (11:22Z, coord feeb295e : « Je valide la maquette B pour comparer et synchroniser ») | Demande du propriétaire (2026-12-25 11:12Z, coord 9c968c06) : « Prends l'exemple de total commander ». Une seule fenêtre montre tout et agit d'un coup | A (décisions 12 et 13) : marquer dans les volets, et une fenêtre de synchronisation à part | La propriétaire redemande A |
| 19 | En B, la synchronisation peut supprimer. La case « Asymétrique : à droite, supprimer ce qui manque à gauche » est décochée au départ. Une suppression a un signe rouge, elle est comptée à part dans le bilan, et la confirmation la liste nom par nom. Elle va à la Corbeille et Ctrl Z la défait. En asymétrique, la gauche ne change pas | Propriétaire (11:16Z, « La suppression doit être prise aussi ») ; forme décidée par coord (note sur 3a208df8). **Confirmée** avec B le 2026-12-25 | La demande du propriétaire, avec les garde-fous de « Ne rien perdre » | Pas de suppression du tout (décision 13, qui reste vraie pour A) | Le propriétaire la retire : la case disparaît |
| 20 | La comparaison de deux fichiers côte à côte, ligne à ligne, est reportée. B garde « Par contenu », qui compare les octets et marque la ligne ≠ « contenu différent » | Ledge. **Confirmée** avec B le 2026-12-25 | C'est une visionneuse de différences à part entière, absente de la liste du lot 8 | La faire dans ce lot | Le propriétaire la demande : un lot ou une PR à part |
| 21 | Le glisser-déposer suit la règle de l'Explorateur : même lecteur, déplacer ; autre lecteur, copier. Ctrl copie, Maj déplace, Alt crée des raccourcis | Ledge (maquette). Confirmée par pilot-lead (2026-12-25 11:24Z, comme recommandé) | Le geste est le même que dans l'Explorateur, d'où viennent et où vont les fichiers ; c'est aussi la règle de `dnd.rs` | Toujours copier, comme Total Commander par défaut | Remarque du propriétaire ; un réglage comme celui de rustyfiles (`set_plain_drag`) |
| 22 | Un lâcher part tout de suite dans la file des copies, sans la fenêtre de F5 ; les conflits posent la question habituelle et Ctrl Z annule | Ledge (maquette) | Un geste à la souris ne doit pas demander une fenêtre de plus ; rien n'est perdu (« Ne rien perdre » du lot 3) | Ouvrir la fenêtre Copier au lâcher | Remarque du propriétaire |
| 23 | Le bouton droit ouvre au lâcher le menu « Copier ici / Déplacer ici / Créer des raccourcis ici / Annuler », le choix du bouton gauche en gras | Ledge (maquette) | Comme l'Explorateur et Total Commander | Pas de menu | Remarque du propriétaire |
| 24 | Ctrl Maj F5 fait un raccourci `.lnk` par défaut, dans le dossier de l'autre volet, nommé « nom - Raccourci.lnk » comme Windows. Lien symbolique, jonction et lien physique sont proposés dans la même fenêtre, grisés avec leur raison quand Windows les refuse | Ledge (maquette). Confirmée par pilot-lead (2026-12-25 11:24Z, comme recommandé) | Total Commander fait un raccourci avec cette touche, et c'est la seule sorte de lien qui marche partout sans droits | Une fenêtre de liens symboliques seule ; une touche par sorte | Remarque du propriétaire |
| 25 | Coller sans fichiers dans le presse-papiers : le texte d'abord, puis l'image. Un texte devient un `.txt` en UTF-8, une image un PNG, nommés « Texte collé » ou « Image collée » avec la date et l'heure ; le nom est prêt à être changé, et Ctrl Z envoie le fichier à la corbeille | Ledge (maquette) | Word et Excel mettent les deux, et des cellules collées dans un dossier sont voulues en texte (ordre de `clipboard.rs`) ; le PNG se lit partout sans perte | L'image d'abord ; demander le format | Remarque du propriétaire |
| 26 | Une copie coupée ne reprend jamais toute seule : au démarrage, la fenêtre des copies la montre avec « Reprendre » et « Abandonner ». Reprendre garde les choix faits, sans reposer les questions. Abandonner garde ce qui est copié et retire les fichiers temporaires de la copie coupée. Un disque absent grise « Reprendre » et dit lequel brancher | Ledge (maquette) | Entre-temps, le propriétaire a pu changer les fichiers ou débrancher un disque | Reprendre seule au démarrage | Remarque du propriétaire |
| 27 | Le glisser-déposer passe par OLE (`SHDoDragDrop` pour sortir, une cible de dépôt sur la fenêtre pour entrer). Ces appels n'écrivent rien dans le registre ni dans le shell | Ledge | La règle du lot (décision 4) ; `RegisterDragDrop` enregistre la fenêtre en mémoire, pas dans le registre | — | — |
