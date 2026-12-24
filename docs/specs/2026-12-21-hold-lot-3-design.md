# Hold, lot 3 : les opérations

Date : 2026-12-21 · État : rédigée par l'agent sur la demande du propriétaire de lancer le lot 3 avant la fusion du lot 2 ; les choix marqués **(R)** sont les recommandations retenues sans question (consigne « tout comme recommandé »), à revoir à la recette · Spec générale : [`2026-12-21-hold-design.md`](2026-12-21-hold-design.md) · Lot 2 : [`2026-12-21-hold-lot-2-design.md`](2026-12-21-hold-lot-2-design.md) · Plan : [`../plans/2026-12-21-hold-lot-3.md`](../plans/2026-12-21-hold-lot-3.md)

## Intention

Le lot 3 fait travailler Hold sur les fichiers : copier, déplacer, dupliquer, renommer, créer, supprimer, coller depuis et vers les autres programmes, annuler. Les copies passent en arrière-plan, dans une file d'attente, sans jamais décaler les volets. La liste suit ce qui change sur le disque, que ce soit Hold ou un autre programme qui le change. Le clic droit ouvre le menu de l'Explorateur, où les articles de base passent par Hold.

## Objectifs

- Copier ou déplacer la sélection vers l'autre volet en deux touches (F5, Entrée), et continuer à travailler pendant la copie.
- Ne jamais perdre un fichier : rien n'est remplacé sans le demander, la suppression va à la corbeille par défaut, et Ctrl Z annule la dernière opération.
- Voir chaque changement du dossier ouvert sans Ctrl R.
- Garder les cibles des lots 1 et 2 pendant une copie : une touche jusqu'au curseur dessiné en moins de 16 ms, la fenêtre jamais figée.
- Copier 10 000 petits fichiers dans le temps de rustyfiles (voir « Mesures »).

## Non-objectifs (lots suivants)

- Compresser et extraire (Alt F5, Alt F9) : lot 4, avec les archives. Ils entreront dans la même file d'attente.
- F3 et F4 : lot 4. Maj F4 crée le fichier sans l'ouvrir au lot 3 **(R)**.
- Le renommage multiple (Ctrl M), créer un lien (Ctrl Maj F5), le glisser-déposer : lot 8.
- La reprise d'une copie coupée par un plantage (le journal de `fastcopy.rs`) : lot 8 **(R)**. Une copie coupée ne perd rien (voir « Ne rien perdre ») ; elle ne reprend simplement pas toute seule.
- La page Paramètres › Copies (limite de vitesse, vérification après copie, confirmation de la corbeille) : lot 6.
- Le coller d'une image ou d'un texte du presse-papiers comme nouveau fichier : lot 8 **(R)**.

## Anti-objectifs

- Une barre de progression qui apparaît, pousse les volets et disparaît.
- Un fichier écrasé sans question, une suppression définitive sans confirmation.
- Une opération sur le fil de la fenêtre ou sous le verrou de l'état : le moindre renommage passe par un fil de travail.
- Un message bref : Hold n'en a pas (décision 13 du lot 2). Un échec va dans la ligne d'alerte du volet ou sur la carte de l'opération.
- Une touche écrite dans l'interface hors de la barre des touches de fonction (règle de `docs/shortcuts.md`) : les dialogues nomment leurs boutons, pas leurs touches.

## Ce que le lot reprend de rustyfiles

La feuille de route nommait des fichiers ; voici ce qu'ils offrent vraiment, lu dans `vendor/rustyfiles/` (commit `00303a5`). Chaque fichier repris est copié dans une crate de Hold avec la mention MIT et son chemin d'origine en tête (`AGENTS.md`), comme `listing.rs`, `drives.rs` et `history.rs` au lot 1.

| Fichier d'origine | Ce qu'il donne | Ce que Hold en prend |
|---|---|---|
| `rf-win/src/fastcopy.rs` | Le moteur de copie et de déplacement : `CopyFile2` sur plusieurs fils, plan fait avant d'écrire, conflits posés en une seule liste (`Conflict`, `Resolve` : remplacer, ignorer, garder les deux, sous un autre nom), dossiers fusionnés, remplacement par un nom temporaire échangé à la fin, déplacement sur un même volume par renommage, source effacée seulement après une copie vérifiée, pause et progression à l'octet, fils par genre de disque (`threads_for_kind`) | Tout, sauf le journal de reprise (lot 8) et le paramètre de vérification (lot 6 ; `Verify::Off` par défaut, comme rustyfiles) → `hold-win/src/ops/fastcopy.rs` |
| `rf-win/src/fileops.rs` | Le moteur du shell (`IFileOperation`), `Tracker` (progression, annulation, pause, question des conflits, résultats source → destination), `rename`, `new_folder`, `new_text_file`, `unique_name` (`nom (2).ext`), `refuse_into_own_folder`, suppression par le shell | `Tracker`, `Transfer`, `ByteProgress`, le renommage, la création, les refus et le moteur du shell pour ce que `fastcopy` lui laisse → `hold-win/src/ops/fileops.rs` |
| `rf-win/src/engine_guard.rs` | Le moteur du shell ne finit jamais sans fenêtre du shell : une décision par genre d'opération, un délai au démarrage | Repris tel quel → `hold-win/src/ops/engine_guard.rs` |
| `rf-win/src/fastdelete.rs` | La suppression définitive en parallèle (Maj Suppr), les liens supprimés comme liens | Repris → `hold-win/src/ops/fastdelete.rs` |
| `rf-win/src/fastrecycle.rs` | La corbeille en un renommage par élément sur un disque NTFS fixe (`$R…`, `$I…`) ; le reste passe par le shell | Repris → `hold-win/src/ops/fastrecycle.rs` |
| `rf-win/src/recycle.rs` | La corbeille par l'espace de noms du shell : restaurer (`restore`, `restore_moved`) | Restaurer seulement, pour Ctrl Z → `hold-win/src/ops/recycle.rs` |
| `rf-win/src/watch.rs` | La surveillance d'un dossier (`ReadDirectoryChangesW` par la crate `notify`), groupée : les noms changés, ou « tout relire » au-delà de 256 noms | Repris → `hold-win/src/watch.rs` ; `notify` 8 (CC0-1.0, permise par `deny.toml`) entre dans les dépendances |
| `rf-win/src/clipboard.rs` | Le presse-papiers de l'Explorateur : `CF_HDROP` et « Preferred DropEffect » (copier ou couper) | `set_files`, `get_files`, `can_paste`, et l'écriture d'un texte pour Ctrl Maj C → `hold-win/src/clipboard.rs` |
| `rf-win/src/ctxmenu.rs` (avec `sta.rs`, `menu_theme.rs`) | Le menu contextuel de l'Explorateur (`IContextMenu`), avec des articles de l'application (`ExtraItem` : un libellé, un numéro), joué sur un fil STA du shell | Repris et étendu (voir « Le menu contextuel ») → `hold-win/src/ctxmenu.rs` |
| `rf-core/src/transfer.rs` | La vitesse lissée (`SpeedMeter`), le temps restant (`eta_secs`), la vie des cartes (apparaître après 600 ms, rester 4 s une fois finies) | `SpeedMeter`, `eta_secs`, `card_stage` → `hold-core/src/ops/pace.rs` |

Ce que la feuille de route attribuait à tort, et ce que Hold écrit lui-même :

- **Annuler et rétablir** : `rf-core/src/history.rs` est l'historique Précédent et Suivant (déjà repris au lot 1) et `transfer.rs` ne fait que la vitesse. L'annulation de rustyfiles (`undo.rs`) vit dans `rf-app`, qui n'a pas été copié. Hold écrit la sienne dans `hold-core` (modèle pur, testé sous Linux), sur les résultats que `Tracker` rend.
- **Élévation** : `rf-elevate` ne copie aucun fichier. C'est un assistant installé dans Program Files et lancé par une tâche planifiée, pour des travaux nommés (lire la table MFT, des raccourcis du menu Démarrer, des périphériques USB). L'élévation d'une opération, chez rustyfiles, c'est le moteur du shell : ce que `fastcopy` n'a pas pu faire (accès refusé) est repassé au shell à la fin, qui demande lui-même les droits. Hold fait de même et ne reprend pas `rf-elevate` **(R)**.
- **La file d'attente** n'est pas dans rustyfiles (chaque opération part tout de suite) : Hold l'écrit dans `hold-core` (règles) et `hold-engine` (fils).

## Comportement

### Sur quoi une opération agit

- **La sélection** d'une opération : les entrées marquées que la liste montre, sinon l'entrée sous le curseur. `..` n'en fait jamais partie. Sans entrée (curseur sur `..`, rien de marqué), la touche ne fait rien.
- Avec le filtre rapide (ajout du lot 2, Ctrl S), les marques cachées par le filtre ne comptent pas **(R)** : une opération n'agit jamais sur ce qu'on ne voit pas.
- Les marques des sources s'effacent quand l'opération est lancée (dialogue validé), comme le prototype **(R)**.

### F5 copier, F6 déplacer

- **F5** ouvre la fenêtre « Copier », **F6** la fenêtre « Déplacer » : la fenêtre modale de 460 px du prototype (rayon 16 px, fond `--at-card`, voile `rgba(10,8,6,.55)`), titre en 16 px graisse 600.
- Texte : « Copier « rapport.pdf » vers : » pour une entrée, « Copier 3 éléments vers : » pour plusieurs ; de même avec « Déplacer ».
- Le champ (Geist Mono 12 px, hauteur 34 px, fond `--at-well`) contient le dossier de l'autre volet, suivi de `\`, tout sélectionné. L'autre volet est proposé même s'il est caché (spec générale).
- Sous le champ, le choix **« Si un fichier existe : »** **(R : la maquette le place dans la fenêtre des copies ; il ne sert qu'avant le départ, il vient donc ici)** : « demander » (par défaut, chaque fois), « remplacer », « ignorer », « garder les deux ». Une liste déroulante au style des boutons, non gardée d'une fois sur l'autre.
- Boutons, de gauche à droite : « Annuler », « File d'attente », « Copier » (ou « Déplacer »), ce dernier en corail. Entrée vaut « Copier », Échap « Annuler », F2 « File d'attente » (`docs/shortcuts.md`, rubrique Copies) **(R)**.
- **Le chemin tapé** se lit comme dans Ctrl L : absolu, relatif au dossier du volet actif, UNC, variables `%NOM%`, `..`.
- **Destination qui n'existe pas** **(R, comme Total Commander)** : pour une seule entrée dont le dossier parent existe, le dernier segment est le nouveau nom de la copie (`D:\x\neuf.txt`) ; sinon les dossiers manquants sont créés, et la copie va dedans.
- **Refus dans la fenêtre**, écrits sous le champ en corail, la fenêtre restant ouverte (vérifiés par `hold-core`, sans toucher au disque) :

| Cas | Texte |
|---|---|
| Champ vide | « Indiquez un dossier de destination. » |
| Caractère interdit dans un nom | « Un nom ne peut pas contenir \ / : * ? " < > \| » |
| Un dossier dans lui-même ou dans un de ses sous-dossiers | « Impossible de copier « src » dans lui-même. » (« déplacer » pour F6) |
| Déplacer vers le dossier d'origine | « Ces éléments sont déjà dans ce dossier. » |

- **Copier vers le dossier d'origine** (F5 avec le dossier du volet actif) fait une copie sur place, comme Maj F5 avec plusieurs entrées : chaque copie prend un nom libre `nom (2).ext` **(R)**.
- Une destination introuvable au moment de copier (lecteur retiré entre-temps, partage muet) est une erreur de l'opération, sur sa carte (voir « La fenêtre des copies »).
- Déplacer sur un même volume est un renommage : instantané, sans carte. Vers un autre volume, une copie puis l'effacement de chaque source une fois sa copie vérifiée.

### Maj F5 dupliquer, Maj F6 renommer

- **Maj F5** sur une entrée ouvre la fenêtre « Dupliquer », texte « Nom de la copie : », champ rempli du nom libre (`rapport (2).pdf`), le nom sans l'extension sélectionné, bouton « Dupliquer ». Sur plusieurs entrées, pas de fenêtre : chacune est copiée sur place sous son nom libre **(R)**.
- **Maj F6** renomme **dans la liste** **(R : comme Total Commander et l'Explorateur ; le prototype ouvrait une fenêtre)** : la cellule Nom de la ligne du curseur devient un champ qui couvre Nom et Ext., rempli du nom complet, le nom sans l'extension sélectionné (tout le nom pour un dossier). Le champ : fond `--at-well`, contour corail, rayon 4 px, police de la liste. Entrée valide ; Échap, un clic ailleurs ou un changement de dossier annulent ; Tab valide puis renomme la ligne suivante **(R, Explorateur)**.
- Maj F6 agit sur l'entrée sous le curseur, même s'il y a des marques (le renommage multiple viendra au lot 8).
- Refus, dans une bulle sous le champ (fond `--at-raise`, encre pleine, 12 px), le champ restant ouvert :

| Cas | Texte |
|---|---|
| Caractère interdit | « Un nom ne peut pas contenir \ / : * ? " < > \| » |
| Nom réservé par Windows (`CON`, `NUL`, `COM1`…) | « « CON » est un nom réservé par Windows. » |
| Nom qui finit par un point ou une espace | « Un nom ne peut pas finir par un point ou une espace. » |
| Un autre élément du dossier porte déjà ce nom (sans casse) | « « rapport.pdf » existe déjà ici. » |

- Un nom inchangé ferme le champ sans rien faire ; un changement de casse seule renomme.
- Après le renommage, le curseur suit l'entrée sous son nouveau nom. Un échec de Windows va dans la ligne d'alerte : « Impossible de renommer « a.txt » : » suivi du message de Windows.

### F7 nouveau dossier, Maj F4 nouveau fichier texte, `md`

- **F7** ouvre la fenêtre « Nouveau dossier », texte « Nom du dossier : », champ « Nouveau dossier » tout sélectionné, bouton « Créer ». Un nom avec `\` crée les sous-dossiers d'un coup (`a\b\c`), comme Total Commander **(R)**.
- **Maj F4** ouvre la fenêtre « Nouveau fichier texte », texte « Nom du fichier : », champ « nouveau.txt » (le nom sans l'extension sélectionné), bouton « Créer ». Le fichier est créé vide, sans s'ouvrir **(R : F4 arrive au lot 4)**.
- Refus sous le champ : ceux du renommage (avec `\` permis pour F7) ; « « Nouveau dossier » existe déjà ici. » si un élément du dossier porte ce nom.
- Après la création, le curseur va sur le nouvel élément (le premier niveau pour `a\b\c`).
- **`md <nom>`** et **`mkdir <nom>`** **(R)** dans la ligne de commande créent le dossier comme F7, relatif au dossier du volet actif ou absolu, sans fenêtre ; `md` seul ne fait rien. Un nom refusé ou un échec va dans la ligne d'alerte : « Impossible de créer « … » : » suivi de la raison.
- Le dossier vide garde « Ce dossier est vide. » sans aide **(R)** : le lot 1 la reportait au lot 3 (« F7 crée un dossier, Maj F4 un fichier texte »), mais aucune touche ne s'écrit dans l'interface.

### F8 et Suppr, Maj Suppr

- **F8** et **Suppr** ouvrent la fenêtre « Supprimer » : « Envoyer « rapport.pdf » à la corbeille ? », « Envoyer 3 éléments à la corbeille ? ». Boutons « Annuler », « Corbeille » (corail). Entrée vaut « Corbeille ».
- **Maj Suppr** ouvre « Supprimer définitivement » : « Supprimer définitivement « rapport.pdf » ? Cette suppression ne s'annule pas. » ; boutons « Annuler », « Supprimer » (fond `#d6543d`, encre blanche) **(R)**.
- Les deux demandent toujours **(R : Total Commander et le prototype ; « ne plus demander pour la corbeille » viendra avec Paramètres)**.
- **Ce que la corbeille ne prend pas** (lecteur réseau, clé USB, élément plus gros que la corbeille, corbeille éteinte) : Hold le sait avant de demander (`fastrecycle::bin_refuses_any`, lecture des réglages de la corbeille, sur un fil de travail pendant que la fenêtre s'ouvre). La fenêtre devient « Supprimer définitivement », avec le texte « Ces éléments ne peuvent pas aller à la corbeille : ils seront supprimés définitivement. » et le bouton « Supprimer ». Un mélange se traite en deux : ce que la corbeille prend y va, le reste est nommé dans ce texte.
- La corbeille passe par `fastrecycle` (un renommage par élément sur un disque NTFS fixe), le reste par le moteur du shell, qui garde ses propres fenêtres pour un fichier utilisé par un autre programme **(R : la fenêtre « fichier utilisé » de Hold attendra)**.
- Une suppression longue (plus de 600 ms) a sa carte dans la fenêtre des copies, titrée « Corbeille : 3 éléments » ou « Supprimer : 3 éléments ».
- Le curseur reste au même rang de la liste (l'entrée suivante prend la place).

### Le presse-papiers

- **Ctrl C** et **Ctrl X** mettent la sélection dans le presse-papiers de Windows, au format de l'Explorateur (liste de fichiers et effet « copier » ou « couper ») : l'Explorateur et les autres programmes collent ce que Hold copie.
- **Ctrl V** colle dans le dossier du volet actif, sans fenêtre de destination, ce que Hold ou un autre programme a copié ou coupé : une copie, ou un déplacement pour « couper ». « Si un fichier existe » vaut « demander ». Coller une copie dans le dossier d'origine duplique (`nom (2).ext`). Après un déplacement, le presse-papiers est vidé, comme l'Explorateur.
- Ctrl V sans fichiers dans le presse-papiers ne fait rien.
- Rien ne marque les éléments coupés dans la liste **(R : Total Commander ne les marque pas)**.
- **Ctrl Maj C** copie le chemin complet de la sélection, un par ligne ; sur `..` sans marque, le dossier du volet. **Ctrl Alt C** copie les noms seuls **(R : même code, déjà dans `docs/shortcuts.md`)**.
- Dans la ligne de commande qui contient du texte, Ctrl C, Ctrl X, Ctrl V, Ctrl Z et Ctrl Y agissent sur le texte, comme dans tout champ ; la ligne vide les laisse à la liste **(R)**.

### La file d'attente

- Toute opération qui écrit beaucoup passe par la file : copier, déplacer vers un autre volume, coller, dupliquer, supprimer, et leurs annulations. Renommer, créer, déplacer sur un même volume ne font pas la queue : ils partent tout de suite, sur un fil de travail.
- **Voies** **(R, spec générale)** : une opération porte les disques physiques de sa source et de sa destination. Elle part dès qu'aucune opération en cours ne touche un de ses disques ; vers des disques différents, plusieurs opérations avancent ensemble. Tout ce qui passe par le réseau suit une seule voie « réseau » : une opération réseau à la fois.
- **« File d'attente »** (le bouton ou F2 dans la fenêtre Copier) met l'opération derrière toutes celles déjà dans la file, même si ses disques sont libres, comme la file de Total Commander.
- Une opération en attente montre pourquoi : « après la copie en cours » (même disque, ou mise en file), « après l'opération en cours » quand rien de ce qu'elle attend n'est une copie (lot 4), « réseau, une copie à la fois ».
- **Pause** arrête l'opération entre deux morceaux (le fichier en cours s'arrête au morceau près) ; **Reprendre** la relance. Une opération en pause garde sa voie.
- **Annuler** arrête l'opération : ce qui est déjà copié reste, un fichier remplacé à moitié garde l'ancien (le remplacement se fait par un nom temporaire), un déplacement garde chaque source dont la copie n'est pas finie. L'annulation d'une opération en attente la retire de la file.
- **Ctrl Alt P** met tout en pause, ou reprend tout si tout est en pause ; **Ctrl J** montre ou range la fenêtre des copies. L'action « Annuler la copie en cours » reste sans touche, comme `docs/shortcuts.md` le dit.
- **Quitter avec des opérations en cours** (Alt F4, Fermer) ouvre « Des copies sont en cours » : « Quitter arrête 2 opérations. Ce qui est déjà copié reste. » ; boutons « Continuer les copies » (par défaut) et « Quitter quand même ».

### La fenêtre des copies

D'après `Main.dc.html` (fenêtre flottante) et `Apercu.dc.html` (liste des tâches).

- **Quand elle s'ouvre** : quand une opération dure plus de 600 ms (`transfer.rs`) ; une opération plus brève ne se voit que dans la liste. Une fois rangée dans la barre de titre, elle ne se rouvre pas pour les opérations suivantes : le « +N » de l'indicateur grandit **(R)**. Elle se rouvre d'elle-même pour une question (conflit, place) ou quand une opération finit en erreur.
- **Où** : une carte flottante dans la fenêtre de Hold, en bas à droite, au-dessus de la barre des touches (droite 16 px, bas 96 px), 340 px de large, rayon 14 px, fond `--at-card`, contour `--at-line2` et ombre de la maquette. Elle passe au-dessus des volets sans les pousser.
- **En-tête** : « Copies · 1 sur 3 » (opérations en cours sur toutes celles de la fenêtre), puis le bouton Réduire (28 × 28 px, trait de 10 px, info-bulle « Réduire dans la barre de titre »).
- **Une carte par opération en cours** (fond `--at-raise`, rayon 10 px) : le titre (une ligne, coupée par …), le pourcentage à droite ; la barre de 6 px (corail, fond `--at-well`) ; la ligne de détail en Geist Mono 12 px, encre secondaire ; les boutons « Pause » (ou « Reprendre ») et « Annuler ».
- **Titres** **(R, d'après la maquette)** : une copie n'a pas de verbe, les autres en ont un.

| Opération | Titre |
|---|---|
| Copier, coller une copie | « rapport.pdf → E:\Sauvegarde », « 3 dossiers → E:\Sauvegarde », « 1 248 fichiers → … », « 5 éléments → … » (fichiers et dossiers mêlés) |
| Déplacer, coller ce qui était coupé | « Déplacer 3 éléments → D:\Archives » |
| Dupliquer | « Dupliquer rapport.pdf » |
| Corbeille, suppression | « Corbeille : 3 éléments », « Supprimer : 3 éléments » |
| Une annulation (Ctrl Z) | « Annuler : » suivi du titre de l'opération annulée |

- **Détail** : « préparation… » pendant que le plan se fait ; puis « 184 Mo/s · encore 0:41 » (vitesse lissée sur 4 s, temps restant de `transfer.rs`) ; « en pause » ; pour une suppression, « 1 204 sur 3 410 éléments ».
- **Les opérations en attente** : le bouton « File d'attente (2) » sous les cartes en cours déplie leurs cartes, au style de `Apercu.dc.html` : titre, état « en attente » à droite, barre vide en encre secondaire, la raison en détail ; un bouton « Annuler » par carte.
- **Fin** : une carte finie reste 4 s, état « fini », détail « Copié : 1 248 fichiers → E:\Sauvegarde » (« Déplacé : », « Envoyé à la corbeille : », « Supprimé : »), puis s'en va. La fenêtre se ferme quand sa dernière carte s'en va.
- **Erreurs** : une opération finie avec des éléments non faits garde sa carte, état « erreurs » en corail, détail « 3 éléments non copiés » et un bouton « Détails » qui déplie la liste (nom, puis le message de Windows) ; « Fermer » la retire. Une opération qui n'a rien pu faire (destination introuvable) dit en détail « Impossible de copier : » suivi du message de Windows.
- **Clavier** : la fenêtre ne prend pas le clavier toute seule ; un clic dans la fenêtre le lui donne (Tab entre ses boutons), Échap la range et rend le clavier au volet.

### L'indicateur de la barre de titre

- Visible dès qu'il y a une opération dans la fenêtre des copies **et** que celle-ci est rangée. Place **(R)** : à droite, après le bouton « Mise à jour prête » s'il est là, avant « Deux volets ».
- Le bouton de la maquette : 28 px de haut, rayon 8 px, fond `--at-card`, 12 px ; l'icône copie corail de 14 px, le pourcentage (chiffres tabulaires), une mini-barre de 64 × 4 px, le temps restant en encre secondaire, et « +2 » (fond `--at-raise`) quand des opérations attendent. Le pourcentage et le temps sont ceux de toutes les opérations en cours réunies.
- `aria-label` : « Copies en cours : 62 %, 2 en attente » ; info-bulle identique. Un clic rouvre la fenêtre.
- En pause, le temps est remplacé par « en pause ». Il disparaît quand la fenêtre se ferme.
- La barre de titre garde sa hauteur ; le chemin du volet actif se coupe (…) pour lui faire place. Rien ne bouge dans les volets. *(Le chemin ne figure plus dans la barre de titre : retiré par décision du propriétaire du 2026-12-24 (qitem-20261224140221-245b869ac1a4d7ba) ; il reste dans la ligne du chemin du volet et dans l'en-tête des résultats de recherche.)*

### Conflits de noms

- Les dossiers de même nom se fusionnent sans question (comme l'Explorateur et rustyfiles). Les fichiers de même nom suivent « Si un fichier existe ».
- Avec « demander », le moteur pose tous les conflits de l'opération d'un coup, avant d'écrire (`fastcopy`) ; la fenêtre « Ce nom existe déjà » les présente un par un **(R)** :
  - le texte « « rapport.pdf » existe déjà dans E:\Sauvegarde. » ;
  - deux lignes en Geist Mono : « Nouveau : 1,2 Mo · 20/12/2026 15:33 » et « Existant : 1,1 Mo · 18/12/2026 09:41 », le plus récent suivi de « · plus récent » ;
  - les boutons « Remplacer », « Ignorer », « Garder les deux », « Renommer… », puis « Annuler la copie » à gauche ;
  - la case « Faire de même pour les 11 autres conflits » quand il en reste.
- « Garder les deux » nomme la copie `rapport (2).pdf`. « Renommer… » change le texte en un champ « Nouveau nom : » rempli de ce nom libre ; Entrée valide.
- Un fichier contre un dossier (ou l'inverse) ne se remplace pas : « Remplacer » est grisé, avec l'info-bulle « Un dossier et un fichier ne se remplacent pas ».
- Le focus est sur « Ignorer » (rien n'est perdu) ; Entrée choisit le bouton qui a le focus ; Échap vaut « Annuler la copie » **(R)**.
- Plusieurs opérations qui demandent en même temps : une fenêtre à la fois, dans l'ordre où elles ont demandé.
- **Remplacer garde l'ancien fichier** **(R)** : le fichier remplacé va à la corbeille quand elle le prend (même règle que F8), sinon il est effacé. Ctrl Z sur la copie le rend.
- **Pas assez de place** : avant d'écrire, le moteur compare la taille à copier et l'espace libre ; s'il manque de la place, la fenêtre « Pas assez de place » dit « Il faut 12,4 Go sur E: ; 3,1 Go sont libres. » ; boutons « Annuler la copie », « Copier quand même », « Réessayer ».

### Annuler et rétablir

- **Ctrl Z** annule la dernière opération finie de Hold, où qu'elle ait eu lieu (pas seulement dans le dossier ouvert), comme l'Explorateur ; **Ctrl Y** la rétablit **(R)**. Ces deux touches entrent dans `docs/shortcuts.md` (Fichiers), avec leurs actions `undo` et `redo`.
- Ce qui s'annule, et comment :

| Opération | Annuler | Rétablir |
|---|---|---|
| Renommer | rendre l'ancien nom | renommer à nouveau |
| Nouveau dossier, nouveau fichier | l'envoyer à la corbeille | le recréer |
| Copier, dupliquer, coller une copie | envoyer les copies faites à la corbeille, et rendre les fichiers remplacés depuis la corbeille | copier à nouveau, avec les mêmes choix de conflit |
| Déplacer, coller ce qui était coupé | remettre chaque élément où il était | déplacer à nouveau |
| Corbeille | rendre les éléments à leur place depuis la corbeille | les renvoyer à la corbeille |
| Supprimer définitivement | ne s'annule pas : la fenêtre l'a dit | – |

- L'annulation ne supprime jamais définitivement **(R)** : ce qu'elle retire va à la corbeille (sinon, sur un lecteur sans corbeille, elle demande « Supprimer définitivement » comme Maj Suppr).
- Une annulation qui tomberait sur un élément changé depuis (un nom repris par un autre fichier, un élément disparu) le saute et le dit dans la ligne d'alerte : « Annulation incomplète : 2 éléments ont changé depuis. » ; le reste est annulé.
- Une opération en cours ne s'annule pas par Ctrl Z : Ctrl Z annule la dernière opération finie, et l'annulation d'une copie en cours se fait par son bouton « Annuler ». Une copie annulée en cours de route s'annule ensuite par Ctrl Z pour ce qu'elle a fait.
- Une annulation longue passe par la file, avec sa carte. Une annulation est une opération de plus : Ctrl Y la défait. Une nouvelle opération efface ce qu'on pouvait rétablir.
- Rien à annuler, ou à rétablir : la touche ne fait rien **(R : pas de message bref)**.
- L'historique garde 100 opérations, en mémoire, oubliées à la fermeture de Hold **(R)**.
- Après une annulation, le curseur va sur l'élément rendu quand il est dans le dossier ouvert.
- Les opérations faites par le menu contextuel avec les articles de Windows (Envoyer vers, 7-Zip…) ne sont pas dans l'historique de Hold.

### L'élévation pour une opération

- Ce que Hold n'a pas le droit de faire (copier dans `C:\Program Files`, créer un dossier dans `C:\Windows`, renommer un fichier protégé) est repassé au moteur de Windows, qui ouvre sa fenêtre « Accès au dossier de destination refusé » avec le bouton « Continuer » au bouclier ; accepter donne les droits pour cette opération seulement, comme l'Explorateur.
- Hold ne demande jamais les droits pour lui-même et ne tourne jamais en administrateur.
- La fenêtre de Windows appartient à celle de Hold (`set_dialog_owner`). Refuser laisse ces éléments dans les erreurs de l'opération : « Accès refusé ».
- Sans fenêtre du shell en marche (Explorateur arrêté), le moteur de Windows ne finit jamais (`engine_guard.rs`) : Hold ne l'appelle pas et l'élément va dans les erreurs avec « Windows ne peut pas demander les droits sans l'Explorateur. » **(R)**.

### La liste suit le disque

- Chaque onglet des volets montrés surveille son dossier, sans ses sous-dossiers. Un onglet du volet caché ne surveille rien (il ne liste rien, lot 2) ; montré à nouveau, il se relit.
- Les changements arrivent par paquets (150 ms de calme au plus, et au moins toutes les 750 ms pendant une rafale) **(R)**. Hold relit les seuls noms changés et met à jour leurs entrées : ajout, retrait, taille, date. Au-delà de 256 noms, ou quand Windows a perdu des événements, le dossier se relit en entier, comme Ctrl R, sans « … » ni ligne vide pendant ce temps.
- Le curseur reste sur son entrée ; si elle disparaît, il prend l'entrée qui vient à son rang. Les marques et les tailles de dossiers restent sur leurs entrées ; celles d'une entrée disparue s'en vont. Une entrée renommée par un autre programme garde ses marques **(R)**.
- Le tri place les nouvelles entrées sans bouger la vue : la première ligne visible reste la même, sauf si le curseur sortirait de l'écran.
- Le dossier ouvert qui disparaît (supprimé, clé retirée) : l'onglet remonte au premier parent qui existe, avec l'alerte du lot 1 « Ce dossier n'existe plus : … ».
- Un dossier qu'on ne peut pas surveiller (certains partages réseau, des dossiers virtuels) ne l'est pas, sans le dire : Ctrl R reste le moyen de le relire **(R)**.
- Ctrl R et F2 relisent toujours le dossier à la demande.

### Les tailles des dossiers

Le lot 2 les gardait en mémoire jusqu'au changement de dossier, faute de surveillance (décision 12 du lot 2).

- Une taille calculée (Espace, Alt Maj Entrée) est gardée par chemin, en mémoire et sur disque (`%LOCALAPPDATA%\Hold\sizes.json`, les 10 000 plus récentes) **(R)**, avec sa date de calcul.
- Un dossier qui a une taille gardée la montre dès qu'il apparaît dans une liste, puis Hold la **vérifie en arrière-plan** : il la recalcule sans « … », après les calculs demandés, un dossier à la fois par onglet, et la remplace si elle a changé. Une taille partielle garde son « + ».
- Les opérations de Hold oublient la taille des dossiers qu'elles touchent et de leurs parents : celle-ci repasse par « … » et se recalcule si le dossier est dans une liste ouverte.
- La surveillance du dossier ouvert oublie la taille d'un sous-dossier qui change de date ou qui disparaît.
- Ctrl R recalcule les tailles gardées des dossiers de la liste (au lot 2, il les oubliait).
- Le tri par taille et le poids marqué comptent les tailles gardées.

### Le menu contextuel

D'après `Contexte.dc.html` et ses quatre cas (`CtxFichier`, `CtxPlusieurs`, `CtxDossier`, `CtxFond`).

- **Clic droit** sur une ligne marquée : le menu de toutes les entrées marquées (montrées). Sur une ligne non marquée : le curseur y va et le menu est celui de cette entrée seule, les marques restent **(R : Total Commander)**. Sur le fond de la liste (sous les lignes) : le menu du dossier ouvert. Sur `..` : rien.
- **Maj F10** et la touche **Menu** ouvrent le menu de la sélection à la ligne du curseur **(R : comme le prototype ; action `contextMenu` ajoutée à `docs/shortcuts.md`, avec le nom de touche `ContextMenu`)**.
- **Le menu est celui de Windows** (`IContextMenu`, le menu classique, dans le thème clair ou sombre de Hold), avec les articles de Hold mêlés à ceux de Windows, dans l'ordre de la maquette :

| Cas | Articles, de haut en bas (ceux de Hold en gras) |
|---|---|
| Un fichier | Ouvrir, Ouvrir avec ▸ · **Couper**, **Copier**, **Renommer**, **Supprimer**, **Copier le chemin** · les articles du type de fichier et des extensions (Partager, 7-Zip ▸, Envoyer vers ▸…) · Propriétés |
| Plusieurs entrées | « 3 éléments » (grisé) · Ouvrir · **Couper**, **Copier**, **Supprimer**, **Copier les chemins** · Partager, extensions, Envoyer vers ▸ · Propriétés |
| Un dossier | Ouvrir, **Ouvrir dans un nouvel onglet**, **Ouvrir dans l'autre volet** · **Ajouter aux favoris** (ou **Retirer des favoris**) · **Couper**, **Copier**, **Renommer**, **Supprimer**, **Copier le chemin** · Ouvrir dans le Terminal, Accorder l'accès à ▸, extensions, Envoyer vers ▸ · Propriétés |
| Le fond de la liste | **Affichage ▸** (**Détails**, **Icônes**, la vue en cours cochée), **Actualiser** · **Coller** (grisé sans fichiers à coller) · Ouvrir dans le Terminal · Nouveau ▸ (de Windows) · Propriétés |

- Les articles de Hold font les actions de Hold : Couper (Ctrl X), Copier (Ctrl C), Coller (Ctrl V), Renommer (Maj F6, dans la liste), Supprimer (F8, avec sa fenêtre), Copier le chemin (Ctrl Maj C), Ouvrir dans un nouvel onglet (Ctrl ↑), Ouvrir dans l'autre volet (Ctrl ← ou Ctrl → selon le côté), Ajouter aux favoris, Affichage, Actualiser (Ctrl R). Les articles de Windows qui font la même chose (son Couper, Copier, Coller, Supprimer, Renommer, Créer un raccourci) sont retirés du menu.
- « Nouveau ▸ Dossier » de Windows passe par F7 de Hold (`MenuOutcome::NewFolder`). Les autres articles de « Nouveau ▸ » sont ceux de Windows : l'élément créé apparaît par la surveillance, hors de l'historique d'annulation **(R)**.
- Les articles de Hold n'ont ni icône ni touche, comme le dit `ExtraItem`. Pour placer les articles de Hold dans cet ordre, sous-menu « Affichage ▸ » et coche compris, la copie de `ctxmenu.rs` étend `ExtraItem` : une place (en tête, avant ou après un groupe de Windows), des enfants, une coche, un état grisé (décisions du 2026-12-21).
- Le libellé de Windows « Propriétés » est gardé tel quel ; **Alt Entrée** ouvre les propriétés de la sélection **(R : même verbe, `docs/shortcuts.md` l'avait déjà)**.
- Le menu s'ouvre au pointeur pour un clic droit, sous la ligne du curseur au clavier. Échap ou un clic ailleurs le ferme.
- Le menu se construit hors du fil de la fenêtre, sur le fil STA du shell : une extension lente ne fige pas Hold. Un menu qui n'est pas prêt en 2 s s'ouvre sans les articles des extensions en retard (`build_deferring`, `MAX_DEFERRED`).

### La barre des touches

- F5 Copier, F6 Déplacer, F7 Nouveau dossier et F8 Supprimer ne sont plus grisés ; F3 et F4 le restent jusqu'au lot 4.

## Raccourcis du lot

Ceux de [`docs/shortcuts.md`](../shortcuts.md), avec ces changements faits dans le même commit que leur code :

- Ajouts : « Annuler » `Ctrl Z` et « Rétablir » `Ctrl Y` (Fichiers) ; « Menu contextuel » `Maj F10`, autre combinaison `Menu` (Fichiers) ; le nom de touche `ContextMenu` dans la liste des noms de `settings.json`. Le total passe de 107 à 110 actions.
- Les touches déjà écrites prennent effet : `Maj F4`, `F5`, `Maj F5`, `F6`, `Maj F6`, `F7`, `F8`, `Suppr`, `Maj Suppr`, `Ctrl C`, `Ctrl X`, `Ctrl V`, `Ctrl Maj C`, `Ctrl Alt C`, `Alt Entrée`, `Ctrl J`, `Ctrl Alt P`, et `F2` dans la fenêtre Copier.
- Nouvelles actions de `keymap` : `copyToOther`, `moveToOther`, `newFolder`, `delete` (qui existaient sans effet), `newFile`, `duplicate`, `renameInPlace`, `deletePermanent`, `clipCopy`, `clipCut`, `clipPaste`, `copyPath`, `copyNames`, `properties`, `contextMenu`, `undo`, `redo`, `showQueue`, `pauseAll`, `cancelCurrent` (sans touche), et `queue`, qui n'agit que dans la fenêtre Copier.

## Architecture

- **hold-core** (Linux) :
  - `ops/` (nouveau) : la demande d'une opération (genre, sources, destination, règle de conflit, mise en file), la lecture et les refus de la destination, la validation d'un nom (`names.rs`), les voies et l'ordonnancement de la file (`queue.rs`, pur : quelle opération part quand une autre finit), la vitesse et le temps restant (`pace.rs`, de `transfer.rs`), l'historique d'annulation (`undo.rs` : une opération finie et ce qui l'inverse, construits sur les paires source → résultat), les titres et détails (`messages.rs`).
  - L'état : les fenêtres ouvertes (Copier, Supprimer, conflit…) sont dans la vue ; l'état porte les opérations, la fenêtre des copies (ouverte ou rangée), les questions en attente, le renommage dans la liste en cours, l'historique d'annulation. Les changements du disque (`Changes`) se posent sur le listage d'un onglet : entrées ajoutées, changées, retirées, génération nouvelle (ADR 0005), curseur, marques et tailles reportés par nom.
  - Les tailles gardées : une table chemin → (taille, partielle, date), chargée et écrite par `hold-engine`.
  - Nouveaux effets : opérations à lancer, mettre en pause, reprendre, annuler ; renommages et créations ; surveillances à poser et à retirer ; presse-papiers ; menu contextuel ; tailles à vérifier.
- **hold-engine** : le service des opérations (`ops.rs`) : un fil par opération en cours, les voies tenues par la règle de `hold-core`, la progression publiée au plus 10 fois par seconde, les questions (conflit, place) qui bloquent le fil de l'opération jusqu'à la réponse de la vue ; le service de surveillance (`watch.rs`) : une surveillance par onglet montré, les paquets de noms relus (`stat`) hors du verrou ; les tailles gardées (`sizes.rs` étendu) et leur fichier.
- **hold-win** : `ops/` (copie, déplacement, corbeille, suppression, restauration, renommage, création, moteur du shell et sa garde), `watch.rs`, `clipboard.rs`, `ctxmenu.rs` et le fil STA, le numéro du disque physique d'un chemin (pour les voies), les noms réservés.
- **Instantané** : les opérations (identifiant, titre, état, pourcentage, détail, raison d'attente, erreurs), la fenêtre des copies (ouverte ou rangée), l'indicateur, la question en attente (conflit avec ses deux fichiers, place), le renommage en cours, « peut annuler » et « peut rétablir ». La progression ne change pas la génération des listes.
- **Commandes Tauri** (cinq endroits chacune, comme au lot 2) : `op_start`, `op_pause`, `op_resume`, `op_cancel`, `ops_window`, `answer_conflicts`, `answer_room`, `rename_entry`, `create_entry`, `context_menu`, `context_choice`. Les touches simples (Ctrl C, Ctrl Z, F8…) passent par `act`.

## Ne rien perdre

Les règles que les tests du plan vérifient :

1. Un fichier remplacé est copié sous un nom temporaire, puis échangé ; une copie coupée laisse l'ancien en place.
2. Un déplacement vers un autre volume efface une source seulement après que sa copie a la même taille et la même date.
3. Un fichier remplacé va à la corbeille quand elle le prend.
4. Une annulation n'efface jamais définitivement.
5. Une suppression définitive demande toujours, et dit qu'elle ne s'annule pas.
6. Un dossier n'est jamais copié ni déplacé dans lui-même.
7. Une opération en cours à la fermeture de Hold ne s'arrête que sur « Quitter quand même ».

## Mesures

Celles des lots 1 et 2, plus :

| Mesure | Cible |
|---|---|
| Copier 10 000 petits fichiers (4 Ko) sur un même disque NVMe | < 2 s **(R : rustyfiles 1,0 s, l'Explorateur 17 s)** |
| Copier un fichier de 4 Go sur un même disque NVMe | au moins le débit de l'Explorateur |
| Corbeille d'un dossier de 20 000 fichiers sur NTFS | < 1 s |
| Un fichier créé par un autre programme dans le dossier ouvert, jusqu'à sa ligne dessinée | < 500 ms |
| Renommer (Entrée dans le champ) jusqu'au nouveau nom dessiné | < 100 ms |
| Pendant une copie de 10 000 fichiers : une touche jusqu'au curseur dessiné | < 16 ms au 95e centile, aucune image de plus de 50 ms |
| Clic droit jusqu'au menu affiché, sur un fichier `.txt` | < 300 ms |

## Questions pour le propriétaire

1. **Remplacer garde l'ancien fichier dans la corbeille** (décision 11) : sûr, mais la corbeille se remplit lors de grosses copies qui remplacent beaucoup. L'autre voie : effacer l'ancien, et Ctrl Z ne le rend pas.
2. **Le filtre rapide** (ajouté au lot 2 après l'écriture de ce lot) : les opérations ignorent les marques cachées par le filtre (décision 2). Le contraire est celui de Total Commander, où le filtre démarque.
3. **Hold sans l'Explorateur** (Berth peut-il le remplacer ?) : sans fenêtre du shell, ni la corbeille pour ce que `fastrecycle` ne prend pas, ni l'élévation ne marchent (décision 22).

## Décisions prises sans question (« tout comme recommandé »)

Le propriétaire a demandé le 2026-12-21 de lancer le lot 3 et, pour les choix, « tout comme recommandé ». Ces choix, marqués **(R)** plus haut, comblent ce que la feuille de route, la maquette et le prototype laissaient ouvert :

1. Sélection d'une opération : les marques montrées, sinon le curseur ; marques effacées au lancement.
2. Avec le filtre rapide, les marques cachées ne comptent pas.
3. « Si un fichier existe » dans la fenêtre Copier, pas dans la fenêtre des copies ; non gardé.
4. Bouton « File d'attente » et F2 dans la fenêtre Copier.
5. Destination absente : nouveau nom pour une seule entrée, sinon dossiers créés (Total Commander).
6. F5 vers le dossier d'origine duplique ; Maj F5 ouvre une fenêtre pour une entrée, aucune pour plusieurs ; nom libre `nom (2).ext`.
7. Renommer dans la liste (Maj F6), Tab passe à la suivante ; le prototype ouvrait une fenêtre.
8. F7 avec `\` crée les sous-dossiers ; `md` et `mkdir` ; Maj F4 crée sans ouvrir ; pas d'aide dans le dossier vide.
9. F8 et Maj Suppr demandent toujours ; « Supprimer » définitif en rouge ; ce que la corbeille ne prend pas est dit avant.
10. Les fenêtres de Windows pour un fichier utilisé ; Ctrl V sans fichiers ne fait rien ; pas de marque des éléments coupés ; Ctrl Alt C ; Ctrl C X V Z Y dans la ligne de commande non vide agissent sur le texte.
11. Remplacer envoie l'ancien fichier à la corbeille quand elle le prend.
12. Voies par disque physique, une voie réseau ; une opération courte (renommer, créer, déplacer sur un volume) ne fait pas la queue.
13. La fenêtre des copies : carte flottante de `Main.dc.html` avec la liste d'attente de `Apercu.dc.html` ; ouverte après 600 ms, pas rouverte une fois rangée (sauf question ou erreur) ; cartes finies 4 s ; titres sans verbe pour une copie.
14. L'indicateur après « Mise à jour prête », avant « Deux volets ».
15. Conflits un par un, « pour tous » par une case ; focus sur « Ignorer », Échap annule la copie ; « Renommer… » en champ.
16. Fenêtre « Pas assez de place » ; fenêtre « Des copies sont en cours » en quittant.
17. Ctrl Z et Ctrl Y globaux, 100 opérations en mémoire ; l'annulation passe par la corbeille ; rien à annuler ne fait rien.
18. Ctrl Alt P sur toutes les opérations ; « Annuler la copie en cours » sans touche.
19. Surveillance de chaque onglet montré, paquets de 150 ms, relecture au-delà de 256 noms ; un dossier non surveillable ne le dit pas.
20. Tailles des dossiers gardées sur disque (10 000), vérifiées en arrière-plan, oubliées par les opérations et la surveillance ; Ctrl R les recalcule.
21. Clic droit comme Total Commander (ligne non marquée : elle seule) ; Maj F10 et Menu ; Alt Entrée ; « Nouveau ▸ » de Windows hors de l'historique sauf Dossier.
22. Élévation par le moteur de Windows, sans `rf-elevate` ; sans Explorateur, une erreur.
23. Hors du lot : le journal de reprise, le collage d'images, la page Paramètres › Copies.
