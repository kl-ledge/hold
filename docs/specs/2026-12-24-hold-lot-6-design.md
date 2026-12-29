# Hold, lot 6 : les paramètres

> **2026-12-25 : l'import de Total Commander (`wincmd.ini`) est retiré du lot à la demande du propriétaire.** C'est un retrait, pas un report : la partie « Import de Total Commander » et ses renvois restent reste pour mémoire et ne se construit pas.

> **2026-12-29 :** la disposition de la fenêtre (rubriques par familles, réglages en blocs, commande à droite) est remplacée par celle de la spec [Réglages et connexions](2026-12-29-hold-reglages-connexions-design.md) ; les règles restent.

Date : 2026-12-24 · État : **validée par le propriétaire le 2026-12-24** (maquettes, et décisions en fin de document : les recommandations, sauf la 6) ; les choix marqués **(R)** se revoient à la recette · Spec générale : [`2026-12-21-hold-design.md`](2026-12-21-hold-design.md) (§ Paramètres) · Feuille de route : [`2026-12-21-hold-roadmap.md`](../plans/2026-12-21-hold-roadmap.md) (« Lot 6 ») · Étude technique : [`2026-12-24-hold-lot-6-etude.md`](../plans/2026-12-24-hold-lot-6-etude.md) (dev-back) · Maquettes : [`docs/mockups/lot-6/`](../mockups/lot-6/)

## Intention

Régler Hold sans ouvrir `settings.json` à la main. Les lots 1 à 5 ont repoussé ici une douzaine de réglages : le thème, les touches, les favoris en groupes, la barre des touches de fonction, la limite de vitesse des copies, les lecteurs indexés. Ils arrivent dans une fenêtre Paramètres, avec ses rubriques à gauche. Et quelqu'un qui vient de Total Commander retrouve ses touches, ses favoris, ses onglets, ses colonnes et ses couleurs en un import, sans rien recopier.

## Objectifs

- Chaque réglage que les lots 1 à 5 ont renvoyé au lot 6 se change dans la fenêtre, et prend effet tout de suite, sans redémarrer Hold.
- Changer une touche : un clic, la combinaison, et c'est fait ; un conflit se voit et se règle sur place.
- Un import de `wincmd.ini` qui dit avant ce qu'il va reprendre, après ce qu'il a repris et ce qu'il a laissé, et qui s'annule en un clic.
- Un `settings.json` qui reste lisible et modifiable à la main, comme aujourd'hui.

## Non-objectifs

- Paramètres › Connexions : le lot des sources distantes. La fenêtre du lot 6 la reçoit telle que dessinée (`sources-distantes/Reglages.dc.html`), entre Favoris et Raccourcis clavier (voir « La fenêtre »).
- L'import des connexions FTP de Total Commander (`wcx_ftp.ini`) : le même lot.
- Des commandes utilisateur, des boutons, une barre de boutons, des plugins : Hold n'en a pas ; leurs touches dans `wincmd.ini` sont ignorées et listées comme telles.
- Une autre langue que le français.
- Des colonnes nouvelles qui demandent de lire autre chose que ce que le listage lit déjà (version d'un `.exe`, dimensions d'une image, colonnes de plugins) **(R)**.
- Changer la palette du thème : les couleurs de fond, de texte et de curseur de Total Commander ne sont pas reprises ; seul l'accent se choisit.
- Synchroniser les réglages entre deux PC. L'export des raccourcis, et la copie de `settings.json`, suffisent.

## Anti-objectifs

- Un import qui écrit dans les fichiers de Total Commander, ou qui change quelque chose avant « Importer ».
- Un réglage qui demande de redémarrer Hold.
- Une touche changée qui casse une touche ailleurs sans le dire.
- Un `settings.json` modifié à la main qui est écrasé par la fenêtre sans que l'utilisateur le sache.
- Une rubrique remplie de réglages que personne n'a demandés : chaque ligne de la fenêtre répond à un renvoi d'un lot précédent, à la spec générale ou à l'import de Total Commander (voir « D'où vient chaque réglage »).

## Approches

**Enregistrer.** Retenu (décision 1) : A. chaque changement est enregistré aussitôt, comme le reste de l'état l'est déjà (le hub écrit `settings.json` en arrière-plan après chaque changement d'état) ; la ligne du bas dit le dernier changement et l'annule. B : des boutons Annuler et Appliquer, comme dans la maquette générale (`canvas/Raccourcis.dc.html`) ; il faut alors garder une copie de travail des réglages pendant que la fenêtre est ouverte, et dire quoi faire des changements quand on la ferme. A suit Windows 11 et Berth, et ne demande pas au cœur de tenir un brouillon. L'étude technique propose B (un brouillon tenu par `Core`, appliqué à chaud) ; les deux se font, la différence est ce que l'utilisateur voit : décision 1. La rubrique Connexions garde ses boutons Tester, Annuler et Créer : ils portent sur la fiche d'une connexion, pas sur la fenêtre.

**La fenêtre.** Retenu (décision 2) : A. une fenêtre Windows à part (une deuxième fenêtre Tauri), une seule à la fois, comme le dit la spec générale ; la fenêtre des fichiers reste utilisable à côté, et un changement s'y voit tout de suite. B : un panneau par-dessus la fenêtre des fichiers ; plus simple, mais il cache ce qu'on règle (le thème, les colonnes, les touches de la barre).

**Les schémas de raccourcis.** Retenu (décisions 4 et 5) : A. un schéma est une table de base (Hold, Explorateur) ; les changements de l'utilisateur se posent dessus et se gardent à part. Changer de schéma demande quoi faire de ses changements. B : un schéma est une copie complète que l'on modifie ; plus simple à écrire, mais revenir au schéma d'origine perd tout. A garde le `keymap` d'aujourd'hui tel quel : c'est déjà une liste de changements sur une table de base.

## La fenêtre

Maquette : `General.dc.html`, et chaque écran de la toile (le composant `Parametres.dc.html`, une scène par écran).

- Elle s'ouvre par le bouton engrenage de la barre de titre de la fenêtre des fichiers (à ajouter : il n'y est pas au 0.5.0), par `Ctrl ,`, et par le menu contextuel du fond de la barre de titre **(R)**. Une deuxième demande ramène la fenêtre déjà ouverte au premier plan.
- Taille 1280 × 800 au premier lancement, au centre de l'écran de la fenêtre des fichiers ; sa place et sa taille se gardent (`settingsWindow` dans `settings.json`). Minimum 960 × 640. Pas de bouton Agrandir.
- Barre de titre : engrenage, « Paramètres », « Fichiers », Réduire, Fermer. Échap ferme la fenêtre, sauf pendant une saisie de touche ou dans un dialogue.
- À gauche, « Chercher un réglage » puis les rubriques : Général, Affichage, Volets et onglets, Favoris, Raccourcis clavier, Copies, Recherche et index, Ligne de commande, Archives, Visionneuse, puis À propos (ajoutée le 2026-12-26, ADR 0006). Connexions viendra entre Favoris et Raccourcis clavier ; sa maquette la place après Volets et onglets, la rubrique Favoris n'existant pas encore quand elle a été dessinée.
- Une rubrique montre un compteur quand il dit quelque chose : « 2 modifiés » sous Raccourcis clavier.
- Clavier : ↑ ↓ dans la liste des rubriques, Tab passe au contenu, `Ctrl Tab` et `Ctrl Maj Tab` changent de rubrique de partout, `Ctrl F` va dans « Chercher un réglage », sauf dans la rubrique Connexions : là, `Ctrl F` va au champ « Filtrer » de la liste des connexions, une touche de contexte qui passe avant (décision 20). Chaque contrôle a son focus visible (contour corail).
- « Chercher un réglage » filtre les rubriques et les lignes par leur libellé et leur sous-texte ; une rubrique sans ligne trouvée se grise ; Entrée ouvre la première trouvée et met le focus sur la ligne.
- En-tête de rubrique : titre, une phrase qui dit ce qu'elle règle, et ses boutons à droite (Importer…, Exporter… dans Raccourcis clavier).
- Le contenu : des blocs titrés en petites capitales ; chaque ligne a son libellé à gauche (240 px, avec un sous-texte gris quand il aide), son contrôle à droite et, dessous, une phrase grise quand le réglage a une conséquence qui ne se voit pas.
- Contrôles : boutons segmentés pour un choix parmi deux à quatre, interrupteur pour oui ou non, cases à cocher pour une option d'une ligne, liste déroulante au-delà de quatre choix, champ (Geist Mono pour un chemin), et listes avec poignée ⋮⋮ quand l'ordre compte.
- Ligne du bas : « Les changements sont enregistrés aussitôt. », remplacée après un changement par ce changement, avec Annuler, pendant 8 s ou jusqu'au suivant ; à droite, « Rétablir cette rubrique » (« Tout rétablir » dans Raccourcis clavier), qui demande confirmation en disant combien de réglages reviennent à leur valeur par défaut.
- Thème clair et sombre : ceux de la fenêtre des fichiers, et ils changent en même temps (`GeneralClair`, `RaccourcisClair`, `TcClair`).

### Quand `settings.json` change sous la fenêtre

- **Préalable (étude, § 1).** Aujourd'hui Hold réécrit `settings.json` à chaque lancement et y perd les clés inconnues, l'ordre et la mise en forme (seuls `keymap` et `favorites` restent tels qu'écrits). Le lot 6 écrit par-dessus le document lu (clés inconnues, ordre et mise en forme gardés) et ne réécrit pas un fichier inchangé. Sans cela, l'anti-objectif « un `settings.json` modifié à la main écrasé sans le dire » n'est pas tenu.

- Hold relit `settings.json` quand le fichier change sur le disque (modifié à la main pendant que Hold tourne) ; la fenêtre se met à jour, et la ligne du bas le dit : « settings.json a été modifié hors de Hold : réglages relus. »
- Un fichier qui ne se lit plus (JSON cassé) n'est pas écrasé : la ligne du bas le dit en rouge, avec « Ouvrir settings.json », et la fenêtre n'enregistre plus rien tant qu'il n'est pas réparé **(R)**. Aujourd'hui un fichier cassé au lancement est mis de côté (`settings.json.bad-<secondes>`) ; cette règle reste celle du lancement.
- Les notes qui ne vont aujourd'hui qu'au journal se montrent dans la rubrique qu'elles concernent, dans un bandeau ambre en tête : une entrée de `keymap` mal écrite dans Raccourcis clavier (`Notes.dc.html` : « 2 entrées de keymap dans settings.json n'ont pas été comprises ; elles restent dans le fichier. », Ouvrir settings.json, Retirer ces entrées), une entrée de `favorites` dans Favoris, un fichier mis de côté au lancement (`settings.json.bad-…`) dans Général, avec « Ouvrir le dossier ».
- Le détail technique (observateur, écriture atomique, fichier d'une version plus récente laissé intact) est dans l'étude, § 1.

## Les rubriques

Le tableau dit d'où vient chaque réglage : un renvoi d'un lot précédent, la spec générale, ou l'import de Total Commander. Une ligne marquée **nouveau** change un comportement de Hold et pas seulement un réglage ; elle peut sortir du lot à la validation sans toucher le reste.

### Général (`General.dc.html`, `TcAbsent.dc.html`)

| Réglage | Choix | Clé de `settings.json` | D'où |
|---|---|---|---|
| Thème | Comme Berth (si Berth est installé) · Comme Windows · Clair · Sombre | `theme` : `berth`, `system`, `light`, `dark` | spec générale ; lot 1 (le thème suit Windows en attendant) |
| Accent | six teintes, ou celui de Berth | `accent` : `null` (Berth ou corail), ou une couleur | spec générale (« clair, sombre, accent ») |
| Total Commander | la carte d'import (voir « Import de Total Commander ») | `tcImport` | roadmap |
| À l'ouverture | Rouvrir les onglets de la dernière fois · Un onglet sur le dossier personnel | `startup.tabs` | ce que `session` fait déjà, rendu réglable |
| Volets | Un volet · Deux volets · Comme la dernière fois | `startup.panes` | idem (`session.split`) |

- Sans Berth, « Comme Berth » n'apparaît pas et le défaut est « Comme Windows ». Avec Berth et « Comme Berth », les pastilles d'accent sont grisées et « Celui de Berth » le dit.
- « Comme Berth » lit `%APPDATA%\Berth\settings.json` (`theme` : `auto`, `light`, `dark` ; `accent` : `coral`, `amber`, `sage`, `blue`, `lavender`, `windows`, `custom` avec `accentCustom`). Il apparaît dès que ce fichier existe. Quand l'accent de Berth est `windows`, Hold prend lui aussi la couleur d'accent de Windows, et la suit quand elle change : la ligne « Accent » dit « Celui de Berth : la couleur de Windows ». Avec `custom`, Hold prend `accentCustom`. Hold ne montre jamais un accent différent de celui de Berth sous « Comme Berth » ; si la couleur de Windows ne peut pas être lue, Hold prend le corail et la ligne dit « Celui de Berth : la couleur de Windows, illisible ici ; corail en attendant ». (Réponse à dev-back, PR 3, 2026-12-24.)
- **(Retiré le 2026-12-25 avec l'import de Total Commander : la ligne « Total Commander » du tableau et cette carte disparaissent de Général.)** La carte Total Commander a trois états : trouvé (chemin et date de lecture, « Importer… »), déjà importé (date, « Annuler l'import », « Importer à nouveau… »), introuvable (« Choisir wincmd.ini… »).

### Affichage (`Affichage.dc.html`, `Couleur.dc.html`, `CouleurClair.dc.html`, `CouleurAttribut.dc.html`)

| Réglage | Choix | Clé | D'où |
|---|---|---|---|
| Taille de l'interface | 100 % · 125 % · 150 % · 175 % · 200 % | `display.uiScale` | les touches `Ctrl =`, `Ctrl -`, `Ctrl 0` de `docs/shortcuts.md` ; décision du propriétaire du 2026-12-24 à 14:00Z (qitem-20261224135902-0a24eceffbbd6961), qui remplace « Taille du texte » (`display.textSize`) |
| Fichiers cachés et système | interrupteur | `showHidden` (existe) | lot 1 (`Ctrl H`) |
| Colonnes | Nom (fixe), Ext., Taille, Modifié, Attributs ; cochées, dans l'ordre | `display.columns` | import des colonnes de Total Commander ; **nouveau** : Attributs et l'ordre |
| Couleurs des fichiers | règles masque → couleur, la première qui s'applique ; interrupteur | `display.colorRules` | import des couleurs de Total Commander ; **nouveau** |

- Taille de l'interface vient en tête d'Affichage, sous son propre titre « Interface », avant « Liste » (Fichiers cachés et système, Colonnes) et « Couleurs des fichiers » : elle ne concerne plus la seule liste (décision de pilot-lead, 2026-12-24 14:05Z).
- Colonnes : Nom ne se décoche pas. Ext. décochée met l'extension dans le Nom, comme l'Explorateur. Les largeurs se règlent dans le volet, en tirant l'en-tête, et se gardent dans la même clé. Attributs (L C S A) est la seule colonne nouvelle, parce que Total Commander la montre par défaut et que le listage lit déjà les attributs ; Créé est l'autre candidate **(R)**.
- Couleurs : une règle = un ou plusieurs masques (`*.exe *.msi`) ou un attribut, une couleur, un nom. La couleur s'applique au nom, pas au fond de la ligne ; le curseur et les fichiers marqués gardent l'accent. Défaut : aucune règle, interrupteur éteint.
- **Le dialogue d'une règle** (`Couleur.dc.html`, `CouleurClair.dc.html`, `CouleurAttribut.dc.html`) : « Ajouter une règle » l'ouvre vide (« Nouvelle règle de couleur », bouton Ajouter) ; « Modifier… », un double clic ou Entrée sur une règle l'ouvre rempli (« Modifier la règle « Archives » », bouton Enregistrer, et « Supprimer la règle » à gauche du pied).
  - Nom : proposé d'après les masques ou l'attribut tant qu'on ne l'a pas changé (« Lecture seule »), modifiable.
  - Fichiers : Par masque · Par attribut.
  - Masques : séparés par des espaces, `*` et `?` comme dans Total Commander ; un masque sans point (`Makefile`) vise un nom entier ; la casse ne compte pas. Champ vide : Enregistrer reste grisé, sans message.
  - Attribut : Caché · Système · Lecture seule · Compressé · Chiffré.
  - Couleur : huit pastilles (Brique, Ocre, Sauge, Bleu, Lavande, Rose, Sarcelle, Gris) et un champ hexadécimal (`#C9A24A`) ; un code invalide met le champ en rouge et grise Enregistrer.
  - Aperçu dans un volet : quatre fichiers d'exemple, avec ceux que la règle vise dans sa couleur, et les autres règles appliquées, pour voir l'ordre.
  - Quand une règle placée avant prend les mêmes fichiers (un fichier caché et en lecture seule), une phrase ambre le dit sous le champ : « La règle « Fichiers cachés » vient avant : un fichier caché et en lecture seule prend sa couleur. Glisser les règles pour changer l'ordre. »
  - En thème clair, une couleur est assombrie à l'affichage jusqu'à un contraste de 4,5:1 sur le fond du volet ; la valeur enregistrée ne change pas (« Ajustée au thème clair pour rester lisible. »).
  - Une nouvelle règle s'ajoute à la fin de la liste. Échap ou Annuler ferme sans rien changer ; Supprimer la règle ne demande pas de confirmation, la ligne du bas de la fenêtre propose Annuler.

### Volets et onglets (`Volets.dc.html`)

| Réglage | Choix | Clé | D'où |
|---|---|---|---|
| Vue d'un nouvel onglet | Détails · Icônes | `panes.newTabView` | lot 1 (vue par volet) |
| Tri d'un nouvel onglet | Nom, Ext., Date, Taille ; croissant ou décroissant | `panes.newTabSort` | lot 1 |
| Nouvel onglet (`Ctrl T`) | Sur le même dossier · Sur le dossier personnel | `panes.newTabPath` | lot 1 |
| Position | Après l'onglet actif · À la fin | `panes.newTabAt` | lot 1 |
| Barre des touches de fonction | interrupteur | `functionBar` (existe) | lot 2 (« une option à l'écran viendra avec Paramètres ») |
| Une lettre seule | Filtre le volet · Va dans la ligne de commande · Saute au nom | `letters` (existe) : `quickFilter` (défaut), `commandLine`, `quickJump` | lot 2 ; 0.7.0 (le filtre par défaut) ; décision 17 |

- `Ctrl T` « Sur le même dossier » copie l'onglet actif (dossier, tri, vue, curseur), comme aujourd'hui. « Vue » et « Tri d'un nouvel onglet » valent pour tout autre nouvel onglet : `Ctrl T` sur le dossier personnel, `Ctrl ↑`, « Ouvrir dans un nouvel onglet » du menu, l'onglet de départ « Un onglet sur le dossier personnel ».
- « Position » vaut pour tous les onglets que Hold ouvre (`Ctrl T`, `Ctrl ↑`, le menu, `hold.exe dossier`), pas seulement pour `Ctrl T`. (Réponses à dev-back, PR 3, 2026-12-24.)

### Favoris (`Favoris.dc.html`)

Le lot 2 a renvoyé ici « Modifier les favoris… » : aujourd'hui les groupes ne s'écrivent qu'à la main.

- Un arbre : favoris (dossier jaune, nom, chemin en Geist Mono) et groupes (chevron, nom, « 3 favoris »), sur plusieurs niveaux, dans l'ordre du menu de l'étoile.
- Glisser pour ranger ou pour mettre dans un groupe ; `Alt ↑` `Alt ↓` déplacent la ligne au clavier, `Alt →` la met dans le groupe du dessus, `Alt ←` la sort de son groupe. F2 renomme, Suppr retire (un groupe non vide demande confirmation et dit combien de favoris il contient).
- Sous l'arbre : « Ajouter un dossier… » (sélecteur de dossier de Windows), « Nouveau groupe », « Ajouter le dossier du volet » (celui du volet actif de la fenêtre des fichiers).
- Sous la liste, la fiche du favori choisi : Nom, Dossier (champ et Parcourir…). Un chemin qui n'existe plus est écrit en gris italique avec « introuvable » ; il reste dans la liste.
- La lettre soulignée du menu reste choisie par Hold (la première lettre libre du nom ; `a` et `r` réservées au premier niveau), comme au lot 2 : pas de touche à saisir.
- Pas de séparateurs : `favorites.rs` n'en a pas. Ceux de Total Commander sont ignorés à l'import (décision 11).
- Clé : `favorites`, inchangée.

### Raccourcis clavier

Voir la partie suivante.

### Copies (`Copies.dc.html`)

| Réglage | Choix | Clé | D'où |
|---|---|---|---|
| Vitesse | Sans limite · Limitée à _n_ Mo/s | `copies.speedLimit` | lot 3 ; **nouveau** (la limite de vitesse) |
| Vérifier après la copie | interrupteur | `copies.verify` | lot 3 ; **nouveau** (relire chaque fichier copié) |
| F8 et Suppr | Corbeille · Définitivement | `delete.default` | lot 3 |
| Confirmer | Avant de mettre à la corbeille | `delete.confirmRecycle` | lot 3 (« ne plus demander pour la corbeille ») |

### Recherche et index (`Recherche.dc.html`)

| Réglage | Choix | Clé | D'où |
|---|---|---|---|
| Lecteurs indexés | les lecteurs, cochés ; nombre de noms ou « non indexé », « amovible » | `indexDrives` (existe) | lot 5, décision 2 |
| Dossiers exclus | la liste de rustyfiles, plus les dossiers ajoutés ; Ajouter, Retirer, Rétablir la liste | `indexExcluded` | lot 5, décision 3 |
| Dernières recherches | Effacer | `searchHistory`, `advancedNames` (existent) | lot 5 |

- Cocher un lecteur lance sa construction tout de suite (l'état se voit dans Ctrl F, portée « Partout », comme au lot 5) ; décocher le retire de l'index et libère sa mémoire.
- Une exclusion se donne par nom (`node_modules`, partout) ou par chemin (`D:\Projets\archives-2019`, ce dossier) ; le dossier exclu reste trouvable, comme au lot 5.

### Ligne de commande (`Commande.dc.html`)

| Réglage | Choix | Clé | D'où |
|---|---|---|---|
| Ligne de commande | interrupteur (affichée sous les volets) | `commandLine.visible` | spec générale **(R)** |
| Terminal (`Ctrl Alt T`) | Terminal Windows, ou la console ; PowerShell 7, Windows PowerShell, Invite de commandes, une distribution WSL | `commandLine.terminal` | `docs/shortcuts.md` (« Ouvrir un terminal ici ») |
| Historique | 50 dernières commandes ; Effacer | `commandHistory` (existe) | lot 2 |

- Terminal : la première liste propose « Terminal Windows » et « Console Windows », la seconde « PowerShell 7 », « Windows PowerShell », « Invite de commandes », puis une ligne par distribution WSL installée (« Ubuntu (WSL) »). Un programme absent du PC n'est pas proposé. Défaut : Terminal Windows et PowerShell 7 s'ils sont là, sinon la console et Windows PowerShell.
- Un choix qui a disparu depuis (programme désinstallé, distribution supprimée) reste affiché dans sa liste, en italique gris, suivi de « (introuvable) ». `Ctrl Alt T` ouvre alors le défaut qui existe, et la ligne d'alerte de la fenêtre des fichiers le dit, une fois par session : « Terminal Windows est introuvable : PowerShell 7 s'ouvre dans la console Windows. Paramètres › Ligne de commande pour choisir. » (le nom de ce qui manque, puis ce qui s'ouvre). (Réponse à dev-back, PR 3, 2026-12-24.)
  - Le même modèle pour les deux autres cas (validé par le propriétaire le 2026-12-24 à 10:25Z, qitem-human-answer-928efe5c7e60faad4e1e) : seul le shell manque, « PowerShell 7 est introuvable : Windows PowerShell s'ouvre dans Terminal Windows. Paramètres › Ligne de commande pour choisir. » ; les deux manquent, « Terminal Windows et PowerShell 7 sont introuvables : Windows PowerShell s'ouvre dans la console Windows. Paramètres › Ligne de commande pour choisir. »
  - Les noms sont ceux des listes : « Terminal Windows », « Console Windows », « PowerShell 7 », « Windows PowerShell », « Invite de commandes », « Ubuntu (WSL) ». L'hôte ouvert se dit « dans Terminal Windows » ou « dans la console Windows ».

### Archives (`Archives.dc.html`)

| Réglage | Choix | Clé | D'où |
|---|---|---|---|
| Entrée sur une archive | L'ouvre comme un dossier · L'ouvre avec son programme | `archives.enterOpens` | lot 4 |
| Format (Alt F5) | ZIP · 7z · TAR · TAR.ZST | `archives.format` | lot 4 |
| Compression | Rapide · Normale · Forte | `archives.level` | lot 4 |
| Après la compression | Supprimer les fichiers compressés | `archives.deleteAfter` | lot 4 |
| Mots de passe | Le temps de la session · Jamais retenus | `archives.rememberPasswords` | lot 4 (mots de passe des archives) |

Le dialogue d'Alt F5 garde ses propres choix pour une fois ; la rubrique donne ceux qu'il propose d'abord.

### Visionneuse (`Visionneuse.dc.html`)

| Réglage | Choix | Clé | D'où |
|---|---|---|---|
| Texte (F3) | Retour à la ligne, Numéros de ligne | `viewer.wrap`, `viewer.lineNumbers` | lot 4 |
| Encodage par défaut | Détecter (UTF-8 sinon Windows-1252), ou un encodage | `viewer.encoding` | lot 4 |
| Éditeur (F4) | Celui de Windows pour ce type · Un programme (chemin, Parcourir…) | `editor` (existe) | lot 4 |

## Les raccourcis clavier

Maquettes : `Raccourcis`, `RaccourcisClair`, `Saisie`, `Conflit`, `Reservee`, `Filtre`, `Vide`, `Schema`, `Exporte`, `Importer`, `Notes`, `Grisees`. Elles reprennent l'écran de la maquette générale (`canvas/Raccourcis.dc.html`), avec trois différences : plus de boutons Annuler et Appliquer, des schémas Hold et Explorateur (le schéma « Total Commander » de la maquette générale est le schéma Hold), et l'import de Total Commander déplacé dans Général, parce qu'il reprend bien plus que des touches.

### La liste

- Les 130 actions de `docs/shortcuts.md` (nombre vérifié par le test `shortcuts_md_counts_its_actions`), rangées dans ses 11 catégories : Navigation 20, Onglets 9, Sélection 9, Fichiers 24, Archives 4, Affichage 17, Recherche 16, Ligne de commande 8, Copies 4, Aperçu 11, Fenêtre et outils 8. La spec générale (106) et `docs/features.md` (117) sont corrigés (130). Le libellé, la catégorie et l'ordre viennent d'un catalogue sorti du test vers `hold-core` (étude, § 2), envoyé aux vues : pas de copie à la main côté TypeScript.
- Les touches fixes des vues (Échap et Entrée des dialogues, flèches des menus, touches d'édition de la ligne de commande) ne sont ni montrées ni modifiables (décision 9).
- Une action annoncée par `docs/shortcuts.md` mais pas encore codée apparaît grisée (décision 15, `Grisees.dc.html`, la catégorie Fenêtre et outils : palette de commandes, nouvelle fenêtre, comparer et synchroniser les dossiers, menu principal, aide) : libellé en gris secondaire (`--ink2`) suivi d'une étiquette « Pas encore dans Hold » à bord pointillé, touches à demi-opacité, cellules non cliquables, pas de bouton Rétablir. Au survol, une bulle : « Cette action viendra dans un prochain lot. Ses touches restent réservées : les prendre pour une autre action demande confirmation. » Prendre une de ces touches passe par le bandeau de conflit, comme pour une action codée. La ligne du bas, dans cette catégorie : « 6 actions de cette catégorie ne sont pas encore dans Hold : leurs touches sont montrées, pas modifiables. » L'action `Paramètres` (`Ctrl ,`) est codée au lot 6.
- Colonnes : Action, Raccourci, Autre combinaison, et le bouton Rétablir de la ligne (grisé quand la ligne n'est pas modifiée). Une action modifiée porte un point corail après son nom.
- Au-dessus : « Rechercher une action ou une touche », le schéma, « + 2 changements », le nombre d'actions, puis les catégories en pastilles (Tout, puis chacune avec son nombre).
- Rechercher : par mot de l'action (« onglet », « copier »), ou par touche avec le bouton « Par touche » du champ, puis la combinaison pressée (`Filtre.dc.html` : F5 trouve aussi Maj F5, Ctrl Maj F5 et Alt F5). Rien trouvé : « Aucune action ne correspond à « … ». » et une phrase d'aide (`Vide.dc.html`).

### Changer une touche

- Un clic sur une combinaison (ou Entrée sur la ligne) passe la cellule en saisie : « Appuyez sur la combinaison… », contour corail (`Saisie.dc.html`). Échap annule, Retour arrière retire la combinaison (l'action devient « Non attribué »), toute autre combinaison la remplace. Un clic sur « Autre combinaison » fait de même pour la deuxième.
- Une combinaison libre est prise tout de suite, enregistrée, et la ligne du bas le dit avec Annuler.
- **Conflit** (`Conflit.dc.html`) : la combinaison sert déjà à une autre action dans un contexte qui recoupe celui-ci (les contextes viennent de `Action::contexts()` : liste, ligne de commande, fenêtre de copie, aperçu, visionneuse, recherche). Un bandeau sous la ligne : « Alt ↓ est déjà pris par « Historique des dossiers ». » et trois boutons : **Prendre la touche** (l'autre action la perd), **Échanger** (l'autre action reçoit l'ancienne combinaison de celle-ci ; absent si celle-ci n'en avait pas), **Annuler**. L'autre ligne, si elle est visible, a sa touche entourée d'ambre. Rien n'est enregistré avant un choix.
- La même combinaison dans des contextes qui ne se recoupent pas (Entrée dans la liste et dans l'aperçu) n'est pas un conflit.
- **Combinaisons refusées** (`Reservee.dc.html`) : celles que Windows garde (toute combinaison avec la touche Windows, `Ctrl Alt Suppr`, `Alt Tab`, `Ctrl Échap`, `Alt Échap`, `Ctrl Maj Échap`, `Impr écran`), et une touche seule qui écrit un caractère dans la liste, parce que les lettres seules vont au filtre du volet, à la ligne de commande ou au saut rapide. `Alt F4` reste à Quitter et ne se donne pas à une autre action (ADR 0004). Une troisième combinaison pour une même action n'est pas possible : il n'y a que deux cellules. Bandeau : « Windows garde Win E pour lui. » avec Réessayer et Annuler.
- Les touches à paramètre (`Alt 1…9` pour les onglets, `Ctrl Alt lettre` pour le saut rapide) se changent en bloc : on choisit le modificateur, pas chaque touche **(R)**.

### Les schémas (`Schema.dc.html`)

- **Hold** : la table de Total Commander d'aujourd'hui, celle de `docs/shortcuts.md`. C'est le défaut.
- **Explorateur** (décision 6) : la table Hold, plus les touches de l'Explorateur de Windows qui ne prennent la place d'aucune touche de Hold. Une touche de l'Explorateur déjà prise dans Hold n'est pas reprise :

  | Action | Hold | Explorateur |
  |---|---|---|
  | Dossier parent | `Retour arrière`, `Ctrl PgPréc` | `Retour arrière`, `Alt ↑` **(R)** |
  | Nouveau dossier | `F7` | `F7`, `Ctrl Maj N` |
  | Vue détails | `Ctrl F2` | `Ctrl F2`, `Ctrl Maj 6` |
  | Vue icônes | `Ctrl F1` | `Ctrl F1`, `Ctrl Maj 2` |

  Gardées telles quelles parce qu'elles servent déjà dans Hold : `F5` copie (Actualiser reste `Ctrl R`), `Retour arrière` remonte au parent (Précédent reste `Alt ←`), `Ctrl E` reste l'historique des commandes. Déjà comme dans l'Explorateur : `F2` renomme (lot 5, décision 14), `Alt D` et `Ctrl L` vont au chemin, `Ctrl C` `Ctrl X` `Ctrl V`, `Suppr`, `Alt Entrée`, `Alt ←` `Alt →`. Une action n'a que deux combinaisons : `Alt ↑` prend la place de `Ctrl PgPréc` pour le dossier parent (l'onglet de résultats garde `Retour arrière`, la même action). La barre des touches de fonction est la même dans les deux schémas. Cette table devient une troisième colonne « Explorateur » dans les tableaux de `docs/shortcuts.md` (vide = comme Hold, `—` = sans touche), vérifiée par un test comme la colonne Hold (étude, § 2). Elle se vérifie action par action contre l'Explorateur de Windows 11 au moment de l'écrire.
- Choisir Explorateur ne change pas `letters` : une lettre seule va toujours où la rubrique Volets et onglets le dit **(R)**.
- **L'import de Total Commander n'est pas un schéma** : le schéma Hold a déjà les touches de Total Commander, l'import y pose des changements (étude, § 2). L'ADR 0004, qui parle d'un schéma « import », la maquette générale, qui en montre trois, et `docs/shortcuts.md:5`, qui l'annonce comme un schéma, sont corrigés.
- Les changements de l'utilisateur se gardent à part et se posent sur le schéma choisi. Changer de schéma avec des changements ouvre un dialogue : « Passer au schéma Explorateur ? », ce que le schéma change, « Vos 2 changements » et leur liste, puis Annuler, Les abandonner, **Les garder**. Un changement gardé qui entre en conflit avec le nouveau schéma l'emporte, et la ligne du bas dit combien de touches du schéma il a déplacées.
- « Tout rétablir » efface les changements et garde le schéma.

### Exporter et importer (`Exporte.dc.html`, `Importer.dc.html`)

- **Exporter…** ouvre le dialogue Enregistrer de Windows (`hold-raccourcis.json` dans Documents) ; la ligne du bas confirme : « Exporté dans D:\Sauvegardes\hold-raccourcis.json : schéma Hold et 2 changements. »
- Le fichier : `{ "format": "hold-keymap", "version": 1, "exportedBy": "0.8.0", "scheme": "hold", "keymap": [ … ] }`, où `keymap` a exactement la forme de la clé de `settings.json`, avec les mêmes règles et les mêmes notes. Il se lit et s'écrit à la main.
- **Importer…** ouvre le dialogue Ouvrir de Windows (le fichier est lu hors du fil de la fenêtre), puis un aperçu : le fichier (et « Autre fichier… »), le schéma, le nombre de changements et ceux qui sont nouveaux, les touches qu'ils prennent à une autre action (en ambre), ce qui est ignoré (action inconnue de cette version, touche invalide). « Importer » remplace les changements actuels par ceux du fichier ; Annuler ne change rien.
- Un `wincmd.ini` choisi ici n'est pas lu comme un fichier de raccourcis : l'aperçu propose « Importer depuis Total Commander » à la place.
  - **Changé le 2026-12-25 avec le retrait de l'import :** Hold reconnaît toujours le fichier et refuse de le lire. L'aperçu dit « Ce fichier est le wincmd.ini de Total Commander, pas un fichier de raccourcis de Hold. » (texte recommandé par design-ux, à trancher par pilot-lead), et Importer reste grisé.

## Import de Total Commander

> **Retiré du lot 6 le 2026-12-25, à la demande du propriétaire** (transmis par coord dans 66eba8e0, puis par pilot-lead dans qitem-20261225103452-d35945730d2f95d2) : « Trop de boulot pour trop peu d'utilisation ». C'est un retrait, pas un report. Cette partie reste telle qu'elle a été validée, pour mémoire : rien de ce qu'elle décrit ne se construit (PR 11 et 12 du plan). Les mentions de l'import ailleurs dans cette spec (la carte de Général, la clé `tcImport`, les textes, les décisions 7 à 13, « Total Commander (PR 11 et 12) ») tombent avec elle.

Maquettes : `Tc.dc.html`, `TcClair.dc.html`, `TcResultat.dc.html`, `TcAbsent.dc.html`. Correspondance détaillée et sources : l'étude technique de dev-back.

### Trouver `wincmd.ini`

L'ordre de Total Commander lui-même (étude, § 3) : la variable `COMMANDER_INI` (rarement visible depuis Hold), le `wincmd.ini` du dossier du programme quand il porte `UseIniInProgramDir`, la valeur `IniFileName` sous `HKCU\Software\Ghisler\Total Commander` puis sous `HKLM`, et enfin `%APPDATA%\GHISLER\wincmd.ini`. Les variables d'environnement du chemin sont développées. La spec générale (« dossier de Total Commander, puis `%APPDATA%\GHISLER` ») est corrigée : elle oubliait le registre.

- Les sections redirigées (`AlternateUserIni`, `RedirectSection`) sont suivies, sinon il manquerait les favoris ou les onglets.
- Encodage : ANSI dans la page de code du système, ou UTF-16 LE avec marque ; un fichier réenregistré en UTF-8 par le Bloc-notes est lu aussi ; dans un fichier ANSI, une valeur précédée de la marque UTF-8 est lue en UTF-8 (à confirmer sur un vrai fichier).
- `wincmd.key` (la licence) n'est jamais lu. `usercmd.ini` ne sert qu'à nommer les commandes `em_…` dans le rapport.
- La recherche se fait à l'ouverture de la rubrique Général, en arrière-plan ; rien trouvé : « Choisir wincmd.ini… » (`TcAbsent.dc.html`).

### L'aperçu (`Tc.dc.html`)

Un dialogue par-dessus la fenêtre Paramètres : le fichier trouvé (et « Autre fichier… »), d'où il vient et son encodage, puis une ligne par catégorie, cochée par défaut sauf Couleurs **(R)**, avec son résumé et « Détails ». Une catégorie sans rien à reprendre est grisée avec « Rien dans ce fichier ». Un fichier illisible : le dialogue le dit (« wincmd.ini n'a pas pu être lu : … ») avec Autre fichier… et Fermer.

| Catégorie | Ce qui est lu | Où ça va | Ignoré, et pourquoi |
|---|---|---|---|
| Raccourcis | `[Shortcuts]` (`CS+N=cm_MkDir`) | changements du schéma Hold : chaque `cm_…` vers son action Hold (table de l'étude, § 3) | `[ShortcutsWin]` (touche Windows), commandes utilisateur `em_…`, `cm_…` sans équivalent (`cm_MultiRenameFiles`), entrées avec paramètres, touches illisibles |
| Favoris | `[DirMenu]` : `menuN`, `cmdN=cd …`, sous-menus `-Nom` … `--` | un groupe « Total Commander » dans les favoris, avec ses sous-menus ; `&` des titres retiré | séparateurs, entrées qui lancent autre chose que `cd`, `pathN` (cible dans l'autre volet), `keyN`, chemins FTP ou de greffons |
| Onglets | `[LeftTabs]`, `[RightTabs]` (chemins, `activetab`) ; `[Left]`, `[Right]` (chemin, tri, vue de l'onglet actif) | ajoutés après les onglets ouverts de chaque volet ; deux volets si Total Commander en avait deux | titres d'onglets (Hold n'en a pas), chemins FTP, de greffons ou introuvables ; le verrou n'est pas repris tant que sa place dans `N_options` n'est pas vérifiée |
| Colonnes | `[CustomFields]` : les champs `tc.name`, `tc.ext`, `tc.size`, `tc.writedate`, `tc.attributes`, et leurs largeurs | `display.columns` | champs de greffons ; colonnes que Hold n'a pas |
| Couleurs | `[Colors]` (ou `[ColorsDark]` si Hold est en sombre) : `ColorFilterN` et `ColorFilterNColor` | `display.colorRules` | `BackColor`, `ForeColor`, `MarkColor`, `CursorColor`… : le thème de Hold les garde |
| Fichiers cachés | `[Configuration] ShowHiddenSystem` | `showHidden` | le reste de `[Configuration]`, sans le dire un par un |

Jamais repris, et nommés une fois dans le rapport : boutons et barres de boutons, menu Démarrer (`[user]`), greffons, associations, commandes utilisateur, fichiers `.tab` (des jeux d'onglets enregistrés, pas les onglets ouverts), connexions FTP.

Une touche de Total Commander dont la commande n'a pas d'équivalent laisse la touche à l'action de Hold qui l'a (décision 13).

« Détails » ouvre la ligne : la combinaison ou l'entrée de Total Commander, sa commande, et ce que Hold en fait (« Nouveau dossier · Ctrl Maj N, en plus de F7 », « Prend Alt ↓ à « Historique des dossiers » » en ambre, « Ignoré : commande utilisateur » en gris).

Pied du dialogue : « L'import s'annule en un clic tant que vous ne réimportez pas. », Annuler, et « Importer _n_ catégories ».

### Le résultat (`TcResultat.dc.html`)

- « Import terminé » : une ligne par catégorie, ✓ et ce qui a été repris ; une catégorie non cochée dit « Non choisies : … restent les mêmes ».
- « Ignoré : _n_ », ouverte : chaque élément laissé, avec sa raison (« Commande utilisateur : Hold n'en a pas », « Connexions FTP : un lot à venir », « Favori qui lance un programme », « Colonne de plugin »).
- Boutons : Annuler l'import, Voir les raccourcis (ouvre la rubrique, filtrée sur les changements), Fermer.
- La carte de Général passe à « Réglages de Total Commander importés le … » avec Annuler l'import et Importer à nouveau…

### Annuler l'import

Avant d'importer, Hold garde une copie des parties de `settings.json` qu'il va changer (`tcImport.before`). « Annuler l'import » les remet et retire les onglets ajoutés qui sont encore ouverts. Un deuxième import remplace cette copie : on n'annule que le dernier. L'étude limitait l'annulation au temps où Paramètres reste ouvert ; la garder dans le fichier coûte une clé et permet de changer d'avis le lendemain **(R)**. Rien n'est jamais écrit dans les fichiers de Total Commander.

## `settings.json`

Les clés existantes ne changent pas (`showHidden`, `session`, `window`, `keymap`, `letters`, `functionBar`, `editor`, `commandHistory`, `favorites`, `searchHistory`, `indexDrives`, `advancedNames`). Les nouvelles ont toutes une valeur par défaut : un fichier du 0.5.0 se lit, et sa migration en version 3 (celle de main : `letters` à `"commandLine"` passe au filtre) est écrite une fois, au lancement ; la version reste 3 tant qu'aucune clé ne change de sens (règle de `schema.rs`).

```json
{
  "version": 3,
  "theme": "berth",
  "accent": null,
  "startup": { "tabs": "restore", "panes": "last" },
  "settingsWindow": { "x": 320, "y": 140, "width": 1280, "height": 800 },
  "display": {
    "uiScale": 100,
    "columns": [ { "id": "name" }, { "id": "ext", "width": 56 }, { "id": "size", "width": 96 }, { "id": "modified", "width": 140 } ],
    "colorRules": { "enabled": true, "rules": [ { "name": "Programmes", "masks": "*.exe *.msi", "color": "#e07a5f" } ] }
  },
  "panes": { "newTabView": "details", "newTabSort": { "by": "name", "desc": false }, "newTabPath": "same", "newTabAt": "afterActive" },
  "keyScheme": "hold",
  "keymap": [ { "action": "favorites", "keys": ["Ctrl+Shift+D"] } ],
  "copies": { "speedLimit": null, "verify": false },
  "delete": { "default": "recycle", "confirmRecycle": true },
  "indexExcluded": [ "node_modules", ".git", "D:\\Projets\\archives-2019" ],
  "commandLine": { "visible": true, "terminal": { "host": "wt", "shell": "pwsh" } },
  "archives": { "enterOpens": "folder", "format": "zip", "level": "normal", "deleteAfter": false, "rememberPasswords": "session" },
  "viewer": { "wrap": true, "lineNumbers": false, "encoding": "auto" },
  "tcImport": { "at": "2026-12-24T08:42:00Z", "source": "C:\\Users\\moi\\AppData\\Roaming\\GHISLER\\wincmd.ini", "before": { } }
}
```

- Une valeur inconnue ou mal typée dans une clé nouvelle retombe sur son défaut et se note dans le journal, comme `letters` aujourd'hui : elle ne met pas le fichier de côté.
- `keymap` garde sa forme et ses règles (`effective()`) : une entrée remplace les touches par défaut de son action, `"keys": []` la laisse sans touche. Les entrées que cette version ne comprend pas restent dans le fichier.
- Les noms exacts des clés se fixent dans le plan d'implémentation ; cette liste dit ce qui est gardé.

## Textes

Tous en français. Les textes des maquettes font foi ; en voici les principaux.

| Où | Texte |
|---|---|
| Ligne du bas, au repos | Les changements sont enregistrés aussitôt. |
| Ligne du bas, après un changement | « Thème : Sombre. » Annuler |
| Rétablir | Rétablir cette rubrique · Tout rétablir (Raccourcis) · « 5 réglages reviennent à leur valeur par défaut. » |
| Saisie | Appuyez sur la combinaison… |
| Conflit | « Alt ↓ est déjà pris par « Historique des dossiers ». » · Prendre la touche · Échanger · Annuler |
| Refusée | « Windows garde Win E pour lui. » · Réessayer · Annuler |
| Aucune action | Aucune action ne correspond à « ctrl alt y ». |
| Schéma | Passer au schéma Explorateur ? · Les abandonner · Les garder |
| Export | Exporté dans _chemin_ : schéma Hold et 2 changements. |
| Total Commander | Total Commander trouvé sur ce PC · Total Commander n'a pas été trouvé · Choisir wincmd.ini… · Importer depuis Total Commander · Importer _n_ catégories · Import terminé · Annuler l'import |
| settings.json modifié | settings.json a été modifié hors de Hold : réglages relus. |

## Architecture

- La fenêtre Paramètres est une deuxième fenêtre Tauri qui rend le même instantané typé que la fenêtre des fichiers (la règle de Berth) : une vue `Settings` dans `apps/hold/src`, qui envoie des intentions (`SetSetting`, `SetKey`, `ImportKeymap`, `ImportTc`…) au processus Rust ; le cœur applique, enregistre, et les deux fenêtres reçoivent le nouvel état.
- `crates/hold-core` : les nouvelles clés typées, l'écriture par-dessus le document lu, les schémas (`KeyScheme { Hold, Explorer }`, `default_keymap(scheme)`), le catalogue des actions (libellé, catégorie, ordre), la détection des conflits avant d'écrire (une intention `keymap_try(action, slot, keys)` qui rend « libre » ou l'action qui tient la touche), la lecture et l'écriture du fichier d'export.
- La lecture de `wincmd.ini` (un analyseur INI d'une centaine de lignes), la table `cm_…` → action et le calcul de l'aperçu sont dans `hold-core` (testés sur Linux avec des fichiers d'exemple) ; trouver le fichier (registre, dossiers), la page de code ANSI et la lecture du disque sont dans `hold-win` et un fil de `hold-engine`. Rien de cela ne tourne sur le fil de la fenêtre. Le découpage en PR empilées est celui de l'étude, § 4.
- Les dialogues Ouvrir et Enregistrer de Windows passent par Tauri.

## Tests

- Cœur : chaque nouvelle clé lue avec sa valeur par défaut, une valeur fausse qui retombe sur le défaut, un `settings.json` du 0.5.0 lu sans perte ; les schémas ; chaque conflit (même contexte, contextes séparés, échange) ; l'export relu à l'identique.
- `wincmd.ini` : des fichiers d'exemple en UTF-16, UTF-8 et ANSI, un fichier vide, des sections absentes, des sous-menus imbriqués et mal fermés, des commandes inconnues ; l'aperçu et le résultat comptés ; l'annulation qui rend le `settings.json` d'avant.
- Vues : les écrans de la toile rendus contre la maquette (`tools/render`, comme aux lots précédents), sombre et clair.
- Fenêtre : ouvrir, changer une touche, la voir marcher dans la fenêtre des fichiers sans redémarrer ; changer le thème et le voir dans les deux fenêtres.

## D'où vient chaque réglage

Chaque ligne des rubriques répond à l'un de ces renvois : spec générale § Paramètres et § Avec Berth (thème, accent) ; lot 1 (thème, vue et tri par volet, `keymap` venu de Rust) ; lot 2 (`functionBar`, `letters`, « Modifier les favoris… ») ; lot 3 (vitesse, vérification, confirmation de la corbeille) ; lot 4 (Archives, Visionneuse, `editor`) ; lot 5 (lecteurs indexés, dossiers exclus) ; roadmap (raccourcis modifiables, schémas, import et export, `wincmd.ini`). Les lignes **nouveau** des tableaux sont celles qui ajoutent un comportement.

## Décisions du propriétaire (2026-12-24)

Validées entre 08:30Z et 08:32Z, « avec les recommandations », sauf la 6. Les réponses sont sur la queue (références entre parenthèses). Le texte de chaque question reste dans l'historique de ce fichier (commit 4de5e0c).

1. **Enregistrer** (qitem-human-answer-39ede263961b822b2951). Retenu : chaque changement enregistré aussitôt, Annuler dans la ligne du bas. Pas de boutons Annuler et Appliquer ; pas de brouillon dans `Core`.
2. **Fenêtre à part** (idem). Retenu : une deuxième fenêtre Windows.
3. **`settings.json` modifié à la main pendant que Hold tourne** (qitem-human-answer-b571a5d7677d6f6e3dc7). Retenu : relu et appliqué ; un fichier devenu invalide n'est pas écrasé, et un bandeau le dit.
4. **Schémas** (idem). Retenu : deux, Hold et Explorateur ; l'import de Total Commander pose des changements sur Hold, ce n'est pas un schéma.
5. **Changer de schéma** (idem). Retenu : demander, « Les garder » par défaut ; Explorateur ne change pas où vont les lettres seules.
6. **Explorateur et F5** (idem), **contre la recommandation**. Retenu : F5 garde la copie ; le schéma Explorateur ne prend que les touches de l'Explorateur sans conflit avec Hold (voir « Les schémas »).
7. **Colonnes et couleurs** (qitem-human-answer-39ede263961b822b2951). Retenu : créées au lot 6 (Affichage), l'import des couleurs décoché par défaut.
8. **« N'agir que dans un contexte »** (qitem-human-answer-194a499b796e0d9d64d4). Retenu : retiré.
9. **Touches fixes** (idem). Retenu : ni montrées ni modifiables.
10. **Favoris importés** (idem). Retenu : dans un groupe « Total Commander ».
11. **Séparateurs des favoris** (idem). Retenu : ignorés à l'import.
12. **Onglets importés** (qitem-human-answer-5e6141aadd52fd5ae5cb). Retenu : ajoutés après les onglets ouverts, deux volets si Total Commander en avait deux.
13. **Touche de Total Commander sans équivalent** (idem). Retenu : laissée à l'action de Hold qui l'a.
14. **Copies : vitesse et vérification** (idem). Retenu : au lot 6.
15. **Nombre d'actions** (idem). Retenu : 128 ; devenu 130 avec la 0.7.0, qui ajoute « Aller à la ligne de commande » et « Passer du dossier à partout, et retour » (recalage de pilot-lead, 2026-12-24) ; les actions annoncées mais pas codées apparaissent grisées, « Pas encore dans Hold ».
16. **Touches des actions pas encore codées** (validé à 08:49Z, avec les écrans `Couleur`, `CouleurClair`, `CouleurAttribut` et `Grisees`). Retenu : réservées ; les donner à une autre action passe par le bandeau de conflit.
17. **Une lettre seule** (2026-12-24 à 14:07Z, qitem-20261224140747-2889394cf7a4483c). Retenu : trois choix, « Filtre le volet » (premier, par défaut, comme la 0.7.0), « Va dans la ligne de commande », « Saute au nom » ; l'aide dit « La lettre ouvre le badge Filtre. Comme Total Commander, elle peut aller dans la ligne de commande ; Ctrl Alt lettre saute au nom. »
18. **Le thème de Berth** (idem). Retenu : le lot 6 apporte le thème et l'accent de Berth ; le lot 7 ne garde que les surfaces translucides. La PR 1 corrige la feuille de route, `features.md`, la spec du lot 7 et `AGENTS.md`.
19. **Pas de question au premier lancement** (idem). Retenu : aucun choix de schéma au premier lancement ; Hold part sur le schéma Hold, l'Explorateur se choisit dans Raccourcis clavier. La PR 1 corrige l'ADR 0004.
20. **`Ctrl F` dans Connexions** (idem ; réponse de qitem-20261224140756-2b3ba59e5e3b3d7a). Retenu : dans Paramètres › Connexions, `Ctrl F` va au champ « Filtrer » de la liste, une touche de contexte qui passe avant ; ailleurs dans Paramètres, il va à « Chercher un réglage ». La PR 1 accorde la spec des sources distantes.

## Compléments pour la PR 5 (questions de dev-front, 2026-12-24)

### Ce qui découle de la maquette validée

- **Ligne du bas après « settings.json relu »** : même aspect qu'un changement (✓ vert, 8 s), sans Annuler : Hold n'a rien à défaire.
- **Choix « (introuvable) »** : en italique gris aussi quand la liste est fermée.
- **Liste déroulante ouverte** : le style des menus de Hold (`.hold-menu` : carte, 4 px de marge, lignes de 30 px, survol `--raise`), avec une coche corail devant le choix actif (`Liste.dc.html`).
- **Accent** : avec Berth et un thème autre que « Comme Berth », les pastilles sont actives et la phrase sous Thème disparaît. Sans Berth, ou sans « Comme Berth », un accent `null` vaut Corail : l'anneau est sur Corail et la note « Celui de Berth » n'est pas montrée. Pastilles grisées : opacité 0,5, comme les actions grisées.
- **Engrenage de la fenêtre des fichiers** : celui de `docs/mockups/canvas/Main.dc.html` (32 × 28 px, rayon 8, icône 16 px en `--ink2`), survol comme les autres boutons de la barre de titre.
- **Taille de l'interface** (remplace « Taille du texte », décision du propriétaire du 2026-12-24 à 14:00Z) : elle agrandit tout, la barre de titre, la fenêtre des fichiers et la fenêtre Paramètres, et s'ajoute à la mise à l'échelle de Windows. La taille minimale de chaque fenêtre suit l'échelle (720 × 420 pour les fichiers, 960 × 640 pour Paramètres, multipliés par la taille de l'interface, plafonnés à la zone de travail de l'écran) : une fenêtre plus petite grandit en restant sur l'écran, une fenêtre agrandie ne bouge pas (décision de pilot-lead, 2026-12-24 14:15Z).

### Validé par le propriétaire (2026-12-24 à 10:50Z, qitem-human-answer-5f462d496c9e35463013)

- **settings.json ne se lit plus** (`Casse.dc.html`) : bandeau rouge (`--err`) en haut de la rubrique ouverte, « settings.json a été modifié hors de Hold et ne se lit plus. Hold ne l'écrase pas : réparez-le, et les réglages reviennent. », la raison du lecteur en Geist Mono dessous, en anglais, telle quelle ; bouton « Ouvrir settings.json ». Les contrôles sont grisés (opacité 0,45) et inactifs, « Rétablir cette rubrique » disparaît, la ligne du bas dit en rouge « settings.json ne se lit plus : rien n'est enregistré tant qu'il n'est pas réparé. »
- **Fichier mis de côté au lancement** : bandeau ambre dans Général, « settings.json ne se lisait pas au lancement : Hold l'a mis de côté et a repris les réglages par défaut. », le nom `settings.json.bad-…` en Geist Mono dessous, bouton « Ouvrir le dossier ».
- **Notes `general`** : titre du bandeau sur le modèle de celui des raccourcis, « 2 réglages de settings.json n'ont pas été compris ; ils restent dans le fichier. »
- **Rétablir cette rubrique** (`Retablir.dc.html`) : dialogue « Rétablir la rubrique Copies ? », « 3 réglages reviennent à leur valeur par défaut. Les autres rubriques ne changent pas. », la liste des réglages « avant → après », boutons Annuler et Rétablir ; la ligne du bas propose ensuite Annuler. Rien à rétablir : le bouton est grisé (opacité 0,4) et inactif.
- **Chercher un réglage** (`Chercher.dc.html`) : le champ prend un bord corail et une croix pour effacer ; seules les lignes trouvées restent, sur fond `--coralSoft` ; la rubrique dit « 2 réglages trouvés pour « corbeille ». » ; les rubriques sans résultat passent à 0,4 et les autres portent leur nombre. Aucun résultat : « Aucun réglage pour « … ». » à la place des lignes.
- **Tri d'un nouvel onglet** (`Liste.dc.html`) : huit choix, « Nom, croissant » … « Taille, décroissant », la date se dit « Modifié » comme la colonne.
- **Accents** : les cinq de Berth, avec ses deux teintes (clair · sombre) : Corail #d6543d · #f27a63, Ambre #b36109 · #f0a43a, Sauge #4f7d4a · #8cc084, Bleu #2f63c8 · #7aa2f7, Lavande #7350c4 · #b49cf2. Rose disparaît, comme dans Berth. Les pastilles montrent la teinte du thème en cours.
- **Taille de l'interface** (remplace les tailles en px de « Taille du texte », décision du propriétaire du 2026-12-24 à 14:00Z) : 100 %, 125 %, 150 %, 175 % et 200 %, sans cran plus fin, 100 % par défaut. `Ctrl =` et `Ctrl -` passent d'un cran à l'autre, `Ctrl 0` revient à 100 %. Aux bornes, `Ctrl =` à 200 % et `Ctrl -` à 100 % ne font rien, sans message (décision de pilot-lead, 2026-12-24 14:05Z). Le pavé numérique ne sert pas : `Ctrl Num+` et `Ctrl Num-` restent « Tout sélectionner » et « Tout désélectionner ». Un `settings.json` qui dit encore `textSize` se reprend : Petite et Normale donnent 100 %, Grande 125 %.
- **Textes de la ligne du bas** : « <libellé> : <choix tel qu'écrit>. », par exemple « Taille de l'interface : 125 %. » ; interrupteurs : « Fichiers cachés et système : affichés. » / « masqués. », « Barre des touches de fonction : affichée. » / « masquée. », « Ligne de commande : affichée. » / « masquée. » ; cases : « Confirmer avant la corbeille : oui. » / « non. », « Retour à la ligne : oui. » / « non. » ; accent remis à Berth : « Accent : celui de Berth. » ; « Terminal : Terminal Windows, PowerShell 7. » ; « Éditeur : notepad++.exe. » (le nom du fichier) ; « Historique des commandes effacé. ». Après Annuler : « Annulé : Thème revient à Sombre. », sans bouton. Historique : « 50 dernières commandes » (le maximum), « 12 dernières commandes », « La dernière commande », « Aucune commande » avec Effacer grisé.
- **Visionneuse, Éditeur sur « Celui de Windows pour ce type »** : le champ et Parcourir… sont masqués.

### Validé par le propriétaire (2026-12-24 à 10:57Z)

- **Ligne du bas après Rétablir** : « Rubrique Copies rétablie : 3 réglages. », avec Annuler. Après Annuler : « Annulé : la rubrique Copies revient comme avant. », sans bouton.

## Compléments pour la PR 4 (questions de dev-back, 2026-12-24)

### Ce qui découle de la maquette validée

- **Rétablir la rubrique Recherche** : comme toute rubrique, tous ses réglages reviennent au défaut, lecteurs indexés compris ; le dialogue les liste « avant → après ». L'historique n'est pas un réglage : il garde son « Effacer ».
- **Lecteur amovible** : sa case est active, comme pour tout lecteur (au lot 5, une clé USB s'indexe à la demande, « Indexer E: (clé USB) ») ; non indexé, il porte « amovible » à la place du nombre de noms, comme dans la maquette ; indexé, son nombre de noms.
- **Dossiers exclus** : « ajouté » marque une entrée hors de la liste de rustyfiles ; une entrée de cette liste qu'on retire disparaît, « Rétablir la liste » la remet.

### Validé par le propriétaire (2026-12-24 à 11:10Z, qitem-human-answer-5119d5652021af7b491c)

- **Encodage par défaut** : « Détecter (UTF-8 sinon Windows-1252) », puis « UTF-8 », « UTF-16 LE », « UTF-16 BE », « Windows-1252 ».
- **Confirmer avant la corbeille** : le réglage seul ; la fenêtre de suppression n'a pas de case « Ne plus demander ». Le texte sous la case devient « Décochée, F8 envoie à la corbeille sans demander. La fenêtre s'ouvre quand même si un élément ne peut pas y aller. » (remplace celui de la maquette, qui renvoyait à une case inexistante).
- **Favoris et la ligne du bas** : chaque modification est enregistrée aussitôt et la ligne du bas propose Annuler, comme pour les réglages : « Favori ajouté : Projets. », « Favori renommé : Projets. », « Favori déplacé dans Travail. », « Favori retiré : Projets. », « Groupe créé : Nouveau groupe. » (le nom affiché dans l'arbre). Un dossier déjà favori n'est pas ajouté : sa ligne est sélectionnée et la ligne du bas dit « Projets est déjà dans les favoris. », sans Annuler.
- **Nouveau groupe** : la ligne apparaît sous la sélection, son nom en champ de saisie comme un F2, « Nouveau groupe » écrit et sélectionné ; Entrée garde ce qui est tapé, Échap garde « Nouveau groupe ».

### Favoris : textes validés par le propriétaire (2026-12-24 à 12:13Z ; demandés par dev-front et dev-back à 11:55Z)

- **Dossier changé** : « Dossier de Projets : D:\Travail\Projets. », avec Annuler.
- **Favori sorti de son groupe** : « Favori déplacé hors des groupes. »
- **Un groupe** : « Groupe renommé : Travail. », « Groupe déplacé dans Personnel. », « Groupe déplacé hors des groupes. », « Groupe retiré : Travail. » (un groupe vide) ou « Groupe retiré : Travail, avec 3 favoris. », tous avec Annuler.
- **Retirer un groupe non vide** (`Groupe.dc.html`) : dialogue « Retirer le groupe « Travail » ? », « Ses 3 favoris sont retirés avec lui. », pied « La ligne du bas proposera Annuler. », boutons Annuler et Retirer (Entrée). Un seul favori : « Son favori est retiré avec lui. »

### Recherche et Favoris : ce qui découle de la maquette validée (dev-front, 11:59Z)

- **Type de support d'un lecteur** (« SSD NTFS », « disque dur NTFS », « Clé USB · exFAT ») : gardé ; `hold-win` le connaît déjà (`disk.rs`, pénalité de recherche, bus, amovible), le back l'ajoute à ce que la vue reçoit.
- **Date d'import** (« 22 favoris · importés le 24/12/2026 ») : gardée, sur le groupe créé par l'import ; elle vient de `tcImport.at`.
- **Nombre d'un groupe** : il compte aussi les favoris des sous-groupes (comme « 22 favoris dans 4 sous-menus » de l'import) ; « 1 favori » au singulier.

### Recherche et Favoris : textes validés par le propriétaire (2026-12-24 à 12:13Z ; demandés par dev-front à 11:59Z)

- **Lecteurs** : « E: ajouté à l'index. », « E: retiré de l'index. », avec Annuler.
- **Dossiers exclus** : « Exclusion ajoutée : D:\Projets\x. », « Exclusion retirée : node_modules. », « Liste des exclusions rétablie. », avec Annuler.
- **Historique des recherches** : « Historique des recherches effacé. », avec Annuler (sur le modèle de « Historique des commandes effacé. »).
- **Après Annuler** : « Annulé : les favoris reviennent comme avant. », « Annulé : les lecteurs indexés reviennent comme avant. », « Annulé : les dossiers exclus reviennent comme avant. », « Annulé : l'historique des recherches revient. »
- **Lecteur coché dont l'index se construit** : « en construction · 62 % » à la place du nombre de noms (sur le modèle du lot 5, « Index en construction : D: 62 % »).
- **Groupe vide** : « Aucun favori ».

## Compléments pour les PR 6 à 12, et restes des PR 4 et 5 (validés par le propriétaire le 2026-12-24 à 12:14Z, avec la correction de 12:11Z : pas de Réessayer ni d'Ignorer)

Relevé d'avance par design-ux (annuler, vide, en cours, erreur), complété par dev-back et dev-front.

### Copies (PR 6)

- Ligne du bas : « Vitesse : limitée à 20 Mo/s. », « Vitesse : sans limite. », « Vérifier après la copie : oui. » / « non. ».
- Champ Mo/s : chiffres seuls, de 1 à 10 000 ; vide ou 0 met le champ en rouge et n'enregistre rien, sans message.
- La phrase « Se change aussi dans la fenêtre des copies » (jamais dessinée) devient « Vaut pour toutes les copies en cours. » ; la fenêtre des copies dit seulement la limite : « 62 % · 20 Mo/s, limitée · encore 3:10 ».
- La limite vaut pour les copies et les déplacements, pas pour l'extraction ni la compression ; un déplacement sur le même volume est un renommage, sans limite ni vérification.
- Vérification : la ligne de la copie dit « Vérification · 38 % ». Une copie qui diffère reste en place : « La copie de rapport.pdf diffère de l'original. » ; une relecture impossible : « Impossible de relire la copie de rapport.pdf : <raison de Windows>. » ; les deux comme les autres échecs du lot 3 : la carte de l'opération finit en erreurs et le fichier est listé dans Détails, avec Fermer (pas de Réessayer). Un déplacement vers un autre volume vérifie avant de supprimer l'original, et garde l'original si la copie diffère.

### Affichage (PR 7 et 8)

- Colonne Attributs : en-tête « Attr. », info-bulle « Attributs : L lecture seule, C caché, S système, A archive » ; une cellule sans attribut reste vide.
- Ligne du bas : « Colonne Attributs affichée. » / « masquée. », « Colonnes : ordre changé. » ; une largeur tirée dans le volet ne dit rien.
- Couleurs, ligne du bas : « Règle ajoutée : Archives. », « Règle modifiée : Archives. », « Règle supprimée : Archives. », « Règle déplacée : Archives. », « Couleurs des fichiers : activées. » / « désactivées. ». Liste vide : « Aucune règle pour l'instant. » au-dessus de « Ajouter une règle ».

### Raccourcis (PR 9 et 10)

- Ligne du bas : « Copier : Ctrl Maj C. » ; « Copier : non attribué. » ; Prendre la touche : « Alt ↓ va à Favoris ; Historique des dossiers n'a plus de touche. » ; Échanger : « Favoris et Historique des dossiers ont échangé leurs touches. » ; Rétablir une ligne : « Copier : touches par défaut. » ; Tout rétablir, sans dialogue : « Raccourcis rétablis : 2 changements effacés. » ; « Schéma : Explorateur. » ; import : « Importé : 5 changements, dont 2 nouveaux. ».
- Import : « Ce fichier n'est pas un fichier de raccourcis de Hold. » ; « Ce fichier vient d'une version plus récente de Hold : 2 entrées ignorées. ». Export : « Impossible d'enregistrer dans D:\…\hold-raccourcis.json : <raison de Windows>. ».
- Touches à paramètre (`Parametre.dc.html`) : la ligne montre « Alt 1…9 » ; en saisie, « Modificateur et un chiffre… », et la ligne du bas « Les neuf touches changent ensemble : Ctrl 3 donne Ctrl 1…9. Échap annule. ». Même chose pour « Ctrl Alt lettre ».

### Total Commander (PR 11 et 12)

> Retiré le 2026-12-25 avec l'import de Total Commander (voir « Import de Total Commander »).

- Carte de Général pendant la recherche : « Recherche de Total Commander… », bouton grisé. (Rien trouvé : `TcAbsent`, déjà validé.)
- Fichier qui n'est pas un wincmd.ini : « Ce fichier ne ressemble pas à un wincmd.ini : aucune section de Total Commander. » ; fichier illisible : « Impossible de lire wincmd.ini : <raison de Windows>. ».
- Annuler l'import : un dialogue seulement si des réglages repris ont changé depuis, « Annuler l'import ? Les raccourcis et les favoris reviennent à leur état du 24/12/2026 ; vos changements faits depuis dans ces catégories sont perdus. », Annuler et « Annuler l'import » ; puis la ligne du bas, « Import annulé : les réglages d'avant sont revenus. ».
- L'import en cours grise « Importer 4 catégories », sans autre texte.

### Favoris et Recherche (restes des PR 4 et 5)

- Historique des recherches : « Aucune recherche gardée » quand les deux sont vides (Effacer grisé) ; sinon « 1 dans Ctrl F, 1 nom dans Alt F7 », au singulier quand il le faut.
- Fiche du dessous : un groupe choisi, « Groupe choisi » avec le Nom seul ; à l'ouverture, la première ligne est choisie ; liste vide : « Aucun favori : l'étoile ou Ctrl D en ajoutent. » à la place de l'arbre.
- Sans texte, découlant de la maquette : glisser montre un trait accent de 2 px entre deux lignes, ou le groupe visé sur `--coralSoft` ; F2 et Nouveau groupe utilisent le champ du F2 de la liste des fichiers.

## Compléments pour les PR 6 à 8 (dev-front, 12:28Z)

### Ce qui découle de la maquette validée

- **Vitesse** : sur « Sans limite », le champ Mo/s est inactif. « Limitée » lui donne le focus, prérempli avec la dernière limite de la session, sinon 20.
- **Nom proposé d'une règle** : d'après l'attribut, son nom (« Lecture seule ») ; d'après les masques, les masques tels qu'écrits sans « *. » (`*.zip *.7z *.rar` → « zip 7z rar »), tant que le nom n'a pas été touché. C'est la saisie de l'utilisateur, pas un texte de Hold.
- **Règle choisie dans la liste** : fond `--raise`, comme dans Favoris.
- **Aperçu du dialogue** : des fichiers du volet actif, deux visés par la règle et deux autres quand il y en a, avec leur taille, comme dans la maquette.

### Validé par le propriétaire

- **Favori ou groupe déplacé au même niveau** (`Alt ↑` `Alt ↓`, glisser entre deux lignes ; validé par le propriétaire à 12:39Z) : « Favori déplacé : Projets. », « Groupe déplacé : Travail. », avec Annuler (sur le modèle de « Règle déplacée : Archives. »). Un groupe sans aucun favori, même avec des sous-groupes vides, se retire sans confirmation (la confirmation est pour un groupe non vide) : « Groupe retiré : Travail. », avec Annuler.
- **Aperçu quand le volet n'a aucun fichier visé, ou aucun fichier** (validé par le propriétaire à 12:32Z) : Hold complète avec des noms tirés des masques, « exemple.zip », « exemple.7z » (sans taille), et pour un attribut « exemple.txt » ; les fichiers non visés manquants restent absents.

## Dernier passage sur les PR 6 à 12 (design-ux ; validé par le propriétaire le 2026-12-24 à 12:39Z)

Revue complète des écrans des raccourcis et de l'import, cas par cas. Rien d'autre n'a été trouvé que ces trois points.

- **Raisons de « Ignoré »** dans le résultat de l'import (`TcResultat`), une par cas que la PR 11 rencontre, en plus de celles de la maquette (« Commande utilisateur : Hold n'en a pas », « Connexions FTP : un lot à venir », « Favori qui lance un programme », « Colonne de plugin ») :
  « Commande sans équivalent dans Hold » ; « Commande avec paramètres » ; « Touche illisible » ; « Touche Windows : Windows la garde » ; « Chemin introuvable » ; « Chemin FTP ou de greffon » ; « Titre d'onglet : Hold n'en a pas » ; « Cible dans l'autre volet » ; « Touche de menu » ; « Couleur de l'interface : le thème de Hold la garde ». Les séparateurs et le reste de `[Configuration]` ne sont pas listés un par un.
- **Conflit d'une touche à paramètre** (`Ctrl 1…9` alors que `Ctrl 1` est à « Vue icônes ») : le bandeau de conflit dit « Ctrl 1…9 recoupe 2 touches déjà prises : Ctrl 1 (« Vue icônes »), Ctrl 2 (« Vue détails »). », avec Prendre les touches et Annuler (pas d'Échanger, qui n'a pas de sens pour neuf touches).
- **Exporter et importer sans changement** : export, « Exporté dans D:\…\hold-raccourcis.json : schéma Hold, sans changement. » ; aperçu d'import dont rien n'est nouveau, « Rien de nouveau : ces 2 changements sont déjà les vôtres. », Importer grisé.

