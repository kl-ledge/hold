# Fonctionnalités

Tout ce que Hold doit savoir faire, d'où vient chaque idée et dans quel lot elle arrive. Les lots sont décrits dans le [plan](plans/2026-12-21-hold-roadmap.md).

Source :

- **RF** : rustyfiles le fait déjà ; Hold reprend son code ([`vendor/rustyfiles/`](../vendor/rustyfiles/)) ou son comportement.
- **TC** : Total Commander le fait ; Hold reprend le geste, sans code.
- **Hold** : nouveau, demandé pendant la conception de la maquette.

Dans la colonne Maquette, **proto** veut dire que le prototype cliquable le fait déjà, **écran** qu'un écran de la maquette le montre, et **—** que rien n'est dessiné encore.

## Fenêtre et volets

| Fonctionnalité | Source | Lot | Maquette |
|---|---|---|---|
| Un seul dossier à l'écran par défaut ; « Deux volets » (bouton ou Ctrl F11) partage la fenêtre | Hold | 1–2 | proto |
| Deux volets côte à côte, chacun avec ses onglets ; Tab passe de l'un à l'autre | TC, RF | 2 | proto |
| Volet actif marqué par un liseré corail à deux volets ; onglets en pastilles, l'actif rempli | Hold | 1 | proto |
| Échanger les volets (Ctrl U), ouvrir le dossier sous le curseur dans le volet gauche ou droit (Ctrl ←, Ctrl →) | TC | 2 | proto |
| Onglets : nouveau, fermer, rouvrir le dernier fermé, verrouiller, Alt 1 à 9 ; fermer le seul onglet d'un volet ferme le volet, à deux volets | TC, RF | 1 | proto |
| Onglets glissés hors de la fenêtre pour en faire une nouvelle ; sessions d'onglets enregistrées — sortis du lot 8 le 2026-12-26 à la demande de la propriétaire, idée pour plus tard ([plan](plans/2026-12-21-hold-roadmap.md#idées-pour-plus-tard)) | RF | plus tard | écran |
| Ligne du chemin au-dessus de chaque liste (`D:\Projets\berth\*.*`), avec la navigation, l'espace libre et la vue du volet | TC | 1 | proto |
| Segments du chemin cliquables dans la ligne du chemin, Ctrl L pour taper un chemin | RF | 1 | proto |
| Lecteurs dans une fenêtre sous la puce du lecteur, avec leur espace libre (lot 1) ; favoris sous un bouton étoile de la ligne du chemin, en groupes et sous-menus (lot 2) | Hold, TC | 1–2 | écran |
| Barre latérale, affichée par défaut, à masquer et à régler : favoris, dossiers de Windows, lecteurs, récents, puis connexions avec les sources distantes, dans leurs dossiers imbriqués et repliables ([spec](specs/2026-12-25-hold-barre-laterale-design.md)) | Hold | après 7 | proto |
| Barre des touches de fonction en bas (F3 à F8, Alt F4) : elle montre les touches en vigueur, seul endroit hors de Paramètres où des touches s'affichent ; elle peut être masquée | TC | 2 | proto |
| Barre de raccourcis sous la barre de titre, à masquer dans Paramètres : des fonctions de Hold et des programmes, lancés avec le dossier ou les éléments du volet ; les programmes se trouvent aussi dans la palette ([spec](specs/2026-12-28-hold-raccourcis-design.md)) | TC | après 9 | proto |
| Ligne de commande sous les volets, limitée à leur largeur ; Ctrl / y va, ou les lettres tapées avec le réglage `letters` | TC | 2 | proto |
| « Quoi de neuf » : au premier démarrage après une mise à jour, une page montre une fois les nouveautés, un court clip et une ou deux phrases pour chacune ; à revoir depuis Paramètres › À propos ([spec](specs/2026-12-29-hold-quoi-de-neuf-design.md)) | Hold | suivant | proto |
| Bouton Paramètres (engrenage) dans la barre de titre, Ctrl , | Hold | 6 | proto |
| Look de Berth : palette « Établi » de Ledge, Geist, thème clair et sombre, fenêtre opaque | Hold | 1 | écran |

## Liste des fichiers

| Fonctionnalité | Source | Lot | Maquette |
|---|---|---|---|
| Listage hors du fil de la fenêtre : un dossier lent ou énorme ne la fige jamais | RF | 1 | — |
| Colonnes Nom, Ext. (séparée, comme TC), Taille, Modifié ; tri au clic, inverse au second clic | TC | 1 | proto |
| Dossiers d'abord, `..` en tête, `<DOSSIER>` et `<HAUT>` dans la colonne Taille | TC | 1 | proto |
| Taille d'un dossier calculée à la demande (Espace sur un dossier, Alt Maj Entrée pour tous) ; gardée en mémoire au lot 2 ; au lot 3, gardée sur disque (10 000 dossiers), montrée aussitôt puis vérifiée en arrière-plan | TC, RF | 2, 3 | proto |
| Vues Détails et Icônes ; plus tard liste, colonnes, Photos | RF | 1, 8 | écran |
| Icônes et miniatures du shell, en cache disque | RF | 1 | — |
| Colonne d'état Git, étiquettes de couleur, regroupement | RF | 8 | — |
| Fichiers cachés affichés ou non (Ctrl H) | RF | 1 | — |
| Actualiser à la demande (Ctrl R) | TC | 1 | — |
| Liste qui suit les changements du dossier ouvert, sans Ctrl R | RF | 3 | — |

## Navigation

| Fonctionnalité | Source | Lot | Maquette |
|---|---|---|---|
| Entrée ouvre, Retour arrière remonte, Alt ← → dans l'historique, Ctrl \ racine du lecteur | TC | 1 | proto |
| Historique des dossiers (Alt ↓), dossiers favoris (Ctrl D) avec des sous-menus imbriqués sur plusieurs niveaux : `Ctrl D` ouvre le menu des favoris sur le volet actif, choisir un favori l'ouvre dans ce volet, et le menu commence par « Ajouter le dossier courant » | TC | 2 | proto, écran |
| Saut rapide par nom (Ctrl Alt lettre, ou lettres seules au choix) | TC | 2 | proto |
| Début, Fin, Page préc., Page suiv. | TC | 1 | proto |
| Choisir le lecteur d'un volet (Alt F1, Alt F2) : `Alt F1` ouvre la liste des lecteurs pour le volet gauche, `Alt F2` pour le volet droit ; une lettre ou les flèches puis Entrée choisissent, et le lecteur s'ouvre dans ce volet ; avec un seul volet, les deux ouvrent les lecteurs de ce volet | TC | 1 | écran |
| Partages SMB, buckets S3, SFTP et FTP comme des dossiers, connexions gérées dans Paramètres › Connexions et ouvertes sous la puce du lecteur ([spec](specs/2026-12-23-hold-sources-distantes-design.md)) | RF, TC, Hold | après 7 | écran |
| Connexions rangées en dossiers et sous-dossiers (`Travail/Documents/Production`) : liste sur toute la largeur, un bloc par dossier sous son chemin, filtre, une page par connexion ; dossiers créés par « Nouveau dossier » ou par le menu d'un dossier, qui les renomme, les déplace et les supprime ; connexions et dossiers déplacés aussi par glisser-déposer ; champ « Dossier » sur la page ([spec](specs/2026-12-29-hold-reglages-connexions-design.md)) | Hold, TC | après 7 | proto |
| Bastions SSH : un onglet « Bastions » dans Paramètres › Connexions, le champ « Bastion » d'une connexion SFTP, S3 ou FTP, qui en choisit un ou le crée d'après une adresse, le proxy du PC pour FTP, `ProxyJump` et `ProxyCommand` de `~/.ssh/config` suivis, et Ctrl Alt T par le même chemin ([spec](specs/2026-12-29-hold-bastions-design.md), [S3 et FTP](specs/2026-12-29-hold-bastions-s3-ftp-design.md), [`ProxyCommand`](specs/2026-12-29-hold-proxycommand-design.md), [écran](specs/2026-12-29-hold-reglages-connexions-design.md)) | Hold | après 7 | proto |

## Sélection

| Fonctionnalité | Source | Lot | Maquette |
|---|---|---|---|
| Espace marque sans bouger le curseur (choix du propriétaire), Inser marque et descend ; fichiers marqués en corail | TC | 2 | proto |
| Maj ↑ ↓, Ctrl A, Ctrl Maj A, inverser (*), même extension (Alt +), Ctrl clic, Maj clic | TC | 2 | proto |
| Sélectionner ou désélectionner par masque (Num + / Num −), restaurer la sélection précédente (Num /) | TC | 2 | proto (fenêtre) |
| Résumé sous la liste : marqués, taille marquée, dossiers et fichiers | TC | 1 | proto |

## Opérations sur les fichiers

| Fonctionnalité | Source | Lot | Maquette |
|---|---|---|---|
| F5 copier et F6 déplacer vers l'autre volet, avec un dialogue qui propose sa destination | TC | 3 | proto |
| Moteur de copie de rustyfiles (17× l'Explorateur sur 10 000 petits fichiers), copies réseau une à la fois | RF | 3 | — |
| Copies en arrière-plan, en file d'attente : pause, reprise, annulation | RF | 3 | proto |
| La copie s'ouvre d'abord dans une fenêtre ; Réduire la range dans un indicateur de la barre de titre (pourcentage, temps restant, nombre en attente), qui ne décale jamais les volets | Hold | 3 | proto, écran |
| Conflits de noms : demander, remplacer (l'ancien à la corbeille), ignorer, garder les deux, renommer, « pour tous » ; un par un | TC, RF | 3 | — |
| Maj F5 dupliquer sur place, Maj F6 ou F2 (lot 5) renommer sur place, F7 nouveau dossier, Maj F7 (lot 8) ou Maj F4 nouveau fichier texte | TC | 3 | proto |
| F8 et Suppr vers la corbeille, Maj Suppr définitivement ; Ctrl Z annule, Ctrl Y rétablit | TC, RF | 3 | proto |
| Annuler et rétablir les renommages, copies, déplacements et suppressions | RF | 3 | proto (suppression) |
| Ctrl C, X, V entre Hold et les autres programmes ; copier le chemin (Ctrl Maj C), les noms (Ctrl Alt C), avec un éclat vert sur ce qui vient d'être copié | TC, RF | 3 | proto |
| Élévation pour une seule opération dans un dossier protégé, par la fenêtre de Windows (moteur du shell) | RF | 3 | — |
| Renommage multiple (Ctrl M) | TC, RF | 8 | écran |
| Comparer les deux volets et sélectionner ce qui diffère, disque, partage, SFTP, FTP/FTPS et S3 compris ; synchroniser (vers le disque et les partages seulement) | TC, RF | 8 | écran |
| Clic droit : menu contextuel de l'Explorateur (`rf-win/src/ctxmenu.rs`), avec les articles de Hold ; Couper, Copier, Coller, Supprimer, Renommer et Nouveau dossier passent par les opérations de Hold ; Maj F10, Menu, Alt Entrée | RF | 3 | écran |
| Glisser-déposer avec les autres programmes | RF | 8 | écran |
| Utilisation du disque avec treemap, doublons | RF | 8 | — |
| Convertir (images, son, vidéo, documents, tableaux) — sorti du lot 8 le 2026-12-26 à la demande de la propriétaire, idée pour plus tard ([plan](plans/2026-12-21-hold-roadmap.md#idées-pour-plus-tard)) | RF | plus tard | écran |

## Aperçu et visionneuse

| Fonctionnalité | Source | Lot | Maquette |
|---|---|---|---|
| Ctrl Q : aperçu rapide à la place de l'autre volet, qui suit le curseur | TC | 4 | proto |
| F3 : visionneuse plein cadre, ↑ ↓ pour le fichier voisin, Échap pour fermer | TC, RF | 4 | proto, écran |
| Texte et code, images, PDF ; fiche d'informations pour le reste | RF | 4 | proto |
| Vidéo et son (moteur `rustdecoder`, lecteur `rf-player`) | RF | 8 | — |
| F4 ouvre l'éditeur choisi dans Paramètres | TC | 4 | proto |

## Archives

| Fonctionnalité | Source | Lot | Maquette |
|---|---|---|---|
| ZIP, 7z, RAR, tar, ISO ouverts comme des dossiers, y compris protégés par mot de passe ; voir, ouvrir et extraire (F5) leurs fichiers ; un programme n'est jamais lancé depuis une archive | RF | 4 | proto (ZIP) |
| Lecture seule signalée dans la ligne du chemin (« archive zip, lecture seule ») | Hold | 4 | proto |
| Entrer (Ctrl PgSuiv) ; compresser (Alt F5) en zip, 7z, tar.gz ou tar.zst, sans jamais remplacer un fichier ; extraire (Alt F9) ; tester (Alt Maj F9) sans rien écrire | TC | 4 | proto |
| Ajouter, supprimer, renommer dans ZIP, 7z et tar | RF | 8 | — |

## Recherche

| Fonctionnalité | Source | Lot | Maquette |
|---|---|---|---|
| Index des noms de tous les lecteurs (parcours et journal USN, sans la MFT ni droits d'administrateur), résultats pendant la frappe (Ctrl F) | RF | 5 | proto |
| Entrée sur un résultat ouvre son dossier avec le curseur dessus | Hold | 5 | proto |
| Recherche avancée (Alt F7) : nom, contenu (Alt Maj F7), taille, date, noms dans les archives ; sans figer la fenêtre, arrêtée par Échap, 10 000 résultats au plus | TC | 5 | écran |
| Filtre rapide du volet (Ctrl S) : la liste ne montre que les noms qui contiennent le texte tapé ; Ctrl S dans le badge passe au saut rapide et retour | TC | 2 | — |
| Résultats dans un onglet du volet actif (Alt F7, ou Maj Entrée dans la liste de Ctrl F), avec une colonne Dossier ; les touches de fichier y marchent, Ctrl PgPréc va au dossier du résultat, Retour arrière y revient, Ctrl R relance | TC | 5 | écran |

## Ligne de commande

| Fonctionnalité | Source | Lot | Maquette |
|---|---|---|---|
| Invite avec le dossier du volet actif ; `cd`, lettre de lecteur (lot 2) ; `md` (lot 3, avec F7) | TC | 2, 3 | proto |
| Un mot qui n'est pas un chemin lance le programme dans le dossier ouvert, sans droits administrateur | RF, TC | 2 | proto (simulé) |
| Ctrl Entrée colle le nom sous le curseur, Ctrl P le chemin du volet ; Ctrl E ou Ctrl ↓ rappellent les 50 dernières commandes ; Tab complète un nom | TC | 2 | — |
| L'interrupteur « Ligne de commande » de Paramètres la cache vraiment ; masquée, les lettres réglées sur la ligne de commande filtrent le volet, les touches qui la visent (Ctrl /, Ctrl Entrée, Ctrl P, Ctrl E, Ctrl ↓) ne font rien, et le texte en cours est gardé | TC, Hold | suivant | — |

## Paramètres

| Fonctionnalité | Source | Lot | Maquette |
|---|---|---|---|
| Raccourcis clavier : 131 actions en 11 catégories, deux combinaisons chacune, saisie au clic, conflits signalés | Hold, TC | 6 | écran |
| Schémas Hold (Total Commander), Explorateur ; import et export | Hold | 6 | écran |
| ~~Import des réglages de Total Commander depuis `wincmd.ini` : raccourcis, favoris et leurs sous-menus, onglets, colonnes, couleurs~~ — retiré le 2026-12-25 à la demande du propriétaire, ne se fera pas | Hold | — | écran |
| Pages Général, Affichage, Volets et onglets, Copies, Recherche et index, Ligne de commande, Archives, Visionneuse, rangées par familles (Apparence, Fichiers, Réseau, Clavier, Hold) dans la colonne, une icône chacune ; page centrée, un bloc par groupe, la commande à droite de son libellé, une liste ou un éditeur sous le sien ([spec](specs/2026-12-29-hold-reglages-connexions-design.md)) | Hold | 6 | écran |

## Agents

Guide : [`agents.md`](agents.md). Spec : [`2026-12-24-hold-agents-design.md`](specs/2026-12-24-hold-agents-design.md). Maquette : [`mockups/agents/`](mockups/agents/index.html).

| Fonctionnalité | Source | Lot | Maquette |
|---|---|---|---|
| Les agents (Claude Code et autres clients MCP, sous Windows ou WSL) lisent par le Hold ouvert avec `hold-mcp.exe` : état, dossiers, recherches, « montrer » | Hold | Agents, 1 | — |
| Ils copient, déplacent, renomment, créent, compressent, extraient et mettent à la corbeille, dans la même file que la personne, sans toucher à ses volets, à son presse-papiers ni à son Ctrl Z | Hold | Agents, 2 | — |
| Indicateur « Agents » de la barre de titre et panneau (Ctrl Maj J) : ce que chaque agent a fait, Répondre, Montrer, Arrêter, Annuler, Détails | Hold | Agents, 2 | écran |
| Suppression définitive demandée par un agent : jamais sans l'accord de la personne, chemins montrés en entier, Entrée refuse, « Plus tard » la laisse en attente | Hold | Agents, 2 | écran |
| Accès des agents : interrupteur dans Paramètres › Général, effet immédiat | Hold | Agents, 2 | écran |
| `hold-mcp.exe` installé avec Hold, qui démarre s'il est fermé | Hold | Agents, 3 | — |

## Avec Berth

| Fonctionnalité | Source | Lot | Maquette |
|---|---|---|---|
| Hold dans le réglage « Gestionnaire de fichiers » de Berth : la case Fichiers du dock et « Afficher dans le dossier » de la recherche l'ouvrent | Hold | 7 | — |
| Une seule fenêtre : `hold.exe "<dossier>"` ouvre un onglet dans le Hold ouvert, `hold.exe --select "<chemin>"` met le curseur sur le fichier, `hold.exe` seul ramène la fenêtre devant | Hold | 7 | — |
| Les fenêtres de Hold sous la case Fichiers du dock (point, aperçus, attention) | Hold | 7 | — |
| Thème, accent et surfaces translucides suivant ceux de Berth | Hold | 7 | — |
| Installateur NSIS par utilisateur et mises à jour signées, comme Berth | Hold | 7 | — |
| ~~Gestionnaire de fichiers par défaut de Windows (dossiers, Win+E), en option~~ — retiré le 2026-12-25 à la demande du propriétaire (pas d'écriture dans le registre), ne se fera pas | RF | — | — |
| ~~Dans les boîtes Ouvrir et Enregistrer des autres programmes, en option~~ — retiré le 2026-12-25 par coord (il faudrait écrire dans le shell ou le registre), ne se fera pas | RF | — | — |
