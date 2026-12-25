# Hold : lettres, Ctrl F dans le dossier, Ctrl W à deux volets

Date : 2026-12-24 · État : **principes validés par le propriétaire le 2026-12-24** ; les choix marqués **(R)** se revoient à la relecture · Modifie : [lot 2](2026-12-21-hold-lot-2-design.md) (lettres, Ctrl W), [lot 5](2026-12-23-hold-lot-5-design.md) (Ctrl F), [ADR 0004](../adr/0004-keyboard-total-commander.md)

## Intention

On cherche d'abord dans le dossier ouvert, le plus souvent en tapant ; la ligne de commande et la recherche partout restent à une touche.

## 1. Les lettres tapées filtrent le volet

- Un caractère tapé dans un volet ouvre le badge « Filtre », comme `Ctrl S` puis ce caractère. Si l'onglet est déjà filtré, il s'ajoute au texte du filtre. Le badge ouvert garde ses règles (lot 2).
- **`Ctrl /`** (nouvelle action `commandLine`) donne le clavier à la ligne de commande, son texte gardé. Pendant un filtre, le badge se ferme et le filtre reste. Le `/` du pavé numérique convient aussi. `→` ne change pas.
- Le réglage `letters` gagne `"quickFilter"`, la nouvelle valeur par défaut ; `"commandLine"` et `"quickJump"` restent.
- Hold écrit toujours `letters` dans `settings.json`. Le schéma passe en version 3 : `"commandLine"` d'un fichier de version 1 ou 2 devient `"quickFilter"`, `"quickJump"` reste. On ne distingue pas un `"commandLine"` choisi à la main : il se remet une fois, et le CHANGELOG le dit.
- `Ctrl Entrée`, `Ctrl P` et `Ctrl E` agissent sur la ligne de commande comme avant.

## 2. Ctrl W ferme le volet

- À deux volets, fermer le seul onglet d'un volet ferme ce volet : l'autre reste seul, avec ses onglets et le clavier. Vaut pour `Ctrl W`, le clic du milieu, la croix et le menu de l'onglet.
- Le volet fermé est gardé caché : `Ctrl F11` le rouvre à droite avec son onglet, même s'il était à gauche.
- Un onglet verrouillé ne se ferme pas. Avec un seul volet affiché (aperçu rapide compris **(R)**), le dernier onglet ne se ferme pas.

## 3. Ctrl F cherche dans le dossier, Tab partout

- `Ctrl F` s'ouvre toujours sur **le dossier du volet actif et ses sous-dossiers**, le texte précédent sélectionné. `Tab` passe à « Partout » et retour : le texte reste et la recherche repart. `Échap` vide le champ, puis rend le clavier ; `Tab` ne le rend plus.
- Dans une archive ou un onglet de résultats, le dossier est celui qu'Alt F7 propose dans « Dans ».
- Une pastille à gauche du texte dit la portée **(R)** : « Projets » (chemin entier dans l'info-bulle) ou « Partout ». Un clic fait comme `Tab`. Le texte d'attente dit « Rechercher dans ce dossier » ou « Rechercher partout », et le pied ajoute « Tab partout » ou « Tab ce dossier » (les autres libellés se raccourcissent pour tenir : « Ctrl Entrée autre volet », « Maj Entrée dans un onglet »).
- Dossier indexé : l'index répond. Sinon (réseau, clé USB, `node_modules`…) : le parcours d'Alt F7, résultats au fur et à mesure, arrêté à chaque lettre, au changement de portée et à la fermeture.
- En tête, à droite : « Recherche en cours… » pendant la recherche, puis le chemin du dossier. L'état de l'index et ses boutons ne se montrent que pour « Partout ».
- Rien trouvé : « Aucun nom ne contient « x » dans ce dossier. », seulement une fois la recherche finie. Un dossier illisible (partage coupé, accès refusé) dit « Ce dossier n'a pas pu être lu. »
- Pendant un parcours, le meilleur résultat reste choisi ; une fois `↑` ou `↓` utilisé, la ligne choisie ne change plus.
- `Maj Entrée` et `Alt F7` gardent la portée : dans le dossier, `Maj Entrée` lance la recherche complète dans un onglet de résultats.
- Limite : un sous-dossier exclu de l'index (`node_modules`) n'est pas fouillé depuis un dossier indexé ; il l'est quand on l'ouvre.

## Approches

- **Lettres** : nouvelle valeur de `letters` (retenue), plutôt que détourner `"commandLine"`, qui perdrait l'ancien comportement.
- **Ligne de commande** : `→` écartée, elle change d'icône en vue Icônes ; `Ctrl /` choisie par le propriétaire.
- **Volet fermé** : caché comme avec `Ctrl F11` (retenu), plutôt que détruit : rien n'est perdu.
- **Ctrl F dans un dossier** : par le moteur d'Alt F7 (`Finder`), qui sait déjà prendre l'index ou parcourir (retenu), plutôt qu'ajouter un parcours au service d'index.

## Hors du sujet

Paramètres (lot 6), mémoriser la portée, changer `Ctrl S` ou `Alt F7`.
