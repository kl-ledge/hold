# Hold, lot 2 : le travail à deux volets

Date : 2026-12-21 · État : rédigée par l'agent sur la consigne du propriétaire « tout comme recommandé » ; les choix marqués **(R)** sont les recommandations retenues sans question, à revoir à la recette · Spec générale : [`2026-12-21-hold-design.md`](2026-12-21-hold-design.md) · Lot 1 : [`2026-12-21-hold-lot-1-design.md`](2026-12-21-hold-lot-1-design.md) · Plan : [`../plans/2026-12-21-hold-lot-2.md`](../plans/2026-12-21-hold-lot-2.md)

## Intention

Le lot 2 fait de Hold un gestionnaire à la Total Commander : deux volets côte à côte, le marquage au clavier, la ligne de commande et la barre des touches de fonction, les favoris en sous-menus, l'historique des dossiers et le saut rapide. Ce lot ne copie, ne déplace et ne supprime toujours rien : il prépare ce que le lot 3 fera sur la sélection et vers l'autre volet.

## Objectifs

- Passer d'un volet à deux en une touche, et travailler dans l'un ou l'autre au clavier sans souris.
- Marquer des fichiers comme dans Total Commander, et voir dans le résumé combien et quel poids.
- Retrouver ses dossiers par les favoris (Ctrl D), l'historique (Alt ↓) et le saut rapide.
- Lancer un programme dans le dossier ouvert depuis la ligne de commande.
- Garder les cibles du lot 1 : une touche jusqu'au curseur dessiné en moins de 16 ms, la fenêtre jamais figée.

## Non-objectifs (lots suivants)

- Copier, déplacer, supprimer, renommer, créer (F5 à F8, `md` de la ligne de commande compris) : lot 3. La barre des touches montre F5 à F8, sans effet au lot 2 (voir « La barre des touches »).
- L'aperçu (Ctrl Q), F3 et F4 : lot 4.
- La fenêtre Paramètres, l'édition des favoris et des raccourcis à l'écran : lot 6. Au lot 2, les groupes de favoris s'écrivent dans `settings.json`.
- L'aide (F1) et sa liste de touches.

## Anti-objectifs

- Un bouton ou un article de menu dessiné qui ne fait rien. Exception voulue : la barre des touches de fonction (voir plus bas).
- Une touche écrite dans l'interface ailleurs que dans la barre des touches de fonction.
- Le calcul de la taille d'un dossier, une sonde réseau ou le lancement d'un programme sur le fil de la fenêtre.
- Un marquage perdu par un morceau de listage qui arrive ou un retri : les marques suivent les entrées, pas les numéros de ligne.

## Comportement

### Deux volets

- Au démarrage, Hold rouvre le nombre de volets de la dernière session (un au premier lancement).
- **Ctrl F11** et le bouton **« Deux volets »** de la barre de titre montrent ou cachent le second volet. Le second volet revient sur ses onglets de la dernière fois ; s'il n'en a jamais eu, il s'ouvre sur le dossier du volet gauche. Cacher le second volet garde ses onglets, rend le clavier au volet gauche, et arrête leurs listages.
- Le bouton « Deux volets » **(R)** se place dans la barre de titre, à droite, avant Réduire : la spec générale y voyait le candidat, et la barre d'outils du prototype a été retirée au lot 1. Bouton icône de 32 × 28 px, rayon 8 px, icône « deux volets » de 16 px du prototype, info-bulle « Deux volets », `aria-pressed`. Éteint : encre secondaire, sans fond ; allumé : fond `--at-raise`, encre pleine.
- Les deux volets se partagent l'établi à parts égales, séparés par l'espace de 6 px de la maquette ; pas de poignée **(R)**.
- **Tab** passe à l'autre volet ; avec un seul volet, Tab ne fait rien **(R)** (le prototype affichait un message bref ; Hold n'a pas de messages brefs).
- Le volet actif porte le liseré corail (`0 0 0 1px var(--at-coral)`), l'autre le contour neutre. Le curseur du volet inactif est une ligne `--at-card` sans contour.
- Un clic dans un volet le rend actif.
- **Ctrl ←** et **Ctrl →** ouvrent le dossier sous le curseur dans le volet gauche, dans le volet droit, comme Total Commander **(R)** ; sur un fichier ou `..`, le dossier ouvert du volet actif. Ctrl → passe en deux volets s'il le faut. Le volet actif ne change pas. Le dossier s'ouvre dans l'onglet actif de ce volet (dans un nouvel onglet s'il est verrouillé).
- **Ctrl U** échange les volets (leurs onglets) ; le volet actif garde son côté de l'écran, donc le clavier suit les onglets qui changent de côté **(R : comme Total Commander)**. Avec un seul volet, Ctrl U passe en deux volets puis échange **(R : comme le prototype)**.
- **Alt F1** et **Alt F2** ouvrent les lecteurs du volet gauche et du volet droit (fait au lot 1 pour un volet). Alt F2 avec un seul volet ouvre ceux du volet gauche.
- À deux volets, l'espace libre de la ligne du chemin se réduit à « 612,0 Go libres » ; la jauge et « sur 1,8 To » restent dans la fenêtre des lecteurs.
- Chaque volet est nommé « Volet gauche » et « Volet droit » pour les lecteurs d'écran.
- La session garde les deux volets, leurs onglets, le volet actif et l'affichage d'un ou deux volets.

### Marquer

| Touche | Ce qu'elle fait |
|---|---|
| Espace | Marque ou démarque l'entrée sous le curseur ; le curseur ne bouge pas (choix du propriétaire, 2026-12-21 ; Total Commander descend). Sur un dossier, lance aussi le calcul de sa taille. |
| Inser | Marque ou démarque, puis descend (sans calcul de taille). |
| Maj ↑, Maj ↓ | Marque l'entrée sous le curseur et monte ou descend. Si l'entrée de départ était marquée, ces touches démarquent jusqu'à ce qu'on relâche Maj (comme Total Commander). |
| Ctrl A, Ctrl Num+ | Tout marquer (sauf `..`). |
| Ctrl Maj A, Ctrl Num- | Tout démarquer. |
| Num+ | Marquer par masque (fenêtre « Marquer »). |
| Num- | Démarquer par masque (fenêtre « Démarquer »). |
| Num* | Inverser les marques des fichiers et des dossiers (décision du propriétaire, 2026-12-31 ; avant, les dossiers ne bougeaient pas). |
| Alt Num+ | Marquer tous les fichiers de même extension que celui sous le curseur. |
| Num/ | Rendre la sélection d'avant le dernier changement collectif (Ctrl A, masque, inversion, démarquage). |
| Alt Maj Entrée | Calculer la taille de tous les dossiers de la liste. |
| Ctrl clic | Marque ou démarque la ligne cliquée. |
| Maj clic | Marque de la ligne du curseur à la ligne cliquée. |

- `..` ne se marque jamais.
- Une entrée marquée s'écrit en corail, en graisse 600, Ext. et Modifié compris ; sous le curseur, la ligne garde le fond et le contour du curseur. `aria-selected` suit la marque ; la liste est `aria-multiselectable`.
- Les marques restent sur leurs entrées quand le listage avance, quand le tri change et après Ctrl R (par nom). Elles s'effacent quand l'onglet change de dossier.
- Les touches du pavé numérique ne servent qu'avec Verr Num ; les touches de caractère `*` et `+` du clavier principal tapent dans la ligne de commande **(R : comme Total Commander)**.
- **Fenêtre de masque** **(R)** : la fenêtre modale de 460 px du prototype, titrée « Marquer » ou « Démarquer », avec le texte « Fichiers dont le nom correspond à : » et un champ Geist Mono rempli de `*.*`, tout sélectionné ; boutons « Annuler » et « Marquer » (« Démarquer »). Plusieurs masques se séparent par `;` (`*.rs;*.toml`) ; `?` vaut un caractère, `*` plusieurs ; sans casse. Un masque sans point vise le nom entier (`*abc*`). Les dossiers ne sont visés que si le masque finit par `\` (`src\`), comme Total Commander. Entrée valide, Échap annule.

### Taille des dossiers

- Espace sur un dossier, ou Alt Maj Entrée pour tous, calcule la taille du dossier hors du fil de la fenêtre, sous-dossiers compris (fichiers cachés compris, liens non suivis). Un lien ou une jonction de la liste ne se calcule pas : Espace le marque seulement, Alt Maj Entrée le passe. Un dossier OneDrive dont les fichiers ne sont pas sur le disque se calcule comme un autre.
- Pendant le calcul, la colonne Taille montre « … » ; à la fin, la taille au format du lot 1 (`1,2 Mo`) à la place de `<DOSSIER>`. Un dossier qu'on ne peut pas lire en entier montre la taille trouvée, suivie de « + » **(R)**.
- Le tri par taille tient compte des tailles calculées ; un dossier sans taille reste à 0. La liste triée par taille se retrie une fois les calculs de l'onglet finis, pas à chaque taille qui arrive.
- Les tailles restent en mémoire jusqu'à ce que l'onglet change de dossier ou Ctrl R **(R : la spec générale dit « gardée entre deux lancements » ; cela attend la surveillance des dossiers du lot 3, sans laquelle une taille gardée mentirait)**.
- Changer de dossier abandonne les calculs en cours de cet onglet.

### Le résumé

- Sans marque, celui du lot 1 : `6 dossiers · 8 fichiers, 316,8 Ko`.
- Avec des marques **(R)** : `3 marqués sur 14, 1,2 Mo · 6 dossiers · 8 fichiers, 316,8 Ko` (« 1 marqué sur 14 »). Le poids marqué compte les tailles de dossiers calculées. Le nombre total ne compte pas `..`.

### La ligne de commande

> **Modifié le 2026-12-24** par [`2026-12-24-hold-clavier-recherche-volets-design.md`](2026-12-24-hold-clavier-recherche-volets-design.md) : les lettres tapées filtrent le volet, `Ctrl /` va à la ligne de commande, `Ctrl W` sur le seul onglet d'un volet ferme ce volet. Vaut partout dans cette spec.

- Sous les volets, de leur largeur seulement : une ligne de 32 px, marges 0 6 px 6 px, rayon 10 px, fond `--at-well`, Geist Mono 12 px. L'invite est le dossier du volet actif suivi de `>` (`D:\Projets\berth>`), en encre secondaire. Contour `--at-line`, corail à 60 % quand la ligne contient du texte. Nommée « Ligne de commande ». Sans texte d'aide **(R)**.
- **Les lettres tapées dans un volet** (sans Ctrl ni Alt, hors des touches de la table) vont dans la ligne de commande, qui prend le clavier, comme Total Commander. Un réglage `letters` de `settings.json` les envoie au saut rapide à la place (`"commandLine"` par défaut, `"quickJump"`).
- Entrée exécute la ligne ; une ligne vide ouvre l'entrée sous le curseur, comme Entrée dans la liste.
- `cd <chemin>` va au dossier (mêmes chemins que Ctrl L : absolu, relatif au dossier ouvert, UNC, variables, `..`) ; `cd` seul ne fait rien ; `cd \` va à la racine. `X:` seul va à la racine du lecteur X. Un chemin vers un dossier tapé seul y va aussi.
- Tout autre texte est lancé comme la boîte Exécuter de Windows, dans le dossier du volet actif, sans demander l'élévation : comme la boîte Exécuter, un programme qui exige les droits administrateur les demande lui-même. Le premier mot est le programme, le reste ses arguments ; un document s'ouvre avec son programme ; une adresse (`https://…`, `mailto:…` : deux caractères au moins avant le `:`) est passée telle quelle à Windows.
- Un échec se dit dans la ligne d'alerte du volet : « Dossier introuvable : … » ; « Impossible de lancer « … » : » suivi du message de Windows.
- Après Entrée, la ligne se vide et le clavier revient à la liste.
- Échap vide la ligne et rend le clavier à la liste.
- ↑, ↓, PgPréc, PgSuiv, les touches de fonction et les raccourcis avec Ctrl ou Alt rendent le clavier à la liste et y agissent, sauf ceux de la ligne de commande :

| Touche (dans la ligne de commande) | Ce qu'elle fait |
|---|---|
| Ctrl Entrée | Insère le nom sous le curseur (entre guillemets s'il a une espace), suivi d'une espace. Marche aussi depuis la liste : la ligne prend le clavier. |
| Ctrl Maj Entrée | Insère le chemin complet sous le curseur. |
| Ctrl P | Insère le chemin du volet actif. |
| Ctrl E, Ctrl ↓ | Ouvre l'historique des commandes (les 50 dernières, gardées dans `settings.json`), une liste sous la ligne, au style du menu des favoris, titrée « COMMANDES » ; ↑ ↓ puis Entrée remet la commande dans la ligne ; Échap ferme. |
| Tab | Complète le nom du fichier ou dossier en cours de frappe, dans le dossier ouvert ; Tab encore passe au suivant. |
| Échap | Vide la ligne. |

- `md` n'est pas compris au lot 2 : il arrive au lot 3 avec F7 et l'annulation ; au lot 2 il est lancé comme un autre mot et Windows le refuse.

### La barre des touches de fonction

- En bas de la fenêtre, toute sa largeur, sous la ligne de commande : sept boutons à parts égales, hauteur 30 px, écart 4 px, marge 6 px, fond `--at-side`, trait `--at-line` au-dessus. Chaque bouton : fond `--at-card`, rayon 8 px, la touche en corail 11 px graisse 600, puis le libellé.
- **Libellés** : « Voir », « Modifier », « Copier », « Déplacer », « Nouveau dossier », « Supprimer », « Quitter » ; touches : celles en vigueur dans la table (F3, F4, F5, F6, F7, F8, Alt F4 par défaut), lues dans `keymap`. Une action sans touche montre son libellé seul.
- **Exception à « rien de dessiné qui ne fait rien »** **(R)** : la barre montre les sept touches dès le lot 2, comme la maquette, parce qu'elle est aussi l'aide-mémoire des touches. F3 à F8 sont grisées (encre secondaire à 50 %, `aria-disabled`) jusqu'à leur lot ; Quitter marche.
- Un clic sur un bouton actif fait l'action de sa touche.
- La barre se masque par le réglage `functionBar` de `settings.json` (`true` par défaut) ; l'option à l'écran arrive avec Paramètres (lot 6).

### Les favoris

- **Bouton étoile** dans la ligne du chemin, juste après Précédent, Suivant et Parent : 26 × 26 px, rayon 6 px, étoile de 14 px, info-bulle « Favoris », `aria-haspopup="menu"`. L'étoile est pleine quand le dossier ouvert est un favori. Menu ouvert : fond `--at-raise`, encre pleine.
- **Ctrl D** ouvre le menu sur le volet actif.
- **Le menu** (300 px, fond `--at-card`, rayon 10 px, ombre de la maquette) : titre « FAVORIS » ; puis « Ajouter le dossier courant » (icône +, le nom du dossier en Geist Mono 11 px à droite, info-bulle « Ajouter D:\… aux favoris »), ou « Retirer des favoris » (icône −, info-bulle « Retirer D:\… des favoris ») si le dossier ouvert est déjà un favori ; un trait ; les favoris et les groupes.
- « Modifier les favoris… » n'est pas dans le menu au lot 2 **(R)** : il arrive avec Paramètres (lot 6).
- **Une ligne** (30 px) : l'icône dossier pleine (favori) ou dossier ouvert ocre `#d9a35a` (groupe), le nom dont la première lettre libre est soulignée, une coche si c'est le dossier du volet (« Dossier du volet »), la lettre du lecteur à droite en Geist Mono 11 px, un chevron › si la ligne a un sous-menu. Info-bulle : le chemin du favori, ou « Projets : 3 favoris » pour un groupe.
- **Sous-menus** de 220 px, ouverts à droite de leur ligne, sur plusieurs niveaux.
- **Clavier** : ↑ ↓ bougent ; → ouvre le sous-menu ; ← ou Échap remonte d'un niveau, Échap au premier niveau ferme ; Entrée choisit ; une lettre soulignée choisit sa ligne (`a` ajoute, `r` retire) ; Ctrl D ferme.
- **Souris** : un clic sur un favori l'ouvre ; sur un groupe, ouvre ou ferme son sous-menu ; une ligne à la fois dossier et groupe ouvre le dossier au clic et son sous-menu avec → ou au survol (décision du 2026-12-21).
- Choisir un favori l'ouvre dans le volet du menu (un nouvel onglet si l'onglet est verrouillé). Un favori qui n'existe plus donne l'alerte « Ce dossier n'existe plus : … ».
- « Ajouter le dossier courant » ajoute le dossier à la fin du premier niveau, nommé par son dernier segment (la lettre pour une racine : `D:`).
- **Stockage** : `favorites` dans `settings.json`, une liste d'articles `{ "name", "path"?, "items"? }` : un favori a un chemin, un groupe a des articles, une ligne peut avoir les deux. Le format est décrit dans `docs/shortcuts.md` à côté de `keymap`, pour écrire ses groupes à la main en attendant le lot 6.

### L'historique des dossiers

- **Alt ↓** ouvre sous la ligne du chemin la liste des dossiers visités par l'onglet, le plus récent en haut, au style du menu des favoris, titrée « HISTORIQUE » **(R : le prototype n'en avait qu'un message bref)**. Les 20 derniers dossiers distincts, le dossier ouvert coché. ↑ ↓ puis Entrée, ou un clic, y va (et place l'historique de l'onglet comme Alt ← le ferait) ; Échap ferme.

### Le saut rapide

- **Ctrl Alt lettre** (ou une lettre seule avec `letters: "quickJump"`) ouvre le saut rapide : un badge en bas à gauche du volet, au-dessus de la liste (« Saut rapide » en encre secondaire, puis le texte tapé en Geist Mono et un trait de curseur), fond `--at-raise`, contour corail à 60 %.
- Le curseur va au premier nom qui commence par le texte tapé (sans casse, sans accents distingués **(R)**) ; ↓ et ↑ vont au suivant et au précédent qui commencent pareil.
- Retour arrière efface une lettre ; Échap ferme ; Entrée ferme et ouvre l'entrée ; toute autre touche ferme le badge et agit normalement. Changer de dossier le ferme.
- AltGr (décision de la revue du lot 2) : Windows envoie AltGr comme Ctrl et Alt, et Chromium peut annoncer AltGr pour un vrai Ctrl Alt gauche sur une disposition qui a AltGr. Quand AltGr est annoncé :
  - si la touche tape un caractère autre que la simple lettre de sa touche (`\` et `@` sur AZERTY, `€`), c'est du texte tapé, qui va dans la ligne de commande ; aucun raccourci (AltGr 8 n'est pas Ctrl \) ;
  - si elle tape sa simple lettre (A à Z : AltGr n'a pas de caractère sur cette touche, ou c'était un vrai Ctrl Alt), c'est Ctrl Alt lettre : le saut rapide (jamais Ctrl A).

### Le filtre rapide

Demande du propriétaire du 2026-12-21 : un raccourci pour que la liste ne montre que ce qui répond au texte tapé, comme le filtre rapide de Total Commander, à côté du saut rapide qui ne fait que déplacer le curseur.

- **Deux modes d'un même badge** : « Saut rapide » (le curseur va au premier nom qui commence par le texte, rien n'est caché) et « Filtre » (la liste ne montre que les entrées dont le nom **contient** le texte, sans casse ni accents distingués, comme le saut rapide ; dossiers et fichiers filtrés pareil ; `..` reste toujours).
- **Ctrl S** (action `quickFilter`, changeable dans `keymap`) ouvre le badge en mode Filtre, avec le texte du filtre en place s'il y en a un. Dans le badge, **Ctrl S** passe d'un mode à l'autre en gardant le texte : vers Saut rapide, le filtre s'enlève et le curseur va au premier nom qui commence par le texte ; vers Filtre, la liste se filtre.
- Le badge garde son style ; son libellé dit le mode : « Saut rapide » ou « Filtre », puis le texte tapé.
- **En mode Filtre** : le curseur va à la première entrée qui répond (pas sur `..` s'il y en a une) ; ↓ et ↑ bougent dans la liste filtrée ; Retour arrière efface une lettre et la liste suit à chaque touche ; un texte vide ne filtre rien. Entrée ouvre l'entrée sous le curseur et enlève le filtre ; Échap enlève le filtre et ferme le badge ; changer de dossier l'enlève.
- Une autre touche, ou un clic, ferme le badge **et garde le filtre** : on peut marquer (Ctrl A), trier ou passer à l'autre volet sur la liste filtrée. Ctrl S rouvre le badge sur le texte du filtre, Échap l'enlève alors. Ctrl R garde le filtre ; chaque onglet a le sien.
- **Le résumé** compte ce que la liste montre, suivi de ` · filtre « txt »` : `2 dossiers · 3 fichiers, 12,4 Ko · filtre « rap »`. Une liste filtrée sans réponse ne dit pas « Ce dossier est vide. » ; le résumé dit `0 dossier · 0 fichier, 0 o · filtre « xyz »`.
- **Les marques** des entrées cachées par le filtre restent ; Ctrl A, les masques (Num+, Num-), Num* et Alt Num+ n'agissent que sur les entrées montrées, et le nombre de marqués du résumé ne compte que celles-ci.
- **Où il vit** : le filtre est un état de l'onglet en Rust, une vue du listage comme le tri (ADR 0005) : les lignes, leur nombre et le résumé arrivent déjà filtrés. Le filtrage se fait hors du verrou de l'état, sur le fil de tri de l'onglet ; quand le texte s'allonge, il ne reprend que les entrées déjà montrées, sans retrier. Cible : moins de 50 ms par touche dans un dossier de 100 000 entrées.

## Raccourcis du lot

Ceux de [`docs/shortcuts.md`](../shortcuts.md), avec ces changements faits dans le même commit que leur code :

- « Ouvrir le dossier sous le curseur dans le volet gauche » `Ctrl ←` et « … dans le volet droit » `Ctrl →` remplacent « … dans l'autre volet » `Ctrl →` (Total Commander).
- Nouvelles actions du lot pour `keymap` : `otherPane`, `twoPanes`, `swapPanes`, `openLeft`, `openRight`, `mark`, `markNoSize`, `markUp`, `markDown`, `markAll`, `unmarkAll`, `markMask`, `unmarkMask`, `invertMarks`, `markSameExt`, `restoreMarks`, `folderSizes`, `favorites`, `history`, `quickJump`, `quickFilter` (filtre rapide, demande du 2026-12-21), et celles de la ligne de commande (`insertName`, `insertPath`, `insertPanePath`, `commandHistory`).

## Architecture

- **hold-core** : `Core` garde toujours deux volets dès que le second a existé, et un drapeau `split`. Les marques sont un ensemble d'indices d'entrées du listage (pas de lignes), reportées par nom quand un listage du même dossier remplace les entrées, la sélection d'avant pour Num/. Les tailles de dossiers sont une table nom → état (en cours, taille, partielle), pour qu'un calcul demandé pendant Ctrl R tombe sur son dossier dans le nouveau listage. La complétion par Tab est dans hold-core (`command::complete`), sur les noms du listage de l'onglet : elle ne lit pas le disque. Le masque est un module pur (`mask.rs`) testé sous Linux. Les favoris et l'historique des commandes sont dans `Settings` (version 2, migration de la version 1 : rien à convertir, champs ajoutés). Le résumé et les textes nouveaux vont dans `messages.rs`.
- **hold-engine** : un service de taille des dossiers (fils de travail, abandon par onglet et génération, comme le listage) ; le parcours vient de `hold-win`.
- **hold-win** : parcours d'un dossier pour sa taille (`FindFirstFileExW`, sans suivre les liens), lancement d'une commande (`ShellExecuteExW` avec le dossier de travail, sans `runas`).
- **Instantané** : `split`, volet actif, pour chaque volet ses onglets et sa vue ; par onglet le nombre de marques et le résumé ; les favoris (arbre, dossier favori ou non) ; la ligne de commande (invite) ; la barre des touches (touches en vigueur). Les lignes gagnent `marked` et une taille de dossier.
- **Vue** : la ligne de commande est un champ de la vue ; ce qu'on y tape reste dans la vue jusqu'à Entrée (`run_command(text)`), Tab (`complete(text)`) ou un historique.

## Mesures

Celles du lot 1, plus :

| Mesure | Cible |
|---|---|
| Ctrl A dans un dossier de 100 000 fichiers, jusqu'au résumé dessiné | < 100 ms |
| Espace maintenue sur 1 000 lignes | aucune image de plus de 50 ms |
| Alt Maj Entrée sur un dossier de 100 sous-dossiers | la fenêtre répond pendant le calcul |

## Décisions prises sans question (« tout comme recommandé »)

Le propriétaire a demandé le 2026-12-21 d'avancer avec les recommandations. Ces choix, marqués **(R)** plus haut, comblent les écarts entre la maquette, le prototype et la spec générale :

1. « Deux volets » dans la barre de titre, pas de barre d'outils.
2. La barre des touches finit par « Alt F4 Quitter » (spec et `Main.dc.html`), pas « F1 Aide » (prototype).
3. Format du résumé avec marques : `3 marqués sur 14, 1,2 Mo · ` devant le résumé du lot 1.
4. Pavé numérique comme `docs/shortcuts.md` (Num*, Alt Num+, Ctrl Num-), pas les caractères du prototype.
5. Saut rapide par Ctrl Alt lettre (`docs/shortcuts.md`), pas Alt lettre (prototype) : Alt lettre reste aux menus et à Alt 1…9.
6. Ctrl ← et Ctrl → comme Total Commander (volet gauche, volet droit).
7. Ctrl U avec un volet passe en deux volets, comme le prototype.
8. Historique des commandes et complétion par Tab, que le prototype n'avait pas.
9. Historique des dossiers en liste (Alt ↓), fenêtre de masque, état « … » des tailles : dessinés ici, absents de la maquette.
10. Pas de « Modifier les favoris… » avant le lot 6.
11. Espace libre réduite à deux volets, au format du lot 1 (une décimale).
12. `md` au lot 3 ; tailles des dossiers en mémoire seulement jusqu'au lot 3.
13. Pas de message bref : Tab avec un volet ne fait rien, les échecs vont dans la ligne d'alerte.
