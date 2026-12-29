# Hold pour les agents

Claude Code, ou un autre client MCP, peut ranger des fichiers par Hold : il liste, cherche, copie, déplace, renomme, compresse, extrait et met à la corbeille. Il travaille en fond, sans toucher à vos volets, à votre curseur, à votre presse-papiers ni à votre Ctrl Z. Vous regardez quand vous voulez, et rien n’est remplacé ni supprimé définitivement par Hold sans votre réponse.

L’agent passe par `hold-mcp.exe`, un petit programme que l’installateur de Hold pose à côté de `hold.exe`, dans `%LOCALAPPDATA%\Hold`. Il faut la version 0.9.0 ou une plus récente.

## Installer

Une commande, une seule fois, à l’endroit où Claude Code tourne. `--scope user` le déclare pour tous vos dossiers ; sans cela, il ne l’est que pour le dossier où vous tapez la commande.

**Claude Code sous Windows**, dans PowerShell :

```powershell
claude mcp add --scope user hold -- "$env:LOCALAPPDATA\Hold\hold-mcp.exe"
```

ou dans l’invite de commandes (`cmd`) :

```bat
claude mcp add --scope user hold -- "%LOCALAPPDATA%\Hold\hold-mcp.exe"
```

**Claude Code dans WSL** : remplacez `<nom>` par le nom de votre dossier dans `C:\Users`.

```sh
claude mcp add --scope user hold -- "/mnt/c/Users/<nom>/AppData/Local/Hold/hold-mcp.exe" --distro "$WSL_DISTRO_NAME"
```

`--distro` dit à Hold dans quelle distribution sont vos chemins Linux. La réponse de la commande doit finir par son nom, comme `--distro Ubuntu`. S’il manque, la variable était vide : retirez la déclaration (`claude mcp remove --scope user hold`) et recommencez avec le nom en toutes lettres. `wslpath -w /` le montre, après `\\wsl.localhost\`.

**Un autre client MCP** : un serveur « stdio », dont la commande est le chemin de `hold-mcp.exe`. Depuis WSL, ses arguments sont `--distro` et le nom de la distribution.

```json
{ "mcpServers": { "hold": { "command": "C:\\Users\\<nom>\\AppData\\Local\\Hold\\hold-mcp.exe" } } }
```

## Vérifier

1. Relancez Claude Code et tapez `/mcp` : `hold` est connecté. Cela prouve que `hold-mcp.exe` se lance, pas encore qu’il joint Hold.
2. Demandez : « Avec hold, quels sont mes lecteurs ? » Claude Code vous demande s’il peut se servir de l’outil : c’est sa propre question, pas celle de Hold.
3. La réponse donne vos lecteurs. Si Hold est ouvert, « Agents » apparaît dans sa barre de titre.

Nommez Hold dans vos demandes (« avec hold, range… ») : sinon, l’agent peut se servir de son propre terminal, et rien n’en paraît dans Hold.

## Ce que les agents peuvent faire

Vingt-quatre outils :

| Outil | Ce qu’il fait | Votre réponse |
|---|---|---|
| `status` | Les lecteurs, le dossier de chaque volet et les éléments que vous avez marqués : « range les fichiers que j’ai marqués » fonctionne | non |
| `list_folder` | Liste les noms d’un dossier ou d’une archive ; les tailles et les dates sur demande | non |
| `search_names` | Cherche par le nom, tout de suite, dans l’index de Hold | non |
| `search_files` | Cherche sur le disque, par nom, contenu, taille ou date, et dans les archives par le nom. Donne les chemins ; tailles et dates sur demande, ou quand la recherche porte sur elles | non |
| `folder_sizes` | Dit ce qui prend de la place dans un dossier : son total, puis ses plus gros éléments, sous-dossiers compris si on le demande | non |
| `compare_folders` | Compare deux dossiers, pour vérifier une sauvegarde par exemple : ce qui manque d’un côté, ce qui est plus récent, ce qui diffère ; par taille et date, ou par contenu sur demande | non |
| `find_duplicates` | Cherche les fichiers au même contenu dans un dossier, et dit la place à gagner. Ne supprime rien | non |
| `show` | Ouvre un dossier, un fichier ou le résultat d’une opération dans Hold, et met Hold devant. L’agent a pour consigne de ne le faire que si vous demandez à voir | non |
| `copy` | Copie vers un dossier, depuis une archive aussi : des éléments nommés, ou par règle (« tous les `*.jpg` de ce dossier ») | si un nom est pris ou si la place manque |
| `move` | Déplace vers un dossier, de la même façon | si un nom est pris ou si la place manque |
| `organize` | Range les fichiers d’un dossier dans plusieurs dossiers en un appel, par règle (`*.jpg`) ou par nom ; crée les dossiers qui manquent, dit ce qui reste et comment tout annuler (dans WSL, les dossiers créés restent, vides) | si un nom est pris ou si la place manque |
| `rename` | Renomme ; refusé si le nom est pris | non |
| `rename_many` | Renomme beaucoup d’éléments d’un même dossier en une opération : un par un, ou par une règle comme celle de Ctrl M (« tous les `*.jpg` en `vacances-001`, `vacances-002`… »). Tout ou rien : un seul nom pris ou interdit, et rien n’est renommé. Sur demande, un aperçu qui ne renomme rien | non |
| `create_folder` | Crée un dossier ; refusé si le nom est pris | non |
| `compress` | Crée une archive .zip, .7z, .tar.gz ou .tar.zst ; un nom pris donne `photos (2).zip` | non |
| `extract` | Extrait des archives entières | si un nom est pris ou si la place manque |
| `test_archive` | Lit une archive entière et vérifie qu’elle est en bon état, avant de mettre les originaux à la corbeille par exemple ; dit quand le format ne permet pas d’en être sûr | non |
| `tags` | Lit vos étiquettes de couleur, en met et en retire | non |
| `recycle` | Met à la corbeille | non |
| `sync_folders` | Met à jour un dossier d’après un autre, dans un sens ou les deux, ou en miroir (ce qui n’existe qu’à droite va à la corbeille) ; Hold montre tout le plan d’abord | **toujours** |
| `delete_permanently` | Demande une suppression définitive | **toujours** |
| `operation` | Dit où en est une de ses opérations | non |
| `cancel` | Arrête une de ses opérations ; ce qui est fait reste | non |
| `undo` | Annule une ou plusieurs de ses opérations, dans l’ordre donné | non |

Hold ne donne jamais le contenu d’un fichier. `search_files` dit en revanche quels fichiers contiennent un texte.

**Une règle** ne prend que les fichiers posés directement dans le dossier : ni les sous-dossiers, ni ce qu’ils contiennent, ni les fichiers cachés. Hold dit à l’agent combien de fichiers elle a pris, combien d’autres restent, et combien de fichiers cachés elle a laissés, avec le nom des dix premiers. Si rien ne correspond, ou si le dossier change pendant qu’il est lu, rien n’est lancé.

Un outil qui agit répond quand l’opération est finie, ou après 10 secondes avec son numéro ; l’agent la suit alors avec `operation`. Si vous l’interrompez pendant cette attente, l’opération continue : « Arrêter » ou « Annuler », dans le panneau, s’en occupe.

Pour un nom pris, l’agent peut aussi choisir de passer l’élément ou de garder les deux. Il n’a aucun moyen de choisir « remplacer » : vous seul le pouvez.

## Ce que votre accord protège

Il protège des erreurs : un agent qui se trompe de dossier ne remplace rien et ne supprime rien définitivement par Hold sans vous.

**Il ne protège pas d’un agent malveillant.** Un agent qui a un terminal peut supprimer vos fichiers avec, sans passer par Hold. De même, tout programme lancé sous votre compte Windows, dans WSL aussi, peut se servir de `hold-mcp.exe`. Les autres comptes et le réseau ne le peuvent pas.

## Le panneau « Agents »

L’indicateur à gauche de « Deux volets » apparaît dès qu’un agent s’est servi de Hold : « Agents », « 1 en cours » ou « 1 question ». Un clic, ou Ctrl Maj J, ouvre le panneau.

- **Répondre** ouvre la question. Une question ne s’ouvre jamais toute seule : le bouton de Hold clignote dans la barre des tâches si Hold n’est pas devant.
- **Montrer** ouvre le dossier de l’opération.
- **Arrêter** l’interrompt ; ce qui est fait reste.
- **Annuler** la défait. Un élément changé depuis est laissé tel quel.
- **Détails** dit ce qui n’a pas été fait.

Pour une suppression définitive, la fenêtre dit quel agent demande et montre les chemins entiers (« Tout montrer » au-delà de douze). Entrée refuse ; Échap ou « Plus tard » laisse la question en attente ; le bouton rouge supprime, une demi-seconde après l’ouverture au plus tôt.

Pour une synchronisation, la fenêtre montre les deux dossiers, ce qui sera copié, remplacé et mis à la corbeille, avec les listes (« Voir »). Rien ne change avant « Synchroniser » ; ce bouton est rouge, et une phrase le dit, quand un fichier remplacé serait effacé faute de corbeille ; la synchronisation ne s’annule alors pas. Un fichier changé depuis n’est pas remplacé sans une question, et ni lui ni un dossier dont le contenu a changé ne va à la corbeille.

Votre Ctrl Z ne défait que ce que vous avez fait, jamais le travail d’un agent. Le panneau garde les 100 dernières opérations, jusqu’à la fermeture de Hold.

## Quand Hold est fermé

L’appel d’un agent le démarre sans fenêtre, avec vos droits à vous, pas ceux de l’agent. Si vous lancez Hold à ce moment, sa fenêtre s’ouvre avec vos onglets. Si l’agent a une question, Hold apparaît réduit dans la barre des tâches.

Ce Hold sans fenêtre se ferme seul 5 minutes après le départ du dernier agent, jamais pendant une opération ou une question. Un Claude Code resté ouvert compte comme présent dès qu’il s’est servi de Hold. Une fois sa fenêtre ouverte, Hold ne se ferme plus seul.

Quand un agent part, ses questions sont retirées et ses autres opérations vont à leur fin. Revenu, il ne peut plus suivre ni annuler celles d’avant : vous le pouvez, dans le panneau.

## Couper l’accès

- **Pour tous les agents** : Paramètres › Général, « Accès des agents ». Il est allumé au départ ; éteint, les agents connectés sont coupés aussitôt. Ce qu’ils avaient lancé va à sa fin : « Arrêter », dans le panneau, l’interrompt. Dans `%APPDATA%\Hold\settings.json`, c’est `"agents": false`.
- **Pour Claude Code seulement** : `claude mcp remove --scope user hold`.

## Limites

- **WSL, réseau et clés USB : pas de corbeille.** `recycle` y refuse, sans rien supprimer ; l’agent peut alors vous demander une suppression définitive. Copier, compresser, extraire et créer un dossier y marchent, mais ne s’annulent pas : l’agent et le panneau le disent. Renommer, un par un ou en nombre, et déplacer s’annulent.
- **Données annexes** : un disque FAT32 ou exFAT, comme beaucoup de clés USB, ne peut pas garder ce qu’un autre programme a ajouté à un fichier, comme des notes. `move` et `organize` y refusent alors de déplacer, et l’agent sait pourquoi ; `copy` copie et dit combien de fichiers ont perdu ces données, que les originaux gardent. La marque « téléchargé d’Internet » seule n’est pas annoncée.
- **Corbeille trop pleine** : si tout n’y tient pas, `recycle` ne fait rien et nomme les éléments, plutôt que de laisser Windows en vider les plus anciens.
- **SSH et services** : un agent lancé par une session SSH ou par un service ne peut pas démarrer Hold. Ouvrez Hold vous-même.
- **Administrateur** : Hold ne demande jamais ces droits pour un agent. Ce que Windows refuse échoue, avec sa raison, même si l’agent tourne dans un terminal d’administrateur.
- **Chemins** : toujours complets (`C:\…`, `/mnt/c/…`, `/home/…`). Hold n’agit pas sur la racine d’un lecteur ou d’un partage.
- **Noms** : depuis WSL, un nom qui contient `\` ou finit par un point ou une espace est refusé, comme ceux que Windows se réserve (`CON`, `NUL`…).
- **Quantités** : 200 éléments par réponse, la suite sur demande pour un dossier ; 10 000 éléments par opération, 1 000 par suppression définitive ; 32 opérations non terminées par agent ; 60 secondes par recherche sur le disque ou par mesure.
- **`compare_folders` et `find_duplicates`** peuvent durer plus qu’un appel : ils continuent alors dans Hold, et l’agent les suit par leur numéro. Deux à la fois par agent ; ils s’arrêtent quand il part, ou après 5 minutes sans qu’il les suive. Un fichier OneDrive en ligne seulement n’est jamais téléchargé. Les serveurs (SFTP, FTP, S3) sont refusés.
- **`folder_sizes`** : au-delà du temps donné, la réponse est partielle, et le dit. Elle compte les fichiers cachés, ne suit pas les liens, et refuse la racine d’une distribution WSL, qui contient aussi les lecteurs de Windows.
- **`search_names`** ne voit pas ce que l’index laisse de côté (`AppData`, `node_modules`, `.git`, le réseau, les fichiers de WSL). `search_files` y va, plus lentement.
- **Archives** : un agent n’y écrit pas, et une archive à mot de passe échoue.
- **`sync_folders`** laisse de côté, et dit à l’agent : ce qui est plus récent à droite (en miroir aussi), ce qu’aucune date ne départage, les liens, les fichiers en ligne seulement, les dossiers qui ne se lisent pas en entier et ce que la corbeille ne prend pas, ou ne garderait pas faute de place. Au plus 10 000 copies, et 1 000 éléments remplacés ou jetés : au-delà, « Comparer les dossiers » dans Hold.
- **Étiquettes** : ce qu’un agent change se voit tout de suite dans Hold, mais ne s’annule ni au panneau ni par Ctrl Z ; l’agent reçoit les étiquettes d’avant et peut les remettre. Il ne renomme pas vos couleurs. Dans WSL, `a` et `A` partagent leurs étiquettes. Un élément atteint par une jonction n’a pas celles mises sous son vrai chemin.
- **Liens** : une copie laisse de côté les liens symboliques et les jonctions, et le dit.

## Si cela ne marche pas

L’agent reçoit la raison, le plus souvent en anglais ; demandez-la-lui.

| Ce qui se passe | Que faire |
|---|---|
| `hold` n’est pas connecté dans `/mcp` | Vérifiez que `hold-mcp.exe` est bien au chemin déclaré : `claude mcp get hold` |
| `hold` n’est connu que dans un dossier | Il a été déclaré sans `--scope user` : retirez-le dans ce dossier avec `claude mcp remove hold`, puis déclarez-le comme plus haut |
| « Hold does not accept agents » | Rallumez « Accès des agents », dans Paramètres › Général |
| « its settings.json cannot be used » | Ouvrez Hold : il dit ce qui ne va pas dans le fichier. Rallumez-y « Accès des agents » |
| « The person must open Hold » | Ouvrez Hold, puis redemandez |
| « Hold was started, but does not answer » | Windows montre peut-être un message (SmartScreen, un antivirus) : répondez-y, ou ouvrez Hold vous-même, puis redemandez |
| « start hold-mcp with --distro » | La distribution manque : refaites la déclaration de WSL |
| Les outils ont disparu après une mise à jour de Hold | L’installateur a arrêté `hold-mcp.exe` pour le remplacer : `/mcp`, puis reconnectez `hold`, ou relancez Claude Code |
| « This Hold is too old to tell hidden files apart » | Le Hold ouvert est plus ancien que `hold-mcp` : mettez-le à jour. D’ici là, l’agent peut donner les noms des fichiers |
| « update Hold » ou « update hold-mcp » | Les deux ne sont pas de la même version : mettez Hold à jour, puis relancez l’agent |
| « whether it carried out the request is not known » | La connexion a été coupée en route. `hold-mcp` ne renvoie jamais une demande déjà partie : regardez dans le panneau ou le dossier avant de redemander |
| L’agent attend sans fin | Une question vous attend sans doute dans le panneau « Agents » |

Avant de passer à cette version, laissez finir les copies en cours : c’est encore l’ancien Hold qui l’installe, et il n’attend pas. Ensuite, « Mise à jour prête » vous demande d’abord si des opérations sont en cours, les vôtres ou celles des agents, et ne s’installe qu’une fois tout arrêté.
