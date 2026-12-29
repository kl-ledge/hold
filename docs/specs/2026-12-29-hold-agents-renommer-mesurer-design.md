# Agents : renommer en nombre, mesurer un dossier

Deux outils de plus pour les agents, `rename_many` et `folder_sizes`. Complète [Hold pour les agents](2026-12-24-hold-agents-design.md), dont les règles restent : rien ne change à l'écran, rien n'est remplacé sans la personne.

## Intention

- **Renommer 200 fichiers** demande aujourd'hui 200 appels, et autant d'annulations.
- **« Qu'est-ce qui prend de la place ? »** n'a pas de réponse : `list_folder` ne donne pas la taille des dossiers.

Hold sait déjà faire les deux (Ctrl M, Ctrl Maj U). On branche ces moteurs, on n'en écrit pas d'autres.

## Hors du lot

Comparer des dossiers, chercher les doublons, les étiquettes, les serveurs (SFTP, FTP, S3), renommer dans une archive ou dans plusieurs dossiers à la fois.

## Approches

| | L'agent donne | Pour | Contre |
|---|---|---|---|
| A | Des paires ancien → nouveau | Tout est possible | Long à écrire pour 500 photos |
| B | Une règle, celle de Ctrl M | Très court | Pas de nom au cas par cas |
| **C, choisie par le propriétaire** | L'une ou l'autre | Couvre les deux | Une description un peu plus longue |

## `rename_many`

- **Un dossier par appel** (`folder`), 10 000 éléments au plus.
- **Des paires** : `renames`, une liste de `{from, to}`. **Ou une règle**, sur les fichiers pris par `match` ou les éléments donnés par `names` : les masques `name` et `ext` (`[N]`, `[E]`, `[C]`, `[P]`, `[Y]`, `[M]`, `[D]`), `find` et `with` (`regex`, `case_sensitive` ; pas `replace` : aucun outil ne propose ce mot, qui ferait croire qu'on peut écraser un fichier), `casing`, et le compteur `start`, `step`, `digits`. Donner les deux est refusé.
- `match` suit la règle de `copy` : ni dossiers, ni fichiers cachés. Le compteur suit l'ordre de `names`, puis celui des noms du dossier.
- **Tout ou rien.** Un seul nom refusé (vide, interdit par Windows, en double, déjà pris) et rien n'est renommé ; la réponse nomme les dix premiers et leur raison. Deux noms peuvent s'échanger.
- **`preview: true`** donne les nouveaux noms et les refus sans rien renommer : 200 au plus, les refus d'abord.
- **Une seule opération** dans le panneau, une seule annulation, dans WSL et sur le réseau aussi. Aucune question à la personne.
- Dans WSL, `a` et `A` sont deux fichiers : `a` → `A` est refusé si `A` existe.

## `folder_sizes`

- Donne le total du dossier, puis ses plus gros éléments, le plus gros d'abord. `limit` : 20 par défaut, 200 au plus. `depth`, de 1 (par défaut) à 3 : les éléments des sous-dossiers sont dans la même liste.
- **Durée** : `timeout_s`, 30 par défaut, 60 au plus. Au-delà, la réponse est partielle : elle le dit, et marque `partial` les dossiers dont la mesure n'est pas finie. Un disque qui ne répond plus ne retient pas la réponse plus de 2 secondes de plus.
- Les fichiers cachés comptent. Les liens ne sont ni suivis ni comptés. Les dossiers illisibles et les fichiers seulement en ligne sont comptés à part et dits ; aucun fichier n'est ouvert.
- Refusé : un fichier, une archive, et la racine d'une distribution WSL, qui contient aussi les lecteurs de Windows et `/proc`.
- C'est une lecture : rien dans le panneau.

## Le canal

`PROTOCOL` passe de 2 à 3. `hold.exe` et `hold-mcp.exe` sont installés ensemble ; deux versions différentes se le disent déjà. Les noms se calculent dans Hold, jamais dans `hold-mcp`, qui ne fait que résoudre `match`.

`docs/agents.md` décrit les deux outils et corrige leur nombre : dix-neuf (il disait seize pour dix-sept).

## Laissé au constructeur

Le texte des descriptions, court : tous les agents les lisent au démarrage.
