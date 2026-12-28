# Raccourcis vers des fonctions et des programmes

Une barre d'outils sous la barre de titre, avec les boutons que la personne choisit : des fonctions de Hold et des programmes de l'ordinateur. Maquette validée : [raccourcis](../mockups/raccourcis/index.html), proposition A.

## Approches

| | Où | Pour | Contre |
|---|---|---|---|
| **A, retenue** | Une barre d'outils sous la barre de titre | Un clic, toujours visible, comme dans Total Commander | Prend 38 px de haut |
| B | Une section de la barre latérale | Les noms se lisent | Cachée avec la barre latérale |
| C | Des épingles dans la palette | Rien d'affiché | Deux gestes |

De C on garde une chose : les programmes de la barre se trouvent aussi dans la palette (`Ctrl K`).

## Ce qu'on voit

- La barre est affichée par défaut. Vide, elle ne porte que « Ajouter un raccourci ». Paramètres › Volets et onglets la masque (`shortcutBar`).
- Une fonction porte une icône au trait, un programme sa propre icône. L'info-bulle dit le nom, puis ce qui se passera, ou pourquoi le raccourci ne peut rien ici.
- Ce qui ne tient pas passe sous « » ».
- Clic droit sur un raccourci : Lancer, Modifier… (programmes), Séparateur après, Retirer. Partout sur la barre : Ajouter un raccourci…, Icônes et noms ou Icônes seules (`shortcutNames`).
- On ajoute par « + », en déposant un programme sur la barre (à l'endroit visé), ou par clic droit sur un programme dans un volet, « Ajouter aux raccourcis… ». On range en faisant glisser un bouton.
- Un programme disparu est grisé, avec un point ambre. Le clic propose de le retirer ou de le retrouver.

## Ce que reçoit un programme

| « Lui donner » | `give` | Reçoit | Démarre dans |
|---|---|---|---|
| Rien | `none` | rien | son propre dossier |
| Le dossier ouvert | `folder` | le dossier du volet actif | le dossier ouvert |
| Les éléments marqués, sinon celui sous le curseur | `marked` | un chemin par élément | le dossier ouvert |
| Les dossiers des deux volets | `both` | le volet actif, puis l'autre | le dossier ouvert |
| Autre chose… | `own` | `line`, où `{dossier}`, `{autre}`, `{marqués}` et `{curseur}` sont remplacés | le dossier ouvert |

- Chaque chemin est toujours entre guillemets (les siens, ou ceux de « Sa ligne » s'il s'y trouve déjà), sa barre oblique inverse finale doublée : `D:\` ne mange pas le guillemet, et un `&` dans un nom n'est pas une commande pour un script.
- Un nom avec `%` est refusé pour ce qui n'est pas un `.exe` : `cmd` y lirait une variable. Un nom qui finit par un point ou une espace est refusé : le programme en ouvrirait un autre. Plus de 30 000 caractères : refusé (limite de Windows, 32 767).
- `cmd`, PowerShell et les autres interpréteurs, lancés eux-mêmes ou nommés dans « Sa ligne », relisent ce qu'on leur donne : un nom qui porte un signe de commande (`&`, `;`, `$`, `(`, une apostrophe…) leur est refusé, avec la raison.
- Dans une archive ou sur un serveur, un programme qui attend un dossier ou des fichiers est grisé, avec la raison. « Rien » marche partout.
- Jamais de droits d'administrateur, comme la ligne de commande.

## `settings.json`

```json
"shortcutBar": true,
"shortcutNames": false,
"shortcuts": [
  { "function": "multiRename" },
  { "separator": true },
  { "name": "Éditeur", "program": "C:\\Outils\\editeur.exe", "give": "marked" },
  { "name": "Terminal", "program": "%LOCALAPPDATA%\\Microsoft\\WindowsApps\\wt.exe", "give": "own", "line": "-d {dossier}" }
]
```

La liste est gardée telle qu'écrite, comme `favorites` : un article que Hold ne sait pas lire est ignoré, noté, et reste dans le fichier. Un programme se donne par son chemin complet (variables permises).

## Où vit quoi

- `hold-core/src/shortcuts.rs` : lecture, modifications, ligne d'arguments. `state/shortcuts.rs` : intentions, raisons, fenêtre ouverte.
- L'instantané porte `shortcuts` (la barre) et `palette.programs`. Chaque changement de la liste augmente `rev` ; une intention d'une autre `rev` est ignorée.
- La présence des programmes et leur icône se lisent hors du fil de la fenêtre et du verrou, au démarrage, à chaque changement de la liste et à chaque lancement. On lit le fichier sans suivre les liens : les alias du Microsoft Store (`wt.exe`) ne se suivent pas.

## Hors du lot

Une touche par raccourci, plusieurs barres, des groupes, le lancement en administrateur.
