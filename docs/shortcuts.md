# Raccourcis clavier

La liste de départ des actions de Hold et de leurs touches par défaut, reprise de l’écran « Paramètres › Raccourcis clavier » de la maquette ([`docs/mockups/canvas/Raccourcis.dc.html`](mockups/canvas/Raccourcis.dc.html)).

Le schéma par défaut, « Hold », suit **Total Commander**. Chaque action reçoit jusqu’à deux combinaisons, toutes modifiables dans Paramètres › Raccourcis clavier. Le schéma « Explorateur » reprend la table Hold, plus les touches de l’Explorateur de Windows qui ne prennent la place d’aucune touche de Hold : c’est la colonne « Explorateur » des tableaux (vide = comme Hold, `—` = sans touche). Une action n’a que deux combinaisons : pour le dossier parent, `Alt ↑` prend la place de `Ctrl PgPréc`. L’import du `wincmd.ini` de Total Commander n’est pas un schéma : il pose des changements sur le schéma Hold (voir [features.md](features.md)).

Une case vide veut dire « pas de touche par défaut » : l’action existe, à attribuer dans Paramètres.

## Navigation

| Action | Raccourci | Autre combinaison | Explorateur |
|---|---|---|---|
| Ouvrir le fichier ou entrer dans le dossier | `Entrée` |  |  |
| Dossier parent | `Retour arrière` | `Ctrl PgPréc` | `Retour arrière`, `Alt ↑` |
| Précédent dans l’historique | `Alt ←` |  |  |
| Suivant dans l’historique | `Alt →` |  |  |
| Racine du lecteur | `Ctrl \` |  |  |
| Passer à l’autre volet | `Tab` |  |  |
| Choisir le lecteur, volet gauche | `Alt F1` |  |  |
| Choisir le lecteur, volet droit | `Alt F2` |  |  |
| Se déconnecter de la source du volet | `Ctrl Maj F` |  |  |
| Aller à la barre d’adresse | `Ctrl L` | `Alt D` |  |
| Historique des dossiers | `Alt ↓` |  |  |
| Dossiers favoris | `Ctrl D` |  |  |
| Ouvrir le dossier sous le curseur dans le volet gauche | `Ctrl ←` |  |  |
| Ouvrir le dossier sous le curseur dans le volet droit | `Ctrl →` |  |  |
| Échanger les volets | `Ctrl U` |  |  |
| Première entrée | `Début` |  |  |
| Dernière entrée | `Fin` |  |  |
| Page précédente / suivante | `PgPréc` | `PgSuiv` |  |
| Entrée au-dessus / en dessous | `↑` | `↓` |  |
| Entrée à gauche / à droite (vue Icônes) | `←` | `→` |  |
| Saut rapide par nom | `Ctrl Alt lettre` |  |  |

À la souris, les boutons Précédent et Suivant font `Alt ←` et `Alt →` dans le volet sous la souris, qui devient le volet actif. Sous la visionneuse ou une fenêtre ouverte par-dessus les volets, ils ne font rien.

La séparation entre les deux volets se tire à la souris, et un double-clic remet 50 / 50. Au clavier, les touches prévues sont `Ctrl Maj →` (élargir le volet gauche) et `Ctrl Maj ←` (élargir le volet droit), par 5 points, avec un arrêt à 50 / 50. « Volets à parts égales » n'aura pas de touche par défaut. Ces actions entrent dans le tableau avec la PR qui les code (arborescence, décision 8).

## Onglets

| Action | Raccourci | Autre combinaison | Explorateur |
|---|---|---|---|
| Nouvel onglet | `Ctrl T` |  |  |
| Ouvrir le dossier sous le curseur dans un onglet | `Ctrl ↑` |  |  |
| Fermer l’onglet | `Ctrl W` |  |  |
| Fermer les autres onglets | `Ctrl Maj W` |  |  |
| Rouvrir l’onglet fermé | `Ctrl Maj T` |  |  |
| Onglet suivant | `Ctrl Tab` |  |  |
| Onglet précédent | `Ctrl Maj Tab` |  |  |
| Aller à l’onglet 1 à 9 | `Alt 1…9` |  |  |
| Verrouiller l’onglet |  |  |  |

À deux volets, fermer le seul onglet d’un volet ferme ce volet ; l’autre reste seul et prend le clavier. `Ctrl F11` le rouvre à droite, avec son onglet. Un onglet verrouillé ne se ferme pas.

## Sélection

| Action | Raccourci | Autre combinaison | Explorateur |
|---|---|---|---|
| Marquer le fichier sous le curseur | `Espace` | `Insert` |  |
| Étendre la sélection | `Maj ↑` | `Maj ↓` |  |
| Tout sélectionner | `Ctrl A` | `Ctrl Num+` |  |
| Tout désélectionner | `Ctrl Maj A` | `Ctrl Num-` |  |
| Sélectionner par masque | `Num+` |  |  |
| Désélectionner par masque | `Num-` |  |  |
| Inverser la sélection | `Num*` |  |  |
| Sélectionner la même extension | `Alt Num+` |  |  |
| Restaurer la sélection précédente | `Num/` |  |  |

À la souris, un glisser du bouton gauche parti d’une entrée non sélectionnée ou du fond de la liste sélectionne les entrées traversées : il remplace la sélection (`Num/` rend la précédente), et avec `Ctrl` il s’y ajoute. La liste défile près de ses bords. Un glisser parti d’une entrée sélectionnée ne fait rien pour l’instant.

## Fichiers

| Action | Raccourci | Autre combinaison | Explorateur |
|---|---|---|---|
| Aperçu rapide | `Ctrl Q` |  |  |
| Utilisation du disque | `Ctrl Maj U` |  |  |
| Chercher les doublons |  |  |  |
| Voir | `F3` |  |  |
| Modifier | `F4` |  |  |
| Nouveau fichier texte | `Maj F7` | `Maj F4` |  |
| Copier vers l’autre volet | `F5` |  |  |
| Dupliquer sur place | `Maj F5` |  |  |
| Déplacer vers l’autre volet | `F6` |  |  |
| Renommer sur place | `Maj F6` | `F2` |  |
| Renommage multiple | `Ctrl M` |  |  |
| Nouveau dossier | `F7` |  | `F7`, `Ctrl Maj N` |
| Supprimer (corbeille) | `F8` | `Suppr` |  |
| Supprimer définitivement | `Maj Suppr` |  |  |
| Copier dans le presse-papiers | `Ctrl C` |  |  |
| Couper | `Ctrl X` |  |  |
| Coller | `Ctrl V` |  |  |
| Copier le chemin complet | `Ctrl Maj C` |  |  |
| Copier les noms seuls | `Ctrl Alt C` |  |  |
| Créer un lien | `Ctrl Maj F5` |  |  |
| Annuler | `Ctrl Z` |  |  |
| Rétablir | `Ctrl Y` |  |  |
| Menu contextuel | `Maj F10` | `Menu` |  |
| Propriétés | `Alt Entrée` |  |  |
| Calculer la taille des dossiers | `Alt Maj Entrée` |  |  |
| Étiquette |  |  |  |
| Comparer deux fichiers par contenu |  |  |  |

« Comparer deux fichiers par contenu » n’a pas de touche par défaut, comme dans Total Commander : elle prend les deux fichiers marqués du volet actif, sinon le fichier sous le curseur de chaque volet (lot 8, décision 235). Dans Comparer les dossiers, `Entrée` sur une ligne présente des deux côtés ouvre la même comparaison (décision 234). L’écran « Comparer les fichiers » a ses propres touches, qui ne valent que là : voir les règles plus bas (décisions 228, 239 et 240).

## Archives

| Action | Raccourci | Autre combinaison | Explorateur |
|---|---|---|---|
| Compresser la sélection | `Alt F5` |  |  |
| Extraire | `Alt F9` |  |  |
| Tester l’archive | `Alt Maj F9` |  |  |
| Entrer dans l’archive ou le dossier | `Ctrl PgSuiv` |  |  |

`Entrée` entre aussi dans une archive, d’après son nom (zip, 7z, rar, tar, gz, xz, zst, bz2, iso, `.001`). `Ctrl PgSuiv` reconnaît le contenu : il entre dans un docx, un jar, un epub ou un cbz, que `Entrée` ouvre avec leur programme ; sur un autre fichier, il ne fait rien.

Dans une archive, `Entrée` ouvre une copie temporaire du fichier, en lecture seule, avec son programme ; un programme ou un script n’est jamais lancé de là. `F5` copie la sélection hors de l’archive.

`Alt F9` et `Alt Maj F9` prennent les archives marquées, sinon celle du curseur, d’après leur nom ; dans une archive, celle où l’on est. Une archive qui a plusieurs éléments à sa racine s’extrait dans un dossier à son nom. `Alt F5` ne remplace jamais un fichier : un nom déjà pris donne `nom (2).zip` ; dans une archive, il est refusé. Dans sa fenêtre, `Tab` passe du nom au format, les flèches changent le format et l’extension du nom avec lui, `Entrée` compresse, `Échap` annule.

## Affichage

| Action | Raccourci | Autre combinaison | Explorateur |
|---|---|---|---|
| Vue détails | `Ctrl F2` |  | `Ctrl F2`, `Ctrl Maj 6` |
| Vue icônes | `Ctrl F1` |  | `Ctrl F1`, `Ctrl Maj 2` |
| Un volet / deux volets | `Ctrl F11` |  |  |
| Arborescence | `Ctrl F8` |  |  |
| Trier par nom | `Ctrl F3` |  |  |
| Trier par extension | `Ctrl F4` |  |  |
| Trier par date | `Ctrl F5` |  |  |
| Trier par taille | `Ctrl F6` |  |  |
| Sans tri | `Ctrl F7` |  |  |
| Inverser l’ordre du tri | `Ctrl Maj F3` |  |  |
| Regrouper par |  |  |  |
| Afficher les fichiers cachés | `Ctrl H` |  |  |
| Vue à plat, sous-dossiers compris | `Ctrl B` |  |  |
| Actualiser | `Ctrl R` |  |  |
| Agrandir l’interface | `Ctrl =` |  |  |
| Réduire l’interface | `Ctrl -` |  |  |
| Interface à 100 % | `Ctrl 0` |  |  |
| Plein écran | `F11` |  |  |

`Ctrl =`, `Ctrl -` et `Ctrl 0` changent la taille de l’interface des deux fenêtres : dans la fenêtre des fichiers, depuis la liste ; dans Paramètres, partout, y compris depuis « Chercher un réglage ». Une touche choisie sans `Ctrl` (par exemple `+`) n’agit pas quand un champ de saisie a le clavier : le caractère s’y écrit. Sur un clavier AZERTY, ce sont le `=` à droite de `)`, le `-` du 6 et le `0` de la rangée des chiffres ; le pavé numérique ne sert pas (`Ctrl Num-` reste « Tout désélectionner »).

## Recherche

| Action | Raccourci | Autre combinaison | Explorateur |
|---|---|---|---|
| Rechercher dans le dossier ou partout | `Ctrl F` |  |  |
| Recherche avancée | `Alt F7` |  |  |
| Rechercher dans le contenu | `Alt Maj F7` |  |  |
| Filtrer le volet | `Ctrl S` |  |  |

Dans la liste de `Ctrl F`, tant que le champ a le curseur (aucune autre touche n’y agit) :

| Action | Raccourci | Autre combinaison | Explorateur |
|---|---|---|---|
| Résultat précédent | `↑` |  |  |
| Résultat suivant | `↓` |  |  |
| Page de résultats précédente | `PgPréc` |  |  |
| Page de résultats suivante | `PgSuiv` |  |  |
| Ouvrir le dossier du résultat | `Entrée` |  |  |
| Ouvrir le dossier du résultat dans l’autre volet | `Ctrl Entrée` |  |  |
| Vider le champ, puis rendre le clavier au volet | `Échap` |  |  |
| Passer du dossier à partout, et retour | `Tab` |  |  |
| Rendre le clavier au volet |  |  |  |
| Retirer une recherche de l’historique | `Suppr` |  |  |
| Mettre tous les résultats dans un onglet | `Maj Entrée` |  |  |

`Ctrl F` cherche les noms dans le dossier ouvert et ses sous-dossiers ; `Tab` passe à « Partout », tous les lecteurs indexés, et revient. Il vaut dans les volets, la ligne de commande, l’aperçu rapide et la visionneuse ; une fenêtre modale garde ses touches. Le champ vide montre les dernières recherches ouvertes : `↑` `↓` les choisissent, `Entrée` en reprend une, `Suppr` la retire. `Maj Entrée` met tous les résultats, 10 000 au plus, dans un onglet de résultats du volet actif.

Dans la fenêtre `Alt F7`, `Alt` et la lettre soulignée vont à chaque champ, cochent une case, ouvrent le choix d’un dossier (`Alt P`, « Parcourir… ») ou effacent tout (`Alt E`). Dans « Rechercher » et « Dans », `↓` ouvre la liste (derniers noms, lieux) et la parcourt avec `↑`, `Entrée` prend la ligne, `Échap` ferme la liste sans fermer la fenêtre. `Tab` et `Maj Tab` tournent dans la fenêtre, `Entrée` recherche, `Échap` annule.

Dans l’onglet de résultats d’une recherche (`Alt F7`, ou `Maj Entrée` dans la liste de « Rechercher partout ») :

| Action | Raccourci | Autre combinaison | Explorateur |
|---|---|---|---|
| Arrêter la recherche | `Échap` |  |  |

Les autres touches y gardent leur action, à leur façon : `Entrée` ouvre le résultat comme partout ; `Ctrl PgPréc` va au dossier du résultat, le curseur dessus (`Retour arrière`, la même action, aussi) ; `Ctrl ←` et `Ctrl →` ouvrent le dossier du résultat dans le volet gauche ou droit ; dans le dossier atteint, `Retour arrière` ou `Ctrl PgPréc` revient aux résultats tant qu’on ne l’a pas quitté ; `Ctrl R` relance la recherche ; `Alt F7` rouvre sa fenêtre remplie. `F7`, `Maj F7` et `Maj F4` y sont refusés dans la ligne d’alerte.

## Ligne de commande

| Action | Raccourci | Autre combinaison | Explorateur |
|---|---|---|---|
| Aller à la ligne de commande | `Ctrl /` |  |  |
| Insérer le nom sous le curseur | `Ctrl Entrée` |  |  |
| Insérer le chemin complet | `Ctrl Maj Entrée` |  |  |
| Insérer le chemin du volet | `Ctrl P` |  |  |
| Historique des commandes | `Ctrl E` | `Ctrl ↓` |  |
| Compléter (dans la ligne de commande) | `Tab` |  |  |
| Vider la ligne | `Échap` |  |  |
| Ouvrir un terminal ici | `Ctrl Alt T` |  |  |

## Copies

| Action | Raccourci | Autre combinaison | Explorateur |
|---|---|---|---|
| Mettre en file d’attente (fenêtre de copie) | `F2` |  |  |
| Afficher la file d’attente | `Ctrl J` |  |  |
| Afficher le panneau des agents | `Ctrl Maj J` |  |  |
| Mettre en pause ou reprendre | `Ctrl Alt P` |  |  |
| Annuler la copie en cours |  |  |  |

## Aperçu

| Action | Raccourci | Autre combinaison | Explorateur |
|---|---|---|---|
| Donner le clavier à l’aperçu rapide, le rendre à la liste | `Tab` | `Échap` |  |
| Fermer la visionneuse | `F3` | `Échap` |  |
| Fichier précédent | `←` | `↑` |  |
| Fichier suivant | `→` | `↓` |  |
| Ouvrir le fichier montré | `Entrée` |  |  |
| Zoom avant / arrière | `+` | `-` |  |
| Taille réelle | `0` |  |  |
| Page du contenu précédente | `PgPréc` |  |  |
| Page du contenu suivante | `PgSuiv` | `Espace` |  |
| Début du contenu | `Début` |  |  |
| Fin du contenu | `Fin` |  |  |
| Lire une vidéo ou un son, la mettre en pause | `Espace` |  |  |
| Reculer de 5 secondes | `←` |  |  |
| Avancer de 5 secondes | `→` |  |  |
| Couper le son, le rendre | `M` |  |  |

`Ctrl Q` ouvre et ferme l’aperçu rapide ; dans la visionneuse, il la ferme. `F4` y ouvre l’éditeur et `Alt F4` quitte Hold ; aucune autre touche des volets n’y agit. Le défilement (`PgPréc`, `PgSuiv`, `Espace`, `Début`, `Fin`) vaut dans la visionneuse et dans l’aperçu rapide qui a le clavier ; les voisins, l’ouverture et le zoom, dans la visionneuse seulement.

Sur une vidéo ou un son que l’aperçu lit, dans l’aperçu rapide qui a le clavier comme dans la visionneuse, `Espace`, `←`, `→` et `M` vont au lecteur avant toute autre touche : ils ne font plus défiler, et `←` `→` ne changent plus de fichier ; dans la visionneuse, `↑` et `↓` le font toujours (décision 185). Rien ne démarre seul : l’aperçu s’ouvre en pause, sur la première image.

## Fenêtre et outils

| Action | Raccourci | Autre combinaison | Explorateur |
|---|---|---|---|
| Palette de commandes | `Ctrl K` | `Ctrl Maj P` |  |
| Paramètres | `Ctrl ,` |  |  |
| Afficher ou masquer la barre latérale | `Ctrl Maj B` |  |  |
| Nouvelle fenêtre | `Ctrl N` |  |  |
| Comparer les dossiers | `Maj F2` |  |  |
| Synchroniser les dossiers | `Ctrl Maj S` |  |  |
| Menu principal | `F10` |  |  |
| Aide | `F1` |  |  |
| Quitter | `Alt F4` |  |  |

## Règles

- Une combinaison déjà prise est signalée à la saisie : la garder ailleurs, l’échanger, ou annuler.
- Les touches propres à un contexte (aperçu, ligne de commande, fenêtre de copie) peuvent reprendre une combinaison des volets : elles ne s’appliquent que là.
- Les lettres tapées seules filtrent le volet, comme `Ctrl S` suivi de ces lettres ; sur un onglet déjà filtré, elles s’ajoutent au filtre. `Ctrl /` va à la ligne de commande. Le réglage `letters` envoie les lettres à la ligne de commande, comme dans Total Commander, ou au saut rapide par nom.
- `Ctrl S` ouvre le badge du saut rapide en mode « Filtre » : la liste ne montre que les noms qui contiennent le texte tapé. Dans le badge, `Ctrl S` passe de « Filtre » à « Saut rapide » et retour, le texte gardé ; `Échap` enlève le filtre, `Entrée` ouvre l’entrée et l’enlève.
- AltGr tape son caractère : une touche qui donne avec AltGr autre chose que sa simple lettre (`\` et `@` sur AZERTY, `€`) écrit ce caractère là où vont les lettres, sans raccourci (AltGr 8 n’est pas `Ctrl \`). Une lettre seule avec AltGr vaut `Ctrl Alt lettre` : le saut rapide, jamais `Ctrl A`.
- `Ctrl Alt C` (copier les noms seuls), `Ctrl Alt P` (mettre les copies en pause) et `Ctrl Alt T` (ouvrir un terminal ici) ne font pas le saut rapide.
- `Ctrl K` ouvre la palette de commandes : un morceau du nom d’une fonction la trouve, sans casse ni accents, les mots dans n’importe quel ordre. `↑` `↓` `PgPréc` `PgSuiv` choisissent, `Entrée` ou un clic lance sur le volet et les marques d’avant l’ouverture ; `Échap`, un clic ailleurs ou `Ctrl K` la ferment. Une action impossible à cet endroit est grisée et dit pourquoi. « Aller à l’onglet 1 à 9 » et « Saut rapide par nom », qui attendent un chiffre ou une lettre, n’y sont pas.
- `Ctrl Maj U` mesure le dossier sous le curseur (ou le dossier affiché ; sur la première ligne d’une racine, tout le lecteur ou tout le partage) à la place de l’autre volet, comme l’aperçu rapide. `Tab` y fait passer le clavier, comme vers l’autre volet : `↑` `↓` choisissent une ligne, `Entrée` entre dans un dossier, `Retour arrière` remonte sans dépasser le dossier mesuré, `Ctrl PgPréc` ouvre l’élément dans le volet d’à côté et y rend le clavier, `Ctrl ↑` l’y ouvre dans un nouvel onglet, `Échap` ou `Ctrl Maj U` ferment, `Tab` rend le clavier à la liste. Tant que la mesure a le clavier, les autres touches ne font rien. Sans `Tab`, la liste garde toutes ses touches.
- Dans la liste des doublons de la mesure (« Chercher les doublons »), avec le clavier : `↑` `↓` vont d’un exemplaire à l’autre à travers les groupes (`PgPréc`, `PgSuiv`, `Début`, `Fin` aussi), `Espace` marque ou démarque l’exemplaire sous le curseur, `F8` envoie les marques à la corbeille par la fenêtre Supprimer habituelle, `Échap` referme la liste et rend la carte ; un second `Échap` ferme la mesure. « Chercher les doublons » n’a pas de touche par défaut, à attribuer.
- Dans l’écran « Comparer les fichiers » : `Alt ↓` et `Alt ↑` vont à la différence suivante, précédente ; `Alt →` et `Alt ←` reprennent la différence courante à droite, à gauche ; `Ctrl S` enregistre le côté où est le curseur ; `Ctrl Z` et `Ctrl Y` annulent et refont dans l’écran, sans toucher à l’annulation des volets ; `Échap` ferme, après la question « Enregistrer les changements ? » s’il y en a. Dans un côté, les lettres s’y écrivent et `Entrée` coupe la ligne. Ces touches ne se changent pas dans `settings.json`.
- `Ctrl Maj F` se déconnecte de la source du volet, comme dans Total Commander. `Ctrl F` n’y sert pas à se connecter : dans Hold, c’est « Rechercher partout » ; on se connecte par `Alt F1` et `Alt F2`, qui listent aussi les connexions.
- Dans la fenêtre des lecteurs (`Alt F1`, `Alt F2`, ou la puce du lecteur) : une lettre choisit un lecteur, `1` à `9` une connexion, `↑` `↓` et `Entrée` aussi ; `/` cherche une connexion par le début de son nom, sans casse ni accents (`Retour arrière` efface une lettre, `Échap` efface la recherche) ; `Suppr` supprime la connexion sous le curseur après confirmation ; `F4` ouvre sa page dans Paramètres › Connexions ; `N` choisit « Nouvelle connexion… » et `G` « Gérer les connexions… » (la liste), sauf quand un lecteur porte cette lettre (le lecteur gagne, et la lettre n’est alors pas soulignée) ; `Échap` ferme. Ces touches ne se changent pas dans `settings.json`.
- Dans la liste de Paramètres › Connexions : `↑` `↓` vont d’une ligne à l’autre sans l’ouvrir, `Entrée` ouvre sa page, `Alt ↑` `Alt ↓` la déplacent dans son dossier (pas tant que le filtre est rempli) ; `Ctrl F` va dans « Filtrer » ; `←` `→` passent des onglets « Connexions » à « Bastions » quand un onglet a le clavier ; dans la liste des bastions, `↑` `↓` et `Entrée` aussi. Le menu d’un dossier s’ouvre par « … », un clic droit ou la touche Menu sur son titre : `↑` `↓` `Début` `Fin` choisissent, `Échap` le ferme. Dans le nom d’un dossier en champ, `Entrée` garde le nom et `Échap` rend celui d’avant.
- Sur les pages de Paramètres › Connexions : au choix du type, `1` à `4` choisissent une carte (les cartes montrées, dans l’ordre SMB, S3, SFTP, FTP), les flèches passent d’une carte à l’autre, `Entrée` prend celle qui a le clavier. Dans « Dossier » et « Bastion », `↓` `↑` ouvrent la liste et la parcourent, `Entrée` prend la ligne, `Échap` ferme la liste sans quitter la page ; dans « Bastion », `Entrée` sur une adresse nouvelle crée le bastion, et `Échap` rend le choix d’avant. `Échap` sur une page revient à la liste, en demandant d’abord si la page a changé ; sur la liste, il ferme Paramètres. Ces touches ne se changent pas dans `settings.json`.
- `Menu` est la touche Menu du clavier (à droite de la barre d’espace).
- Les touches du pavé numérique (`Num+`, `Num-`, `Num*`, `Num/`) ne servent qu’avec Verr Num ; `+` et `*` du clavier principal se tapent comme des lettres. `Ctrl /` vaut avec le `/` de l’un ou de l’autre.

141 actions au total.

## Changer les touches dans `settings.json`

Les touches se changent dans Paramètres › Raccourcis clavier (`Ctrl ,`). Elles se changent aussi à la main dans `%APPDATA%\Hold\settings.json` (`%APPDATA%\Hold-dev` pour une version de développement). Hold relit le fichier dans la seconde où il change, et ce qu’il ne connaît pas (clés, ordre) reste dans le fichier quand il l’enregistre ; un fichier qui ne se lit plus n’est pas écrasé, Hold n’y écrit plus rien tant qu’il n’est pas réparé. La clé `keymap` est une liste d’entrées `{ "action": …, "keys": [...] }` :

```json
{
  "version": 3,
  "keymap": [
    { "action": "tabNew", "keys": ["Ctrl+N"] },
    { "action": "editPath", "keys": [] },
    { "action": { "tabGo": 1 }, "keys": ["Ctrl+Digit1"] }
  ]
}
```

- Une entrée remplace **toutes** les touches par défaut de son action. `"keys": []` laisse l’action sans touche.
- Une touche prise par une entrée est retirée de l’action qui l’avait par défaut : avec `F2` donné à `tabNew`, Renommer sur place garde seulement `Maj F6`.
- L’écriture d’une combinaison : les modificateurs `Ctrl`, `Alt`, `Shift` joints par `+`, puis la touche. La touche est une lettre ou un caractère (`Ctrl+\`), un chiffre par sa place sur le clavier (`Alt+Digit1`), `F1` à `F24`, ou l’un des noms `Enter`, `Backspace`, `Tab`, `Escape`, `Delete`, `Insert`, `Home`, `End`, `PageUp`, `PageDown`, `ArrowUp`, `ArrowDown`, `ArrowLeft`, `ArrowRight`, `Space`, `ContextMenu` (la touche Menu). Les touches `+`, `-`, `*` et `/` du pavé numérique s’écrivent `NumpadAdd`, `NumpadSubtract`, `NumpadMultiply` et `NumpadDivide` : ce ne sont pas celles du clavier principal. Un chiffre `DigitN` vaut aussi pour le chiffre du pavé numérique avec Verr Num, sauf avec `Ctrl` : `Ctrl+Digit1` est le 1 du clavier principal seulement. L’ordre des modificateurs et la casse ne comptent pas. `Maj` tenu pour taper un signe ne s’écrit pas : `+` est aussi `Maj =`.
- Les actions du lot 1 : `open`, `parent`, `back`, `forward`, `driveRoot`, `drivesLeft`, `drivesRight`, `editPath`, `refresh`, `first`, `last`, `pageUp`, `pageDown`, `up`, `down`, `left`, `right`, `tabNew`, `tabOpenUnderCursor`, `tabClose`, `tabCloseOthers`, `tabReopen`, `tabNext`, `tabPrev`, `{ "tabGo": 1 }` à `{ "tabGo": 9 }`, `tabLock`, `viewDetails`, `viewIcons`, `sortName`, `sortExt`, `sortDate`, `sortSize`, `sortNone`, `sortReverse`, `toggleHidden`, `quit`.
- Les actions du lot 2 : `otherPane`, `twoPanes`, `swapPanes`, `openLeft`, `openRight`, `mark`, `markNoSize`, `markUp`, `markDown`, `markAll`, `unmarkAll`, `markMask`, `unmarkMask`, `invertMarks`, `markSameExt`, `restoreMarks`, `folderSizes`, `favorites`, `history`, `{ "quickJump": "A" }` à `{ "quickJump": "Z" }`, `quickFilter` ; pour la ligne de commande, `commandLine`, `insertName`, `insertPath`, `insertPanePath`, `commandHistory`, `complete`, `clearLine` ; et les touches de la barre : `view`, `edit` (qui agissent depuis le lot 4), `copyToOther`, `moveToOther`, `newFolder`, `delete`.
- Les actions du lot 3 : `newFile`, `duplicate`, `renameInPlace`, `deletePermanent`, `clipCopy`, `clipCut`, `clipPaste`, `copyPath`, `copyNames`, `properties`, `contextMenu`, `undo`, `redo`, `showQueue`, `showAgents`, `pauseAll`, `cancelCurrent` (sans touche) ; et `queue`, qui n’agit que dans les fenêtres Copier et Déplacer (sa touche `F2` y reste libre de celle de Renommer sur place).
- Les actions du lot 4 : `quickView`, `enterArchive`, `compress`, `unpack`, `checkArchive` ; pour l’aperçu rapide, `focusPreview` ; pour la visionneuse, `viewerPrevious`, `viewerNext`, `viewerOpen`, `viewerClose`, `zoomIn`, `zoomOut`, `zoomReset` ; pour les deux, `scrollPageUp`, `scrollPageDown`, `scrollTop`, `scrollBottom`.
- Les actions du lecteur (lot 8, décision 186) : `mediaPlay`, `mediaBack`, `mediaForward`, `mediaMute`, sur une vidéo ou un son de l’aperçu rapide et de la visionneuse.
- Où une touche agit dépend de son action, pas du fichier : `complete` et `clearLine` n’agissent que dans la ligne de commande ; `insertName`, `insertPath`, `insertPanePath`, `commandLine` et `commandHistory` dans la liste comme dans la ligne ; `queue` et les actions du lot 4 où il est dit plus haut ; `quickView`, `edit` et `quit` dans la liste et dans la visionneuse ; toutes les autres dans la liste (tapées dans la ligne, elles rendent le clavier à la liste et y agissent). Une même combinaison peut donc servir une fois dans la liste et une fois dans la ligne : `Tab` passe à l’autre volet dans la liste et complète dans la ligne. Deux actions qui agissent au même endroit ne partagent pas une touche.
- La clé `"keyScheme"` choisit le schéma sur lequel se posent les entrées : `"hold"` (par défaut) ou `"explorer"`.
- Une action a deux combinaisons au plus. Une troisième, une combinaison que Windows garde (`Alt Tab`, `Ctrl Échap`, `Alt Échap`, `Ctrl Maj Échap`, `Ctrl Alt Suppr`), `Alt F4` donnée à une autre action que Quitter, ou une touche seule qui écrit un caractère là où vont les lettres (`"A"`, `"Digit1"`) sont ignorées et notées comme ci-dessous.
- Une action inconnue, une combinaison mal écrite ou une touche déjà prise par une entrée précédente sont ignorées et notées dans le journal (`trace.log` avec `HOLD_TRACE=1`) et dans l’instantané (`settings.notes`) ; Paramètres › Raccourcis clavier les montre dans un bandeau ambre. Hold démarre quand même, et l’entrée reste dans le fichier telle qu’elle est écrite.
- Deux autres clés touchent au clavier, réglables aussi dans Paramètres › Volets et onglets (« Une lettre seule », « Barre des touches de fonction ») : `"letters"` dit où vont les lettres tapées dans un volet, `"quickFilter"` (le filtre du volet, par défaut), `"commandLine"` (la ligne de commande) ou `"quickJump"` (le saut rapide par nom, lot 2) ; un fichier d’avant la version 3 qui dit `"commandLine"` passe une fois au filtre ; `"functionBar"` montre (`true`, par défaut) ou cache (`false`) la barre des touches de fonction.
- La clé `"editor"` donne le programme de `F4` et de `Maj F4` : son chemin, par exemple `"C:\\Program Files\\Notepad++\\notepad++.exe"`. Sans elle, le Bloc-notes.
- La barre de raccourcis, sous la barre de titre, n’a pas de touches : `"shortcutBar"` la montre (`true`, par défaut) ou la cache (`false`), `"shortcutNames"` écrit le nom à côté de chaque icône (`false`, par défaut), et `"shortcuts"` liste ses boutons, de gauche à droite : `{ "function": "multiRename" }` (une action de ce document), `{ "separator": true }`, ou un programme, `{ "name": "Éditeur", "program": "C:\\Outils\\editeur.exe", "give": "marked" }`. `"program"` est un chemin complet, variables permises ; `"give"` vaut `"none"`, `"folder"`, `"marked"`, `"both"` ou `"own"`, avec alors `"line"`, où `{dossier}`, `{autre}`, `{marqués}` et `{curseur}` sont remplacés. Un article que Hold ne sait pas lire est ignoré et noté, et reste dans le fichier ([spec](specs/2026-12-28-hold-raccourcis-design.md)).
- Aucune touche n’est écrite dans l’interface (info-bulles, menus) : seules la barre des touches de fonction (lot 2), qui montre les touches en vigueur, et Paramètres › Raccourcis clavier en affichent.

## Écrire ses favoris dans `settings.json`

Le menu des favoris (`Ctrl D`, l’étoile de la ligne du chemin) ajoute et retire le dossier ouvert ; les groupes se rangent dans Paramètres › Favoris, ou à la main dans le même fichier, de la même façon que `keymap`. La clé `favorites` est une liste d’articles `{ "name", "path"?, "items"? }` : un favori a un chemin, un groupe a des articles (un sous-menu), une ligne peut avoir les deux ; les groupes s’emboîtent sur autant de niveaux qu’on veut. Hold ajoute `"unfolded": true` à un groupe laissé déplié dans la barre latérale.

```json
{
  "version": 3,
  "favorites": [
    {
      "name": "Projets",
      "items": [
        { "name": "berth", "path": "D:\\Projets\\berth" },
        { "name": "Clients", "items": [{ "name": "Acme", "path": "E:\\Clients\\Acme" }] }
      ]
    },
    { "name": "Recette", "path": "\\\\nas\\recette", "items": [{ "name": "Lot 2", "path": "X:\\recette\\lot-2" }] },
    { "name": "Documents", "path": "%USERPROFILE%\\Documents" }
  ]
}
```

- `name` est ce que montre le menu ; sa première lettre libre est soulignée et la choisit au clavier (`a` et `r` sont gardées au premier niveau pour « Ajouter » et « Retirer »).
- `path` se lit comme un chemin tapé dans la ligne du chemin : absolu, UNC, variables `%NOM%`. Les `\` s’écrivent `\\` en JSON.
- Une ligne à la fois dossier et groupe ouvre son dossier au clic, et son sous-menu avec `→` ou au survol.
- « Ajouter le dossier courant » ajoute à la fin du premier niveau ; « Retirer des favoris » retire le dossier ouvert partout où il est (une ligne qui est aussi un groupe garde son sous-menu).
- Sans `favorites`, le menu n’offre que « Ajouter le dossier courant ». Un article que Hold ne sait pas lire (sans `name`, un `path` qui n’est pas un texte, des `items` qui ne sont pas une liste) est ignoré et noté dans le journal (`trace.log` avec `HOLD_TRACE=1`) ; il reste dans le fichier tel qu’il est écrit, même quand le menu ajoute ou retire un favori.
