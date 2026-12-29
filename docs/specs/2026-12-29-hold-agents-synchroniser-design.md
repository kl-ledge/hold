# Agents : synchroniser deux dossiers, avec l'accord de la personne

Un outil de plus, `sync_folders`. Suite de [archives et étiquettes](2026-12-29-hold-agents-archives-etiquettes-design.md) ; les règles de [Hold pour les agents](2026-12-24-hold-agents-design.md) restent.

## Approches

| | Fonctionnement | Pour | Contre |
|---|---|---|---|
| **A, choisie par le propriétaire** | Hold compare, montre tout le plan dans une fenêtre ; rien ne bouge avant le oui | Un seul accord, sur une liste exacte | Une fenêtre de plus |
| B | L'agent ouvre « Comparer les dossiers », déjà remplie | Presque rien à coder | Change l'écran, l'agent ne sait pas la fin |
| C | `compare_folders`, puis `copy` et `recycle` | Marche déjà | Une question par fichier, plusieurs annulations |

## L'outil

`left`, `right`, `mode`, `contents`. La comparaison continue sous un numéro (`search`) quand elle dépasse `wait_s`, comme `compare_folders`. Une fois finie, Hold demande l'accord et donne un numéro d'opération.

- `update` (par défaut) : copie vers la droite ce qui y manque ou est plus récent à gauche.
- `both` : pareil dans les deux sens.
- `mirror` : comme `update`, et ce qui n'existe qu'à droite va à la corbeille. C'est « Asymétrique » de la fenêtre : un fichier **plus récent à droite** n'est pas écrasé, il est signalé.

## Laissé de côté, et dit à l'agent

Plus récent à droite (hors `both`), seulement à droite (en `update`), autre taille ou autre contenu sans date qui tranche, fichier contre dossier, liens, illisible, en ligne seulement (même au fond d'un dossier à copier), ce que la corbeille ne prend pas ou ne garderait pas à coup sûr, et dans WSL un dossier dont le nom n'a pas la même casse des deux côtés.

## La fenêtre

Titre « Synchroniser Photos → Sauvegarde ? », les deux chemins entiers, puis une ligne par action avec son nombre et sa liste. Les remplacements et la corbeille sont listés **en entier** ; les copies, les 100 premières. Au-delà de 1 000 éléments remplacés ou à la corbeille, ou de 10 000 copies, l'outil refuse et renvoie à « Comparer les dossiers ».

« Refuser » a le clavier, « Plus tard » laisse la question dans le panneau, « Synchroniser » attend 500 ms, comme pour une suppression définitive. Il est rouge quand un fichier remplacé sera effacé, faute de corbeille : la fenêtre le dit.

## Garde-fous

- Hold fait le plan ; l'agent ne donne pas de liste.
- Un fichier changé depuis la comparaison : une question avant de le remplacer, et il ne va pas à la corbeille.
- Refusés : le même dossier deux fois, un dossier dans l'autre, la racine d'une distribution WSL, les serveurs.
- Une synchronisation ne démarre jamais sans cet accord, quel que soit le chemin dans le code.

`PROTOCOL` reste à 4 : la 0.13.0 publiée a le 3.
