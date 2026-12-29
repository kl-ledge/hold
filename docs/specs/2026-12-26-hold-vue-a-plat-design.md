# Vue à plat, sous-dossiers compris (Ctrl B)

Date : 2026-12-26 · État : **maquette montrée à la propriétaire par coord ; décisions 1 à 5 retenues par pilot-lead le 2026-12-26 à 10:52Z**. Travail hors du lot 8 : sa spec, son plan et ses décisions, numérotées depuis 1.

Maquette, qui fait foi pour les textes, les mesures et les comportements : [`docs/mockups/vue-a-plat/index.html`](../mockups/vue-a-plat/index.html). Elle s'ouvre dans un navigateur et tout s'y clique. Ses captures claires et sombres sont dans [`captures/`](../mockups/vue-a-plat/captures/).

## Intention

La propriétaire a demandé, le 2026-12-26 : « Existe t'il un raccourcis pour voir tout les fichiers du dossier avec tout les fichiers des sous dossier : équivalent ctrl + b de total commander ? ». Elle a ensuite précisé : « Ajoute la mais hors lot 8 avec maquette ». Elle veut voir d'un coup tous les fichiers d'une arborescence pour les trier, les retrouver ou les rassembler.

## Objectifs

- Voir en une liste les fichiers d'un dossier et de tous ses sous-dossiers, et savoir d'où vient chacun.
- Y travailler comme dans un dossier : trier, filtrer, marquer, ouvrir, copier, déplacer, renommer, supprimer.
- Rassembler des fichiers épars dans un seul dossier, ou les copier en gardant leurs sous-dossiers.

## Hors du travail

- L'intérieur des archives, les sources distantes, les résultats d'une recherche.
- Une vue à plat gardée dans la session : au redémarrage, l'onglet redevient son dossier.
- L'option « Afficher aussi les dossiers » (décision 3).

## À éviter

- Un gros dossier, ou un lecteur réseau lent, qui fige le volet : la lecture se fait à part, et Échap l'arrête.
- Un troisième style de liste : la vue reprend l'allure des résultats de recherche (décision 2).
- Suivre une jonction ou un lien et lire deux fois le même dossier, ou tourner en rond.
- Télécharger un fichier OneDrive en ligne seulement parce qu'il est listé.

## Approches

| | Approche | Pour | Contre |
|---|---|---|---|
| **A (retenue)** | Un état du volet, dans son onglet | Comme Total Commander ; Ctrl B et Retour arrière suffisent | — |
| B | Un onglet de plus, comme les résultats de recherche | Le dossier reste dans son onglet | Un onglet à fermer pour un simple regard ; deux façons de revenir |
| C | Une recherche « tous les fichiers » dans le dossier | Rien à construire | Six touches au lieu d'une ; un onglet de résultats |

## Comportement

**Entrer et sortir.**
- `Ctrl B` met le volet actif à plat, sur le dossier qu'il montre.
- `Ctrl B` à nouveau, ou `Retour arrière`, revient à ce dossier, en vue normale. Le curseur se place sur l'élément du dossier qui contient le fichier où il était : le fichier lui-même, ou le sous-dossier où il se trouve.
- Changer de dossier quitte aussi la vue à plat : par le fil d'Ariane, un favori, un lecteur ou la ligne de commande.

**Le chemin.** Le fil d'Ariane garde le dossier de départ. Il est précédé de la pastille « À plat », dont l'info-bulle dit « Vue à plat, sous-dossiers compris (Ctrl B) ». Le masque devient `**\*.*` au lieu de `*.*` (décision 1).

**Ce qui est listé.**
- Seulement les fichiers du dossier et de tous ses sous-dossiers, pas les dossiers eux-mêmes (décision 3).
- Une colonne **Chemin** suit le nom. Elle est en Geist Mono et donne le sous-dossier de chaque fichier par rapport au dossier de départ (`2025\Énergie\`), vide pour un fichier du dossier même. Elle est raccourcie par le milieu, en gardant le premier et le dernier dossier, comme la colonne Dossier des résultats de recherche (spec du lot 5 ; lot 8, décision 253). Le chemin entier est dans l'info-bulle.
- Les autres colonnes restent celles du volet : Ext., Taille, Modifié.
- Le tri garde celui du volet et porte sur toute la liste. Un clic sur un titre de colonne trie, la colonne Chemin comprise. À égalité, l'ordre suit le chemin.
- Les fichiers cachés et système suivent `Ctrl H`, comme dans un dossier. Un sous-dossier caché n'est pas lu quand `Ctrl H` les masque.

**La lecture.**
- Elle se fait à part, à basse priorité, comme la mesure du disque (lot 8). La liste se remplit au fil du parcours, sans bouger le curseur.
- Une barre fine corail court sous le fil d'Ariane, comme pendant une recherche. La ligne grise dit « Lecture… 7 fichiers dans 4 dossiers · Échap arrête ».
- `Échap` l'arrête : ce qui est lu reste listé. La ligne dit alors « Vue à plat arrêtée · 5 fichiers lus, la suite n'est pas listée · Ctrl B deux fois relance ».
- Les jonctions et les liens symboliques vers un dossier ne sont pas suivis. Un lien vers un fichier est listé comme un fichier.
- Un fichier OneDrive en ligne seulement est listé sans être téléchargé. F3 et l'aperçu le traitent comme ailleurs.
- Un dossier illisible est sauté et compté.
- Il n'y a pas de limite de nombre : la liste est celle d'un dossier, virtualisée.
- La vue ne suit pas les changements faits hors de Hold pendant qu'elle est ouverte. `Ctrl B` deux fois relit le dossier. Ce que Hold change lui-même (F6, F8, F2) se met à jour dans la liste, comme dans les résultats de recherche.

**La ligne grise**, sous le fil d'Ariane, une fois la lecture finie :
- « Vue à plat · 19 fichiers dans 10 dossiers · Ctrl B ou Retour arrière pour revenir ». Le dossier de départ compte parmi les dossiers. Au singulier : « 1 fichier dans 1 dossier ».
- Avec des marques, elle ajoute « · 3 marqués ».
- Avec des dossiers illisibles, elle ajoute « · 2 dossiers illisibles, sautés » (« 1 dossier illisible, sauté »). Un clic sur ce compte déplie la liste des dossiers sautés, chacun suivi de sa raison (« : accès refusé »). Un second clic la replie.
- Le pied du volet dit « 19 fichiers », puis avec des marques « · 3 marqués, 2,5 Mo ».

**Aucun fichier.** Le volet affiche « Aucun fichier », puis « « Vide » et ses 3 sous-dossiers ne contiennent aucun fichier. ». Avec un seul sous-dossier : « « Vide » et son sous-dossier ne contiennent aucun fichier. ». Sans sous-dossier : « « Vide » ne contient aucun fichier. ». La ligne grise dit « Vue à plat · aucun fichier · Ctrl B ou Retour arrière pour revenir ». Si des dossiers n'ont pas pu être lus, une deuxième phrase le dit : « 2 dossiers n'ont pas pu être lus. », « 1 dossier n'a pas pu être lu. » (ajouté le 26/12, décision 12).

**Travailler dans la liste.**
- Ces touches marchent comme dans un dossier : `Espace` et `Inser`, le filtre rapide `Ctrl S`, `F3`, `Ctrl Q`, `F4`, `F2` et `Maj F6`, `Ctrl M`, `F8`, `Maj Suppr`, le menu contextuel. Elles agissent sur chaque fichier à sa vraie place.
- `Entrée` ouvre le fichier avec son programme.
- « Aller au dossier du fichier », dans le menu contextuel, quitte la vue à plat pour le dossier du fichier, le curseur dessus. L'action n'a pas de touche (décision 5).
- `Ctrl ←` et `Ctrl →` ouvrent le dossier du fichier dans le volet gauche ou droit, le curseur dessus, comme dans les résultats de recherche.
- L'invite de la ligne de commande montre le dossier du fichier sous le curseur, comme dans les résultats de recherche. Sans fichier, elle montre le dossier de départ.
- `F7` et `Maj F4` sont refusés dans la ligne d'alerte : « Pas de nouveau dossier dans une vue à plat. », « Pas de nouveau fichier dans une vue à plat. ».
- Un renommage dans la vue à plat change le nom du fichier dans son propre dossier. Un nom déjà pris y est refusé, comme ailleurs.

**Copier ou déplacer.**
- `F5` et `F6` ouvrent la fenêtre habituelle, titrée « Copier 3 fichiers » ou « Déplacer 3 fichiers ». Elle propose le dossier de l'autre volet.
- Elle liste où va chaque fichier et ajoute une case, **« Garder les sous-dossiers »**, avec l'aide : « Recrée « 2025\Énergie », « 2026\Garanties »… dans le dossier de destination. Décoché, tous les fichiers vont au même endroit. ».
- La case est décochée à chaque ouverture (décision 4). Cochée, chaque fichier va dans son chemin relatif sous la destination, et les dossiers manquants sont créés.
- Deux fichiers de même nom vers le même dossier : la fenêtre le dit (« Deux fichiers s'appellent « contrat-energie.pdf » : la file des copies posera la question habituelle pour le second. »), et la file des copies pose la question des conflits. Sinon, la fenêtre dit « Les copies passent par la file des copies ; Ctrl Z les défait. ».
- Les copies passent par la file des copies, et `Ctrl Z` les défait. Un déplacement laisse en place les sous-dossiers d'origine, même vidés.
- Le glisser-déposer depuis la vue à plat fait une copie ou un déplacement sans recréer les sous-dossiers (lot 8, « Au lâcher »).

**Ce qui n'est pas à plat.** Dans une archive, une source distante ou un onglet de résultats, `Ctrl B` est refusé dans la ligne d'alerte : « La vue à plat marche dans un dossier du disque. ». Un lecteur réseau ou un partage `\\serveur\partage` ouvert comme un dossier est un dossier du disque.

**Accès.**
- La pastille, la ligne grise et le compte des dossiers illisibles ont un nom pour les lecteurs d'écran. Le compte est un bouton avec `aria-expanded`.
- La fin de la lecture s'annonce une fois dans la région d'état, pas à chaque fichier.

## Décisions prises par Ledge

Retenues par pilot-lead le 2026-12-26 à 10:52Z, sauf mention contraire.

1. **Un état du volet, pas un onglet.** La vue à plat est un état de l'onglet du volet actif. Le fil d'Ariane porte la pastille « À plat » et le masque `**\*.*`. Un onglet verrouillé entre donc dans la vue à plat sur place : il ne quitte pas son dossier (dev-rust2, PR 2). Écarté : un onglet de plus, comme les résultats de recherche.
2. **L'allure des résultats de recherche.** La ligne grise, la barre corail pendant la lecture et la colonne en Geist Mono existent déjà : Hold n'a pas besoin d'un troisième style de liste.
3. **Pas d'« Afficher aussi les dossiers ».** Les dossiers s'intercaleraient sans rien apporter à une copie ou à un tri, et « Aller au dossier du fichier » couvre ce besoin. La maquette garde la variante pour comparaison.
4. **« Garder les sous-dossiers » décoché à chaque ouverture.** Le cas courant de la vue à plat est de rassembler des fichiers épars en un seul dossier, et un choix gardé d'une fois sur l'autre surprendrait.
5. **« Aller au dossier du fichier » dans le menu contextuel, sans touche à elle.** `Ctrl ←` et `Ctrl →` ouvrent déjà le dossier du fichier dans un volet.
6. **Le curseur au retour** (Ledge). Il se place sur le fichier où il était, ou sur le sous-dossier qui le contient. Écarté : revenir en haut de la liste.
7. **Pas de suivi des changements extérieurs** (Ledge). Il n'y a pas de surveillance de toute l'arborescence : `Ctrl B` deux fois relit le dossier. Les changements faits par Hold se reportent dans la liste. Écarté : un `ReadDirectoryChangesW` récursif, coûteux sur un gros dossier.
8. **« Aller au dossier du fichier » en tête du menu d'un fichier** (dev-rust2, PR 2). La maquette ne montre pas le menu. La ligne ouvre le menu contextuel d'un seul fichier de la vue à plat, seule dans son bloc, au-dessus des lignes de Windows, comme « Ouvrir » dans une archive. Elle n'est pas dans le menu de plusieurs fichiers. Écarté : la placer après « Ouvrir », qui laisserait l'action propre à la vue à plat au milieu des verbes de Windows.
9. **`Ctrl B` reste réservé jusqu'à ce que la vue soit réelle, et `Ctrl M` y marche avant** (pilot-lead, 2026-12-26 12:58Z, PR 2). La PR 2 code la vue à plat derrière l'action, mais sa touche reste réservée, comme celles des actions « pas encore » : sans la lecture (PR 3) ni la vue (PR 5), elle ouvrirait un dossier vide. La PR 5 la démasque. Le renommage multiple (`Ctrl M`) sur des fichiers de dossiers différents demande sa propre règle de conflits : il vient dans une ligne à part après la PR 3, livrée avant le démasquage, pour que la vue n'apparaisse jamais sans une touche que cette spec dit marcher. Écarté : démasquer dès la PR 2 ; laisser `Ctrl M` refusé à la sortie de la vue.
10. **La lecture passe par le parcours de la recherche avancée, sans plafond** (dev-rust2, acceptée par pilot-lead le 2026-12-26 à 13:17Z, PR 3). Ce parcours (Alt F7) envoie déjà ses lignes au fil de l'eau, s'arrête par son jeton, ne suit ni jonction ni lien vers un dossier, ne lit pas un fichier OneDrive en ligne seulement et tourne à basse priorité. Il permet aussi une lecture par onglet. Pour la vue à plat, il n'a pas le plafond de lignes de la recherche. Le choix est invisible : les garde-fous de cette spec restent les mêmes. Chaque lot relisait toute la liste : review-qa2 a mesuré 4,2 s pour 100 000 fichiers et 30,9 s pour 300 000, avec un dernier lot de 46 ms (le coût croît avec ce qui est déjà lu). La liste est donc relue au plus toutes les 250 ms pendant la lecture, puis une fois à la fin et une fois à `Échap` (tranché par pilot-lead le 26/12). Sur 300 000 fichiers arrivés par lots de 200, un toutes les 10 ms, l'état les prend en 1,1 s en tout, avec 60 relectures ; la plus lente prend 50 ms et la dernière, à la fin, 30 ms. C'est la mesure du test `three_hundred_thousand_files_come_in_paced_without_the_cursor_moving`, faite le 2026-12-26 en debug sur un Ryzen 7 7700X ; elle couvre l'état et le tri, mais ni le service de listage ni la fenêtre. Écarté : un mode « fichiers » de la mesure du disque, qui n'émet aucune ligne par fichier et n'admet qu'une mesure à la fois, si bien qu'une vue à plat aurait arrêté une mesure ouverte.

11. **`Ctrl H` montre aussitôt les fichiers cachés lus ; le contenu d'un sous-dossier caché attend une relecture** (dev-rust2, PR 3). La lecture prend les fichiers cachés quel que soit `Ctrl H`, et la liste les montre ou les masque comme dans un dossier. Un sous-dossier caché n'est lu que si `Ctrl H` les montre au moment de la lecture : après `Ctrl H`, `Ctrl B` deux fois lit son contenu. Les fichiers système sans l'attribut caché sont listés, comme dans un dossier. Un dossier qui ne se lit pas est nommé avec sa raison : « accès refusé » (Windows refuse, ou ne joint pas le dossier), « utilisé par un autre programme », « en ligne seulement ». Un dossier disparu pendant la lecture n'est pas compté. Écarté : relire tout le dossier à chaque `Ctrl H`.

12. **L'état vide dit les dossiers qui n'ont pas pu être lus** (tranché par pilot-lead le 26/12, sur recommandation de design-ux, PR 3). Les dossiers sautés ne comptent pas parmi les sous-dossiers : sans réserve, « ne contient aucun fichier » affirmerait ce que Hold n'a pas pu lire. Seulement si des dossiers ont été sautés, une deuxième phrase suit celle de l'état vide, qui reste telle quelle : « 2 dossiers n'ont pas pu être lus. », « 1 dossier n'a pas pu être lu. ». Écarté : « ne contient aucun fichier lisible », qui changeait la phrase validée.

13. **Deux fichiers de même nom se copient l'un après l'autre** (PR 4). Dans une seule passe, la copie gardait le second à côté du premier (`contrat (2).pdf`) sans rien demander, alors que la fenêtre annonce la question. La copie d'une vue à plat se découpe donc en passes sans nom en double, dans une seule opération, que `Ctrl Z` défait d'un coup : la question vient pour le second, une fois le premier arrivé. « Remplacer » choisi d'avance vaut pour ce qui était déjà dans le dossier, jamais pour le fichier que la même copie vient d'y mettre : le second est alors gardé à côté. Déplacé, le premier serait perdu. Les noms déjà pris dans la destination se demandent en une seule question, avant la première écriture, et non sous-dossier par sous-dossier. Vers un dossier de la vue elle-même, un fichier dont un autre prendrait la place part avant lui. Écarté : changer la règle de toutes les copies.

14. **La fenêtre de copie garde son champ et « Si un fichier existe »** (PR 4). La maquette montre la destination en texte et n'a pas ce choix ; la spec demande « la fenêtre habituelle ». Au-delà de 100 fichiers, la liste nomme les 100 premiers, puis dit « et 1 148 autres fichiers ». Avec « Garder les sous-dossiers », la destination est toujours un dossier. Un seul fichier, case décochée, peut recevoir un nouveau nom dans le champ, comme depuis un dossier. Vers le dossier de départ lui-même, F5 fait des copies à côté des originaux et F6 est refusé, comme dans un dossier. Vers une archive, la case n'est pas proposée.

15. **`Ctrl M` renomme chaque fichier dans son propre dossier** (condition de la décision 9, avant le démasquage). Un nom n'est refusé que si le même dossier l'aurait deux fois, ou l'a déjà ; deux dossiers peuvent recevoir le même nom. `[P]` est le dossier de chaque fichier, et le compteur suit l'ordre de la liste. Tout est renommé ou rien, et `Ctrl Z` défait une seule opération. Les résultats d'une recherche refusent toujours `Ctrl M`.

16. **Ce que la vue compte est ce qu'elle montre** (PR 5). Sans `Ctrl H`, les fichiers cachés lus ne sont comptés ni dans la ligne grise ni au pied, et une vue qui n'a que des fichiers cachés dit « Aucun fichier ». Dans la ligne grise, les marques et les dossiers sautés viennent avant le rappel des touches, comme dans la maquette. Dans un volet étroit, Ext., Modifié et Taille s'effacent avant Chemin, et la pastille se réduit à son icône pour laisser le nom du dossier.

17. **Une copie à plat coupée ne reprend que le sous-dossier en cours** (limite acceptée, PR 4). Le journal d'une copie décrit un dossier de destination. Si Hold s'arrête en pleine copie avec « Garder les sous-dossiers », la reprise finit le sous-dossier commencé ; les suivants sont à recopier par un nouveau `F5`, qui demande quoi faire de ceux déjà copiés. Rien n'est perdu : un déplacement laisse à leur place les fichiers qu'il n'a pas encore pris. À lever par un journal qui couvre toute l'opération.

## Laissé à l'équipe

La forme de l'état dans l'instantané, le parcours (celui de la recherche avancée, décision 10), le découpage exact en PR et les tests. Les règles d'`AGENTS.md` valent : l'état est dans le processus Rust, et le fil de la fenêtre ne fait ni disque ni réseau.

## Fini quand

- Tout ce que la maquette montre marche dans la fenêtre, en sombre et en clair, à un et deux volets, sauf la variante non retenue.
- Un dossier de 100 000 fichiers se met à plat sans figer le volet, et `Échap` l'arrête tout de suite.
- Une jonction qui boucle n'est pas suivie, et un dossier illisible est compté sans bloquer la lecture.
- F5 avec « Garder les sous-dossiers » recrée les chemins ; décoché, tout va dans un seul dossier, et les noms en double posent la question habituelle.
- `Action::FlatView` est codée (`is_coded`), et `docs/shortcuts.md` et Raccourcis clavier la montrent.
