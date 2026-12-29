# S3 et FTP à travers un bastion

Date : 2026-12-29 · État : validée par le propriétaire le 2026-12-29 ; S3 et FTP construits, à essayer sous Windows. Complète la spec des [bastions](2026-12-29-hold-bastions-design.md) (« La suite »), dont toutes les règles valent ici sauf mention contraire, et l'[ADR 0008](../adr/0008-remote-sources.md).

**(P)** marque ce que le propriétaire a demandé ou choisi, **(E)** un choix proposé par l'équipe, à corriger s'il ne convient pas.

## Intention

Un bucket ou un serveur FTP peut n'être joignable que depuis un réseau privé : un service S3 interne (MinIO), un bucket Amazon dont la règle n'accepte que son VPC, un FTP d'entreprise. Aujourd'hui, seul SFTP passe par un bastion. S3 et FTP doivent pouvoir le faire aussi, avec la même liste de bastions. **(P)**

### Buts

- « Passer par » dans les connexions S3 et FTP. **(P)**
- S3 d'abord, puis FTP, une PR chacun.

### Hors du lot

- SMB : c'est Windows qui se connecte. **(P)**
- `ProxyJump` et `ProxyCommand` appliqués au serveur S3 ou FTP lui-même : `~/.ssh/config` décrit des connexions SSH. Ils restent suivis pour joindre le bastion : `ProxyCommand` l'est, un bastion lui-même derrière un `ProxyJump` est refusé, comme en SFTP. **(E)**
- Une adresse `ftp://` ou `s3://` tapée sans connexion enregistrée : directe, comme aujourd'hui.
- Une chaîne de bastions.

### Ce qui serait un échec

- Une connexion directe alors qu'un bastion est choisi, même pour un seul fichier ou une seule requête au serveur.
- Un fichier coupé en route et présenté comme entier.
- Le secret du bastion donné au serveur, ou l'inverse.

## Approches

Pour S3, porté par `hold-s3.exe`, un programme à part :

| Approche | Pour | Contre |
|---|---|---|
| A. `hold.exe` garde le bastion et relaie les octets par le canal des deux programmes | SSH reste dans `hold.exe` | Chaque octet fait un aller-retour de plus ; plusieurs flux dans un seul canal, avec un risque de blocage |
| B. `hold.exe` ouvre un port sur le PC | Simple, rapide | Un port que tout programme du PC peut essayer |
| **C. `hold-s3.exe` ouvre lui-même le bastion, avec le code de SFTP** | Empreintes, refus et `ProxyCommand` déjà écrits | Un programme plus gros, qui reçoit aussi le secret du bastion |

**C est retenue** par le propriétaire (2026-12-29). Elle remplace l'esquisse de la spec des bastions, qui suivait A.

Pour FTP, la bibliothèque (`suppaftp`) laisse Hold ouvrir lui-même la connexion de chaque transfert : il l'ouvre par le bastion. L'autre voie, modifier la bibliothèque et la maintenir, est écartée.

## Les écrans

- « Passer par » se place sous l'authentification, comme en SFTP, avec le même menu : « Aucun bastion », les bastions, « Ajouter un bastion… », « Gérer les bastions… ». « Selon ~/.ssh/config » n'y paraît jamais.
- La liste dit « S3 · par Bastion prod », « FTP · par Bastion prod ». « Utilisé par » et le refus de supprimer un bastion comptent ces connexions.
- Les étapes, les questions et les refus du bastion sont ceux de SFTP. « Tester » fait tout le chemin et ne demande rien.
- **FTP, mode actif :** impossible derrière un bastion, car le serveur devrait joindre le PC. Avec un bastion choisi, « Actif » est grisé, avec dessous : « Avec un bastion ou un proxy, seul le mode passif est possible. » Choisir un bastion alors que « Actif » est coché passe à « Passif ». Une connexion écrite à la main avec les deux est refusée, sans rien tenter, avec la même phrase. **(E)**

### Le proxy du PC (FTP)

Demandé par le propriétaire le 2026-12-29 : sans bastion, FTP doit pouvoir passer par le proxy HTTP du PC. **(P)**

- Un champ « Proxy » dans la connexion FTP : « Aucun » (par défaut) ou « Celui du PC » (`HTTPS_PROXY`, sinon `ALL_PROXY`). Choisi plutôt qu'automatique : un serveur interne joint en direct et absent de `NO_PROXY` serait sinon coupé. **(P)**
- Un hôte de `NO_PROXY`, ou le PC lui-même, est joint en direct : c'est ce que disent les réglages du PC. Sans proxy HTTP réglé, la connexion est refusée.
- Commandes et transferts passent par lui (`CONNECT`), en passif seulement, comme par un bastion. Un bastion choisi l'emporte, et le champ disparaît.
- Beaucoup de proxys laissent passer le port 21 et pas ceux des transferts : Hold essaie un port de transfert à l'ouverture, et le refus se lit alors, pas au premier dossier : « Le proxy proxy.exemple.lan:3128 n'arrive pas à joindre ftp.exemple.fr:50012. » Il en va de même d'un bastion.

## Les secrets

- **FTP :** le mot de passe est envoyé au serveur. Il est donc lié aussi à son bastion, comme en SFTP : changer de bastion le fait redemander une fois.
- **S3 :** la clé secrète signe les requêtes et n'est jamais envoyée. Elle reste retenue quand le bastion change. **(E)**
- Le secret du bastion va à `hold-s3.exe` par le canal qui porte déjà la clé S3 : jamais dans une ligne de commande, un fichier ou une trace.

## S3

- **Tout ce qui va au serveur S3 passe par le bastion**, sur les noms que le SDK appelle (`bucket.s3.eu-west-1.amazonaws.com` compris). Le bastion résout ces noms. Le certificat vérifié reste celui du serveur, sous son nom.
- **Le compte n'y passe pas** : SSO, STS et `credential_process` se joignent comme aujourd'hui, proxy de l'environnement compris. **(E)**
- `HTTPS_PROXY` n'est pas utilisé pour le serveur S3 quand un bastion est choisi.
- L'aide du formulaire qui trouve la région d'un bucket Amazon (une requête sans compte) reste directe.
- Une session de bastion par session S3, et un canal par connexion HTTP. Le bastion se connecte en 15 s au plus, puis le serveur en 15 s ; `hold.exe` attend la somme des deux.
- **Bastion perdu :** la requête en cours échoue comme une coupure réseau aujourd'hui. La suivante rouvre le bastion avec les secrets en mémoire, une seule tentative à la fois. Si le bastion refuse alors (mot de passe changé, par exemple), il n'est pas réessayé : la connexion est dite perdue, et « Reconnecter » repose la question. Rien ne passe en direct.
- Le canal entre `hold.exe` et `hold-s3.exe` change de version (4 → 5).

## FTP

- Une session de bastion pour toute la session FTP : les deux connexions de contrôle et un canal par transfert ou listage.
- **Les données vont à l'hôte de la connexion**, au port que le serveur annonce, jamais à l'adresse qu'il annonce : la règle actuelle. `EPSV` d'abord, `PASV` si le serveur le refuse : Hold ne sait pas si le bastion joint le serveur en IPv4 ou en IPv6.
- FTPS explicite et implicite : le chiffrement et le certificat sont ceux du serveur, de bout en bout.
- **Un fichier entier :** la fin d'un sens est transmise sans couper l'autre, tous les octets déjà reçus sont livrés avant, et un transfert n'est réussi qu'après la réponse finale du serveur, comme aujourd'hui. Un canal coupé n'est jamais transmis comme une fin normale.
- Une session inutilisée se ferme avec son bastion et se rouvre à la demande. Une session perdue suit la reprise actuelle (2, 5, 15 s), à travers le bastion.
- Le bastion refuse un port de transfert (`PermitOpen`) : « Le bastion Bastion prod n'autorise pas le passage vers srv-interne.exemple.lan:50012. »

## Dans le code

- `hold-core` : `route` prend le bastion choisi pour S3 et FTP ; `ProxyJump` reste lu pour SFTP seul. SMB garde le champ `bastion` sans s'en servir.
- `hold-remote` : `ssh`, `bastion` et `program` passent sous une fonctionnalité `ssh`, que `sftp` inclut ; `hold-s3` prend `ssh` sans SFTP ni FTP. `Gate` rend un flux dont chaque sens finit séparément.
- FTP : `suppaftp` veut une vraie connexion TCP. Hold en relie une à lui-même, sur `127.0.0.1` : le port n'est ouvert que le temps d'un raccord, et une connexion qui n'est pas la sienne est refusée.
- `hold-s3` : `https.rs` ouvre ses connexions par le bastion pour le serveur S3 ; un second client HTTP, celui d'aujourd'hui, sert au compte.
- Aucune dépendance nouvelle pour Hold. La taille de `hold-s3.exe` avant et après est écrite dans la PR.
- Avec chaque PR : ADR 0008, `docs/features.md`, `CHANGELOG.md`, la recette des bastions.

## Limites acceptées

- FTP derrière un nom qui désigne plusieurs machines : le bastion peut joindre une autre machine pour les données. Le transfert échoue alors ; il ne donne pas un mauvais fichier.
- Un bastion qui n'autorise que certains ports peut accepter la connexion FTP et refuser les listages.

## Vérifier

- **Aucune connexion directe**, pour chaque type : bastion choisi, disparu, refusé, perdu en cours de route. Le serveur d'essai n'est joignable que par le bastion, sous un nom que le PC ne connaît pas.
- **S3** contre MinIO derrière un vrai OpenSSH, en conteneur : lister, lire, écrire, gros envoi en parties, plusieurs requêtes à la fois, bastion coupé puis revenu. Le compte ne passe pas par le bastion ; `HTTPS_PROXY` n'est pas utilisé vers le serveur.
- **FTP** contre de vrais serveurs derrière ce bastion, en clair, explicite et implicite : listages, copies dans les deux sens comparées par empreinte, fichier vide, annulation, coupure pendant une copie, port refusé.
- Chaque secret ne va qu'à son destinataire, et n'est dans aucune trace ; celui de S3 est gardé quand le bastion change, celui de FTP redemandé.
- Les formulaires : « Passer par », « Actif » grisé, brouillon gardé en ajoutant un bastion.
- SFTP : tous ses tests, inchangés.
- Par le propriétaire, sous Windows : un vrai bucket et un vrai FTP derrière un vrai bastion.

## Découpage

1. **PR 1, S3 :** la fonctionnalité `ssh`, la route, le canal des deux programmes, le formulaire S3.
2. **PR 2, FTP :** le flux aux deux fins séparées, la session FTP, le formulaire FTP.
