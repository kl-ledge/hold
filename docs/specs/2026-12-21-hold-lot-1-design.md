# Hold, lot 1 : une fenêtre qui liste

Date : 2026-12-21 · État : décisions prises et maquette validée le 2026-12-21 (`docs/mockups/lot-1/`) · Spec générale : [`2026-12-21-hold-design.md`](2026-12-21-hold-design.md) · Plan : [`../plans/2026-12-21-hold-lot-1.md`](../plans/2026-12-21-hold-lot-1.md)

## Intention

Le lot 1 crée l'application. À la fin, on installe `hold.exe`, on parcourt tout son disque au clavier dans un volet à onglets, au look de Berth, et un dossier de 100 000 fichiers s'ouvre sans figer la fenêtre. Ce lot ne copie, ne déplace et ne supprime rien.

C'est aussi le lot qui pose ce que les sept suivants réutilisent : l'état en Rust, le protocole de listage entre Rust et la vue, la table des raccourcis, les réglages versionnés, la façon de construire depuis WSL.

## Objectifs

- Ouvrir un dossier de 100 000 fichiers : premières lignes en moins de 0,5 s, la fenêtre répond pendant tout le listage.
- Démarrage à froid jusqu'à la première liste en moins de 600 ms ; moins de 150 Mo au repos.
- Toutes les touches de navigation du lot (liste plus bas) font ce qu'elles font dans Total Commander.
- Un utilisateur de Berth reconnaît Hold au premier regard : jetons « Établi », Geist, thème clair et sombre.
- Une version installable (NSIS, par utilisateur), essayée sur la machine du propriétaire, avec ses notes de recette.

## Non-objectifs (lots suivants)

- Le second volet, « Deux volets », Tab, Ctrl U, Ctrl → : lot 2.
- Le marquage, la ligne de commande, la barre des touches de fonction, les favoris (bouton étoile), le saut rapide : lot 2.
- Toute opération sur les fichiers, le presse-papiers, le menu contextuel : lot 3.
- L'aperçu, F3, F4, les archives : lot 4. La recherche : lot 5.
- La fenêtre Paramètres et la modification des raccourcis : lot 6.
- Le lien avec Berth, l'instance unique, `--select`, la signature et les mises à jour : lot 7.

## Anti-objectifs

- Un bouton ou un champ dessiné qui ne fait rien encore. Ce qui arrive dans un lot suivant n'est pas affiché (champ de recherche, « Deux volets », engrenage, ligne de commande, barre des touches).
- Un dossier lent (réseau, disque qui se réveille, lecteur vide) qui fige la fenêtre ou bloque les autres onglets.
- Une liste qui saute sous le curseur pendant qu'un gros dossier arrive : le curseur reste sur la même entrée.
- Des textes en anglais ou en turc (rustyfiles formate par défaut en turc) dans ce que voit l'utilisateur.

## Comportement

### La fenêtre

La disposition de `Main.dc.html`, réduite à ce que fait le lot 1 et dessinée dans [`docs/mockups/lot-1/`](../mockups/lot-1/), de haut en bas :

1. **Barre de titre** (40 px, dessinée par Hold) : icône dossier corail, « Fichiers », chemin de l'onglet actif en texte secondaire ; à droite Réduire, Agrandir, Fermer. Un glisser déplace la fenêtre, un double clic l'agrandit. *(Le chemin ne figure plus dans la barre de titre : retiré par décision du propriétaire du 2026-12-24 (qitem-20261224140221-245b869ac1a4d7ba) ; il reste dans la ligne du chemin du volet et dans l'en-tête des résultats de recherche.)*
2. **Pas de barre latérale.** Les lecteurs sont une fenêtre du volet (voir « Les lecteurs » ci-dessous) ; l'établi prend toute la largeur.
3. **Le volet** : barre d'onglets, ligne du chemin, en-têtes de colonnes, liste, résumé. La **ligne du chemin** (38 px) porte, de gauche à droite : Précédent, Suivant et Parent (boutons de 26 px, grisés quand ils ne mènent nulle part), le chemin aux segments cliquables (le lecteur en premier, dans une puce avec un chevron qui ouvre les lecteurs), l'espace libre, et le sélecteur de vue (icônes Liste et Grille, info-bulles Détails et Icônes). Chaque volet a ainsi sa navigation et sa vue : la vue en deux volets du lot 2 n'a besoin de rien de plus.

Il n'y a pas de barre d'outils.

Le volet seul porte un contour neutre (`--line`) ; le liseré corail ne marque le volet actif qu'à deux volets (lot 2).

### La liste

- Colonnes **Nom**, **Ext.**, **Taille**, **Modifié** (`minmax(0,1fr) 64px 84px 128px`), lignes de 28 px.
- Dossiers d'abord ; `..` en tête de tout dossier qui n'est pas la racine d'un lecteur, avec `<HAUT>` dans Taille ; les dossiers ont `<DOSSIER>`.
- **Nom et Ext.** : pour un fichier, l'extension est ce qui suit le dernier point ; `README.md` donne « README » et « md ». Un nom qui commence par un point et n'en a pas d'autre (`.gitignore`) garde son nom entier et n'a pas d'extension. Les dossiers n'ont jamais d'extension.
- **Taille** : `260 o`, `24,0 Ko`, `148,3 Ko`, `1,2 Mo`, `1,8 To` ; base 1024, une décimale à partir de Ko, virgule décimale, espace insécable avant l'unité.
- **Modifié** : `20/12/2026 15:33`, heure locale.
- **Tri** : clic sur un en-tête, ou Ctrl F3 (nom), Ctrl F4 (extension), Ctrl F5 (date), Ctrl F6 (taille), Ctrl F7 (sans tri, l'ordre du disque). Un second clic ou Ctrl Maj F3 inverse. La date et la taille commencent par le plus récent et le plus gros, comme Total Commander. Le tri des noms est naturel (`fichier2` avant `fichier10`), sans casse. La flèche ↑ ou ↓ suit le nom de la colonne triée. Les dossiers restent en tête dans les deux sens.
- **Curseur** : la ligne teintée de corail avec son contour (`Main.dc.html`). Flèches, Début, Fin, PgPréc, PgSuiv ; un clic le place ; un double clic ouvre.
- **Résumé** sous la liste : `6 dossiers · 8 fichiers, 316,8 Ko`. Le décompte des marqués s'y ajoutera au lot 2.
- **Fichiers cachés** : Ctrl H les montre ou les cache, pour tous les onglets ; le réglage est gardé. Cachés par défaut. Un fichier caché affiché est écrit en texte secondaire. Les fichiers système cachés suivent le même réglage.
- **Actualisation** : seulement à la demande (Ctrl R, F2) ; Hold ne surveille pas encore le dossier ouvert (lot 3).
- **Vues** : Détails (par défaut) et Icônes (Ctrl F2, Ctrl F1, ou le sélecteur Détails | Icônes de la ligne du chemin), par onglet. La vue Icônes montre une grille de vignettes de 96 px : l'icône du shell, ou la miniature pour les images et les vidéos que Windows sait dessiner.
- **Icônes** : chaque ligne a l'icône que lui donne Windows, 16 px en Détails. Tant qu'elle n'est pas arrivée, la ligne montre l'icône dossier ou fichier de la maquette ; l'arrivée ne décale rien.

### Ouvrir et naviguer

| Touche | Ce qu'elle fait |
|---|---|
| Entrée, double clic | Dossier : y entrer. Fichier : l'ouvrir avec son programme par défaut, comme un double clic dans l'Explorateur, sans droits administrateur. `..` : remonter. |
| Retour arrière, Ctrl PgPréc | Remonter au parent, le curseur sur le dossier qu'on quitte. |
| Alt ←, Alt → | Précédent et suivant dans l'historique de l'onglet. |
| Ctrl \ | Racine du lecteur. |
| Alt F1, Alt F2 | La fenêtre des lecteurs du volet gauche, du volet droit ; avec un seul volet, les deux l'ouvrent sur ce volet. |
| Ctrl L, Alt D | La ligne du chemin du volet devient un champ avec le chemin, tout sélectionné. Entrée y va ; Échap annule. |
| Ctrl R, F2 | Actualiser, le curseur reste sur la même entrée si elle existe encore. |
| ↑, ↓ | L'entrée au-dessus, en dessous : une ligne en Détails, une ligne de vignettes en Icônes. En Icônes, ↓ sans vignette en dessous va à la dernière si elle est sur une ligne plus bas. |
| ←, → | En Icônes, la vignette à gauche, à droite. Rien en Détails. |

- La **ligne du chemin**, au-dessus de la liste, montre le chemin `D:\Projets\berth\*.*` en Geist Mono, son premier segment, le lecteur `D:` (la racine du partage `\\nas\partage` pour un chemin UNC), dans une puce avec un chevron ⌄, et l'espace libre à droite (`612,0 Go libres sur 1,8 To`). La puce ouvre la fenêtre des lecteurs ; chaque autre segment se clique et mène à ce dossier ; le dernier est en gras. Un clic sur l'espace vide à droite des segments ouvre le champ Ctrl L. C'est le seul endroit où le chemin s'affiche dans le volet.
- Le sélecteur de vue est fait de deux boutons icônes de 26 × 22 px, Liste et Grille, nommés « Vue détails » et « Vue icônes » pour les lecteurs d'écran, avec les info-bulles « Détails » et « Icônes ».
- **Aucune touche n'est écrite dans l'interface** : ni dans les info-bulles (« Précédent », « Nouvel onglet »), ni dans les menus. Les touches ne se lisent que dans la barre des touches de fonction (lot 2), qui montre celles en vigueur, et dans Paramètres › Raccourcis (lot 6).
- Le champ Ctrl L porte un bouton « Annuler » à droite, sans phrase d'aide.
- **Les lecteurs** (`V2Lecteurs.dc.html`, `V2SplitLecteurs.dc.html`) : une fenêtre de 320 px accrochée sous la puce du lecteur, titrée « LECTEURS ». Chaque ligne montre la lettre qui choisit le lecteur, son icône (disque, clé USB, réseau), son nom avec sa lettre, une jauge et « 612,0 Go libres sur 1,8 To » ; le lecteur du volet porte une coche, et le clavier commence sur lui. Une lettre choisit un lecteur ; ↑, ↓ puis Entrée aussi ; Échap ou un clic ailleurs ferme la fenêtre. Le lecteur choisi s'ouvre à sa racine dans ce volet (un onglet verrouillé l'ouvre dans un nouvel onglet).
  - Les lecteurs sont nommés comme dans l'Explorateur : le nom de volume, puis la lettre entre parenthèses (« Système (C:) », « Données (D:) »). Sans nom de volume : « Disque local (D:) » pour un disque fixe, un disque virtuel en mémoire ou un lecteur de type inconnu, « Lecteur USB (E:) » pour un lecteur amovible, « Lecteur DVD (E:) » pour un lecteur optique ; un lecteur réseau prend le nom de son partage (« partage (\\\\nas) (Z:) »).
  - La lettre reste toujours visible : un nom trop long est coupé par des points de suspension avant la lettre (« work (\\\\bxlvd…) (W:) »). Une ligne n'a pas d'info-bulle : elle passerait par-dessus la ligne suivante (décision du 2026-12-21).
- Le champ Ctrl L se ferme sans rien changer quand le focus va ailleurs dans la fenêtre (comme Échap) ; il reste ouvert quand on quitte la fenêtre (Alt Tab).
- Un champ Ctrl L accepte un chemin absolu, un chemin UNC, une lettre de lecteur (`d:`) et les variables d'environnement (`%APPDATA%`). Un chemin vers un fichier ouvre son dossier avec le curseur dessus.
- Les chemins longs (plus de 260 caractères) se listent et s'ouvrent.

### Pendant le listage

- Les premières lignes s'affichent dès le premier morceau reçu ; les suivantes s'ajoutent, triées, au plus dix fois par seconde.
- Pendant le listage, le résumé dit `Lecture… 41 200 éléments` et la liste reste utilisable : on bouge, on ouvre, on change d'onglet.
- Entrer dans un autre dossier abandonne le listage en cours.
- Le curseur suit son entrée quand le tri la déplace ; avant la première ligne, il est sur `..` (ou la première entrée).

### Quand ça ne marche pas

Le prototype montrait ces erreurs en messages brefs en bas de la fenêtre ; le lot 1 les met dans une ligne d'alerte, qui reste lisible. Un dossier qu'on ne peut pas lire ne remplace pas la liste : l'onglet reste sur le dossier d'où l'on venait, et une ligne d'alerte s'affiche au-dessus de la liste, jusqu'à la prochaine action. Textes :

| Cas | Texte |
|---|---|
| Accès refusé | « Accès refusé : D:\System Volume Information » |
| N'existe pas, ou plus | « Ce dossier n'existe plus : D:\Projets\ancien » |
| Lecteur sans support | « Le lecteur E: est vide. » |
| Lecteur pas prêt | « Le lecteur E: n'est pas prêt. » |
| Réseau | « \\\\NAS\\partage ne répond pas. » |
| Nom invalide (Ctrl L) | « Ce chemin n'est pas valide : … » |
| Autre erreur de Windows | « Impossible d'ouvrir D:\Projets\x : » suivi du message de Windows, ou « erreur <code> » s'il n'y en a pas |
| Ouvrir un fichier échoue | « Impossible d'ouvrir rapport.pdf : » suivi du message de Windows, ou « Impossible d'ouvrir rapport.xyz : aucun programme associé. » quand Windows dit qu'aucun programme n'est associé. Un type que Windows ne connaît pas n'est pas un échec : Windows ouvre sa boîte « Ouvrir avec », comme l'Explorateur. |

- Un partage réseau est sondé avant d'être listé (2 s au plus) ; un serveur qui ne répond pas donne l'alerte réseau sans attendre le délai de Windows.
- Un dossier vide montre « Ce dossier est vide. » au milieu de la liste, sous `..`.
- Un dossier ouvert qui disparaît (clé USB retirée) : la prochaine actualisation remonte au premier parent qui existe, avec l'alerte « n'existe plus ».

### Les onglets

| Touche | Ce qu'elle fait |
|---|---|
| Ctrl T | Nouvel onglet sur le même dossier. |
| Ctrl ↑ | Le dossier sous le curseur dans un nouvel onglet. |
| Ctrl W | Fermer l'onglet (sans effet sur le dernier). |
| Ctrl Maj W | Fermer les autres onglets (sauf les verrouillés). |
| Ctrl Maj T | Rouvrir le dernier fermé (les dix derniers sont gardés). |
| Ctrl Tab, Ctrl Maj Tab | Onglet suivant, précédent. |
| Alt 1 à Alt 9 | Aller à l'onglet n ; Alt 9 va au dernier. |

- Le bouton « + » ouvre un nouvel onglet ; un clic du milieu ferme un onglet.
- Le titre d'un onglet est le nom du dossier (la lettre du lecteur pour une racine : `D:`).
- **Verrouiller** (clic droit sur l'onglet › « Verrouiller l'onglet ») : un cadenas devant le titre ; l'onglet ne se ferme pas par Ctrl W ni Ctrl Maj W ; naviguer dans un onglet verrouillé ouvre la destination dans un nouvel onglet, comme Total Commander. C'est le seul menu du lot 1 : « Verrouiller l'onglet » / « Déverrouiller l'onglet », « Fermer l'onglet ». « Fermer l'onglet » est grisé sur un onglet verrouillé, avec l'info-bulle « Un onglet verrouillé ne se ferme pas », et sur le dernier onglet, sans info-bulle.
- Le style est « A · Pastilles » (`docs/mockups/lot-1/Onglets.dc.html`, choisi le 2026-12-21) : une rangée de 38 px sur le fond du volet, un trait `--line` dessous ; chaque onglet est une pastille de 28 px, l'actif rempli (`--raise`, encre pleine, graisse 500), les autres en encre secondaire, avec un fond discret au survol. Aucun corail sur les onglets. Une croix de 18 px ferme l'onglet actif ou survolé ; jamais sur un onglet verrouillé, qui montre son cadenas devant le titre.
- Chaque onglet a son dossier, son historique, son tri, sa vue et son curseur.
- À la fermeture de Hold, les onglets ouverts, l'onglet actif, leur tri et leur vue sont gardés et rouverts au lancement suivant. Un dossier gardé qui n'existe plus ouvre son premier parent qui existe.

### Lancement

- `hold.exe` ouvre la session gardée, ou le dossier personnel au premier lancement.
- `hold.exe "<dossier>"` ouvre ce dossier dans un nouvel onglet à droite des onglets gardés ; si un onglet gardé montre déjà ce dossier même, c'est lui qui devient l'onglet actif. Le cas d'une instance déjà ouverte attend le lot 7.

### Apparence

- Jetons `--at-*` copiés de Berth (`apps/berth/src/styles/tokens.css`), thèmes clair et sombre ; Hold suit le thème de Windows et change en direct. Le choix du thème arrive avec Paramètres (lot 6).
- Geist et Geist Mono embarquées (Berth n'embarque pas Geist Mono : Hold l'ajoute).
- **Fenêtre opaque** : la barre de titre prend `--at-side`, l'établi, les volets et la liste leur fond ; ni Mica ni transparence. Le fond de la WebView est le `--at-pane` du thème, sans éclair blanc au lancement.
- Barre de titre en thème sombre ou clair selon le thème (`DWMWA_USE_IMMERSIVE_DARK_MODE`), coins arrondis de Windows 11.

## Raccourcis du lot

Ils sont repris de [`docs/shortcuts.md`](../shortcuts.md) sans changement : Navigation (Entrée, Retour arrière, Ctrl PgPréc, Alt ←, Alt →, Ctrl \, Ctrl L, Alt D, Début, Fin, PgPréc, PgSuiv, ↑, ↓, ←, →), Onglets (Ctrl T, Ctrl ↑, Ctrl W, Ctrl Maj W, Ctrl Maj T, Ctrl Tab, Ctrl Maj Tab, Alt 1…9, Verrouiller sans touche), Affichage (Ctrl F1, Ctrl F2, Ctrl F3 à Ctrl F7, Ctrl Maj F3, Ctrl H, Ctrl R, F2), et Alt F4 pour quitter.

Les touches d'un lot suivant ne font rien et ne sont pas prises : F5 ne lance pas l'actualisation de la WebView, Ctrl F ne lance pas sa recherche, Ctrl P n'imprime pas, Ctrl + et Ctrl − ne zooment pas. Les raccourcis propres à WebView2 sont tous coupés.

## Architecture

Ce que pose le lot 1, dans la structure de la spec générale :

```
crates/hold-core     modèle (entrées, tri, historique, format), état (onglets, volet), intentions, instantané, réglages, table des raccourcis. Ni Windows ni Tauri : se teste sous Linux.
crates/hold-engine   le service de listage : fils de travail, générations, abandon, morceaux, tri hors verrou ; lecteurs, icônes (files d'attente).
crates/hold-win      Win32 : listage FindFirstFileExW, lecteurs, sonde réseau, icônes et miniatures du shell, ouverture d'un fichier, cadre de la fenêtre (thème, coins). Tout l'unsafe.
apps/hold/src-tauri  fenêtre, commandes minces, événement d'instantané, protocole hold-icon.
apps/hold/src        vues React.
```

### L'état et le protocole de listage

La règle de Berth tient : un seul processus Rust possède l'état, la vue dessine un instantané typé et renvoie des intentions. Mais 100 000 lignes ne passent pas dans un instantané : la liste triée reste en Rust et la vue demande les lignes qu'elle montre. C'est l'[ADR 0005](../adr/0005-listing-protocol.md).

- **Instantané** (événement `hold://snapshot`, quelques Ko) : onglets, onglet actif, et pour le volet : chemin, lecteur, ligne d'espace libre, tri, vue, cachés, nombre de lignes, position du curseur, génération du listage, état (lecture en cours et nombre reçu, prêt, alerte), résumé ; lecteurs ; capacités de navigation (précédent, suivant, parent).
- **Lignes** (commande `rows(tab, generation, start, count)`) : une page de lignes déjà formatées en français (nom, ext., taille, date, genre, clé d'icône, drapeaux caché et lien). Une génération périmée est refusée et la vue redemande.
- **Intentions** (commandes) : `act(action)` pour une action de la table des raccourcis, `cursor_to(row)`, `open_row(row)`, `navigate(path)`, `sort_by(column)`, `tab_*`, `drive_open(root)`.
- La vue traduit une touche en action avec la table que lui donne Rust (`keymap`), pour que le lot 6 la rende modifiable sans toucher aux vues.

### Réglages

`%APPDATA%\Hold\settings.json` (`Hold-dev` pour une version de développement), version 1, écrit de façon atomique ; un fichier abîmé est mis de côté en `settings.json.bad-<secondes>` ; un fichier d'une version plus récente n'est pas réécrit. Code repris de `berth-core/src/settings/store.rs` et `migrate.rs`. Contenu en version 1 : fichiers cachés affichés, session (onglets avec leur dossier, tri, vue, verrou ; onglet actif), position et taille de la fenêtre.

Les réglages s'écrivent sur un fil à part, jamais sur celui de la fenêtre. À la fermeture, la fenêtre note sa position, se cache, puis un fil écrit les réglages et quitte Hold. Seule exception : `settings.json` est lu au démarrage, avant que la fenêtre existe.

### Ce qui vient de rustyfiles

Copié dans les crates de Hold avec la mention MIT (ADR 0002), et réduit à ce que fait le lot :

| Hold | Depuis rustyfiles (`00303a5`) | Réduction |
|---|---|---|
| `hold-core/src/entry.rs` | `rf-core/src/entry.rs` | `Entry`, `EntryKind`, `attrs`, `Filter` sans motifs ni requête |
| `hold-core/src/sort.rs` | `rf-core/src/sort.rs` | `SortSpec`, `natural_cmp`, `NameKeys`, `sort_indices` ; clés Nom, Ext., Taille, Modifié, sans tri ; sans la collation turque ni la casse |
| `hold-core/src/history.rs` | `rf-core/src/history.rs` | `History`, `came_from` ; `Location` réduit aux chemins |
| `hold-win/src/listing.rs` | `rf-win/src/listing.rs`, `wide.rs` | messages en français ; noms localisés (`desktop.ini`) et racines de synchronisation retirés |
| `hold-win/src/netprobe.rs` | `rf-win/src/netprobe.rs` | la sonde TCP 445/139 et son cache, sans `sysstatus` |
| `hold-win/src/drives.rs` | `rf-win/src/drives.rs` | `Drive`, `visible_drives`, attente réseau de 400 ms ; sans bus externe ni pénalité de recherche |
| `hold-win/src/thumbs.rs`, `thumb_disk.rs` | `rf-win/src/thumbs.rs`, `thumb_limit.rs`, `thumb_disk.rs`, `rf-core/src/thumbcache.rs` | le seul chemin du shell (`IShellItemImageFactory`) ; ni PSD, SVG, PDF, EXIF ni fichiers de design |

Le format des tailles et des dates est écrit pour Hold (`hold-core/src/format.rs`) : celui de rustyfiles se règle par des variables globales et part du turc.

## Mesures

| Mesure | Cible | Comment |
|---|---|---|
| Ouvrir un dossier de 100 000 fichiers | premières lignes < 0,5 s ; tout le dossier trié < 2 s | `hold-bench` crée le dossier ; Hold journalise les temps (`HOLD_TRACE=1`) |
| La fenêtre pendant ce listage | aucune image de plus de 50 ms | flèches maintenues pendant le listage ; trace de performance WebView2 |
| Une touche jusqu'au curseur dessiné | < 16 ms au 95e centile | journal des intentions |
| Démarrage à froid jusqu'à la première liste | < 600 ms | journal |
| Mémoire au repos, une fenêtre, un onglet | < 150 Mo (processus et WebView2) | Gestionnaire des tâches |

Si la première cible n'est pas tenue, le lot ne se termine pas sans une décision sur l'ADR 0001 (Tauri ou GPUI), comme le prévoit le plan par lots.

## Décisions du propriétaire

Prises le 2026-12-21 sur les questions de cette spec.

1. **Fenêtre opaque** : ni Mica ni transparence. Décision revue le 2026-12-21 : Mica, d'abord retenu, est retiré ; la transparence est renvoyée au lot 8.
2. **Pas d'actualisation automatique au lot 1** : Ctrl R et F2 seulement. La surveillance du dossier ouvert (`rf-win/src/watch.rs`) arrive au lot 3, avec les opérations.
3. **Miniatures en vue Icônes dès le lot 1**, avec leur cache disque.
4. **Identifiant de l'application** : `dev.hold.app` (`dev.hold.app.dev` pour une version de développement, comme Berth).
