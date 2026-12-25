# Hold pour les agents : un serveur MCP

Date : 2026-12-24 · État : **conception validée par le propriétaire le 2026-12-24**. L'approche, les règles d'accord, la limite de la corbeille dans WSL et le Ctrl Z séparé sont ses décisions (2026-12-24) ; les points marqués **(R)** ont été choisis en écrivant.

## Intention

Les agents du propriétaire (Claude Code et autres clients MCP, sous Windows ou dans WSL) manipulent fichiers et dossiers par Hold, comme ils pilotent un navigateur par Playwright. Ses mots : « si à un moment j'ai besoin de voir je veux le voir, sinon il travaille en fond ».

## Objectifs

- Un agent liste, cherche, copie, déplace, renomme, compresse, extrait et met à la corbeille sans rien changer à l'écran : ni volet, ni onglet, ni curseur, ni focus.
- Ce travail se voit dans Hold quand on le veut : ce qui est fait, en cours ou en attente d'un accord, et où.
- L'agent profite de ce que Hold a déjà : l'index des noms, la file par disque, les conflits, la corbeille, les archives, l'annulation.

## Hors du lot

- Simuler des clics et des touches, ou lire l'écran. Lire et modifier le contenu des fichiers : les agents savent le faire.
- L'accès depuis une autre machine, les sources distantes, les archives avec mot de passe (l'opération échoue en le disant).
- Un historique gardé d'un lancement à l'autre.
- Une corbeille propre à Hold pour WSL et le réseau : un lot à part, plus tard, si le besoin se confirme.

## À éviter

- Un agent qui dérange : fenêtre qui surgit, question qui bloque le volet où l'on travaille.
- Une suppression définitive ou un remplacement sans accord.
- Présenter l'accord comme une barrière de sécurité. Un agent qui a un shell peut supprimer sans Hold : la règle protège des erreurs, pas d'un programme malveillant.

## Approches

| | Approche | Pour | Contre |
|---|---|---|---|
| **A (choisie par le propriétaire)** | Un petit serveur MCP branché sur le Hold ouvert | Un seul état : même index, même file, travail visible | Hold doit savoir démarrer sans fenêtre |
| B | Un serveur à part, sur `hold-engine` | Marche sans Hold | Rien de visible dans Hold ; deux programmes sur le même index |
| C | Piloter la page par le port de débogage, comme `tools/smoke/` | Rapide à essayer | Agit dans les volets de la personne ; port ouvert à tout programme du PC |

## Fonctionnement

```
agent ─stdio (MCP)→ hold-mcp.exe ─canal nommé→ hold.exe (Hub → Core, moteur)
```

- **`hold-mcp.exe`** traduit MCP vers le canal et ne touche jamais aux fichiers. Il est installé à côté de `hold.exe`. Depuis WSL, l'agent lance le même `.exe`.
- **Le canal** est un canal nommé Windows, propre à l'identifiant de l'application (une version de développement a le sien), réservé au compte de la personne et refusé au réseau. Les deux côtés échangent leur version de protocole ; un écart donne une erreur claire.
- **Chaque connexion est un agent**, nommé par le client MCP (« claude-code »), numéroté s'il y en a plusieurs. Plusieurs agents peuvent travailler ensemble.
- Les opérations d'un agent sont des `Work` (`hold-core/src/ops/request.rs`) avec une nouvelle origine, sans onglet ni fenêtre de dialogue. Elles passent par la file existante. Les validations faites aujourd'hui dans `dialog_submit` sont partagées, pas recopiées.
- Listages et recherches d'un agent ne passent par aucun onglet et n'interrompent pas ceux de la personne : `SearchService` ne garde que la dernière demande, il lui faut donc une voie séparée.
- Règle du projet inchangée : ni disque ni réseau sur le fil de la fenêtre ou sous le verrou de l'état.

### Chemins

Chemins Windows absolus, `\\wsl.localhost\…` compris. `hold-mcp.exe` traduit aussi `/mnt/c/…` en `C:\…`, et les autres chemins Linux absolus si la distribution est connue (déduite de son dossier de lancement ou donnée par `--distro`) ; sinon, il les refuse. Un chemin relatif est refusé **(R)**.

Les chemins rendus (listes, résultats, erreurs) ont la forme que l'agent utilise : `/mnt/c/…` et chemins Linux pour un agent WSL, chemins Windows sinon **(R)**. `hold-mcp.exe` se sait dans WSL par son dossier de lancement ou par `--distro`, que la documentation d'installation WSL fait toujours donner.

### Outils

Noms et descriptions en anglais, comme le code. Les messages venus de Hold restent en français.

| Outil | Effet | Accord |
|---|---|---|
| `status` | Lecteurs, état de l'index, dossier affiché et éléments marqués de chaque volet | non |
| `list_folder` | Contenu d'un dossier ou d'une archive, trié, par pages | non |
| `search_names` | Recherche dans l'index, sur tous les lecteurs ou sous un dossier ; dit si l'index est incomplet | non |
| `search_files` | Les règles d'Alt F7 : nom, contenu, taille, date, archives | non |
| `copy`, `move` | Vers un dossier, plusieurs sources possibles. `copy` accepte aussi des éléments pris dans une archive (`C:\a.zip\photos\x.jpg`), comme F5 **(R)** | si remplacement |
| `rename`, `create_folder` | Refusé si le nom existe | non |
| `compress` | Comme Alt F5 : un nom pris donne `photos (2).zip`, rien n'est remplacé | non |
| `extract` | Des archives entières, comme Alt F9 | si remplacement |
| `recycle` | À la corbeille | non |
| `delete_permanently` | Suppression définitive | **toujours** |
| `operation` | État, avancement, résultat et erreurs ; peut attendre la fin, 60 s au plus par appel **(R)** | non |
| `organize` | Plusieurs groupes « règle ou noms → dossier » d’un même dossier, en un appel : les dossiers manquants sont créés, puis chaque groupe est un déplacement ordinaire. Un fichier ne va que dans un groupe ; au moindre doute, rien n’est déplacé | si un nom est pris |
| `cancel`, `undo` | Seulement sur une opération du même agent ; `undo` en prend plusieurs, dans l’ordre | non |
| `show` | Montre un dossier, un fichier ou une opération dans Hold | non |

- Un outil qui agit répond quand l'opération est finie, ou après 10 s avec son numéro (`wait_s` le change pour les opérations longues) ; avant le 2026-12-25, il répondait tout de suite avec le numéro.
- `copy` et `move` prennent un dossier (`from`) avec des noms ou une règle (`match`), ou des chemins complets. La règle se calcule dans `hold-mcp` sur la liste entière du dossier, et Hold reçoit des chemins : ses contrôles restent les mêmes.
- `status` donne les éléments marqués : « range les fichiers que j'ai marqués » fonctionne.
- La description de `show` dit de ne l'appeler que si la personne demande à voir. Il passe par `open_request`. Si Windows refuse de mettre Hold devant, son bouton clignote dans la barre des tâches.

### Accords et conflits

- `copy`, `move` et `extract` prennent `on_conflict` : `ask` (par défaut), `skip` ou `keep_both`. **Il n'y a pas de `replace`** : seule la personne remplace, dans Hold.
- `recycle` sur un élément que la corbeille ne prend pas (réseau, trop gros) ne supprime rien : il échoue en nommant l'élément. L'agent peut ensuite demander `delete_permanently`.
- **Dans WSL et sur le réseau, il n'y a pas de corbeille** (décision du propriétaire : limite acceptée). Toute suppression y demande donc un accord. Annuler une copie, une compression, une extraction ou un nouveau dossier y est impossible, car cela passe par la corbeille ; annuler un renommage ou un déplacement sur le même volume marche. La réponse de l'outil et le panneau disent dès le départ si l'opération pourra être annulée ; sinon, pas de bouton « Annuler ».
- Une question d'agent (accord, conflit, place) n'ouvre pas de fenêtre. Elle attend dans le panneau Agents ; l'indicateur le dit, et le bouton de Hold clignote, si Hold n'est pas devant, jusqu'à ce qu'il le soit. Elle s'ouvre quand la personne clique « Répondre ».
- Une demande de suppression montre l'agent, les éléments et leur nombre. Boutons « Refuser » (par défaut) et « Supprimer définitivement ». Pas de « toujours autoriser » **(R)**.
- L'opération qui attend une réponse ne retient pas la file des autres. L'agent la voit « en attente de la personne ». Aujourd'hui, une opération arrêtée sur une question garde ses disques : pour celles des agents, la file doit les rendre pendant l'attente et les reprendre ensuite.
- **Déconnexion (R).** Les demandes d'accord de l'agent sont retirées, ses opérations arrêtées sur une question sont annulées (ce qui est déjà fait reste, et s'annule), les autres vont à leur fin. Un agent qui revient est un nouvel agent : il ne peut plus suivre ni annuler les opérations d'avant, la personne le peut depuis le panneau.
- **Droits d'administrateur (R).** Une opération d'agent ne les demande jamais et n'ouvre aucune fenêtre de Windows : l'élément échoue avec « Accès refusé ». Le moteur de Windows, qui ouvre aujourd'hui cette fenêtre, doit donc avoir un mode muet.

### Voir

L'indicateur « Agents » de la barre de titre apparaît dès qu'un agent est connecté ou a travaillé pendant la session. Il ouvre un panneau :

```
Agents
──────────────────────────────────────────────────────
claude-code                                   connecté
  ? Supprimer définitivement 3 éléments     [Répondre]
  ▸ Déplacer 12 fichiers → D:\Factures  62 %
                                   [Montrer] [Arrêter]
  ✓ Renommer scan.pdf → facture-12.pdf
                                   [Montrer] [Annuler]
```

- « Montrer » ouvre le dossier concerné, dans un nouvel onglet ou celui qui y est déjà.
- Les opérations d'agents n'ouvrent pas la fenêtre des copies de la personne. Le panneau garde les 100 dernières de la session **(R)**. Listages et recherches n'y figurent pas.
- **Ctrl Z n'annule que ce que la personne a fait** (décision du propriétaire). Une opération d'agent s'annule par son bouton « Annuler ». Avec un historique commun, Ctrl Z pourrait défaire un travail d'agent qu'on n'a pas vu. Comme aujourd'hui, un élément changé depuis est laissé tel quel.
- La maquette du panneau et de la question est validée par le propriétaire avant leur code.

### Hold fermé

- Si aucun Hold ne tourne, `hold-mcp.exe` lance `hold.exe --background` au premier appel d'outil : état, moteur et index, sans fenêtre visible.
- Un lancement normal, `show` ou une question fait paraître la fenêtre ; pour une question, elle arrive réduite dans la barre des tâches, sans prendre le focus.
- Un Hold jamais montré se ferme 5 minutes après le départ du dernier agent, sans opération ni question en cours **(R)**.
- Fermer la fenêtre quitte Hold comme aujourd'hui, avec la question existante si des opérations sont en cours, celles des agents comprises. L'agent reçoit une erreur ; son appel suivant relance Hold en fond.
- Un Hold qui se ferme est attendu, comme au lot 7. Une mise à jour ferme d'abord les `hold-mcp.exe` ouverts, pour que l'installateur puisse les remplacer ; le client MCP doit alors se reconnecter. La pastille « Mise à jour prête » demande d'abord, comme pour quitter, si une opération est en cours, celles des agents comprises, et rien ne s'installe tant qu'une d'elles écrit encore.

### Réglage

`agents` dans `settings.json`, activé par défaut **(R)** : un programme du même compte a déjà accès aux fichiers. Désactivé, le canal n'est pas ouvert et `hold-mcp.exe` le dit. Sa case dans Paramètres vient avec le lot 6.

## Livraison

Un gros lot, en trois PR après celles du lot 6 qui touchent `settings/` :

1. Le canal, `hold-mcp.exe`, les outils de lecture et `show`, avec Hold ouvert.
2. Les opérations, accords, conflits, annulation et panneau Agents, après la maquette.
3. `--background`, la mise à jour avec un agent connecté, l'installation et la documentation pour Claude Code sous Windows et dans WSL.

## Vérification

- Sous Linux, avec les sources factices : le protocole, chaque outil, les accords, et qu'une opération d'agent ne change ni volets, ni marques, ni presse-papiers, ni Ctrl Z.
- Sous Windows : droits du canal, deux agents ensemble, démarrage en fond, focus jamais pris, mise à jour avec un agent connecté.
- Recette : depuis Claude Code dans WSL, « range mes factures » en fond, regarder en route, refuser une suppression, annuler un déplacement.

## Laissé au constructeur

La bibliothèque MCP, le format des messages du canal, le découpage en crates (l'`unsafe` reste dans `hold-win`), la taille des pages et le texte des descriptions d'outils.
