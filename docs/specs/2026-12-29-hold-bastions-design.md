# Bastions : ouvrir un serveur à travers un autre

> **2026-12-29 :** la disposition de Paramètres › Connexions (onglet « Bastions », pages, champ « Bastion ») est remplacée par celle de la spec [Réglages et connexions](2026-12-29-hold-reglages-connexions-design.md) ; les règles restent, sauf celles qu'elle nomme.

Date : 2026-12-29 · État : validée par le propriétaire le 2026-12-29 ; construite (branche `feat/bastions`), essayée sous Linux seulement. La [recette](../recette/2026-12-29-bastions.md) reste à jouer sous Windows.

Maquette : [`docs/mockups/sources-distantes/bastions/index.html`](../mockups/sources-distantes/bastions/index.html), cliquable, à ouvrir dans un navigateur. Complète la spec des [sources distantes](2026-12-23-hold-sources-distantes-design.md) et l'[ADR 0008](../adr/0008-remote-sources.md).

Dans ce document, **(P)** marque ce que le propriétaire a demandé ou choisi, **(E)** un choix proposé par l'équipe, à corriger s'il ne convient pas.

## Intention

Certains serveurs ne se joignent pas directement : il faut passer par un bastion SSH. Aujourd'hui, Hold se connecte toujours en direct en SFTP et ignore `ProxyJump` de `~/.ssh/config` ; ces serveurs restent « injoignables ».

La personne règle ses bastions une fois, dans une liste. Quand elle règle la connexion finale, elle choisit dans cette liste, ou y ajoute un bastion sans quitter le formulaire. **(P)**

### Buts

- Une liste de bastions, dans Paramètres › Connexions, dans une section qui se replie. **(P)**
- Un champ « Passer par » dans une connexion SFTP, avec la liste et « Ajouter un bastion… ». **(P)**
- SFTP d'abord, avec un modèle et un code prêts pour les autres types. **(P)**
- `ProxyJump` de `~/.ssh/config` suivi quand rien n'est choisi dans Hold. **(E)**, montré dans la maquette.

### Hors du lot

- FTP et S3 par un bastion : lots suivants, préparés ici (« La suite »). SMB : c'est Windows qui se connecte, à étudier à part.
- Les proxys HTTP ou SOCKS.
- Une chaîne de plusieurs bastions.
- `ProxyCommand` de `~/.ssh/config` : ignoré dans ce lot, suivi depuis ([spec](2026-12-29-hold-proxycommand-design.md)).

### Ce qui serait un échec

- Hold se connecte en direct alors qu'un bastion est choisi. Cela n'arrive jamais, même si le bastion a disparu des réglages.
- Un message qui ne dit pas lequel, du bastion ou du serveur, a refusé.
- Un bastion présenté comme un dossier à ouvrir (barre latérale, fenêtre des lecteurs).

## Approches

| Approche | Pour | Contre |
|---|---|---|
| A. Un champ libre `alice@bastion.exemple.fr` dans chaque connexion | Le plus simple | À retaper partout ; pas de clé ni de mot de passe propres au bastion |
| B. Une autre connexion SFTP sert de bastion | Rien de nouveau à enregistrer | Le bastion paraît parmi les serveurs à ouvrir, alors que beaucoup refusent le SFTP |
| C. Seulement `ProxyJump` de `~/.ssh/config` | Aucun écran | Rien ne se règle dans Hold |
| **D. Une liste de bastions à part, choisie dans la connexion** | Réglé une fois, avec sa clé ; absent de la barre latérale | Un objet de plus à enregistrer et à gérer |

**D est retenue**, sur demande du propriétaire (2026-12-29). Elle reprend `ProxyJump` de C.

## Les écrans

Les textes et les dispositions sont ceux de la maquette. Ce qui suit dit les règles.

### Le champ « Passer par »

> **2026-12-29 :** ce champ devient « Bastion », où l'on choisit un bastion ou tape une adresse pour en créer un. Ses textes et ses règles sont dans « Bastion » de la spec [Réglages et connexions](2026-12-29-hold-reglages-connexions-design.md), qui l'emporte sur ce qui suit.

- Dans le formulaire SFTP, sous l'authentification. Absent des autres types.
- Le menu : « Aucun bastion », les bastions dans leur ordre, un trait, « Ajouter un bastion… », « Gérer les bastions… ». Flèches, Entrée, Échap.
- Quand `~/.ssh/config` donne un `ProxyJump` à l'hôte, « Aucun bastion » est remplacé par « Selon ~/.ssh/config » suivi du bastion trouvé, avec la phrase de la maquette dessous. Un bastion choisi dans Hold l'emporte. **(E)**
- La liste de gauche dit « SFTP · par Bastion prod ».
- Un bastion enregistré dans la connexion mais absent de la liste s'affiche « Bastion introuvable », en refus. La connexion ne s'ouvre pas : « Le bastion de srv-interne n'existe plus : choisissez-en un autre dans la connexion. » **(E)**
- `ProxyJump` n'est pas lu sous un bloc `Match` ni dans un fichier inclus (`Include`), que Hold ne lit pas : la connexion est directe, comme avant. Un `ProxyJump` illisible est refusé : « Le ProxyJump de {connexion} dans ~/.ssh/config n'est pas lisible. »
- Changer « Passer par » compte comme changer l'hôte pour une session ouverte : elle garde ses anciens réglages jusqu'à la déconnexion, avec la phrase actuelle de « Appliquer ».
- « Dupliquer » garde le bastion.

### Ajouter un bastion

- Une fenêtre par-dessus le formulaire : Nom, Adresse (`utilisateur@hôte:port`, ou un nom de `~/.ssh/config`), Authentification (Agent SSH, Clé, Mot de passe, comme SFTP). « Tester », « Annuler », « Ajouter ».
- « Ajouter » enregistre le bastion tout de suite, puis le choisit dans le brouillon de la connexion. Le reste du brouillon ne bouge pas. Annuler ensuite la connexion ne retire pas le bastion. **(E)**
- Depuis « Ajouter… » de la section, le nouveau bastion est ouvert à droite.
- Le nom est obligatoire et unique sans tenir compte de la casse, avec les règles des noms de connexion. L'adresse est obligatoire. L'hôte et l'utilisateur refusent les caractères qu'un shell lit (espaces, guillemets, `` ` $ ; | & < > ( ) ^ % ! ``), un `-` en tête, et pour l'hôte `\ / @` ; un utilisateur garde sa barre oblique inverse (`DOMAINE\alice`). Une entrée écrite à la main qui enfreint ces règles vaut un bastion introuvable. Les refus se lisent sous les champs : « Cette adresse n'est pas valide. », « Un nom de bastion ne peut pas contenir / : @ ».

### La section « Bastions »

- Sous la liste des connexions, toujours visible quand la liste défile. Au-delà de quatre bastions, elle défile elle-même. **(E)**
- Un clic sur son titre, Entrée ou Espace, la replie ou la déplie. **(P)** Repliée, elle garde son titre, le nombre de bastions et « Ajouter… ». Le repli est retenu dans `settings.json`, comme celui des sections de la barre latérale, sans passer par « Appliquer ». Elle est dépliée au départ. **(E)**
- « Gérer les bastions… », ou l'ouverture d'un bastion, la déplie.
- Sans bastion : « Aucun bastion » en gris et « Ajouter… ».
- Un bastion choisi s'ouvre à droite : les champs de l'ajout, l'empreinte de l'hôte, « Utilisé par » avec un lien vers chaque connexion. « Tester », « Annuler », « Appliquer ». Un formulaire modifié et quitté pose la question actuelle.
- Pas de groupes, ni de rangement à la main : l'ordre est celui de l'ajout. **(E)**
- « Filtrer » ne touche pas les bastions. **(E)**
- Fenêtre étroite : sous 1040 px, le libellé passe au-dessus du réglage et la liste fait 260 px ; sous 720 px, 220 px ; les boutons passent à la ligne plutôt que de sortir. Aucune maquette ne montre cette disposition : elle est à valider. **(E)**

### Supprimer

- Utilisé par une connexion enregistrée : refusé, avec les noms des connexions (« Choisissez-lui un autre bastion, ou aucun » pour une seule, « Choisissez-leur » pour plusieurs).
- Sinon, une confirmation. Son secret retenu est effacé du Gestionnaire d'identification. Une session ouverte à travers lui continue jusqu'à la déconnexion. **(E)**

## Se connecter

1. Le bastion : nom résolu par le PC, connexion TCP, empreinte vérifiée, authentification.
2. Le bastion ouvre un canal vers le serveur (`direct-tcpip`). **Le nom du serveur est résolu par le bastion**, jamais par le PC : il n'est souvent connu que de lui.
3. Dans ce canal, la session SSH du serveur, comme aujourd'hui : empreinte, authentification, SFTP.

Règles :

- `~/.ssh/config` est lu pour le bastion comme pour un serveur (`HostName`, `Port`, `User`, `IdentityFile`).
- Chaque étape a son délai de 15 s, l'une après l'autre. **(E)**
- Chaque connexion ouvre sa propre session sur le bastion ; elles ne se partagent pas. **(E)** Plus simple, au prix d'une authentification de plus par connexion.
- Un bastion, ou un serveur, qui ne propose ni clé ni mot de passe (code à usage unique…) est refusé : « il demande une authentification que Hold ne connaît pas. » Un serveur qui veut une clé puis un mot de passe n'est pas pris non plus, avec ou sans bastion (limite plus ancienne).
- Une connexion annulée, ou remplacée par une autre, ne revient jamais : si elle aboutit trop tard, sa session est fermée aussitôt.
- La session du bastion vit et se ferme avec celle du serveur. Si elle se perd, c'est la connexion qui est perdue : reprise actuelle (2, 5, 15 s), à travers le bastion, avec les secrets déjà en mémoire. Rien n'est redemandé.
- Les étapes affichées nomment le bastion : « Connexion au bastion Bastion prod », puis « Connexion à srv-interne par Bastion prod ».

### Empreintes et secrets

- L'empreinte du bastion et celle du serveur se vérifient dans `~/.ssh/known_hosts`, chacune sous son propre hôte et port. Une empreinte inconnue ou changée pose la question actuelle, le bastion nommé : « Première connexion au bastion Bastion prod ». Une confiance donnée vaut pour la seule clé montrée.
- Un secret demandé dit pour qui : « Se connecter au bastion Bastion prod ». Les deux peuvent être demandés à la suite, le bastion d'abord ; une réponse déjà donnée n'est pas redemandée.
- Le secret du bastion est retenu comme les autres (`Hold/b1/password`, `Hold/b1/passphrase`), lié à l'adresse du bastion : lu pour une autre adresse, il est absent. Il n'est jamais écrit dans `settings.json`, ni envoyé au serveur final, et réciproquement. Un secret demandé n'est retenu qu'une fois que le bastion a laissé entrer Hold ; un mot de passe saisi dans le formulaire du bastion l'est avec « Ajouter » ou « Appliquer ». En « Agent SSH », un mot de passe demandé par le test ne sert qu'au test. « Clé » sans chemin vaut « Agent SSH » : aucune phrase de passe n'est demandée ni retenue.
- **Le secret retenu du serveur final est lié aussi à l'adresse de son bastion**, choisi ou venu de `ProxyJump` : une même adresse interne derrière deux bastions peut être deux machines (décision 159). Changer de bastion fait donc redemander le mot de passe une fois ; le formulaire le montre aussitôt, champ vide et « Retenir » décoché, comme pour une autre adresse. Sans bastion, rien ne change : les mots de passe déjà retenus restent valables. **(E)**
- Pour un `ProxyJump`, le secret du bastion reste en mémoire pour la session, sans « Retenir » : aucun bastion enregistré ne peut le porter. **(E)**

### Les refus

| Cas | Texte |
|---|---|
| Le bastion ne répond pas | « Le bastion Bastion prod (bastion.exemple.fr:22) ne répond pas. Le serveur srv-interne n'a pas été essayé. » |
| Nom du bastion introuvable | « Nom d'hôte du bastion introuvable : bastion.exemple.fr. » |
| Le bastion refuse la connexion | « Le bastion Bastion prod a refusé la connexion : … » |
| Le bastion interdit le passage | « Le bastion Bastion prod n'autorise pas le passage vers srv-interne.exemple.lan:22. » |
| Le bastion ne joint pas le serveur | « Le bastion Bastion prod n'arrive pas à joindre srv-interne.exemple.lan:22. » |
| `ProxyJump` illisible | « Le ProxyJump de srv-interne dans ~/.ssh/config n'est pas lisible. » |
| Clé du bastion absente | « Clé du bastion Bastion prod introuvable : C:\Users\Alice\.ssh\id_bastion » |
| `ProxyJump` à plusieurs bastions | « ~/.ssh/config fait passer srv-interne par plusieurs bastions : Hold n'en suit qu'un. » |

Les refus du serveur final gardent leurs textes actuels.

### Tester

- Une connexion : tout le chemin, à travers le bastion. « Connexion réussie par Bastion prod, en 0,2 s. »
- Le test d'une connexion ne demande rien, comme aujourd'hui (décision 167) : devant une empreinte inconnue, celle du bastion ou du serveur, il renvoie à l'ouverture dans le volet.
- Un bastion : jusqu'à l'authentification comprise. « Bastion joint, connexion acceptée. » Ce test, lui, montre l'empreinte à vérifier et demande la phrase de passe de la clé ou le mot de passe manquant **(P)**, dans une fenêtre par-dessus Paramètres. C'est une exception à la décision 167 : un bastion ne s'ouvre jamais dans un volet, donc sans elle, tester un bastion neuf échouerait presque toujours. Une empreinte changée reste un refus, sans remplacement depuis le test. Un secret saisi là sert au test ; il n'est retenu qu'avec « Ajouter » ou « Appliquer ».
- Le test ne prouve pas que le bastion laisse passer vers un serveur donné.

### `ProxyJump`

- Formes lues : `hôte`, `utilisateur@hôte:port`, `ssh://…`, ou un nom défini dans le même fichier. `none` : connexion directe. La première valeur trouvée l'emporte, comme `ssh`.
- Plusieurs bastions séparés par des virgules, ou un bastion qui a lui-même un `ProxyJump` : refus du tableau, plutôt qu'une tentative directe. La même règle vaut pour un bastion de la liste dont l'adresse est un nom de `~/.ssh/config` avec un `ProxyJump`.
- Vaut aussi pour une adresse `sftp://` tapée sans connexion enregistrée.

### Le terminal (Ctrl Alt T)

`ssh.exe` passe par le même bastion. `-J` suffit avec l'agent ou un mot de passe. `-J` ne sait pas recevoir de clé : avec « Clé », Hold utilise `ProxyCommand` et `ssh -W`. Le port n'est écrit que s'il n'est pas 22, dans les deux cas : `~/.ssh/config` peut en donner un autre à un bastion désigné par son nom. Sans bastion choisi, rien ne change : `ssh.exe` suit déjà `~/.ssh/config`. Les valeurs sont protégées contre l'interprétation par `ssh`, le shell et Windows Terminal ; un hôte ou un utilisateur qui commence par `-` est refusé dès le formulaire. Un chemin de clé du bastion qui contient `%`, `${`, un guillemet ou un caractère de contrôle, ou qui finit par `\`, ne peut pas être donné à `ssh` : le terminal ne s'ouvre pas et le dit (« Le terminal ne peut pas utiliser la clé du bastion Bastion prod : son chemin contient un caractère que ssh ne lit pas. ») ; les volets, eux, marchent. Un bastion disparu, ou lui-même derrière un `ProxyJump`, n'ouvre pas de terminal non plus.

## Données

Dans `settings.json` :

```json
"bastions": [
  { "id": "b1", "name": "Bastion prod", "host": "bastion.exemple.fr", "port": 22,
    "user": "alice", "auth": "key", "key": "~/.ssh/id_bastion", "remember": true }
],
"nextBastionId": 2,
"bastionsFolded": false,
"connections": [ { "id": "c2", "…": "…", "bastion": "b1" } ]
```

- `bastion` est un champ de la connexion, **commun à tous les types**, et non un champ de SFTP. Absent : aucun bastion choisi. Seul SFTP le montre et s'en sert dans ce lot ; les autres types (FTP, S3, SMB) le gardent tel quel et se connectent sans lui.
- Mêmes règles que les connexions : identifiant jamais réutilisé, champs et entrées inconnus gardés tels quels, aucun secret.
- Un Hold plus ancien garde `bastion` sans le comprendre et tente une connexion directe. C'est accepté : elle échoue si le serveur n'est pas joignable en direct.

## Dans le code

- `hold-core` : le bastion, sa liste et ses règles, à côté de `remote/book.rs` ; les textes et les questions, qui disent si elles visent le bastion ou le serveur.
- `hold-remote` : un module du bastion qui ouvre la session et rend **un flux vers `hôte:port`**, sans rien savoir de SFTP. `sftp.rs` prend ce flux ou la connexion TCP directe. La vérification d'empreinte et l'authentification de `sftp.rs` servent aux deux.
- Aucune dépendance nouvelle : `russh` ouvre déjà ce canal.
- L'ADR 0008 reçoit la décision. `docs/features.md` et `CHANGELOG.md` suivent.

### La suite : FTP et S3

- **FTP** : le flux sert à la connexion de contrôle, et un canal de plus à chaque transfert, en mode passif seulement. Le flux que rend aujourd'hui le bastion se ferme dans les deux sens dès qu'un côté finit : à revoir, FTP disant qu'un fichier est entier par la fin d'un seul sens.
- **S3** : `hold-s3.exe` est un programme à part ; Hold garde la session du bastion et lui passe le flux.
- Le champ « Passer par », la liste et le champ `bastion` ne changent pas.

## Vérifier

- Sur Linux, avec de faux serveurs SSH dans les tests : le chemin complet ; aucune connexion directe tentée quand un bastion est choisi, disparu ou en échec ; un nom connu du seul bastion ; chaque ligne du tableau des refus ; empreinte inconnue puis changée, pour chacun des deux ; secrets demandés à la suite, une fois chacun, et jamais envoyés à l'autre ; mot de passe retenu non réutilisé derrière un autre bastion, et toujours valable sans bastion ; reprise après une perte.
- Lecture et écriture des réglages, `ProxyJump` sous toutes ses formes, commandes du terminal.
- Les vues : ajout depuis le formulaire sans perdre le brouillon, repli retenu, suppression refusée, clavier, fenêtre étroite, sombre et clair, comparées à la maquette.
- Par le propriétaire : un serveur derrière un vrai bastion, puis Ctrl Alt T.

## Laissé à l'équipe

Le découpage en PR, les noms des types, la forme exacte des questions entre le moteur et l'état, et la disposition étroite de la section, dans les règles de la version 0.8.1.
