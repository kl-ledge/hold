# Maquettes

La maquette de Hold a été faite sur une toile de design Claude, « Berth Fichiers, maquette ». Ce dossier en garde une copie, pour qu'elle vive avec le code.

![Les écrans de la toile](apercu-toile.png)

*Les quatre écrans de la toile, dans une version de la journée du 2026-12-21. Les fichiers `.dc.html` ci-dessous sont plus récents que cette image.*

## Les écrans

| Fichier | Écran | Interactif |
|---|---|---|
| [`canvas/Main.dc.html`](canvas/Main.dc.html) | Fichiers : un volet, « Deux volets » pour partager, indicateur de copie dans la barre de titre, fenêtres des lecteurs et des favoris (sans barre latérale), barre des touches de fonction | oui : volets, curseur, deux volets, favoris |
| [`canvas/Apercu.dc.html`](canvas/Apercu.dc.html) | Aperçu (Ctrl Q) d'une image lue dans une archive, et la fenêtre des copies en arrière-plan | non |
| [`canvas/Raccourcis.dc.html`](canvas/Raccourcis.dc.html) | Paramètres › Raccourcis clavier : 106 actions, schémas, import depuis Total Commander | oui : catégories, saisie d'une combinaison, import |
| [`canvas/Contexte.dc.html`](canvas/Contexte.dc.html), [`CtxFichier`](canvas/CtxFichier.dc.html), [`CtxPlusieurs`](canvas/CtxPlusieurs.dc.html), [`CtxDossier`](canvas/CtxDossier.dc.html), [`CtxFond`](canvas/CtxFond.dc.html) | Menu contextuel (clic droit), prévu au lot 3 : un fichier, plusieurs fichiers, un dossier, le fond de la liste ; sombre et clair | non |
| [`canvas/Prototype.dc.html`](canvas/Prototype.dc.html) | Le prototype : une fausse arborescence de quatre lecteurs, le clavier de Total Commander, les copies qui avancent | oui, entièrement |
| [`canvas/canvas.json`](canvas/canvas.json) | La disposition de la toile | |
| [`sources-distantes/`](sources-distantes/) | Sources distantes (SMB, S3, SFTP, FTP), à valider : lecteurs et connexions sous la puce du lecteur, « Nouvelle connexion » pour chaque type, volets SFTP, S3 et FTPS, connexion en cours, mot de passe refusé, première connexion et empreinte changée, connexion perdue, lenteur, hôte injoignable, accès refusé, dossier vide, 41 000 objets, F5 vers SFTP et fenêtre des copies, certificat FTPS invalide, modifications F4 non renvoyées ; tour 2 : Paramètres › Connexions (`Reglages.dc.html`, le type d'abord), `\\serveur` sans connexion et identifiants SMB ; sombre et clair. Toile à part, chaque écran est un état de `Distant.dc.html`. Spec : [`2026-12-23-hold-sources-distantes-design.md`](../specs/2026-12-23-hold-sources-distantes-design.md) | non |
| [`lot-5/`](lot-5/) | Lot 5, la recherche, à valider : Ctrl F dans la barre de titre et ses résultats pendant la frappe, index en construction, lecteurs non indexés et dossiers exclus, aucun nom trouvé, dernières recherches ; Alt F7, la recherche avancée ; l'onglet de résultats pendant et après la recherche ; sombre et clair. Toile à part, chaque écran est un état de `Recherche.dc.html`. Spec : [`2026-12-23-hold-lot-5-design.md`](../specs/2026-12-23-hold-lot-5-design.md) | non |
| [`lot-6/`](lot-6/) | Lot 6, les paramètres, à valider : la fenêtre Paramètres et ses dix rubriques (Général, Affichage, Volets et onglets, Favoris, Raccourcis clavier, Copies, Recherche et index, Ligne de commande, Archives, Visionneuse) ; dans Raccourcis, la saisie d'une combinaison, un conflit, une combinaison gardée par Windows, la recherche par touche, aucune action trouvée, le changement de schéma, l'export et l'import, les entrées de `settings.json` non comprises, les actions pas encore dans Hold ; le dialogue d'une règle de couleur (par masque, par attribut) ; l'import de `wincmd.ini` (ce qui sera repris, le résultat et ce qui est ignoré, Total Commander introuvable) ; sombre et clair. Toile à part, chaque écran est un état de `Parametres.dc.html` ; captures dans [`lot-6/captures/`](lot-6/captures/). Spec : [`2026-12-24-hold-lot-6-design.md`](../specs/2026-12-24-hold-lot-6-design.md) | non |
| [`etroit/`](etroit/) | Hold 0.8.1, la fenêtre étroite : Paramètres avec le libellé au-dessus du réglage sous 1040 px CSS, les rubriques resserrées sous 840 et un choix trop large en colonne sous 720 (Affichage, Copies, Général et Raccourcis clavier à 760 et 680 px, un conflit) ; la barre des touches F complète dès 1080, avec « F7 Dossier » de 700 à 1079, touches seules en dessous (1080, 720 et 680 px) ; les deux volets de la fenêtre des fichiers à 683 px, avec la règle des colonnes qui s'effacent et sans elle, et les résultats d'une recherche où Dossier rétrécit ; la hauteur sous 560 px (barre F puis lignes d'état repliées, l'en-tête de Paramètres qui défile) ; sombre et clair. Toile à part, `Parametres.dc.html`, `Barre.dc.html`, `Volets.dc.html` et `Fenetre.dc.html` prennent une `largeur` ; captures dans [`etroit/captures/`](etroit/captures/). Spec : [`2026-12-24-hold-0.8.1-etroit-design.md`](../specs/2026-12-24-hold-0.8.1-etroit-design.md) | non |
| [`agents/`](agents/) | Le panneau Agents, validé le 2026-12-24 : l'indicateur de la barre de titre (sans agent, au repos, au travail, une question ; fenêtre à 720 px), le panneau ouvert, une opération dans chacun de ses états, la demande de suppression définitive, un conflit ouvert depuis le panneau, le panneau vide, quarante opérations, le réglage dans Paramètres › Général ; les touches et les choix du propriétaire à la fin ; sombre et clair. Une page seule, [`agents/index.html`](agents/index.html), qui s'ouvre dans un navigateur ; captures dans [`agents/captures/`](agents/captures/). Spec : [`2026-12-24-hold-agents-design.md`](../specs/2026-12-24-hold-agents-design.md) | non |
| [`agents-visuel/`](agents-visuel/) | Le panneau Agents plus visuel, version « par urgence » validée le 2026-12-25 : logos des agents, demandes d'abord, dossiers de départ et d'arrivée, indicateur, tous les états ; remplace l'aspect de `agents/` ; sombre et clair. Une page seule, [`agents-visuel/index.html`](agents-visuel/index.html), qui s'ouvre dans un navigateur ; captures dans [`agents-visuel/captures/`](agents-visuel/captures/). Spec : [`2026-12-25-hold-agents-visuel-design.md`](../specs/2026-12-25-hold-agents-visuel-design.md) | oui |
| [`barre-laterale/`](barre-laterale/) | La barre latérale, validée le 2026-12-25 : par défaut, masquée, lecteurs seuls, à droite, connexions, un volet, fenêtre étroite, et Paramètres › Barre latérale ; sombre et clair. Une page seule, [`barre-laterale/index.html`](barre-laterale/index.html), qui s'ouvre dans un navigateur. Spec : [`2026-12-25-hold-barre-laterale-design.md`](../specs/2026-12-25-hold-barre-laterale-design.md) | oui |
| [`lot-8/`](lot-8/) | Lot 8, montré au propriétaire par fournées sans bloquer le travail (2026-12-25) : renommage multiple (Ctrl M) et ses refus, comparer et synchroniser (Maj F2, Ctrl Maj S) en une fenêtre comme Total Commander (variante B, validée par la propriétaire le 2026-12-25 ; A, dans les volets, est écartée), avec la suppression et sa confirmation, utilisation du disque (Ctrl Maj U), glisser-déposer, créer un lien (Ctrl Maj F5), coller une image, reprendre une copie coupée ; troisième fournée : aperçu vidéo et format non lu, ensembles d'onglets, doublons, plusieurs fenêtres, Convertir, colonne Git avec étiquettes et regroupement (les ensembles d'onglets, plusieurs fenêtres et Convertir sont des idées pour plus tard depuis le 2026-12-26 : leurs écrans restent pour la reprise) ; sombre et clair. Une page seule, [`lot-8/index.html`](lot-8/index.html), qui s'ouvre dans un navigateur ; captures claires et sombres (`-clair.png`, `-sombre.png`) dans [`lot-8/captures/`](lot-8/captures/) ; la troisième fournée a ses états vides et ses erreurs. Spec : `2026-12-25-hold-lot-8-design.md` (en cours) | oui |
| [`arborescence/`](arborescence/) | L'arborescence (Ctrl F8), hors lot 8 (2026-12-26) : l'arbre du lecteur dans le volet, déplié jusqu'au dossier ouvert, les lignes de l'arbre (│ ├ └), un dossier lent sur un lecteur réseau, une jonction, les dossiers cachés masqués et montrés, F7 dans l'arbre, le retour à la liste ; sombre et clair. Une page seule, [`arborescence/index.html`](arborescence/index.html), qui s'ouvre dans un navigateur ; captures dans [`arborescence/captures/`](arborescence/captures/). Spec : [`2026-12-26-hold-arborescence-design.md`](../specs/2026-12-26-hold-arborescence-design.md) | oui : flèches, lettres, Ctrl H, F7, Entrée, Échap |
| [`non-enregistre/`](non-enregistre/) | Réglages non enregistrés (lot suivant), validés par le propriétaire le 2026-12-24 : après 5 échecs d'enregistrement de suite, un bandeau ambre en tête de la rubrique ouverte de Paramètres, avec Réessayer et Ouvrir le dossier ; disque plein en sombre et en clair, une autre erreur de Windows. `Parametres.dc.html` est une copie de celle du lot 6, avec deux scènes de plus ; captures dans [`non-enregistre/captures/`](non-enregistre/captures/). Spec : [`2026-12-24-hold-reglages-non-enregistres-design.md`](../specs/2026-12-24-hold-reglages-non-enregistres-design.md) | non |
| [`lot-1/`](lot-1/) | La fenêtre du lot 1 et ses états : clair, lecture en cours, dossier vide, accès refusé, Ctrl L, onglet verrouillé, vue Icônes, fenêtres des lecteurs et des favoris, onglets en pastilles, mise à jour. Toile à part, validée le 2026-12-21 | oui : curseur, onglets, Détails et Icônes, Ctrl L |

**Import de Total Commander retiré (2026-12-25, à la demande du propriétaire) :** c'est un retrait, pas un report, et les états « Total Commander » des maquettes ne se construisent pas. Dans `lot-6/`, ce sont la carte de Général, `Tc`, `TcClair`, `TcResultat` et `TcAbsent` ; dans `etroit/`, la carte Total Commander de Général ; dans `non-enregistre/` (copie de `lot-6/`), les mêmes scènes. L'import des connexions FTP (`wcx_ftp.ini`) est retiré aussi, le même jour : dans `sources-distantes/`, le bouton « Importer depuis Total Commander » de `Reglages.dc.html` ne se construit pas. Les maquettes restent telles qu'elles ont été validées : le chapô de Général y parle encore de l'import.

Sauf `agents/`, `agents-visuel/`, `arborescence/`, `barre-laterale/` et `lot-8/`, ces fichiers sont au format des toiles Claude (`.dc.html` : du HTML avec des gabarits `{{…}}` et une classe de logique). Ils ne s'ouvrent pas tels quels dans un navigateur : ils servent de référence pour les couleurs, les tailles, les textes et les comportements. Le prototype se teste sur la toile.

## Ce que le prototype fait

- Navigation au clavier de Total Commander : flèches, Entrée, Retour arrière, Alt ← →, Ctrl \, Tab, Ctrl →, Ctrl U.
- Un volet, deux avec Ctrl F11 ; onglets (Alt T, Alt W, Alt 1 à 9 : le navigateur garde Ctrl T et Ctrl W).
- Marquage : Espace, Inser, Maj flèches, Ctrl A, *, Alt + ; taille d'un dossier avec Espace.
- F5, F6, Maj F5, Maj F6, F7, Maj F4, F8, Maj Suppr, Ctrl Z, Ctrl C X V, Ctrl Maj C.
- Copies en file d'attente avec indicateur, pause et annulation.
- Archive ouverte comme un dossier, Alt F5, Alt F9 ; Ctrl Q, F3.
- Recherche dans tous les lecteurs (Ctrl F), ligne de commande (`cd`, `mkdir`, lettre de lecteur), saut rapide (Alt lettre), aide (F1).

## Les jetons

Les couleurs sont celles de la palette « Établi » de Ledge, thème sombre, telles que Berth les déclare dans `apps/berth/src/styles/tokens.css` :

| Jeton | Valeur | Usage dans Hold |
|---|---|---|
| `--at-bench` | `#12100c` | fond derrière les volets |
| `--at-side` | `#1e1b17` | barre de titre, barre latérale, barre des onglets |
| `--at-pane` | `#221f1b` | volets, fenêtre |
| `--at-card` | `#2c2924` | boutons, survol, cartes |
| `--at-raise` | `#35312d` | bouton enfoncé, puces de touches |
| `--at-well` | `#191612` | champs, ligne de commande, aperçu |
| `--at-ink` / `--at-ink2` | `#f3eee6` / `#a09a93` | texte, texte secondaire |
| `--at-line` / `--at-line2` | `#f3eee617` / `#f3eee62b` | traits, contours |
| `--at-coral` | `#f27a63` | volet actif, curseur, fichiers marqués, progression |

Police : Geist, et Geist Mono pour les chemins, la ligne de commande et les touches.
