# Lot 8 de Hold

Date : 2026-12-25 · État : **à relire** par pilot-lead, puis coord avant tout code. Le propriétaire a délégué les décisions de ce lot à Ledge (coord) : « Développe tout en toute autonomie, que ledge prenne les décisions à ma place et fournis ces décisions dans le livrable ». Les maquettes lui sont montrées au fur et à mesure, sans bloquer le travail : s'il réagit, sa remarque passe avant le code de l'écran concerné.

**Maquettes :** [`docs/mockups/lot-8/index.html`](../mockups/lot-8/index.html), qui s'ouvre dans un navigateur, avec les captures claires et, depuis le complément de la troisième fournée, sombres dans [`docs/mockups/lot-8/captures/`](../mockups/lot-8/captures/).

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

## Partie 1 : l'usage quotidien

Les textes entre guillemets sont ceux de l'écran. Les maquettes font foi pour la mise en page ; ce qui suit fait foi pour le comportement.

### Renommage multiple (Ctrl M)

- **Ce qu'il prend.** Les entrées marquées du volet actif, sinon celle du curseur. Dans une archive, dans des résultats de recherche ou sur `..`, Ctrl M est refusé dans la ligne d'alerte : « Pas de renommage multiple ici. »
- **La fenêtre « Renommage multiple ».** À gauche, le masque du nom (`[N]` au départ) et celui de l'extension (`[E]`) ; dessous, les boutons qui insèrent `[N]`, `[N1-3]`, `[E]`, `[C]`, `[P]`, `[A]`, `[M]`, `[J]`. Puis « Chercher » et « Remplacer par » (avec les cases « Majuscules et minuscules différentes » et « Expression régulière »), la casse (« Ne rien changer », « minuscules », « MAJUSCULES », « Première lettre en majuscule ») et le compteur (début, pas, chiffres). À droite, la liste : ancien nom, nouveau nom, et le refus éventuel sur la ligne.
- **Les masques.** `[N]` le nom sans extension, `[N1-3]` ses caractères 1 à 3, `[E]` l'extension, `[C]` le compteur, `[P]` le nom du dossier parent, `[A]`, `[M]`, `[J]` l'année, le mois et le jour de la date de modification. `[Y]` et `[D]` de Total Commander sont acceptés en silence (décision 9).
- **En tapant.** Les nouveaux noms se recalculent à chaque touche. La ligne du bas dit « 6 fichiers changeront de nom. Ctrl Z défait le tout. » (« 5 fichiers changeront de nom, 1 garde le sien. Ctrl Z défait le tout. » quand un nom ne change pas), ou, s'il y a des refus, « 2 noms refusés : rien ne sera renommé tant qu'il en reste. » (décision 38). Le bouton « Renommer » est grisé tant qu'il reste un refus (décision 10), ou quand aucun nom ne change (« Aucun nom ne change. »).
- **Les refus, ligne à ligne :**
  - « Le nom serait vide. »
  - « Windows refuse le caractère « : » dans un nom. »
  - « Windows refuse un nom qui finit par un point ou une espace. »
  - « Windows réserve ce nom (CON, PRN, AUX, NUL, COM1…). »
  - « Un autre fichier recevrait ce nom. » (deux nouveaux noms égaux, sans tenir compte de la casse)
  - « Ce nom existe déjà dans le dossier. » (un fichier hors de la sélection)
  - « Le nom dépasse 255 caractères. » (la limite de Windows, comptée en unités UTF-16)
  - « Expression régulière invalide : … », quand la case « Expression régulière » de « Chercher » est cochée
- **Valider.** Entrée ou « Renommer ». Les renommages se font dans un ordre qui permet les échanges (`a`→`b`, `b`→`a`) par des noms temporaires. Ctrl Z défait tout le renommage d'un coup. Échap ferme sans rien faire.
- **Pendant le renommage.** Si Windows refuse un fichier en cours de route (fichier ouvert ailleurs, droits), ce qui est déjà renommé est remis comme avant, et la ligne d'alerte dit « « rapport.docx » est ouvert dans un autre programme : rien n'est renommé. »
- F2 et Maj F6 ne changent pas (décision 11).

### Comparer et synchroniser (Maj F2, Ctrl Maj S)

La variante B, validée par la propriétaire (décision 18).

- **Ouvrir.** Maj F2 ou Ctrl Maj S ouvrent « Comparer les dossiers » sur les dossiers des deux volets. Dans une archive ou des résultats de recherche : « Comparer marche entre deux dossiers. »
- **Les options**, en haut : « Sous-dossiers », « Par contenu (plus lent) », « Ignorer la date », « Asymétrique : à droite, supprimer ce qui manque à gauche » (décochée au départ, décision 19). Elles se retiennent d'une ouverture à l'autre, sauf « Asymétrique », qui revient décochée à chaque fois.
- **La liste.** Une ligne par nom, la gauche et la droite face à face (nom, taille, date), le signe au milieu :
  - `→` copier vers la droite (manque à droite, ou plus récent à gauche) ;
  - `←` copier vers la gauche ;
  - `≠` même date, tailles ou contenus différents : aucun sens n'est choisi (décision 14), la ligne dit « Différents : cliquez pour choisir un sens » ;
  - `=` égaux ;
  - `×` en rouge : envoyé à la corbeille à droite (seulement en asymétrique).
  Un clic sur le signe fait tourner `→`, `←`, rien ; avec « Asymétrique », une ligne qui n'existe qu'à droite tourne entre `×` et rien.
  Les lignes vont par nom, la gauche et la droite interclassées comme dans Total Commander, dans l'ordre du tri par nom des volets : les dossiers d'abord, la casse ignorée, les nombres lus comme des nombres (`fichier2` avant `fichier10`). Les lignes d'un sous-dossier suivent celles de son dossier, et les sous-dossiers se parcourent eux aussi par nom (décision 142).
- **Les filtres**, au-dessus : `→`, `←`, `≠`, `=`, `×`, « Des deux côtés », « D'un seul côté ». Ils montrent ou cachent, ils ne changent pas ce qui sera fait.
- **Le bilan**, en bas : « 4 fichiers vers la droite (12,4 Mo), 1 vers la gauche (220 Ko). Rien n'est supprimé. » En asymétrique, la suppression est comptée à part : « Envoyer à la corbeille, à droite : 2 fichiers, 3,1 Mo. »
- **« Synchroniser… »** ouvre une confirmation qui liste ce qui sera copié dans chaque sens et, nom par nom, ce qui va à la corbeille (« Ils n'existent qu'à droite. Ctrl Z les rend. »). Le bouton dit « Synchroniser » ou « Synchroniser et supprimer 2 fichiers ». Les copies passent par la file des copies, avec ses questions habituelles ; la corbeille par celle du lot 3.
- **Un fichier remplacé** par une copie `→` ou `←` suit la règle du lot 3 pour « Remplacer » : l'ancien va à la corbeille quand elle le prend, sinon il est effacé. Ctrl Z sur la synchronisation envoie la copie à la corbeille et rend l'ancien depuis la corbeille (comportement du lot 3, test `undo_redo_each_kind` de `hold-core/src/state/undo_tests.rs`). Un ancien que la corbeille n'a pas pris (lecteur réseau, par exemple) ne revient pas. **À vérifier par dev-rust dans la PR 5** : que les remplacements de la synchronisation passent par ce même chemin que « Remplacer », et ce que la confirmation peut dire d'avance d'un lecteur sans corbeille.
- **« Marquer dans les volets »** ferme la fenêtre et marque, de chaque côté, ce qui serait copié vers l'autre côté. F5 copie ensuite les marques.
- **Le calcul** se fait hors du fil de la fenêtre. Pendant les sous-dossiers ou le contenu : « Comparaison… 1 240 fichiers lus », avec « Arrêter ». Un dossier illisible a sa ligne : « Accès refusé : comparé sans son contenu. »
- F3 sur une ligne ouvre chaque fichier dans la visionneuse. La différence ligne à ligne est reportée (décision 20).

### Utilisation du disque (Ctrl Maj U)

- **Ouvrir.** Ctrl Maj U mesure le dossier du curseur (ou le dossier courant sur `..`) et l'affiche dans l'autre volet, comme l'aperçu rapide (décision 15). Ctrl Maj U à nouveau, ou Échap dans ce volet, rend le volet tel qu'il était.
- **Ce qu'on voit.** En haut, le chemin, le total et « 12 480 fichiers, 312 dossiers ». Puis la carte des tailles, un rectangle par entrée, de la couleur de son type, le nom écrit quand il tient. Dessous, la liste triée de la plus grosse à la plus petite : nom, taille, part en pourcentage avec sa barre, nombre de fichiers.
- **Naviguer.** Un clic ou Entrée sur un dossier y entre, Retour arrière remonte, jusqu'au dossier mesuré. Ctrl PgPréc dans le volet de gauche va au dossier choisi.
- **Le calcul.** Il se fait à part, à basse priorité : les volets restent libres. La carte se remplit au fil du parcours, avec « Mesure… 4 200 fichiers » et « Arrêter ». Les jonctions et liens symboliques ne sont ni suivis ni comptés ; un dossier illisible est compté pour 0 et la ligne d'état dit « 3 dossiers illisibles : non comptés. »
- **La taille.** C'est la taille des fichiers, comme la colonne Taille. La place réelle sur le disque (compression, clusters) n'est pas montrée dans ce lot.
- Touche nouvelle (décision 16), à ajouter à `docs/shortcuts.md` avec la PR qui la code.

### Glisser-déposer

- **Dans Hold.** On glisse une ou plusieurs entrées (les marques si l'entrée glissée en fait partie, sinon elle seule) vers l'autre volet, un dossier d'un volet, un onglet, ou un lecteur ou un favori de la barre latérale.
- **Avec l'extérieur.** Vers l'Explorateur, le Bureau, un courriel ou tout programme qui accepte des fichiers ; et depuis eux vers Hold.
- **La règle** (décision 21) : même lecteur, déplacer ; autre lecteur, copier ; Ctrl copie, Maj déplace, Alt crée des raccourcis. L'image glissée dit « Copier dans Projets », « Déplacer dans Projets » ou « Créer des raccourcis dans Projets » ; le dossier visé prend un bord corail.
- **Ce qui est refusé**, et l'image dit pourquoi : déposer un dossier dans lui-même (« Un dossier ne va pas dans lui-même »), dans une archive en lecture seule (« Cette archive est en lecture seule. »), dans des résultats de recherche. Dans une archive modifiable, le lâcher copie toujours, jamais ne déplace (voir Partie 2).
- **Au lâcher.** La copie ou le déplacement part tout de suite dans la file des copies, sans la fenêtre de F5 (décision 22). Les conflits posent la question habituelle. Ctrl Z annule. La ligne d'alerte dit « Copie lancée : elle passe par la file des copies. Ctrl Z l'annule. »
- **Bouton droit** (décision 23) : au lâcher, le menu « Copier ici », « Déplacer ici », « Créer des raccourcis ici », « Annuler », le choix du bouton gauche en gras.
- **Depuis un programme qui n'envoie pas de fichiers** (du texte ou une image glissés depuis un navigateur) : c'est le même traitement que Coller (plus bas).
- **Échap** pendant le glisser annule sans rien faire.

### Créer un lien (Ctrl Maj F5)

- **Ce qu'il prend.** Les entrées marquées, sinon celle du curseur ; le lien va dans le dossier de l'autre volet.
- **La fenêtre « Créer un lien ».** La liste des noms qui seront créés (« budget-2027 - Raccourci.lnk »), puis quatre sortes, chacune avec une phrase :
  - « Raccourci (.lnk) », par défaut (décision 24) : « Un petit fichier qui ouvre l'original, comme les raccourcis du Bureau. Il marche partout, sans droits particuliers. »
  - « Lien symbolique » : « Les programmes voient l'original à cette place. Windows le permet en mode développeur ou avec les droits d'administrateur. »
  - « Jonction » : « Comme un lien symbolique, sans droits particuliers, mais pour un dossier seulement. »
  - « Lien physique » : « Un second nom pour le même fichier, sur le même lecteur. »
- **Grisés, avec la raison :** lien symbolique sans mode développeur ni droits (« Windows le refuse sans le mode développeur. ») ; jonction sur un fichier (« « budget-2027.xlsx » est un fichier. ») ; lien physique sur un dossier ou entre deux lecteurs (« « Photos » est un dossier, et le lien irait sur E: alors que l'original est sur D:. ») ; sur un lecteur qui n'est pas NTFS (« E: n'est pas en NTFS. »).
- **Les noms déjà pris** sont refusés ligne à ligne, comme pour le renommage : « 1 nom déjà pris : rien ne sera créé tant qu'il en reste. »
- **Valider.** « 3 raccourcis dans Association. Ctrl Z les retire. » Hold ne demande jamais d'élévation pour un lien.
- Alt au lâcher d'un glisser crée aussi des raccourcis `.lnk`, sans la fenêtre.

### Coller une image ou un texte (Ctrl V)

- **Quand.** Ctrl V dans un dossier, quand le presse-papiers n'a pas de fichiers mais un texte ou une image. S'il a des fichiers, Ctrl V colle les fichiers, comme depuis le lot 3.
- **Ordre** (décision 25) : le texte d'abord, puis l'image. Un texte devient un `.txt` en UTF-8 sans BOM, que le Bloc-notes de Windows 11 lit tel quel ; une image, un PNG.
- **Le nom.** « Texte collé 2026-12-25 11-40.txt » ou « Image collée 2026-12-25 11-40.png », écrit puis ouvert en renommage sur place, la partie avant l'extension sélectionnée. Entrée garde le nom, Échap aussi (le fichier reste). Un nom pris reçoit « (2) ».
- **Le menu** dit « Coller le texte » ou « Coller l'image » au lieu de « Coller ».
- Ctrl Z envoie le fichier collé à la corbeille. Dans une archive ou des résultats de recherche : « Pas de collage ici. »
- Rien dans le presse-papiers : « Le presse-papiers est vide. » ; un format que Hold ne sait pas écrire : « Le presse-papiers ne contient ni fichiers, ni texte, ni image. »

### Reprendre une copie coupée

- **Quand.** Au démarrage qui suit un arrêt de Hold pendant une copie (plantage, coupure de courant, session fermée), si le journal des copies en contient une inachevée.
- **Ce qu'on voit.** La fenêtre des copies s'ouvre, une carte par copie coupée : « F: → E:\Sauvegarde », « 812 sur 1 248 fichiers · coupée le 25/12 à 10:58 », « Reprendre » et « Abandonner ».
- **Reprendre** continue avec les choix déjà faits (conflits, remplacements), sans reposer les questions. Un fichier que le journal dit fini n'est pas recopié ; tout le reste est recopié par un nom temporaire, comme toujours. Chaque fichier est vérifié à la fin, recopié ou non. Un déplacement ne retire la source qu'après cette vérification.
- **Abandonner** garde ce qui est déjà copié, retire les fichiers temporaires `.holdpart` de la copie coupée et efface son entrée du journal.
- **Un disque absent** grise « Reprendre » et dit « F: n'est pas branché. » ; la carte reste jusqu'à ce qu'on abandonne ou qu'on branche le disque.
- Rien ne repart tout seul (décision 26).

## Partie 2 : l'aperçu, les onglets, les doublons, les archives, la conversion

La troisième fournée de maquettes (2026-12-25) les montre : aperçu vidéo et format non lu, ensembles d'onglets, doublons, plusieurs fenêtres, Convertir, colonne Git avec étiquettes et regroupement. La modification d'archive reprend les fenêtres existantes et n'a pas d'écran propre.

> **Note du 2026-12-25 (21:10Z), complément de la troisième fournée.** La propriétaire ne teste plus : les maquettes sont la seule référence visuelle des PR front. Pilot-lead valide ce complément à sa place (coord, 20:34Z ; décisions 100 à 111). Il ajoute les scènes 19 à 32 : la recherche de doublons en cours et sans résultat, l'aperçu d'un son, la lecture impossible et le fichier trop gros dans une archive, la fenêtre du nom d'un ensemble (nom libre, nom déjà pris), le dossier disparu à l'ouverture d'un ensemble, la liste des ensembles dans Paramètres (avec et sans ensemble), l'onglet lâché hors des fenêtres, la conversion d'une vidéo, une sélection sans format commun, la carte de conversion finie, « Git trop lent », « Regrouper par », les étiquettes dans Paramètres › Affichage. Chaque scène a sa capture en clair et en sombre (`*-clair.png`, `*-sombre.png`).

### La vidéo et le son dans l'aperçu (Ctrl Q, F3)

- **Comment** (décision 28). Hold ne recopie pas les décodeurs de rustyfiles (`rustdecoder`, `rf-player`), qui dessinent dans une fenêtre Windows à eux : l'aperçu est une page de la WebView. La vidéo et le son passent par les éléments `<video>` et `<audio>` de la WebView, nourris par le protocole `hold-view` (lecture par morceaux, sans charger le fichier entier). La WebView lit sans rien installer MP4 (H.264, AAC), WebM (VP8, VP9, AV1, Opus), MP3, M4A, WAV, Ogg et FLAC.
- **Ce qu'on voit.** L'image de la vidéo, ou pour un son la pochette s'il y en a une, sinon l'icône du type. Dessous : lecture et pause, la position (« 1:24 / 12:07 »), la barre qu'on clique pour aller ailleurs, le volume, muet. Les détails (durée, dimensions, codecs) restent sous l'aperçu, comme la carte des autres fichiers.
- **Rien ne démarre seul.** L'aperçu s'ouvre en pause, sur la première image : un curseur qui descend la liste ne doit jamais lancer du son. La lecture s'arrête quand le curseur quitte le fichier.
- **Les touches**, quand l'aperçu a le clavier : Espace lecture et pause, ← et → reculent et avancent de 5 secondes, M coupe le son. Dans les volets, ces touches gardent leur sens. Elles entrent dans `docs/shortcuts.md` (section Aperçu) avec la PR qui les code.
- **Un format que la WebView ne lit pas** (MKV en HEVC, AVI, WMV, MOV en ProRes…) : la carte des détails, avec « Cet aperçu ne lit pas ce format. Entrée l'ouvre avec le programme de Windows. »
- **Un fichier sur le réseau ou dans OneDrive en ligne seulement** se lit au fil de l'eau ; s'il ne vient pas, « Lecture impossible : le fichier ne répond pas. »
- **Dans une archive,** le fichier est d'abord extrait dans le dossier temporaire de Hold, comme pour les images, jusqu'à 512 Mo ; au-delà : « Trop gros pour l'aperçu dans une archive (2,1 Go). »

### Les onglets détachés (Ctrl N)

- **Plusieurs fenêtres** (décision 29). Ctrl N ouvre une nouvelle fenêtre de fichiers, sur le dossier de l'onglet actif. Glisser un onglet hors de la barre d'onglets en fait une nouvelle fenêtre ; le glisser sur la barre d'onglets d'une autre fenêtre l'y déplace.
- **Chaque fenêtre** a ses volets, ses onglets et son volet actif. Les réglages, les favoris, l'historique, la file des copies et l'index sont communs : l'indicateur de copie est dans chaque fenêtre.
- **Fermer.** Alt F4 ou × ferme la fenêtre et ses onglets ; la dernière fenêtre fermée quitte Hold. Maj T rouvre l'onglet fermé dans la fenêtre active.
- **La ligne de commande** (lot 7) : `hold.exe "<dossier>"` ouvre un onglet dans la dernière fenêtre active ; `hold.exe` seul la ramène devant. Hold reste une seule instance.
- **Au démarrage,** la session rouvre toutes les fenêtres, chacune à sa place, avec ses onglets.
- **Fenêtre Paramètres** : toujours une seule, quelle que soit la fenêtre d'où on l'ouvre.

### Les ensembles d'onglets

« Session » désigne déjà l'état rouvert au démarrage (lot 1). Les onglets enregistrés sous un nom s'appellent donc des **ensembles d'onglets** (décision 30).

- **Enregistrer.** Clic droit sur la barre d'onglets › « Enregistrer les onglets… », ou la palette. Un nom est demandé (« Projet Berth ») ; l'ensemble garde les deux volets de la fenêtre, leurs onglets (dossier, tri, vue, verrou) et l'onglet actif. Un nom déjà pris ne pose pas de seconde question : la fenêtre dit « Un ensemble porte déjà ce nom : il sera remplacé. » et le bouton « Enregistrer » devient « Remplacer » (décision 103).
- **Ouvrir.** Clic droit sur la barre d'onglets › « Ouvrir un ensemble d'onglets », qui liste les ensembles par nom, ou la palette. L'ensemble remplace les onglets de la fenêtre active. Ceux qu'il remplace sont gardés sous l'ensemble « Avant l'ouverture », réécrit à chaque ouverture : rien n'est perdu.
- **Un dossier qui n'existe plus** ouvre son onglet sur le plus proche parent qui existe, avec la ligne d'alerte « D:\Archives\2025 n'existe plus : ouvert sur D:\Archives. »
- **Gérer.** Paramètres › Volets et onglets reçoit une liste « Ensembles d'onglets » : renommer, supprimer (décision 104). Renommer vers un nom déjà pris, sans tenir compte de la casse, est refusé dans la ligne : « Un ensemble porte déjà ce nom. » ; on reste en édition avec le texte tapé, rien n'est remplacé. « Avant l'ouverture » est toujours réservé, que cet ensemble existe ou non. Un nom vide : Entrée ne fait rien. Échap rend l'ancien nom.
- **Rangement.** Dans `settings.json`, à côté de la session (clé `tabSets`). Rien n'est écrit ailleurs.
- Pas de touche par défaut (Total Commander n'en a pas) ; les deux commandes sont dans Paramètres › Raccourcis clavier, à attribuer.

### Les doublons

- **Où** (décision 31). Dans l'utilisation du disque : le volet a un bouton « Chercher les doublons » au-dessus de la liste, et la palette a « Chercher les doublons ». La recherche porte sur le dossier mesuré, avec la mesure déjà faite.
- **Comment.** Les fichiers de même taille, puis une empreinte de leurs 64 premiers Ko, puis de leur contenu entier (BLAKE3). Deux noms d'un même fichier (lien physique) ne sont pas des doublons. Les fichiers OneDrive en ligne seulement ne sont pas lus. Taille minimale : 1 Mo par défaut, modifiable dans la ligne du haut.
- **Ce qu'on voit.** Un groupe par contenu, le plus gaspilleur d'abord : « 4 exemplaires de IMG_2041.jpg, 3,8 Mo chacun · 11,4 Mo à gagner ». Dans le groupe, chaque exemplaire avec son dossier et sa date.
- **Agir.** Espace marque un exemplaire ; « Marquer tous sauf le plus ancien » et « … sauf le plus récent » marquent chaque groupe. F8 envoie les marques à la corbeille, après la confirmation habituelle. Marquer tous les exemplaires d'un groupe est refusé : « Gardez au moins un exemplaire de IMG_2041.jpg. » Ctrl Z les rend.
- **Dossiers protégés.** Dans les dossiers de Windows et des programmes (les dossiers connus `Windows`, `ProgramFiles` et `ProgramFilesX86`, lus là où Windows les a mis, sur n'importe quel lecteur), les doublons sont montrés mais pas marquables : « Fichier de Windows ou d'un programme : à laisser. »
- **Le calcul** se fait à part, avec « Lecture… 1,2 Go sur 8,4 Go » et « Arrêter ». Un fichier illisible est sauté et compté : « 3 fichiers illisibles : sautés. »

### Modifier une archive

- **Formats modifiables** : zip, 7z, tar, tar.gz, tar.zst, tar.xz, tar.bz2. En lecture seule : RAR, ISO, les fichiers compressés seuls (`.gz`, `.xz`…), les volumes `.001`. Leur ligne d'état dit toujours « archive rar, lecture seule ».
- **Les gestes sont ceux des dossiers** : F5 et le glisser copient dans l'archive ouverte dans l'autre volet ; F7 y crée un dossier ; Maj F6 et F2 renomment ; F8 supprime. F6 depuis une archive vers un dossier extrait puis retire de l'archive, après confirmation. Un déplacement vers une archive est refusé : on copie, puis on supprime.
- **Ce qui se passe.** L'archive est réécrite à côté (`nom.zip.part`), puis remplace l'ancienne d'un coup : un arrêt au milieu laisse l'archive d'avant intacte. Les entrées non touchées sont recopiées telles quelles. La réécriture passe par la file des copies, avec sa progression : « Mise à jour de photos.zip ».
- **Pas de corbeille dans une archive.** F8 dans une archive demande toujours : « Supprimer 3 éléments de photos.zip ? Ils ne vont pas à la corbeille. » Ctrl Z ne défait pas une modification d'archive (décision 32).
- **Une archive chiffrée** reste chiffrée : le mot de passe est demandé une fois, comme pour l'extraire ; les ajouts sont chiffrés avec lui.
- **Alt F5** dans une archive reste refusé : on compresse depuis un dossier.

### La conversion

Le périmètre proposé par Ledge est **accepté par coord** tel quel (décision 17, 2026-12-25 11:44Z).

- **L'usage visé.** Changer le format d'un fichier pour qu'un autre programme ou une autre personne le lise : alléger des photos pour un courriel, lire un HEIC de téléphone, tirer le son d'une vidéo, ouvrir un tableau sans Excel. Ce n'est ni un éditeur d'images ni un montage vidéo.
- **Ce que je propose de garder :**

  | Famille | Depuis | Vers | Options | Où ça tourne |
  |---|---|---|---|---|
  | Images | PNG, JPEG, WebP, AVIF, HEIC, GIF, BMP, TIFF, ICO, PSD, RAW d'appareil photo | PNG, JPEG, WebP, AVIF, ICO | qualité (90 par défaut), plus grand côté, garder ou retirer les métadonnées (EXIF) | Rust pur ; décodage HEIC, AVIF et RAW par Windows (WIC) |
  | Son | MP3, M4A (AAC, ALAC), FLAC, WAV, AIFF, Ogg, Opus | MP3, M4A, FLAC, WAV | débit (192 kbit/s), garder les étiquettes | FLAC et WAV en Rust ; MP3 et M4A par Media Foundation, dans un processus à part |
  | Vidéo | MP4, MOV, MKV, AVI, WMV, WebM, MPG, M2TS | MP4 (H.264), le son seul (M4A, MP3), GIF animé, une image (PNG) | qualité (basse, moyenne, haute), plus petit côté | Media Foundation, dans un processus à part |
  | Tableaux | XLSX, XLS, ODS, CSV, TSV | XLSX, CSV, ODS | séparateur point-virgule pour le CSV | Rust pur |
  | Images vers PDF | les images ci-dessus | un PDF, une image par page | — | Windows |

- **Ce que je propose de laisser :** les documents texte (DOCX, ODT, EPUB vers PDF) — rustyfiles le dit lui-même, la mise en page n'est pas gardée, et un PDF qui ne ressemble pas au document trompe ; JPEG XL, TIFF, GIF, BMP et QOI en sortie, rares pour l'usage visé ; HEVC et AV1 en sortie vidéo, qui dépendent d'encodeurs que Windows n'a pas toujours ; PDF vers images.
- **Le geste.** Clic droit › « Convertir… » sur les entrées marquées, ou la palette ; pas de touche par défaut (Total Commander n'en a pas), à attribuer dans Raccourcis clavier. La fenêtre « Convertir » montre le nombre de fichiers par famille, le format de sortie (seuls ceux qui conviennent à toute la sélection), les options de ce format, et la destination : le dossier de l'autre volet, par défaut.
- **Jamais de remplacement.** Un nom pris reçoit « (2) » ; l'original n'est jamais touché. La conversion passe par la file des copies, une carte « Conversion », avec « Arrêter ». Ctrl Z envoie les fichiers produits à la corbeille.
- **Refus et erreurs**, ligne à ligne dans la carte : « IMG_2041.heic : Windows ne sait pas lire ce HEIC (extension HEIF absente). », « film.mkv : pas d'encodeur H.264 dans ce Windows. », « Fichier protégé (DRM) : pas de conversion. »

### Colonne d'état Git, étiquettes de couleur, regroupement

**Dans le lot 8 à titre provisoire** (décision 33) : coord pose la question à la propriétaire. Si elle répond « hors du lot », cette section, ses PR et sa maquette sont retirées.

- **La colonne « Git ».** Dans un dossier suivi par Git, une colonne d'état s'ajoute aux colonnes de la vue Détails, masquée au départ (clic droit sur l'en-tête › « Git »). Un mot court par fichier : « modifié », « nouveau », « ajouté », « supprimé », « renommé », « en conflit », « ignoré » ; un dossier prend l'état le plus fort de ce qu'il contient. La ligne d'état du volet dit la branche et l'avance : « main · 2 ↑ 1 ↓ ».
- **Comment.** Hold lance le `git` de l'utilisateur (`status --porcelain=v2`), jamais une bibliothèque, hors du fil de la fenêtre, et rafraîchit quand le dossier change. Pas de Git installé, ou un dossier hors d'un dépôt : la colonne reste vide, sans message. Un dépôt énorme qui dépasse 3 secondes : « Git trop lent ici : état non montré »
- **Lecture seule.** Hold ne fait aucune commande Git qui écrit (ni commit, ni changement de branche) dans ce lot.
- **Les étiquettes de couleur.** Clic droit › « Étiquette » propose six couleurs nommées (« Rouge », « Orange », « Jaune », « Vert », « Bleu », « Violet ») et « Sans étiquette ». Une pastille de la couleur se met devant le nom ; plusieurs étiquettes sur un fichier donnent plusieurs pastilles. Les noms se changent dans Paramètres › Affichage (« Rouge » peut devenir « À relire »).
- **Où elles sont gardées.** Dans `%APPDATA%\Hold\tags.json`, par chemin. Hold n'écrit rien dans les fichiers, ni dans `desktop.ini`, ni dans le registre. Un fichier renommé ou déplacé dans Hold garde son étiquette ; renommé ailleurs, il la perd : la ligne d'état de Paramètres compte « 3 étiquettes sur des fichiers introuvables », avec « Les retirer ».
- **Le regroupement.** Clic droit sur le fond de la liste › « Regrouper par » : « Rien » (par défaut), « Type », « Date de modification » (« Aujourd'hui », « Hier », « Cette semaine », « Ce mois-ci », « Plus ancien »), « Taille » (« Vide », « Petit (< 1 Mo) », « Moyen (< 100 Mo) », « Gros »), « Étiquette », « État Git ». Chaque groupe a un en-tête avec son nombre d'éléments, qu'un clic replie. Le tri s'applique dans chaque groupe. Le regroupement est gardé par onglet, avec la session.
- **Clavier.** Le curseur passe d'un groupe à l'autre comme dans une liste ; `←` sur un en-tête le replie, `→` le déplie. Pas de nouvelle touche par défaut ; « Regrouper par » et « Étiquette » sont des actions à attribuer.

## Raccourcis

| Action | Touche | Note |
|---|---|---|
| Renommage multiple | `Ctrl M` | réservée dans `docs/shortcuts.md`, codée par sa PR |
| Comparer les dossiers | `Maj F2` | réservée ; ouvre la fenêtre B |
| Synchroniser les dossiers | `Ctrl Maj S` | réservée ; ouvre la même fenêtre |
| Utilisation du disque | `Ctrl Maj U` | **nouvelle** ; entre dans `docs/shortcuts.md` avec sa PR |
| Créer un lien | `Ctrl Maj F5` | réservée |
| Coller | `Ctrl V` | existe ; gagne le texte et l'image |
| Nouvelle fenêtre | `Ctrl N` | réservée |
| Enregistrer les onglets, Ouvrir un ensemble d'onglets, Chercher les doublons, Convertir, Regrouper par, Étiquette | — | nouvelles actions sans touche, à attribuer |
| Dans l'aperçu : lecture et pause, reculer et avancer de 5 s, muet | `Espace`, `←` `→`, `M` | touches de contexte |
| Dans Comparer : ouvrir chaque fichier | `F3` | touche de contexte |
| Dans les doublons : marquer, envoyer à la corbeille | `Espace`, `F8` | touches de contexte |

Chaque action nouvelle entre dans `docs/shortcuts.md`, le catalogue des raccourcis et le compte « N actions au total. » dans la PR qui la code : les tests `shortcuts_md_counts_its_actions` et `keymap_matches_shortcuts_md` comparent le fichier au code. Une action réservée qui devient codée sort de la liste de `is_coded`.

## Les erreurs de Windows

Elles sont dites dans la ligne d'alerte ou sur la ligne concernée, avec le nom du fichier, jamais avec un code seul.

| Cas | Où | Texte |
|---|---|---|
| Fichier ouvert dans un autre programme (`ERROR_SHARING_VIOLATION`) | renommage, archive, doublons | « « rapport.docx » est ouvert dans un autre programme. » ; le renommage multiple remet tout comme avant |
| Accès refusé (`ERROR_ACCESS_DENIED`) | partout | « Windows refuse l'accès à « Comptes ». » ; Comparer et la mesure comptent le dossier à part |
| Lien symbolique sans droits (`ERROR_PRIVILEGE_NOT_HELD`) | Créer un lien | grisé d'avance ; si Windows refuse quand même : « Windows refuse le lien symbolique sans le mode développeur. » |
| Lien physique entre deux lecteurs (`ERROR_NOT_SAME_DEVICE`) | Créer un lien | grisé d'avance |
| Lecteur sans NTFS (FAT32, exFAT) | liens symboliques, jonctions, liens physiques | grisé : « E: n'est pas en NTFS. » |
| Disque plein (`ERROR_DISK_FULL`) | glisser, coller, archive, conversion | la question habituelle de la file des copies ; l'archive d'avant reste intacte |
| Disque débranché en route | Comparer, mesure, doublons, reprise | « F: a été débranché. » ; le calcul s'arrête, ce qui est trouvé reste affiché |
| Réseau coupé | idem | « `\\nas\photos` ne répond plus. » |
| OneDrive en ligne seulement | mesure, doublons, Comparer par contenu | pas de téléchargement : compté par sa taille, non lu ; « 12 fichiers en ligne seulement : non lus. » |
| Archive abîmée | modifier une archive | « photos.zip est abîmée : rien n'y est écrit. » |
| Mauvais mot de passe | idem | la question du mot de passe revient, avec « Mot de passe incorrect. » |
| Encodeur ou codec absent (Media Foundation) | conversion, aperçu | sortie grisée dans la fenêtre Convertir : « Pas d'encodeur H.264 dans ce Windows. » ; l'aperçu montre la carte des détails |
| Programme qui refuse le dépôt | glisser vers l'extérieur | rien ne se passe, comme dans l'Explorateur ; aucun message |

## Sécurité

1. **Rien dans le registre ni dans le shell** (décision 4). Le glisser-déposer passe par OLE en mémoire (décision 27) ; les raccourcis et les liens sont des fichiers ; les ensembles d'onglets vont dans `settings.json`.
2. **Aucune élévation.** Hold ne demande jamais les droits d'administrateur pour un lien, un renommage, une comparaison ou une conversion.
3. **Ce qui arrive par le glisser ou le presse-papiers** n'est jamais lancé : des fichiers sont copiés, un texte ou une image écrits dans un fichier.
4. **Noms dans une archive.** Un nom avec `..`, un chemin absolu ou un caractère refusé par Windows est refusé à l'écriture comme il l'est à l'extraction.
5. **Les décodeurs de Windows** (Media Foundation, WIC) tournent dans un processus à part pour la conversion : un fichier piégé qui fait tomber le décodeur ne fait pas tomber Hold. L'aperçu vidéo reste dans la WebView, déjà isolée.
6. **Les doublons** ne proposent jamais de supprimer tous les exemplaires d'un groupe, ni un fichier de Windows ou d'un programme.
7. **Git** se lance sur des dépôts qu'on n'a pas écrits : comme rustyfiles (`git.rs`), Hold passe `core.fsmonitor=false`, `--no-optional-locks` et `protocol.allow=never`, et ne laisse aucun réglage du dépôt lancer un programme. Seul le `git` du PATH est lancé.

## Architecture

Le code de rustyfiles n'est pas compilé tel quel : Hold le recopie dans ses crates avec l'en-tête MIT (ADR 0002), et ses textes turcs deviennent des textes français de Hold.

| Fonction | Repris de rustyfiles | Où dans Hold |
|---|---|---|
| Renommage multiple | `rf-core/rename.rs` (validation, plan d'échanges sûr) ; les masques de Total Commander sont à écrire, rustyfiles a ses propres motifs | `hold-core` (masques, refus), `hold-engine` (exécution, retour arrière) |
| Comparer et synchroniser | `rf-core/panecompare.rs`, `treecompare.rs` | `hold-core` (lignes, signes, bilan), `hold-engine` (parcours, contenu), file des copies |
| Utilisation du disque | `rf-win/diskusage.rs` (arbre compact, parcours à basse priorité), `rf-core/treemap.rs` | `hold-win` (parcours), `hold-core` (vue), application (carte) |
| Doublons | `rf-win/duplicates.rs` (sur l'arbre de la mesure) | `hold-win`, `hold-engine` |
| Glisser-déposer | `rf-win/dnd.rs` | `hold-win` (OLE), `hold-core` (règle), application (images glissées) |
| Créer un lien | `rf-win/shortcut.rs` | `hold-win` |
| Coller | `rf-win/clipboard.rs` | `hold-win`, `hold-core` |
| Reprise | `fastcopy.rs` (`interrupted`, `resume`, `discard`), déjà repris en partie au lot 3 | `hold-win`, `hold-core` (cartes de la fenêtre des copies) |
| Vidéo et son | rien : la WebView | `hold-engine` (lecture par morceaux), protocole `hold-view` (requêtes `Range`), CSP `media-src`, application |
| Onglets détachés | rien | `hold-core` (un état par fenêtre), `src-tauri` (fenêtres), session en version 2 |
| Ensembles d'onglets | rien | `hold-core` (réglages), application |
| Modifier une archive | `rf-archive/edit.rs` (laissé de côté au lot 4) | `hold-archive`, `hold-engine` |
| Colonne Git | `rf-win/git.rs`, `git_program.rs` (le `git` de l'utilisateur, avec ses garde-fous) | `hold-win` (lancer `git`), `hold-core` (états, colonne) |
| Étiquettes, regroupement | `rf-core/tags.rs` (étiquettes en JSON) | `hold-core` (réglages, groupes), application |
| Conversion | `rf-convert`, `rf-win/convert*.rs` | un nouveau crate `hold-convert` (Rust pur, testé sous Linux) ; Media Foundation dans `hold-win`, appelé par un processus d'aide |

## Coûts

Le risque dit ce qui peut mal tourner, pas la difficulté seule.

| Fonction | PR | Risque | Pourquoi |
|---|---|---|---|
| Renommage multiple | 2 (back, front) | faible | code pur, testé sous Linux ; le retour arrière est le seul point délicat |
| Comparer et synchroniser | 3 (comparaison, fenêtre, suppression asymétrique) | moyen | la suppression ; la fenêtre est grande |
| Utilisation du disque | 2 | faible | parcours déjà connu (index, tailles de dossiers) |
| Doublons | 2 (back, front) | moyen | lit beaucoup le disque ; la corbeille en masse |
| Glisser-déposer | 2 (OLE et règle, geste) | élevé | OLE et la WebView se disputent le glisser ; ne se vérifie que sous Windows |
| Créer un lien | 2 (back, front) | faible | |
| Coller une image ou un texte | 1 | faible | |
| Reprise d'une copie coupée | 2 (back, front) | moyen | ne se vérifie qu'avec un vrai arrêt brutal |
| Vidéo et son dans l'aperçu | 2 (protocole par morceaux, lecteur) | moyen | les formats lus dépendent de la WebView |
| Onglets détachés | 3 (état par fenêtre, fenêtres, glisser d'onglet) | élevé | change le modèle « une fenêtre » de tout le cœur |
| Ensembles d'onglets | 2 (back, front) | faible | |
| Modifier une archive | 2 (back, gestes) | moyen | une réécriture ratée abîmerait l'archive : la `.part` l'évite |
| Colonne Git, étiquettes, regroupement | 3 (Git, étiquettes et groupes, vue) | moyen | lancer `git` sur un dépôt téléchargé : voir Sécurité |
| Conversion | 3 (images et tableaux, son et vidéo, fenêtre) | élevé | Media Foundation, processus d'aide, beaucoup de formats |

Soit 31 PR de code, plus le build de validation et la fiche de recette. L'ordre et les dépendances sont dans le plan, [`2026-12-25-hold-lot-8.md`](../plans/2026-12-25-hold-lot-8.md).

## Ce qui se vérifie où

- **Sous Linux** (CI) : les masques et les refus du renommage, l'ordre des échanges ; la comparaison et le bilan (faux arbres) ; la carte des tailles ; les groupes de doublons sur de faux fichiers ; la règle du glisser (lecteur, touches) ; les noms de Coller ; les ensembles d'onglets et la session en version 2 (lecture d'une version 1) ; l'état par fenêtre ; la modification d'archive (zip, 7z, tar, chiffrée, arrêt au milieu) ; la conversion des images et des tableaux ; les états Git sur un dépôt de test (`git` est dans la CI), les étiquettes qui suivent un renommage, les groupes ; les touches et `docs/shortcuts.md`.
- **Sous Windows** : le glisser avec l'Explorateur, le Bureau et Outlook, dans les deux sens ; les quatre sortes de liens, avec et sans mode développeur, NTFS et exFAT ; le presse-papiers de Word, Excel et d'une capture d'écran ; la reprise après un vrai arrêt brutal (processus tué pendant une copie) ; la vidéo et le son dans la WebView ; plusieurs fenêtres, la ligne de commande et la session ; la conversion par Media Foundation ; les doublons et la mesure sur un vrai disque, OneDrive en ligne seulement ; la colonne Git sans Git installé, sur un gros dépôt et sur un dépôt dans WSL ; les erreurs du tableau ci-dessus.
- **À la main** : une fiche de recette `docs/recette/lot-8.md` et les captures contre les maquettes. Les états non dessinés se vérifient contre les textes de cette spec.

## Questions restantes

Chacune a une recommandation ; pilot-lead tranche, ou coord quand il n'y en a pas de nette.

*Note du 2026-12-25 11:45Z : les questions 2 à 6 sont tranchées par pilot-lead comme recommandé (décisions 28 à 32). La question 1 est acceptée par coord telle quelle (décision 17). La question 7 entre dans le lot à titre provisoire, à confirmer par la propriétaire (décision 33).*

1. **Conversion (décision 17)**, pour coord : le périmètre proposé plus haut. Recommandé : images, son, vidéo vers MP4 H.264, son ou image, tableaux, images vers PDF ; pas les documents texte.
2. **L'aperçu vidéo par la WebView (décision 28).** Recommandé : la WebView, sans les décodeurs de rustyfiles. Écarté : recopier `rustdecoder` et dessiner dans une fenêtre posée sur la WebView, qui lirait tous les formats mais coûterait plusieurs PR de plus et un risque élevé.
3. **Plusieurs fenêtres (décision 29).** Recommandé : de vraies fenêtres, une seule instance. Écarté : garder une seule fenêtre et retirer les onglets détachés du lot.
4. **Le nom « ensembles d'onglets » (décision 30).** Recommandé. Écartés : « sessions » (déjà pris), « espaces de travail ».
5. **Les doublons dans l'utilisation du disque (décision 31).** Recommandé. Écarté : une fenêtre à part, ou un critère d'Alt F7.
6. **Pas de Ctrl Z dans une archive (décision 32).** Recommandé : une confirmation à chaque suppression. Écarté : garder une copie de l'archive d'avant, qui doublerait la place prise.
7. **« Colonne d'état Git, étiquettes de couleur, regroupement »**, classée au lot 8 dans `docs/features.md` mais absente de la feuille de route et du brief, pour coord : la retirer réduirait le « tout sauf la transparence » de la propriétaire. Recommandé : hors du lot 8, à reclasser plus tard par le propriétaire.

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
| 14 | Un fichier de même date mais de taille ou de contenu différents n'est jamais copié tout seul : en B, sa ligne porte `≠` et « Différents : cliquez pour choisir un sens » (en A, écartée, c'était « ? ») | Ledge (maquette) | Aucun des deux n'est sûrement le bon | Copier le plus gros | Remarque du propriétaire |
| 15 | L'utilisation du disque s'ouvre dans l'autre volet, comme l'aperçu rapide : une carte des tailles, puis la liste triée | Ledge (maquette) | Elle reste à côté du dossier qu'on mesure, sans fenêtre de plus | Une fenêtre à part ; la liste seule | Remarque du propriétaire |
| 16 | Ctrl Maj U ouvre l'utilisation du disque (touche nouvelle, libre) | Ledge | Total Commander n'a pas de touche pour cela ; « U » comme utilisation. Confirmé par pilot-lead (2026-12-25 11:06Z, comme recommandé). Elle entre dans `docs/shortcuts.md` avec la PR qui la code, car le test `shortcuts_md_counts_its_actions` compte les lignes de ce fichier contre les actions du code | Pas de touche | Elle se change dans Raccourcis clavier |
| 17 | Conversion : images (vers PNG, JPEG, WebP, AVIF, ICO), son (vers MP3, M4A, FLAC, WAV), vidéo (vers MP4 H.264, son seul, GIF, image), tableaux (vers XLSX, CSV, ODS), images vers PDF ; pas les documents texte. Jamais de remplacement, par la file des copies (voir « La conversion ») | Ledge (design-ux). **Acceptée par coord** telle quelle (2026-12-25 11:44Z, ec2b3097) | L'usage visé : changer de format pour qu'un autre lise le fichier. Les documents texte perdent leur mise en page | Tout `rf-convert` ; les documents texte vers PDF ; HEVC et AV1 en sortie | Coord ou le propriétaire ajoute ou retire une famille |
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
| 28 | La vidéo et le son de l'aperçu passent par la WebView (`<video>`, `<audio>`, protocole `hold-view` par morceaux), sans recopier `rustdecoder` ni `rf-player`. Un format qu'elle ne lit pas montre la carte des détails et « Entrée l'ouvre avec le programme de Windows ». L'aperçu s'ouvre en pause | Ledge (design-ux). Confirmée par pilot-lead (2026-12-25 11:45Z, comme recommandé) | L'aperçu est une page de la WebView ; les lecteurs de rustyfiles dessinent dans une fenêtre Windows. Un curseur qui descend la liste ne doit jamais lancer du son | Recopier `rustdecoder` et poser sa fenêtre sur la WebView : tous les formats, mais plusieurs PR et un risque élevé ; lecture automatique | Remarque du propriétaire ; un format manquant qui gêne : rouvrir la piste `rustdecoder` |
| 29 | Les onglets détachés sont de vraies fenêtres de fichiers (Ctrl N, ou un onglet glissé hors de la barre), chacune avec ses volets ; réglages, copies et index communs ; une seule instance ; la session rouvre toutes les fenêtres | Ledge (design-ux). Confirmée par pilot-lead (2026-12-25 11:45Z, comme recommandé) | La demande « onglets détachés » ; Ctrl N est déjà réservée | Une seule fenêtre et retirer les onglets détachés du lot | Remarque du propriétaire |
| 30 | Les onglets enregistrés sous un nom s'appellent « ensembles d'onglets ». Ouvrir un ensemble remplace les onglets de la fenêtre ; les remplacés sont gardés sous « Avant l'ouverture ». Rangés dans `settings.json`. Pas de touche par défaut | Ledge (design-ux). Confirmée par pilot-lead (2026-12-25 11:45Z, comme recommandé) | « Session » désigne déjà l'état rouvert au démarrage ; rien n'est perdu à l'ouverture | « Sessions », « espaces de travail » ; ouvrir dans de nouveaux onglets à côté | Remarque du propriétaire ; le nom se change dans les textes |
| 31 | Les doublons se cherchent depuis l'utilisation du disque, sur le dossier mesuré (taille, puis empreinte BLAKE3) ; F8 les envoie à la corbeille ; jamais tous les exemplaires d'un groupe ; les fichiers de Windows et des programmes ne se marquent pas | Ledge (design-ux). Confirmée par pilot-lead (2026-12-25 11:45Z, comme recommandé) | Le code de rustyfiles part de l'arbre de la mesure ; la mesure montre déjà où va la place | Une fenêtre à part ; un critère d'Alt F7 | Remarque du propriétaire |
| 32 | Modifier une archive : zip, 7z et tar ; réécriture à côté puis remplacement d'un coup ; pas de corbeille ni de Ctrl Z dans une archive, une confirmation à chaque suppression ; un déplacement vers une archive est refusé | Ledge (design-ux). Confirmée par pilot-lead (2026-12-25 11:45Z, comme recommandé) | Une archive n'a pas de corbeille ; garder l'archive d'avant doublerait la place prise | Garder une copie de l'archive d'avant pour Ctrl Z | Remarque du propriétaire |
| 33 | « Colonne d'état Git, étiquettes de couleur, regroupement » entre **dans le lot 8, à confirmer par la propriétaire** : une section de spec, 3 PR en fin de plan qui ne bloquent rien, une maquette dans la fournée 3. Si elle répond « hors du lot », tout est retiré | Coord (2026-12-25 11:44Z, ec2b3097), à titre provisoire ; la question est posée à la propriétaire | La décision 1 (« tout sauf la transparence ») et `docs/features.md`, qui la classe au lot 8 ; la retirer réduirait sa demande | La laisser hors du lot (recommandation de design-ux) | La propriétaire répond « hors du lot » |
| 34 | Chercher et remplacer, puis la casse, portent sur le nom entier, extension comprise, après les masques | Ledge (dev-rust3, PR 2) | Total Commander fait ainsi ; on peut changer `.JPG` en `.jpg` sans toucher au masque de l'extension | Le nom seul, comme la maquette le laisse entendre | Remarque du propriétaire : le faire sur `[N]` seul |
| 35 | Le compteur commence à 1, avance de 1, sur 1 chiffre au moins (20 au plus) | Ledge (dev-rust3, PR 2) | Les valeurs de Total Commander | 2 ou 3 chiffres par défaut | Le propriétaire change le défaut |
| 36 | Un dossier n'a pas d'extension : `[N]` est tout son nom, `[E]` est vide | Ledge (dev-rust3, PR 2) | Comme Total Commander et l'Explorateur : `projet.v2` est un nom de dossier | Couper au dernier point comme pour un fichier | Remarque du propriétaire |
| 37 | Les plages de Total Commander : `[N2-5]`, `[N3-]`, `[N2,4]` (4 caractères depuis le 2e), les nombres négatifs comptés depuis la fin ; `[[` et `]]` écrivent un crochet ; un masque inconnu est écrit tel quel | Ledge (dev-rust3, PR 2) | Les habitudes de TC ; un masque inconnu visible dans le nouveau nom se corrige mieux qu'un refus | Refuser un masque inconnu | Remarque du propriétaire |
| 38 | Les textes de la maquette passent avant ceux de la spec : « 2 noms refusés : … » au lieu de « 2 refus : … » ; « …, 1 garde le sien » ou « n gardent le leur » quand des noms ne changent pas ; « Aucun nom ne change. » | Ledge (dev-rust3, PR 2) | La maquette est la référence des textes ; « refus » seul se lit mal en bas d'une liste de noms | Le texte de la spec | Remarque du propriétaire |
| 39 | Un renommage multiple est une seule opération, et Ctrl Z le défait en un seul pas, dans l'ordre qui permet les échanges. Si un des fichiers a changé depuis, ou si un ancien nom est pris par un autre fichier, rien n'est défait et l'alerte d'annulation incomplète le dit | Ledge (dev-rust3, PR 2) | « Ctrl Z défait le tout » (spec) et « ne rien perdre » : défaire à moitié laisserait un dossier mélangé | Défaire fichier par fichier ce qui peut l'être | Remarque du propriétaire |
| 40 | Les lignes de la fenêtre arrivent par tranches (commande `multi_rename_lines`), comme les lignes des volets ; l'instantané ne porte que la tête de la fenêtre (titre, bilan, bouton, nombre de refus) | Ledge (dev-rust3, PR 2) | L'instantané part à chaque changement d'état, même à chaque avancée d'une copie : 10 000 lignes à chaque fois seraient trop lourdes | Toutes les lignes dans l'instantané | Une mesure qui montre que c'est inutile |
| 41 | Le renommage passe par `MoveFileExW` sans drapeau, sans le shell : il ne demande jamais d'élévation et ne remplace jamais rien. Les noms temporaires `~hold-<n>-<i>.tmp` sont choisis libres dans le dossier. Si Windows refuse un fichier, ce qui est renommé est remis dans l'ordre inverse ; si une remise échoue elle aussi, ce qui reste renommé est gardé dans l'historique, et Ctrl Z peut le défaire | Ledge (dev-rust3, PR 2) | Les règles du lot (aucune élévation, rien dans le shell) et « ne rien perdre » | Le renommage du shell, qui demanderait l'élévation | — |
| 42 | La fenêtre de Ctrl M porte la case « Majuscules et minuscules différentes » juste après « Expression régulière », sur la même ligne, décochée au départ ; « Casse » passe alors à la ligne suivante, sous les deux cases. En sombre, la case « Expression régulière » prend la case du produit | Pilot-lead (25/12, 18:34Z), sur la recommandation de dev-front2 (PR 3) | La spec la prévoit avec « Chercher » et le masque a son `caseSensitive` ; la maquette l'a oubliée | Pas de case, comme la maquette : `caseSensitive` ne pourrait pas être réglé | Le propriétaire la retire : le masque garde `caseSensitive: false` |
| 43 | La liste de « Comparer les dossiers » a toutes les lignes, identiques comprises ; le filtre « = Identiques » les cache au départ | Ledge (dev-rust3, PR 4) | Cocher « = » montre ce qui est pareil, comme dans Total Commander, et les comptes des filtres sont justes | Ne garder que les différences | Une mesure qui montre la liste trop lourde sur un grand dossier |
| 44 | Un dossier présent des deux côtés n'est pas une ligne : c'est un en-tête au-dessus de ses lignes. Un dossier d'un seul côté est une ligne, non parcourue, comptée 0 octet dans le bilan | Ledge (dev-rust3, PR 4) | Une ligne par dossier d'un seul côté suffit à le copier ou à l'envoyer à la corbeille ; le parcourir ralentirait la comparaison pour un chiffre | Le parcourir pour le mesurer ; lister ses fichiers un à un | Remarque du propriétaire : voir la taille d'un dossier manquant |
| 45 | Un dossier illisible est une ligne ≠ fixe, « Accès refusé : comparé sans son contenu. ». Un dossier de départ illisible ne donne pas de ligne : la ligne d'alerte dit la phrase des volets, « Accès refusé : E:\b » | Ledge (dev-rust3, PR 4) | Le reste se compare quand même ; la fenêtre dit la même chose que les volets pour le même refus | « Windows refuse l'accès à « X ». » du tableau des erreurs ; arrêter toute la comparaison | Remarque du propriétaire |
| 46 | Un lien (symbolique, jonction) n'est jamais parcouru : une paire de liens de même nom est une ligne = ; un lien d'un côté et un vrai dossier de même nom de l'autre donnent une ligne ≠ fixe, « un lien d’un côté, un dossier de l’autre » | Ledge (dev-rust3, PR 4 ; revue review-qa2) | Un lien peut boucler ou mener hors des deux dossiers ; une synchronisation ne doit pas copier ce vers quoi il pointe. Une ligne = serait cachée au départ et laissée hors de la synchronisation, alors que rien ne dit que le lien et le dossier ont le même contenu | Suivre les liens ; une ligne = aussi pour un lien d'un seul côté | Remarque du propriétaire |
| 47 | Un fichier d'un côté et un dossier de même nom de l'autre donnent une ligne ≠ fixe, « un fichier d’un côté, un dossier de l’autre » | Ledge (dev-rust3, PR 4) | Copier l'un écraserait l'autre ; la personne doit trancher elle-même hors de la fenêtre | Copier dans un sens par la date | Remarque du propriétaire |
| 48 | Le clic sur le signe d'une ligne d'un seul côté passe de son sens à rien (·) et retour. Les autres lignes tournent comme la maquette (→ ← ·), et ≠ va d'abord à → | Ledge (dev-rust3, PR 4) | Le sens inverse que la maquette proposait copierait depuis le côté vide | Le tour complet de la maquette pour toutes les lignes | Remarque du propriétaire |
| 49 | « à choisir (≠) » ne compte pas les lignes fixes ; sans copie vers la droite, le bilan dit « aucune copie vers la droite » ; les tailles suivent le format des volets (« 220,0 Ko ») | Ledge (dev-rust3, PR 4) | Une ligne fixe ne se choisit pas dans la fenêtre ; le bilan se lit en entier sans « 0 fichier » ; les mêmes tailles qu'ailleurs dans Hold | Compter toutes les lignes ≠ ; « 0 fichier (0 octet) » | Remarque du propriétaire |
| 50 | Les sens choisis à la main restent quand on coche « Asymétrique » ; ils sont oubliés sur « Comparer » ou sur une option qui relance la comparaison (« Sous-dossiers », « Par contenu », « Ignorer la date ») | Ledge (dev-rust3, PR 4) | « Asymétrique » ne change que les signes, pas les lignes ; une nouvelle comparaison donne d'autres lignes, où les anciens choix n'ont plus de sens sûr | Garder les choix d'une comparaison à l'autre par le chemin | Remarque du propriétaire |
| 51 | Maj F2 et Ctrl Maj S comparent le volet de gauche au volet de droite, même caché (comme la destination de F5). Ils sont refusés dans une archive, des résultats ou la liste des partages d'un serveur | Ledge (dev-rust3, PR 4) | Gauche et droite de la fenêtre sont ceux des volets ; F5 vise déjà le volet caché | Refuser quand un volet est caché ; comparer le volet actif à l'autre | Remarque du propriétaire |
| 52 | Les fichiers cachés et système sont comparés, que Ctrl H les montre ou non | Ledge (dev-rust3, PR 4) | Une synchronisation doit les voir : sinon elle laisserait des dossiers différents en disant qu'ils sont pareils | Suivre Ctrl H | Remarque du propriétaire |
| 53 | Avec « Ignorer la date » et « Par contenu », deux fichiers de même taille sont lus, quelle que soit leur date | Ledge (dev-rust3, PR 4) | Ignorer la date veut dire qu'elle ne prouve rien, même égale | Ne lire que ceux de dates différentes | Une comparaison trop lente remontée par le propriétaire |
| 54 | Le calcul envoie les lignes par lots (1 000 lignes ou 100 ms) ; le compte « Comparaison… N fichiers lus » avance même sans nouvelle ligne ; « Arrêter » garde ce qui est trouvé | Ledge (dev-rust3, PR 4) | La fenêtre reste vivante sur un grand dossier sans envoyer un instantané par ligne ; ce qui est trouvé est vrai | Tout envoyer à la fin ; vider la liste sur « Arrêter » | Une mesure qui montre d'autres tailles de lot meilleures |
| 55 | « Synchroniser » lance **une** opération dans la file des opérations : les copies vers la droite, vers la gauche et l'envoi à la corbeille ensemble, une seule carte et **une** entrée Ctrl Z | Ledge (dev-rust3, PR 5) | Retenue par pilot-lead. La personne a validé une synchronisation, pas trois : un seul Ctrl Z la défait en entier, une seule carte la suit et l'annule | Une opération par sens (copie à droite, copie à gauche, corbeille) ; une opération par fichier | Remarque du propriétaire : défaire un seul sens |
| 56 | Un fichier que la synchronisation remplace est remplacé sans question s'il est encore celui que la comparaison a vu (même taille, même date) ; s'il a changé depuis, la question habituelle « Remplacer ? » est posée | Ledge (dev-rust3, PR 5) | Retenue par pilot-lead. La confirmation vaut réponse pour ce que la fenêtre a montré, pas pour un fichier modifié entre-temps | Tout remplacer sans question ; poser la question pour chaque remplacement | Remarque du propriétaire |
| 57 | À l'ouverture de la confirmation, la corbeille est interrogée comme pour Suppr. Une suppression qu'elle refuse est retirée de la synchronisation et jamais effacée : « 2 fichiers ne vont pas dans la corbeille de E: : ils restent. ». Un remplacement sur un tel lecteur reste dans la synchronisation, annoncé par une note par lecteur : « Sur E:, la corbeille ne prend pas les fichiers remplacés : ils seront effacés, et Ctrl Z ne les rendra pas. ». Le bouton attend la réponse | Ledge (dev-rust3, PR 5) | Retenue par pilot-lead. La règle des lots 3 et 8 : rien n'est effacé définitivement sans être dit ; un remplacement suit la règle du lot 3, où l'ancien fichier est effacé | Effacer définitivement après une question ; refuser toute la synchronisation | Remarque du propriétaire |
| 58 | « Marquer dans les volets » ferme la fenêtre et marque, dans chaque volet resté sur son dossier, ce qui serait copié vers l'autre côté : à gauche les éléments →, à droite les éléments ← (non tenus par « Asymétrique »). Un dossier commun est marqué dès qu'une ligne en dessous le serait. Ni les ≠ sans sens, ni les ×, ni les lignes fixes | Ledge (dev-rust3, PR 5) | Retenue par pilot-lead. Les marques préparent un F5 vers l'autre volet ; seul le premier niveau existe dans la liste d'un volet | Marquer aussi les × ; marquer dans un volet qui a changé de dossier | Remarque du propriétaire |
| 59 | La confirmation a trois cases, cochées au départ : « Copier vers la droite », « Copier vers la gauche », « Envoyer à la corbeille, à droite ». « Copier vers la gauche » est grisée en Asymétrique ou quand il n'y a rien à faire ; une case décochée retire sa partie. Le bouton dit « Synchroniser et supprimer N fichiers » quand des suppressions restent, sinon « Synchroniser » | Ledge (dev-rust3, PR 5) | Retenue par pilot-lead. Retirer une partie sans revenir aux signes ; le bouton dit ce qui sera supprimé | Une seule case pour tout ; pas de case, revenir aux signes | Remarque du propriétaire |
| 60 | F3 sur une ligne ouvre la visionneuse sur son fichier de gauche, ou sur celui de droite si la gauche manque ; Précédent et Suivant passent à l'autre côté de la même ligne ; la fenêtre Comparer reste ouverte dessous et revient à la fermeture. Rien sur un dossier | Ledge (dev-rust3, PR 5) | Retenue par pilot-lead. « F3 ouvre chaque fichier dans la visionneuse » : les deux côtés, un à la fois, sans quitter la comparaison | Ouvrir les deux côtés côte à côte ; fermer la fenêtre Comparer | Remarque du propriétaire |
| 61 | Les deux champs de chemin de la fenêtre Comparer sont modifiables ; « Comparer » compare les dossiers tapés de zéro (`%NOM%` développé, un chemin sans racine lu depuis le dossier qu'il remplace). Un chemin qui ne peut pas être un dossier (champ vide, caractère interdit, serveur seul) est refusé dans la ligne d'alerte, sans rien changer : « Indiquez les deux dossiers à comparer. », ou la phrase de la fenêtre Copier. Un dossier introuvable est dit par la comparaison, avec la phrase des volets (« Ce dossier n'existe plus : F:\x »). La fenêtre reste ouverte | Ledge (dev-rust3, PR 5, demandé par pilot-lead pour la PR 6) | La maquette dessine deux champs et « Comparer » : comparer deux dossiers qui ne sont pas ceux des volets est le geste de Total Commander | Chemins en lecture seule ; fermer la fenêtre sur un chemin introuvable | Remarque du propriétaire |
| 70 | Avec la mesure ouverte, `Tab` fait passer le clavier dans la mesure, puis le rend à la liste. C'est le `Tab` de Total Commander, qui passe à l'autre volet : la mesure tient la place de l'autre volet. Dans la mesure, `↑` `↓` (et `PgPréc`, `PgSuiv`, `Début`, `Fin`) déplacent le curseur, `Entrée` entre dans un dossier, `Retour arrière` remonte, jamais au-dessus du dossier mesuré, et `Échap` ou `Ctrl Maj U` ferment. Le clic marche toujours. Sans `Tab`, la liste garde toutes ses touches, `Échap` compris | Pilot-lead (2026-12-25 21:26Z), sur la recommandation de dev-rust (PR 7) | Le geste de Total Commander pour l'autre volet ; la liste ne perd aucune touche tant qu'on n'a pas choisi la mesure | Des touches propres à la mesure sans changer de clavier ; la mesure prend le clavier dès son ouverture | Remarque du propriétaire |
| 71 | Tant que la mesure a le clavier, les autres touches ne font rien (`F5`, `F8`, `F7`, `Ctrl Q`…), comme dans la visionneuse | Ledge (dev-rust, PR 7). **Retenue par pilot-lead** (2026-12-25 22:21Z) | Une touche de fichier agirait sur la liste qu'on ne regarde pas : `F8` supprimerait l'entrée sous un curseur caché | Laisser passer à la liste les touches que la mesure n'utilise pas | Remarque du propriétaire |
| 72 | `Ctrl Maj U` mesure le dossier sous le curseur ; sur `..` ou sur un fichier, le dossier affiché. Refusé dans une archive, dans des résultats et sur un serveur : « Pas de mesure ici. ». Ouvrir la mesure ferme l'aperçu rapide, et l'inverse aussi ; un volet montré à sa place (`Ctrl →`, liste des lecteurs) la ferme et arrête le parcours | Ledge (dev-rust, PR 7) | Le même geste que l'aperçu rapide, qui occupe la même place ; une archive ou des résultats n'ont pas de dossier à parcourir sur le disque | Mesurer le dossier affiché dans tous les cas ; garder la mesure ouverte avec l'aperçu | Remarque du propriétaire |
| 73 | Le parcours réutilise la source d'Alt F7 (`WinFind`), sur un seul fil abaissé, une mesure à la fois. Les liens symboliques et les jonctions ne sont ni suivis ni comptés ; un dossier illisible compte pour 0 et se dit (« 3 dossiers illisibles : non comptés. ») ; un fichier OneDrive en ligne seulement est compté par sa taille, jamais lu. La taille comptée est la taille logique | Ledge (dev-rust, PR 7) | Pas de nouveau code Windows : `hold-win` sait déjà reconnaître les liens et les fichiers en ligne seulement ; un fil abaissé laisse les volets libres ; ne pas lire un fichier OneDrive évite de le télécharger | La lecture du MFT de rustyfiles (elle demande l'élévation) ; la taille sur le disque ; plusieurs fils | Une mesure trop lente sur un vrai gros disque |
| 74 | Un dossier qui disparaît pendant le parcours est sauté. Si c'est le dossier mesuré qui disparaît (disque débranché), le parcours s'arrête avec ce qu'il a trouvé et la mesure le dit | Ledge (dev-rust, PR 7) | Ce qui est trouvé reste vrai ; un dossier supprimé pendant la mesure n'est pas une erreur | Tout jeter ; recommencer | Remarque du propriétaire |
| 75 | Les entrées du dossier mesuré arrivent tout de suite, puis la progression au plus dix fois par seconde (« Mesure… N fichiers ») ; la carte se remplit à mesure que chaque entrée est finie. « Arrêter » garde ce qui est trouvé | Ledge (dev-rust, PR 7) | La mesure est vivante sur un grand disque sans envoyer un instantané par fichier ; même rythme que la recherche d'Alt F7 | Tout envoyer à la fin ; vider sur « Arrêter » | Une mesure qui montre un autre rythme meilleur |
| 76 | La liste montre au plus 500 lignes, triées par taille puis par nom. La carte est calculée dans le core (squarify, coordonnées de 0 à 1) ; les entrées sous 0,4 % du dossier vu partagent une dernière case « N autres », comme dans la maquette | Ledge (dev-rust, PR 7) | L'instantané part à chaque changement : un dossier de 100 000 fichiers ne doit pas l'alourdir ; une case trop petite ne se voit ni ne se clique | Toutes les lignes ; une carte calculée par la vue | Une mesure qui montre la limite gênante |
| 77 | L'arbre mesuré est gardé en mémoire tant que la mesure est ouverte (`Entrée` et `Retour arrière` ne relisent rien), puis libéré à la fermeture | Ledge (dev-rust, PR 7), choix 9 du plan | Naviguer dans la mesure est immédiat ; les doublons de la PR 20 pourront le reprendre | Relire le disque à chaque dossier | Une mémoire trop chargée sur un très gros disque |
| 78 | Pendant le parcours, les lignes sont les entrées du dossier mesuré seules et `Entrée` n'entre nulle part ; on entre dans les dossiers une fois le parcours fini ou arrêté | Ledge (dev-rust, PR 7) | Les sous-dossiers ne sont connus qu'à la fin ; entrer dans un dossier à moitié parcouru montrerait des chiffres faux | Entrer et montrer les chiffres partiels | Remarque du propriétaire |
| 79 | Si le fil du parcours ne peut pas être créé, la mesure s'arrête tout de suite, vide | Ledge (dev-rust, PR 7) | Le volet ne reste jamais bloqué sur « Mesure… » | Une erreur à part | — |
| 85 | Le lien symbolique est proposé quand Windows le permet à ce compte : le mode développeur, LU (jamais écrit) dans `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock\AllowDevelopmentWithoutDevLicense` = 1, ou un jeton élevé. Si Windows refuse quand même (`ERROR_PRIVILEGE_NOT_HELD`), la ligne dit « Windows refuse le lien symbolique sans le mode développeur. » | Pilot-lead (25/12, 21:08Z), sur la recommandation de dev-rust2 (PR 9) | Rien dans le registre (décision 4) ; c'est ce que Windows regarde avec `SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE` | Essayer un lien d'essai sur le disque à chaque ouverture | Un cas où le mode développeur est actif et Windows refuse |
| 86 | « Dans » est fixe : le dossier de l'autre volet. Le front le montre comme un texte, et non comme une zone de saisie | Pilot-lead (25/12, 21:08Z), sur la recommandation de dev-rust2 (PR 9) | La spec : « le lien va dans le dossier de l'autre volet » ; un chemin tapé demanderait de revérifier tout ce que Windows permet | Un champ modifiable comme celui de F5 | Remarque du propriétaire |
| 87 | Une jonction vers un dossier d'un partage réseau est grisée : « « 2019 » est sur un partage réseau. » | Ledge (dev-rust2, PR 9) | Windows ne fait de jonction que vers un dossier d'un volume local | Laisser Windows refuser à la création | — |
| 88 | Deux liens de la même liste qui auraient le même nom (« a » et « a.txt » donnent tous deux « a - Raccourci.lnk ») : le second est refusé, « Un autre lien de cette liste a déjà ce nom. », et rien n'est créé tant qu'il reste | Ledge (dev-rust2, PR 9) | La règle des noms pris (rien ne remplace rien) ; un numéro ajouté tout seul surprendrait | Numéroter « (2) » | Remarque du propriétaire |
| 89 | Le titre compte toujours les éléments : « Créer un lien vers 1 élément », « … vers 2 éléments » | Ledge (dev-rust2, PR 9) | La maquette montre le pluriel ; le singulier suit la même forme | « Créer un lien vers budget-2027.xlsx » pour un seul | Remarque du propriétaire |
| 90 | Sur un lecteur qui n'est pas NTFS, les trois sortes autres que le raccourci disent seulement « E: n'est pas en NTFS. », avant toute autre raison | Ledge (dev-rust2, PR 9) | C'est la raison qui suffit, et la seule qui reste vraie quand on change la sélection | Joindre toutes les raisons | — |
| 91 | Le nom d'un raccourci est celui de la maquette : le nom du fichier sans sa dernière extension (« budget-2027 - Raccourci.lnk »), le nom entier d'un dossier ; les autres sortes prennent le nom de l'original | Ledge (dev-rust2, PR 9) | La maquette fait foi pour les textes (décision 38) ; Windows écrit « budget-2027.xlsx - Raccourci.lnk » | Le nom de l'Explorateur | Remarque du propriétaire |
| 92 | Ctrl Maj F5 ne fait rien dans une archive ou la liste des partages d'un serveur, ni vers un volet qui n'est pas un dossier d'un disque (archive, résultats, serveur) ; la ligne d'alerte dit « Pas de lien ici. » | Ledge (dev-rust2, PR 9) | Un lien pointe vers un fichier du disque et se pose dans un dossier du disque ; même forme que « Pas de renommage multiple ici. » | Une fenêtre qui dirait pourquoi | Remarque du propriétaire |
| 93 | Le bas de la fenêtre écrit le chemin entier du dossier, comme la maquette (« 2 raccourcis dans E:\Sauvegarde. Ctrl Z les retire. »), et non son seul nom comme l'exemple de la spec | Ledge (dev-rust2, PR 9) | La maquette fait foi (décision 38) ; le nom seul ne dit pas sur quel lecteur | Le nom du dossier seul | Remarque du propriétaire |
| 94 | Les lignes de la fenêtre sont toutes dans l'instantané, sans tranches (contrairement à la décision 40) | Ledge (dev-rust2, PR 9). Retenue par pilot-lead (25/12, 22:33Z), comme recommandé | Une sélection à lier est petite d'ordinaire, et une ligne n'a que deux noms ; les tranches demanderaient une commande et un défilement de plus au front | Les tranches de Ctrl M | Une sélection de milliers d'éléments qui alourdit l'instantané : passer aux tranches |
| 95 | Ctrl Z retire les liens créés en les envoyant à la corbeille, en un seul pas ; c'est le lien qui part, jamais ce vers quoi il pointe (la mise à la corbeille et le tampon lisent le lien sans le suivre). Un lien remplacé entre-temps par autre chose est laissé et compté | Ledge (dev-rust2, PR 9) | Comme les créations du lot 3 ; « ne rien perdre » | Supprimer les liens pour de bon | — |
| 96 | Le panneau Agents reçoit une sorte d'opération de plus, `link` (« Créer 2 raccourcis »), pour Ctrl Maj F5 demandé par un agent | Ledge (dev-rust2, PR 9). Retenue par pilot-lead (25/12, 22:33Z), comme recommandé | Aucune sorte existante ne dit une création de liens ; « newFile » tromperait le panneau pour une jonction | Ranger les liens sous `newFile` | Le front n'a pas besoin de la distinguer : la fondre dans `newFile` |
| 100 | Les textes de démonstration de la fournée 3 sont gardés : « Aperçu rapide », « Déplacer dans cette fenêtre », « Qualité », « Plus grand côté » (Inchangé, 3840 px, 1920 px, 1280 px), « Dans », les en-têtes « Fichiers JSON ». La carte des tailles ne se dessine pas pendant les doublons : leur liste en prend la place | Pilot-lead (2026-12-25 12:02Z, comme recommandé par design-ux) | Ils suivent les fenêtres existantes ; la liste des doublons a besoin de toute la hauteur | D'autres libellés | Remarque du propriétaire |
| 101 | Doublons sans résultat : « Aucun doublon de 1 Mo ou plus dans C:\ », puis « Baissez la taille minimale pour chercher plus petit. » La recherche en cours montre « Lecture… 1,2 Go sur 8,4 Go », une barre et « Arrêter » à la place des groupes | Ledge (design-ux, scènes 19 et 20) ; validation par pilot-lead | Un état vide dit ce qui a été cherché et comment élargir ; la taille minimale est la seule chose à changer | Un volet vide ; « Aucun doublon » seul | Remarque du propriétaire |
| 102 | Un son sans pochette montre une grande note à la place de l'image, avec les mêmes commandes que la vidéo. « Lecture impossible : le fichier ne répond pas. » et « Trop gros pour l'aperçu dans une archive (2,1 Go). » gardent la carte réduite à Taille et Modifié, sans commandes | Ledge (design-ux, scènes 21 et 22) ; validation par pilot-lead | Les mêmes touches pour la vidéo et le son ; un fichier qu'on ne lit pas ne donne ni durée ni codecs | Masquer la zone de l'image pour un son | Remarque du propriétaire |
| 103 | « Enregistrer les onglets… » ouvre une petite fenêtre : « Nom », le résumé « 3 onglets à gauche, 2 à droite », « Annuler » et « Enregistrer ». Un nom vide grise « Enregistrer ». Un nom déjà pris ne pose pas une seconde question : la fenêtre dit « Un ensemble porte déjà ce nom : il sera remplacé. » et le bouton devient « Remplacer » | Ledge (design-ux, scène 23) ; validation par pilot-lead. Remplace la forme « Remplacer l'ensemble « Projet Berth » ? », retirée de la section « Les ensembles d'onglets » le 2026-12-25 (relecture de review-qa) | On voit le risque en tapant, sans une boîte de plus | Une seconde boîte de question | Remarque du propriétaire |
| 104 | Paramètres › Volets et onglets : le bloc « Ensembles d'onglets » se place entre « Onglets » et « Lettres tapées dans un volet ». Une ligne par ensemble : nom, « 4 onglets · enregistré le 25/12/2026 », « Renommer », « Supprimer ». « Avant l'ouverture » vient en dernier, avec « ouvert le … » et seulement « Supprimer ». « Supprimer » demande dans la ligne : « Supprimer « Compta 2026 » ? », « Supprimer » ou « Garder ». Sans ensemble : « Aucun ensemble d'onglets. Clic droit sur la barre d'onglets › « Enregistrer les onglets… » pour en créer un. ». Renommer vers un nom déjà pris (casse ignorée) ou vers « Avant l'ouverture », réservé même absent : refus dans la ligne, « Un ensemble porte déjà ce nom. », on reste en édition avec le texte tapé. Nom vide : Entrée ne fait rien ; Échap rend l'ancien nom | Ledge (design-ux, scène 25) ; validation par pilot-lead. Le refus au renommage : **décidé par pilot-lead** (2026-12-25 21:11Z, après la relecture de review-qa) | Un ensemble supprimé ne va pas à la corbeille : la confirmation reste près du bouton. « Avant l'ouverture » est réécrit par Hold, son nom ne se change pas. Remplacer en renommant détruirait un autre ensemble sur un geste mal compris : le remplacement reste à « Enregistrer les onglets… » (décision 103) | Une confirmation en boîte ; « Avant l'ouverture » caché ; au renommage, remplacer l'autre ensemble, ou sortir de l'édition sans rien dire | Remarque du propriétaire |
| 105 | Un onglet glissé hors de toute fenêtre montre « Nouvelle fenêtre » sous l'image glissée, comme « Déplacer dans cette fenêtre » sur une barre d'onglets ; sa place dans la barre de départ reste en pointillés pendant le geste | Ledge (design-ux, scène 26) ; validation par pilot-lead | Le lâcher dit d'avance ce qu'il va faire, comme le glisser-déposer des fichiers | Pas d'indication | Remarque du propriétaire |
| 106 | Convertir une vidéo : « MP4 (H.264) », « Son seul (M4A) », « Son seul (MP3) », « GIF animé », « Image (PNG) » ; « Qualité » Basse, Moyenne (par défaut), Haute ; « Plus petit côté » Inchangé, 1080 px, 720 px, 480 px. « Son seul » grise « Plus petit côté », « Image (PNG) » grise « Qualité » | Ledge (design-ux, scène 27) ; validation par pilot-lead | Les sorties de la décision 17, nommées par ce qu'on obtient | Les noms de conteneurs seuls | Coord ou le propriétaire change la famille |
| 107 | Une sélection qui mélange des familles (images et vidéo) n'a pas de format commun : la fenêtre dit « Ces fichiers n'ont pas de format de sortie commun. Convertissez les images et la vidéo séparément. » et « Convertir » est grisé. L'image tirée d'une vidéo ne compte pas comme un format commun avec les images | Ledge (design-ux, scène 28). **Acceptée par pilot-lead** telle quelle (2026-12-25 20:57Z) | Proposer PNG pour des photos et une vidéo donnerait des photos converties et une seule image de la vidéo : ce n'est pas ce qu'on attend | Proposer PNG à tous ; convertir famille par famille d'un coup | Remarque du propriétaire |
| 108 | La carte de conversion finie suit les cartes de copie : l'état « erreurs » quand des fichiers sont refusés, « 3 images converties · 3 non converties », les refus sous « Détails », « Fermer ». Les fichiers écrits restent dans le dossier de destination | Ledge (design-ux, scène 29) ; validation par pilot-lead | Le même vocabulaire que les cartes du lot 3 (`erreurs` dans `ops.rs`) | « Terminée » | Remarque du propriétaire |
| 109 | « Git trop lent ici : état non montré » (sans point final, suivi de « · 3 dossiers ») se lit dans la ligne d'état du volet, à la place de la branche ; la colonne reste vide | Ledge (design-ux, scène 30) ; validation par pilot-lead | La ligne d'état porte déjà la branche ; aucune alerte ne doit couvrir la liste pour une colonne d'appoint | Une ligne d'alerte | Retirée avec la décision 33 |
| 110 | « Regrouper par » est dans le menu du fond de la liste, entre « Nouveau dossier » et « Propriétés », avec un sous-menu à choix unique : « Rien », « Type », « Date de modification », « Taille », « Étiquette », « État Git » | Ledge (design-ux, scène 31) ; validation par pilot-lead | Le menu du fond porte ce qui vaut pour toute la liste | Une entrée dans le menu de l'en-tête des colonnes | Retirée avec la décision 33 |
| 111 | Paramètres › Affichage reçoit un bloc « Étiquettes » sous « Interface » : six lignes, la pastille et un champ du nom. « 3 étiquettes sur des fichiers introuvables » et « Les retirer » sont dans la ligne du bas de Paramètres. Les blocs existants « Liste » et « Couleurs des fichiers » ne sont pas redessinés dans la maquette et restent tels quels | Ledge (design-ux, scène 32) ; validation par pilot-lead | Les noms se changent là où se règle l'affichage de la liste | Une rubrique « Étiquettes » à part | Retirée avec la décision 33 |
| 127 | Un clic dans la liste ou la carte de la mesure lui donne le clavier, comme dans l'aperçu rapide ; un clic dans l'autre volet le rend à ce volet. `Tab` bascule toujours (décision 70) | Pilot-lead (2026-12-25 22:45Z), sur la recommandation de dev-front (PR 8) | Le geste de l'aperçu rapide ; sans lui, un clic sélectionne sans que les touches suivent | Seul `Tab` donne le clavier | Retirer le passage du clavier au clic |
| 128 | Les textes de la reprise sont ceux de la maquette : la carte dit « F: n’est pas branché : branchez-le pour reprendre. » en corail, l'infobulle de « Reprendre » grisé dit « F: n’est pas branché » ; au-dessus des cartes, « Hold s’est arrêté pendant ces copies. Rien n’est perdu : ce qui est copié reste, et rien ne repart sans vous. » ; l'en-tête dit « Copies coupées · N » tant qu'une copie reste coupée | Pilot-lead (2026-12-25 23:01Z, PR 12 et 13) | La maquette les montre ; Rust les écrit, le front les affiche | D'autres libellés | Changer les textes dans le core |
| 129 | Quitter Hold pendant une copie la laisse coupée : elle revient comme carte au démarrage suivant | Pilot-lead (2026-12-25 23:01Z, PR 12 et 13) | Fermer la fenêtre ne doit pas perdre une copie plus qu'un plantage | Annuler la copie à la sortie | Effacer le journal à la sortie |
| 130 | Une copie reprise ne propose pas d'annuler et n'entre pas dans Ctrl Z | Pilot-lead (2026-12-25 23:01Z, PR 12 et 13) | Ce qui a été copié avant l'arrêt n'est plus défaisable sûrement | Une entrée Ctrl Z pour la reprise | Ajouter l'entrée Ctrl Z |
| 131 | Les éléments qu'une copie avait confiés au shell sont relancés par le shell à la reprise | Pilot-lead (2026-12-25 23:01Z, PR 12 et 13) | Hold ne sait pas où le shell s'était arrêté | Les recopier par Hold | Les recopier par Hold |
| 132 | Un déplacement qui mêle des sources du même disque (renommées) et d'autres (copiées) se fait en deux temps, chacun avec son journal. Hold coupé pendant le premier temps ne laisse en carte que les sources renommées : les autres n'ont pas encore bougé. Coupé entre les deux temps, il ne laisse aucune carte : le premier temps est fini, et les sources du second sont toujours à leur place | Ledge (dev-rust, PR 12) ; validé par pilot-lead (26/12) | Rien n'est perdu : une source ne part qu'après la vérification de sa copie. Un journal pour tout le déplacement mêlerait deux moteurs (renommage sur un fil, copie sur plusieurs) | Un seul journal pour les deux temps | Un journal commun ouvert avant le premier temps |
| 133 | « Reprendre » vérifie comme la copie d'origine : octet par octet si « Vérifier » était coché, et sinon par la taille et la date pour un déplacement avant de retirer ses sources. « Chaque fichier est vérifié à la fin » (Reprendre une copie coupée) vaut donc quand la copie l'était | Ledge (dev-rust, PR 12) ; validé par pilot-lead (26/12) | Le journal garde le choix de la copie ; une reprise ne doit pas coûter plus qu'une copie ordinaire | Tout relire après une reprise | Vérifier toujours à la reprise |
| 134 | Les journaux des copies sont dans `%LOCALAPPDATA%\dev.hold.app\journal` (`Hold-dev\journal` en développement), à côté des vignettes et des tailles gardées | Ledge (dev-rust, PR 12) | Un journal nomme ses disques par leur lettre : il ne vaut que sur cette machine, et le dossier itinérant le suivrait ailleurs. Le dossier de l'installateur est vidé par une mise à jour | Le dossier des réglages (`%APPDATA%`) | — |
| 135 | Le titre d'une copie coupée avec plusieurs sources dit « 3 éléments » (« Déplacer 3 éléments → F:\Archives ») ; avec une seule, son nom | Ledge (dev-rust, PR 12) | Le journal ne dit pas lesquelles sont des dossiers ; « éléments » est le mot de la maquette | « 3 dossiers » ou « 3 fichiers », qui peuvent être faux | Noter la nature des sources dans le journal |
| 136 | Une copie entièrement confiée au shell (partage réseau, WSL, autre chemin hors disque local) n'a pas de journal : coupée, elle ne revient pas en carte. La décision 131 vaut pour les éléments que le shell copie au sein d'une copie de Hold | Ledge (dev-rust, PR 12) ; validé par pilot-lead (26/12) | Hold ne sait pas où le shell s'arrête ; une carte promettrait une reprise que Hold ne peut pas mener | Journaliser les sources et relancer tout par le shell | Une carte « relancer par le shell » |
| 137 | À la reprise, un fichier trouvé à la place d'un nouveau fichier est traité ainsi. Identique à sa source (taille et date) : il compte comme fait. Écrit par la copie coupée (date d'écriture entre son début et la coupure) : c'est un morceau laissé par la coupure, il est recopié. Sinon il est arrivé depuis : il est gardé, ce fichier-là n'est pas copié, et la carte le dit (« Un autre fichier a pris sa place depuis l’arrêt de Hold : il est gardé, et celui-ci n’est pas copié. ») | Ledge (dev-rust, PR 12, revue C2) ; validé par pilot-lead (26/12) | Rien de ce que la personne a mis là depuis ne doit partir sans question. La reprise ne pose pas de question | Le remplacer sans rien dire ; poser la question du conflit | Poser la question du conflit à la reprise |
| 138 | « Reprendre » ne fait rien tant qu'une source ou la destination manque (disque non branché, partage tombé, dossier renommé) : la carte revient, avec « X est introuvable : rien n’a été repris, la copie reste coupée. » Une reprise qui n'a pas pu se faire, ou qu'on retire de la file avant son départ, rend aussi sa carte | Ledge (dev-rust, PR 12, revue C3 et C6) | La carte reste jusqu'à ce qu'on abandonne ou qu'on rebranche le disque (Reprendre une copie coupée) ; une copie « terminée » sans rien copier mentirait | Reprendre ce qui peut l'être | — |
| 139 | Si Hold ne se ferme finalement pas (une mise à jour repoussée), les copies que sa fermeture a arrêtées perdent leur journal, comme une copie annulée | Ledge (dev-rust, PR 12, revue C4) | Elles se sont montrées annulées dans cette session : elles ne doivent pas revenir en cartes au démarrage suivant | Les garder en cartes | — |
| 140 | La fenêtre des copies reste ouverte tant qu'il y reste une carte de copie coupée, et se ferme avec la dernière abandonnée. Réduite alors qu'il ne reste que des copies coupées, son indicateur dit « 2 coupées » (« 1 coupée »), sans barre remplie ni temps, avec l'infobulle « Copies coupées · 2 ». La carte d'une copie coupée revenue après un refus dit pourquoi (décision 138) | Ledge (dev-rust et dev-front, PR 12 et 13, revue B1, M1 et m2) ; validé par pilot-lead (26/12) | Une carte coupée attend une réponse : la fenêtre ne doit pas la cacher. « 0 % » avec une barre vide se lirait comme une copie bloquée | Fermer la fenêtre quand aucune copie ne tourne ; « 0 % » dans l'indicateur | Pas d'indicateur pour les copies coupées |
| 142 | Les lignes de « Comparer les dossiers » vont par nom, la gauche et la droite interclassées, au lieu de l'ordre du parcours. L'ordre est celui du tri par nom des volets (`sort::natural_cmp`) : les dossiers d'abord, la casse ignorée, les nombres lus comme des nombres ; un nom qui est un dossier d'un côté et un fichier de l'autre compte comme un dossier ; deux noms qui ne diffèrent que par la casse restent une seule ligne, rangée au nom de gauche. Le découpage par dossier ne change pas : les lignes d'un dossier, puis celles de ses sous-dossiers, pris par nom | pilot-lead (demande du 25/12 23:05Z ; les deux cas confirmés le 26/12 04:36Z) | Comparer et les volets disent la même chose dans le même ordre, et la fenêtre se lit comme « Synchroniser les dossiers » de Total Commander (décision 18). Source : `compare.rs`, `pair_order` | L'ordre du parcours (PR 4) : la liste de gauche, puis ce qui n'est qu'à droite ; un ordre propre à Comparer (les fichiers et dossiers mêlés, la casse comptée) | Pilot-lead ou la propriétaire redemande un autre ordre |
