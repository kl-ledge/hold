# Hold, gestionnaire de fichiers de Berth

Date : 2026-12-21 · État : maquette et prototype faits, design à valider par le propriétaire.

## Intention

Le propriétaire veut un gestionnaire de fichiers à lui, dans le style de Berth, qui réunisse deux outils qu'il connaît :

- la vitesse et le moteur de **rustyfiles** : rien n'attend le disque sur le fil de la fenêtre, copies rapides, archives ouvertes comme des dossiers, aperçu, index des noms ;
- la manière de travailler de **Total Commander** : deux volets, touches de fonction, marquage au clavier, ligne de commande, favoris en sous-menus.

Berth le lance depuis la case « Fichiers » de son dock (spec de Berth `2026-12-14-file-manager-design.md`), comme le Finder sur macOS.

## État de départ

- Berth sait déjà ouvrir un gestionnaire au choix : Explorateur, Total Commander ou un programme personnalisé (`crates/berth-core/src/files.rs`, réglage `fileManager`). Hold s'y ajoutera.
- rustyfiles est copié, sans modification, dans `vendor/rustyfiles/` (commit `00303a5`, voir `PROVENANCE.md` et l'ADR 0002).
- La maquette (quatre écrans, dont un prototype qui marche) est dans `docs/mockups/`.

## Objectifs

- Ouvrir un dossier de 100 000 fichiers sans que la fenêtre se fige, et le montrer en moins d'une demi-seconde.
- Tout faire au clavier avec les touches de Total Commander, et à la souris pour qui préfère.
- Un seul dossier à l'écran par défaut, deux en une touche.
- Des copies qui ne gênent pas : elles avancent pendant qu'on continue à travailler, sans rien décaler à l'écran.
- Reprendre les réglages d'un utilisateur de Total Commander en un clic.
- Le même look que Berth : un utilisateur de Berth reconnaît Hold au premier regard.

## Non-objectifs

- macOS et Linux.
- Remplacer l'Explorateur partout dans Windows dès la première version (Win+E, boîtes Ouvrir et Enregistrer : lot 8, en option).
- Les extensions de Total Commander (plugins WCX, WFX, WLX) : Hold n'en charge aucune.
- Ferry, le gestionnaire de téléchargements et les autres modules de rustyfiles.

## Anti-objectifs

- Une barre de progression qui apparaît, pousse les volets et disparaît à chaque copie.
- Une opération qui perd un fichier : rien n'est écrasé sans le demander, la suppression passe par la corbeille par défaut, et chaque opération s'annule.
- Une touche qui ne fait pas la même chose que dans Total Commander, dans le schéma par défaut, sans que ce soit écrit dans `docs/shortcuts.md`.
- Une fenêtre qui attend un partage réseau lent.

## Approches

| | Approche | Ce qu'elle donne | Ce qu'elle coûte |
|---|---|---|---|
| **A (proposée)** | Application à part (`hold.exe`), Tauri 2 + React comme Berth, moteur Rust repris de rustyfiles | Se lance sans Berth ; Berth l'ouvre par son réglage ; mêmes outils que Berth | Une deuxième application à installer et à mettre à jour |
| B | Une fenêtre de plus dans Berth | Un seul programme | Hold dépend de Berth ; un plantage de l'un emporte l'autre ; Berth grossit beaucoup |
| C (écartée) | Un fork de rustyfiles avec les touches de TC | Le plus rapide à avoir | L'interface GPUI, pas le look de Berth (ADR 0001) |

## Design

### La fenêtre

De haut en bas (écran « Fichiers », `Main.dc.html`) :

1. **Barre de titre** : icône et nom « Fichiers », chemin du volet actif, puis à droite l'indicateur de copies (quand il y en a), le bouton Paramètres (engrenage, Ctrl ,) et les boutons de Windows. *(Le chemin ne figure plus dans la barre de titre : retiré par décision du propriétaire du 2026-12-24 (qitem-20261224140221-245b869ac1a4d7ba) ; il reste dans la ligne du chemin du volet et dans l'en-tête des résultats de recherche. La recherche est au milieu de la fenêtre.)*
2. **Pas de barre latérale** (décision du 2026-12-21) : les lecteurs s'ouvrent dans une fenêtre sous la puce du lecteur de la ligne du chemin (Alt F1, Alt F2), les favoris sous un bouton étoile de la même ligne (Ctrl D, lot 2).
3. **Volets** : un, ou deux côte à côte. Chacun a ses onglets, sa ligne du chemin, ses en-têtes de colonnes, sa liste et son résumé. La ligne du chemin porte la navigation du volet (Précédent, Suivant, Parent), le chemin (`D:\Projets\berth\*.*`) dont chaque segment se clique et que Ctrl L change en champ, l'espace libre, et le sélecteur de vue Détails ou Icônes : chaque volet a sa navigation et sa vue.
4. **Ligne de commande**, sous les volets et de leur largeur seulement.
5. **Barre des touches** : F3 Voir, F4 Modifier, F5 Copier, F6 Déplacer, F7 Nouveau dossier, F8 Supprimer, Alt F4 Quitter.

Il n'y a pas de barre d'outils. La recherche dans tous les lecteurs (Ctrl F, lot 5) et le bouton « Deux volets » (Ctrl F11) n'ont pas encore de place : leur place se décide avec leur lot (la barre de titre est le candidat).

À deux volets, le volet actif porte un liseré corail ; les onglets sont des pastilles, l'actif rempli, sans corail. Le curseur est une ligne teintée de corail avec un contour ; les fichiers marqués sont écrits en corail, en gras.

### Un volet ou deux

Au démarrage, un seul volet. « Deux volets » (bouton ou Ctrl F11) ajoute le second à droite, sur le dossier où il était la dernière fois. Tab passe de l'un à l'autre ; Ctrl U les échange ; Ctrl → ouvre le dossier sous le curseur dans l'autre volet (et passe en deux volets s'il le faut). F5 et F6 proposent toujours l'autre volet comme destination, même s'il est caché.

### Les copies

Écran « Aperçu avec Ctrl Q et copie en arrière-plan » et prototype.

1. Une copie (F5, F6, Ctrl V, Alt F5, Alt F9) passe par un dialogue court : quoi, vers où (modifiable), Entrée pour lancer.
2. Elle s'ouvre dans une **fenêtre de copie** : chaque tâche, sa barre, sa vitesse, le temps restant, Pause et Annuler ; les tâches suivantes en attente.
3. **Réduire** range la fenêtre dans un **indicateur de la barre de titre** : icône, pourcentage, mini-barre, temps restant, « +2 » pour les tâches en attente. Un clic la rouvre.
4. La fenêtre se ferme toute seule quand tout est fini ; un message bref dit ce qui a été copié et où.
5. Les copies vers un même disque physique passent une à la fois ; vers des disques différents, en parallèle. Réseau : une à la fois.

Rien de tout cela ne change la taille des volets.

### Aperçu

- **Ctrl Q** remplace l'autre volet par l'aperçu du fichier sous le curseur, qui suit le curseur. Ctrl Q à nouveau le retire.
- **F3** ouvre la visionneuse en grand, par-dessus la fenêtre ; ↑ ↓ passent au fichier voisin, F3 ou Échap ferment.
- Texte et code, images, PDF ; pour un dossier ou une archive, ce qu'ils contiennent ; pour le reste, une fiche (type, taille, dates).

### Archives

Une archive s'ouvre comme un dossier (Entrée ou Ctrl PgSuiv). La ligne du chemin dit « archive zip, lecture seule » tant que l'écriture dans ce format n'est pas faite. Alt F5 compresse la sélection, Alt F9 extrait vers l'autre volet.

### Recherche

Ctrl F place le curseur dans le champ de recherche. L'index des noms (repris de rustyfiles : parcours des dossiers, puis journal USN sur NTFS et ReFS, sans droits d'administrateur ; voir la spec du lot 5) répond pendant la frappe. ↑ ↓ choisissent, Entrée ouvre le dossier du résultat avec le curseur dessus. Alt F7 (lot 5) ouvre la recherche avancée de Total Commander : contenu, taille, date, dans les archives.

### Ligne de commande

> **Modifié le 2026-12-24** par [`2026-12-24-hold-clavier-recherche-volets-design.md`](2026-12-24-hold-clavier-recherche-volets-design.md) : les lettres tapées filtrent le volet, `Ctrl /` va à la ligne de commande.

Les lettres tapées dans un volet vont dans la ligne de commande, comme dans Total Commander. Elle comprend `cd`, `md`, une lettre de lecteur et un chemin ; un autre mot est lancé comme programme dans le dossier ouvert, sans droits administrateur, comme la boîte Exécuter. Échap la vide et rend le clavier à la liste.

**L'interrupteur « Ligne de commande »** (Paramètres › Ligne de commande, `commandLine.visible`), décidé par le propriétaire le 2026-12-24 (réponse A, a692c7b2 Q1) ; le détail a été retenu par pilot-lead le 2026-12-24 à 22:20Z, sur le choix B de dev-front :
- **Affichée** (par défaut) : la ligne est toujours sous les volets.
- **Masquée :** la fenêtre des fichiers n'a plus de ligne de commande, et les volets prennent sa hauteur (38 px).
  - **Les lettres tapées :** quand `letters` vaut `"commandLine"`, elles vont au filtre rapide du volet tant que la ligne est masquée, comme avec `"quickFilter"`. Avec `"quickFilter"` (par défaut) ou `"quickJump"`, rien ne change.
  - **Les touches qui visent la ligne** ne font rien : `Ctrl /`, `Ctrl Entrée`, `Ctrl P`, `Ctrl E`, `Ctrl ↓`.
  - **Le texte en cours** dans la ligne au moment où on la masque est gardé. On le retrouve quand on la réaffiche.
  - **Dans Paramètres**, sous le choix « Une lettre seule », une note dit où vont les lettres quand ce choix est « Va dans la ligne de commande » et que la ligne est masquée. Le texte, validé par le propriétaire le 2026-12-24 à 22:22Z (transmis par pilot-lead), est : « La ligne de commande est masquée : les lettres filtrent le volet. »
- **Fenêtre basse :** une ligne masquée ne peut pas recevoir les lignes d'état des volets. Sous 480 px, elles restent donc à leur place (spec de la disposition étroite, « La hauteur de la fenêtre »).

### Favoris

Sous le bouton étoile et sous Ctrl D : une arborescence. Un favori est un dossier ; un groupe contient des favoris et d'autres groupes (les sous-menus de Total Commander), sur plusieurs niveaux. Un groupe ouvre son sous-menu à droite ; un import de `wincmd.ini` les reprend avec leurs sous-menus.

### Paramètres

Écran « Paramètres › Raccourcis clavier » (`Raccourcis.dc.html`).

- Une fenêtre à part, avec ses rubriques à gauche : Général, Affichage, Volets et onglets, Raccourcis clavier, Copies, Recherche et index, Ligne de commande, Archives, Visionneuse.
- **Raccourcis clavier** : 131 actions en 11 catégories ([`docs/shortcuts.md`](../shortcuts.md)), deux combinaisons par action, saisie au clic (« Appuyez sur la combinaison… »), conflit signalé sur place. Schémas : Hold (Total Commander), Explorateur. Importer, exporter, tout rétablir.
- **Importer depuis Total Commander** *(retiré le 2026-12-25 à la demande du propriétaire : ne se fera pas)* : Hold cherche `wincmd.ini` (dossier de Total Commander, puis `%APPDATA%\GHISLER`), dit ce qu'il a trouvé, et reprend au choix les raccourcis, les favoris et leurs sous-menus, les onglets ouverts, les colonnes et les couleurs. Rien n'est écrit dans les fichiers de Total Commander.

### Avec Berth

- Berth ajoute un genre `hold` à son réglage `fileManager`. Il trouve `hold.exe` comme il trouve Total Commander (registre, puis dossier d'installation).
- Ligne de commande de Hold, pour Berth et pour tous : `hold.exe "<dossier>"` ouvre un dossier ; `hold.exe --select "<chemin>"` le montre sélectionné dans son dossier ; une instance déjà ouverte reçoit la demande dans un nouvel onglet.
- Hold lit le thème de Berth (clair, sombre, accent) s'il est installé, et sinon suit Windows.

## Architecture

```
crates/hold-core     état, réglages typés et versionnés, volets, onglets, sélection, raccourcis. Ni Windows ni Tauri.
crates/hold-engine   listage, tri, copies, file d'attente, corbeille, annuler : repris de rf-core et rf-win
crates/hold-win      tout ce qui touche Windows : icônes, menu contextuel, lecteurs, index, élévation. Tout l'unsafe vit ici.
apps/hold/src-tauri  l'application : fenêtres, commandes Tauri minces, protocole de listage
apps/hold/src        les vues React : fenêtre, volets, dialogues, fenêtre de copie, paramètres
vendor/rustyfiles    la copie figée de rustyfiles, jamais compilée telle quelle
```

- Un seul processus Rust possède l'état. Les vues dessinent un instantané typé et renvoient des intentions (la règle de Berth).
- Le listage arrive par morceaux ; la liste est virtualisée.
- Les réglages sont dans `%APPDATA%\Hold\settings.json`, avec un numéro de version et des migrations, comme Berth.

## Mesures

| Mesure | Cible | Repère rustyfiles |
|---|---|---|
| Ouvrir un dossier de 100 000 fichiers | < 0,5 s jusqu'aux premières lignes, la fenêtre répond pendant | 0,1 s |
| Copier 10 000 petits fichiers | du même ordre que rustyfiles | 1,0 s (Explorateur 17 s) |
| Mémoire au repos, une fenêtre | < 150 Mo | — |
| Démarrage à froid jusqu'à la première liste | < 600 ms | — |

## Questions ouvertes

1. Deux volets par défaut pour qui importe ses réglages de Total Commander ? Sans objet depuis le 2026-12-25 : l'import est retiré.
2. Le style des onglets : tranché le 2026-12-21, « A · Pastilles » (`docs/mockups/lot-1/Onglets.dc.html`).
3. Les lettres seules : ligne de commande (Total Commander) ou saut rapide ? Le prototype permet d'essayer les deux.
4. Une archive modifiable dès le lot 4, ou en lecture seule jusqu'au lot 8 ?
5. Hold et Berth dans un même installateur, ou deux ?
