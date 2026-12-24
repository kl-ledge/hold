# Hold, lot 6 : les paramètres

Date : 2026-12-24 · État : **à valider par le propriétaire** (maquettes et questions ouvertes en fin de document) ; les choix marqués **(R)** se revoient à la recette · Spec générale : [`2026-12-21-hold-design.md`](2026-12-21-hold-design.md) (§ Paramètres) · Feuille de route : [`2026-12-21-hold-roadmap.md`](../plans/2026-12-21-hold-roadmap.md) (« Lot 6 ») · Étude technique : [`2026-12-24-hold-lot-6-etude.md`](../plans/2026-12-24-hold-lot-6-etude.md) (dev-back) · Maquettes : [`docs/mockups/lot-6/`](../mockups/lot-6/)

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

**Enregistrer.** A **(R)** : chaque changement est enregistré aussitôt, comme le reste de l'état l'est déjà (le hub écrit `settings.json` en arrière-plan après chaque changement d'état) ; la ligne du bas dit le dernier changement et l'annule. B : des boutons Annuler et Appliquer, comme dans la maquette générale (`canvas/Raccourcis.dc.html`) ; il faut alors garder une copie de travail des réglages pendant que la fenêtre est ouverte, et dire quoi faire des changements quand on la ferme. A suit Windows 11 et Berth, et ne demande pas au cœur de tenir un brouillon. L'étude technique propose B (un brouillon tenu par `Core`, appliqué à chaud) ; les deux se font, la différence est ce que l'utilisateur voit : question 1. La rubrique Connexions garde ses boutons Tester, Annuler et Créer : ils portent sur la fiche d'une connexion, pas sur la fenêtre.

**La fenêtre.** A **(R)** : une fenêtre Windows à part (une deuxième fenêtre Tauri), une seule à la fois, comme le dit la spec générale ; la fenêtre des fichiers reste utilisable à côté, et un changement s'y voit tout de suite. B : un panneau par-dessus la fenêtre des fichiers ; plus simple, mais il cache ce qu'on règle (le thème, les colonnes, les touches de la barre).

**Les schémas de raccourcis.** A **(R)** : un schéma est une table de base (Hold, Explorateur) ; les changements de l'utilisateur se posent dessus et se gardent à part. Changer de schéma demande quoi faire de ses changements. B : un schéma est une copie complète que l'on modifie ; plus simple à écrire, mais revenir au schéma d'origine perd tout. A garde le `keymap` d'aujourd'hui tel quel : c'est déjà une liste de changements sur une table de base.

## La fenêtre

Maquette : `General.dc.html`, et chaque écran de la toile (le composant `Parametres.dc.html`, une scène par écran).

- Elle s'ouvre par le bouton engrenage de la barre de titre de la fenêtre des fichiers (à ajouter : il n'y est pas au 0.5.0), par `Ctrl ,`, et par le menu contextuel du fond de la barre de titre **(R)**. Une deuxième demande ramène la fenêtre déjà ouverte au premier plan.
- Taille 1280 × 800 au premier lancement, au centre de l'écran de la fenêtre des fichiers ; sa place et sa taille se gardent (`settingsWindow` dans `settings.json`). Minimum 960 × 640. Pas de bouton Agrandir.
- Barre de titre : engrenage, « Paramètres », « Fichiers », Réduire, Fermer. Échap ferme la fenêtre, sauf pendant une saisie de touche ou dans un dialogue.
- À gauche, « Chercher un réglage » puis les rubriques : Général, Affichage, Volets et onglets, Favoris, Raccourcis clavier, Copies, Recherche et index, Ligne de commande, Archives, Visionneuse. Connexions viendra entre Favoris et Raccourcis clavier ; sa maquette la place après Volets et onglets, la rubrique Favoris n'existant pas encore quand elle a été dessinée.
- Une rubrique montre un compteur quand il dit quelque chose : « 2 modifiés » sous Raccourcis clavier.
- Clavier : ↑ ↓ dans la liste des rubriques, Tab passe au contenu, `Ctrl Tab` et `Ctrl Maj Tab` changent de rubrique de partout, `Ctrl F` va dans « Chercher un réglage ». Chaque contrôle a son focus visible (contour corail).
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
- La carte Total Commander a trois états : trouvé (chemin et date de lecture, « Importer… »), déjà importé (date, « Annuler l'import », « Importer à nouveau… »), introuvable (« Choisir wincmd.ini… »).

### Affichage (`Affichage.dc.html`)

| Réglage | Choix | Clé | D'où |
|---|---|---|---|
| Taille du texte | Petite · Normale · Grande | `display.textSize` | les touches `Ctrl =`, `Ctrl -`, `Ctrl 0` de `docs/shortcuts.md` |
| Fichiers cachés et système | interrupteur | `showHidden` (existe) | lot 1 (`Ctrl H`) |
| Colonnes | Nom (fixe), Ext., Taille, Modifié, Attributs ; cochées, dans l'ordre | `display.columns` | import des colonnes de Total Commander ; **nouveau** : Attributs et l'ordre |
| Couleurs des fichiers | règles masque → couleur, la première qui va ; interrupteur | `display.colorRules` | import des couleurs de Total Commander ; **nouveau** |

- Colonnes : Nom ne se décoche pas. Ext. décochée met l'extension dans le Nom, comme l'Explorateur. Les largeurs se règlent dans le volet, en tirant l'en-tête, et se gardent dans la même clé. Attributs (L C S A) est la seule colonne nouvelle, parce que Total Commander la montre par défaut et que le listage lit déjà les attributs ; Créé est l'autre candidate **(R)**.
- Couleurs : une règle = un ou plusieurs masques (`*.exe *.msi`) ou un attribut (caché, système, compressé), une couleur, un nom. « Ajouter une règle » et « Modifier… » ouvrent un petit dialogue (masques, attribut, couleur parmi les pastilles ou en hexadécimal) **(R)** : non dessiné, il reprend les champs de la ligne. La couleur s'applique au nom, pas au fond de la ligne ; le curseur et les fichiers marqués gardent l'accent. Défaut : aucune règle, interrupteur éteint.

### Volets et onglets (`Volets.dc.html`)

| Réglage | Choix | Clé | D'où |
|---|---|---|---|
| Vue d'un nouvel onglet | Détails · Icônes | `panes.newTabView` | lot 1 (vue par volet) |
| Tri d'un nouvel onglet | Nom, Ext., Date, Taille ; croissant ou décroissant | `panes.newTabSort` | lot 1 |
| Nouvel onglet (`Ctrl T`) | Sur le même dossier · Sur le dossier personnel | `panes.newTabPath` | lot 1 |
| Position | Après l'onglet actif · À la fin | `panes.newTabAt` | lot 1 |
| Barre des touches de fonction | interrupteur | `functionBar` (existe) | lot 2 (« une option à l'écran viendra avec Paramètres ») |
| Une lettre seule | Va dans la ligne de commande · Saute au nom | `letters` (existe) | lot 2 |

### Favoris (`Favoris.dc.html`)

Le lot 2 a renvoyé ici « Modifier les favoris… » : aujourd'hui les groupes ne s'écrivent qu'à la main.

- Un arbre : favoris (dossier jaune, nom, chemin en Geist Mono) et groupes (chevron, nom, « 3 favoris »), sur plusieurs niveaux, dans l'ordre du menu de l'étoile.
- Glisser pour ranger ou pour mettre dans un groupe ; `Alt ↑` `Alt ↓` déplacent la ligne au clavier, `Alt →` la met dans le groupe du dessus, `Alt ←` la sort de son groupe. F2 renomme, Suppr retire (un groupe non vide demande confirmation et dit combien de favoris il contient).
- Sous l'arbre : « Ajouter un dossier… » (sélecteur de dossier de Windows), « Nouveau groupe », « Ajouter le dossier du volet » (celui du volet actif de la fenêtre des fichiers).
- Sous la liste, la fiche du favori choisi : Nom, Dossier (champ et Parcourir…). Un chemin qui n'existe plus est écrit en gris italique avec « introuvable » ; il reste dans la liste.
- La lettre soulignée du menu reste choisie par Hold (la première lettre libre du nom ; `a` et `r` réservées au premier niveau), comme au lot 2 : pas de touche à saisir.
- Pas de séparateurs : `favorites.rs` n'en a pas. Ceux de Total Commander sont ignorés à l'import (question 11).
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

- Cocher un lecteur lance sa construction tout de suite (l'état se voit dans Ctrl F, comme au lot 5) ; décocher le retire de l'index et libère sa mémoire.
- Une exclusion se donne par nom (`node_modules`, partout) ou par chemin (`D:\Projets\archives-2019`, ce dossier) ; le dossier exclu reste trouvable, comme au lot 5.

### Ligne de commande (`Commande.dc.html`)

| Réglage | Choix | Clé | D'où |
|---|---|---|---|
| Ligne de commande | interrupteur (affichée sous les volets) | `commandLine.visible` | spec générale **(R)** |
| Terminal (`Ctrl Alt T`) | Terminal Windows, ou la console ; PowerShell 7, Windows PowerShell, Invite de commandes, une distribution WSL | `commandLine.terminal` | `docs/shortcuts.md` (« Ouvrir un terminal ici ») |
| Historique | 50 dernières commandes ; Effacer | `commandHistory` (existe) | lot 2 |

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

Maquettes : `Raccourcis`, `RaccourcisClair`, `Saisie`, `Conflit`, `Reservee`, `Filtre`, `Vide`, `Schema`, `Exporte`, `Importer`, `Notes`. Elles reprennent l'écran de la maquette générale (`canvas/Raccourcis.dc.html`), avec trois différences : plus de boutons Annuler et Appliquer, des schémas Hold et Explorateur (le schéma « Total Commander » de la maquette générale est le schéma Hold), et l'import de Total Commander déplacé dans Général, parce qu'il reprend bien plus que des touches.

### La liste

- Les 128 actions de `docs/shortcuts.md` (nombre vérifié par le test `shortcuts_md_counts_its_actions`), rangées dans ses 11 catégories : Navigation 20, Onglets 9, Sélection 9, Fichiers 24, Archives 4, Affichage 17, Recherche 15, Ligne de commande 7, Copies 4, Aperçu 11, Fenêtre et outils 8. La spec générale (106) et `docs/features.md` (117) sont corrigés. Le libellé, la catégorie et l'ordre viennent d'un catalogue sorti du test vers `hold-core` (étude, § 2), envoyé aux vues : pas de copie à la main côté TypeScript.
- Les touches fixes des vues (Échap et Entrée des dialogues, flèches des menus, touches d'édition de la ligne de commande) ne sont ni montrées ni modifiables (question 9).
- Une action annoncée par `docs/shortcuts.md` mais pas encore codée (palette de commandes, nouvelle fenêtre, aide, menu principal) apparaît avec ses touches, son libellé en gris secondaire (`--ink2`), ses cellules non cliquables, et « Pas encore dans Hold » au survol **(R)** ; non dessiné dans la toile. L'action `Paramètres` (`Ctrl ,`) est codée au lot 6.
- Colonnes : Action, Raccourci, Autre combinaison, et le bouton Rétablir de la ligne (grisé quand la ligne n'est pas modifiée). Une action modifiée porte un point corail après son nom.
- Au-dessus : « Rechercher une action ou une touche », le schéma, « + 2 changements », le nombre d'actions, puis les catégories en pastilles (Tout, puis chacune avec son nombre).
- Rechercher : par mot de l'action (« onglet », « copier »), ou par touche avec le bouton « Par touche » du champ, puis la combinaison pressée (`Filtre.dc.html` : F5 trouve aussi Maj F5, Ctrl Maj F5 et Alt F5). Rien trouvé : « Aucune action ne correspond à « … ». » et une phrase d'aide (`Vide.dc.html`).

### Changer une touche

- Un clic sur une combinaison (ou Entrée sur la ligne) passe la cellule en saisie : « Appuyez sur la combinaison… », contour corail (`Saisie.dc.html`). Échap annule, Retour arrière retire la combinaison (l'action devient « Non attribué »), toute autre combinaison la remplace. Un clic sur « Autre combinaison » fait de même pour la deuxième.
- Une combinaison libre est prise tout de suite, enregistrée, et la ligne du bas le dit avec Annuler.
- **Conflit** (`Conflit.dc.html`) : la combinaison sert déjà à une autre action dans un contexte qui recoupe celui-ci (les contextes viennent de `Action::contexts()` : liste, ligne de commande, fenêtre de copie, aperçu, visionneuse, recherche). Un bandeau sous la ligne : « Alt ↓ est déjà pris par « Historique des dossiers ». » et trois boutons : **Prendre la touche** (l'autre action la perd), **Échanger** (l'autre action reçoit l'ancienne combinaison de celle-ci ; absent si celle-ci n'en avait pas), **Annuler**. L'autre ligne, si elle est visible, a sa touche entourée d'ambre. Rien n'est enregistré avant un choix.
- La même combinaison dans des contextes qui ne se recoupent pas (Entrée dans la liste et dans l'aperçu) n'est pas un conflit.
- **Combinaisons refusées** (`Reservee.dc.html`) : celles que Windows garde (toute combinaison avec la touche Windows, `Ctrl Alt Suppr`, `Alt Tab`, `Ctrl Échap`, `Alt Échap`, `Ctrl Maj Échap`, `Impr écran`), et une touche seule qui écrit un caractère dans la liste, parce que les lettres seules vont dans la ligne de commande ou le saut rapide. `Alt F4` reste à Quitter et ne se donne pas à une autre action (ADR 0004). Une troisième combinaison pour une même action n'est pas possible : il n'y a que deux cellules. Bandeau : « Windows garde Win E pour lui. » avec Réessayer et Annuler.
- Les touches à paramètre (`Alt 1…9` pour les onglets, `Ctrl Alt lettre` pour le saut rapide) se changent en bloc : on choisit le modificateur, pas chaque touche **(R)**.

### Les schémas (`Schema.dc.html`)

- **Hold** : la table de Total Commander d'aujourd'hui, celle de `docs/shortcuts.md`. C'est le défaut.
- **Explorateur** : la table Hold, avec les touches de l'Explorateur de Windows là où elles diffèrent :

  | Action | Hold | Explorateur |
  |---|---|---|
  | Actualiser | `Ctrl R` | `F5`, `Ctrl R` |
  | Copier vers l'autre volet | `F5` | non attribuée (Ctrl C, Ctrl V et la barre restent) |
  | Précédent dans l'historique | `Alt ←` | `Alt ←`, `Retour arrière` |
  | Dossier parent | `Retour arrière`, `Ctrl PgPréc` | `Alt ↑`, `Ctrl PgPréc` |
  | Nouveau dossier | `F7` | `Ctrl Maj N`, `F7` |
  | Modifier le chemin | `Ctrl L` | `Ctrl L`, `Alt D` |

  F2 renomme déjà dans les deux (lot 5, décision 14). La barre des touches de fonction suit le schéma : en Explorateur, son F5 dit « Actualiser ». Cette table devient une troisième colonne « Explorateur » dans les tableaux de `docs/shortcuts.md` (vide = comme Hold, `—` = sans touche), vérifiée par un test comme la colonne Hold (étude, § 2). Elle se vérifie action par action contre l'Explorateur de Windows 11 au moment de l'écrire.
- Choisir Explorateur ne change pas `letters` : une lettre seule va toujours où la rubrique Volets et onglets le dit **(R)**.
- **L'import de Total Commander n'est pas un schéma** : le schéma Hold a déjà les touches de Total Commander, l'import y pose des changements (étude, § 2). L'ADR 0004, qui parle d'un schéma « import », et la maquette générale, qui en montre trois, sont corrigées.
- Les changements de l'utilisateur se gardent à part et se posent sur le schéma choisi. Changer de schéma avec des changements ouvre un dialogue : « Passer au schéma Explorateur ? », ce que le schéma change, « Vos 2 changements » et leur liste, puis Annuler, Les abandonner, **Les garder**. Un changement gardé qui entre en conflit avec le nouveau schéma l'emporte, et la ligne du bas dit combien de touches du schéma il a déplacées.
- « Tout rétablir » efface les changements et garde le schéma.

### Exporter et importer (`Exporte.dc.html`, `Importer.dc.html`)

- **Exporter…** ouvre le dialogue Enregistrer de Windows (`hold-raccourcis.json` dans Documents) ; la ligne du bas confirme : « Exporté dans D:\Sauvegardes\hold-raccourcis.json : schéma Hold et 2 changements. »
- Le fichier : `{ "format": "hold-keymap", "version": 1, "exportedBy": "0.6.0", "scheme": "hold", "keymap": [ … ] }`, où `keymap` a exactement la forme de la clé de `settings.json`, avec les mêmes règles et les mêmes notes. Il se lit et s'écrit à la main.
- **Importer…** ouvre le dialogue Ouvrir de Windows (le fichier est lu hors du fil de la fenêtre), puis un aperçu : le fichier (et « Autre fichier… »), le schéma, le nombre de changements et ceux qui sont nouveaux, les touches qu'ils prennent à une autre action (en ambre), ce qui est ignoré (action inconnue de cette version, touche invalide). « Importer » remplace les changements actuels par ceux du fichier ; Annuler ne change rien.
- Un `wincmd.ini` choisi ici n'est pas lu comme un fichier de raccourcis : l'aperçu propose « Importer depuis Total Commander » à la place.

## Import de Total Commander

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

Une touche de Total Commander dont la commande n'a pas d'équivalent laisse la touche à l'action de Hold qui l'a (question 13).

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

Les clés existantes ne changent pas (`showHidden`, `session`, `window`, `keymap`, `letters`, `functionBar`, `editor`, `commandHistory`, `favorites`, `searchHistory`, `indexDrives`, `advancedNames`). Les nouvelles ont toutes une valeur par défaut : un fichier du 0.5.0 se lit tel quel, et la version reste 2 tant qu'aucune clé ne change de sens (règle de `schema.rs`).

```json
{
  "version": 2,
  "theme": "berth",
  "accent": null,
  "startup": { "tabs": "restore", "panes": "last" },
  "settingsWindow": { "x": 320, "y": 140, "width": 1280, "height": 800 },
  "display": {
    "textSize": "normal",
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

## Questions ouvertes

Les miennes et les 11 points de l'étude technique (§ « Points à faire trancher par jde »), fusionnés. Chacune a une recommandation ; « étude n » renvoie au point de dev-back.

1. **Enregistrer** (étude 4). Recommandé (design) : chaque changement enregistré aussitôt, Annuler dans la ligne du bas, comme Windows 11 et Berth. L'étude recommande les boutons Annuler et Appliquer de la maquette générale, avec un brouillon tenu par `Core`. La maquette est dessinée pour la première ; la seconde remet un pied Annuler / Appliquer et demande quoi faire des changements quand on ferme.
2. **Fenêtre à part.** Recommandé : une deuxième fenêtre Windows, la fenêtre des fichiers restant visible. Ou un panneau par-dessus la fenêtre des fichiers.
3. **`settings.json` modifié à la main pendant que Hold tourne** (étude 3). Recommandé : relu et appliqué ; un fichier devenu invalide n'est pas écrasé et un bandeau le dit. Ou garder la règle d'aujourd'hui : on ne le modifie que Hold fermé.
4. **Schémas** (étude 1). Recommandé : deux, Hold et Explorateur ; l'import de Total Commander pose des changements sur Hold, ce n'est pas un schéma. Ou trois, comme la maquette générale (« Berth, Total Commander, Explorateur »).
5. **Changer de schéma** (étude 2). Recommandé : demander, avec « Les garder » par défaut ; la table Explorateur écrite dans cette spec puis en colonne de `docs/shortcuts.md` ; Explorateur ne change pas où vont les lettres seules. Ou les changements se perdent à chaque changement de schéma.
6. **Explorateur et F5.** Recommandé : F5 actualise, « Copier vers l'autre volet » n'a plus de touche (Ctrl C, Ctrl V et la barre restent). Ou F5 garde la copie, et le schéma ne change que les touches sans conflit.
7. **Colonnes et couleurs** (étude 5). Hold n'a pas ces réglages ; l'import ne peut les reprendre que s'ils sont créés. Recommandé : les créer au lot 6 (Affichage : colonnes réglables avec Attributs pour seule colonne nouvelle, règles de couleur par masque), l'import des couleurs décoché par défaut ; deux PR de plus. Ou les laisser hors du lot, et l'import le dit (« Colonnes et couleurs : pas encore dans Hold »).
8. **« N'agir que dans un contexte »** (étude 6), le troisième choix d'un conflit dans la maquette générale. Recommandé : le retirer, le contexte est fixé par l'action ; la maquette du lot 6 ne l'a plus. Ou ajouter un champ `context` aux changements.
9. **Touches fixes** (étude 7) : Échap, Entrée des dialogues, flèches des menus, édition de la ligne de commande. Recommandé : ni montrées ni modifiables. Ou les montrer en lecture seule.
10. **Favoris importés** (étude 8). Recommandé : dans un groupe « Total Commander ». Ou à la place des favoris de Hold.
11. **Séparateurs des favoris.** Recommandé : ignorés à l'import, Hold n'en a pas. Ou ajouter des séparateurs aux favoris.
12. **Onglets importés** (étude 10). Recommandé : ajoutés après les onglets ouverts, et deux volets si Total Commander en avait deux. Ou ils remplacent les onglets ouverts.
13. **Touche de Total Commander sans équivalent** (étude 9). Recommandé : laissée à l'action de Hold qui l'a. Ou libérée.
14. **Copies : vitesse et vérification.** Recommandé : au lot 6, comme le lot 3 l'avait dit. Ou hors du lot (elles ajoutent un comportement à la copie), en gardant les choix de suppression.
15. **Nombre d'actions** (étude 11). Recommandé : 128, celui de `docs/shortcuts.md` vérifié par test, reporté dans la spec générale et `docs/features.md`. Rien à trancher sinon que les actions annoncées mais pas codées apparaissent grisées.
