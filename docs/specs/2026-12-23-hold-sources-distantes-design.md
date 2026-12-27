# Hold : les sources distantes (SMB, S3, SFTP, FTP)

> **2026-12-25 : l'import des connexions FTP de Total Commander (`wcx_ftp.ini`) est retiré le 2026-12-25 à la demande du propriétaire (décision de coord sur recommandation).** Le propriétaire a demandé de supprimer l'import de Total Commander ; la même raison vaut ici. C'est un retrait, pas un report. Le bouton « Importer depuis Total Commander » de Paramètres › Connexions et la décision 9 restent écrits pour mémoire et ne se construisent pas.

Date : 2026-12-23, tours 2 et 3 le même jour · État : **validée par le propriétaire le 2026-12-23** (décisions 1 à 18, écrans du type d'abord) ; plus de question ouverte.

## Intention

Le propriétaire a demandé le 2026-12-23 de « créer les maquettes et les specs pour une intégration samba, S3, sFTP, ftp, SSH ». Il veut parcourir un partage SMB, un bucket S3, un serveur SFTP ou FTP comme un dossier, dans un volet de Hold, avec les touches de Total Commander, et copier entre ces sources et ses disques par la file des copies du lot 3.

Décidé avec lui : quatre types de source, **SMB, S3, SFTP et FTP**. **SSH n'est que le transport de SFTP**, pas un type de connexion à part. Aucun code dans ce travail.

## État de départ

- Le lot 1 sait déjà lister un chemin UNC (`\\nas\partage`), avec une sonde de 2 s, et montrer les lecteurs réseau dans la fenêtre des lecteurs. Il ne sait pas s'y connecter avec un autre compte.
- Le lot 3 met les copies réseau sur une seule voie (« réseau, une copie à la fois ») et passe en « Supprimer définitivement » là où la corbeille ne prend pas.
- rustyfiles (`vendor/rustyfiles`, commit `00303a5`) a déjà, dans `rf-win` :
  - `sftp.rs` : SFTP en Rust pur (`russh` 0.66 et `russh-sftp` 4, sur `ring`) ; signature par l'agent OpenSSH, puis les clés de `~/.ssh` sans phrase de passe, puis un mot de passe tapé pour la connexion ; clé de l'hôte vérifiée dans `~/.ssh/known_hosts`, inconnue → question, changée → refus ; connexion gardée ouverte ; 15 s pour se connecter, 20 s par requête ;
  - `ftp.rs` : FTP par WinINet (dans Windows, proxy du système). WinINet ne fait pas FTPS : à vérifier dans l'ADR, et à remplacer pour FTPS ;
  - `network.rs` : les partages d'un serveur (`\\nas` seul) par `NetShareEnum` ;
  - `remote.rs` : lister, renommer, supprimer, créer, envoyer et recevoir, pour FTP et SFTP.
  - Rien pour S3.
- La feuille de route mettait « Partages réseau, FTP et SFTP comme des dossiers » au lot 8.

## Objectifs

- Ajouter, retrouver et ouvrir une connexion sans barre latérale, depuis la fenêtre des lecteurs.
- Un volet sur une source distante se parcourt, se trie, se marque et se copie comme un dossier local.
- Copier dans les deux sens par la fenêtre des copies et l'indicateur existants.
- Dire ce qui ne marche pas sur chaque type, à l'endroit où on le tente.
- Aucun secret dans `settings.json`, le journal ou l'instantané.

## Non-objectifs

- WebDAV, Google Drive, OneDrive par leur API, Azure Blob : plus tard.
- Changer les droits (`chmod`), le propriétaire, la classe de stockage S3 ; les versions d'un objet S3.
- Synchroniser deux dossiers (lot 8, comparer et synchroniser).
- Un terminal SSH dans Hold : `Ctrl Alt T` ouvre le terminal de Windows (voir « Le volet »).
- Les extensions WFX de Total Commander (non-objectif de la spec générale).

## Anti-objectifs

- Une fenêtre qui attend un serveur : rien de réseau sur le fil de la fenêtre, un serveur muet ne bloque que son onglet.
- Un mot de passe, une clé secrète ou une phrase de passe écrits en clair, ailleurs que dans le Gestionnaire d'identification de Windows.
- Une connexion acceptée sans le dire quand l'empreinte d'un hôte SFTP a changé.
- Un fichier distant écrasé sans l'avoir demandé, ou effacé en laissant croire qu'il est à la corbeille.

## Approches

**Où vivent les connexions.** Tour 2, à la demande du propriétaire : on les **gère** dans Paramètres › Connexions, on les **ouvre** sous la puce du lecteur (Alt F1, Alt F2), et une adresse tapée s'ouvre sans connexion **(R)**. Au tour 1 étaient pesés : la fenêtre des lecteurs seule, un bouton « Réseau » de la ligne du chemin, une fenêtre de gestion à part comme celle de Total Commander (Ctrl F). Paramètres réunit le rangement (groupes, ordre) sans ajouter de fenêtre ; la fenêtre des lecteurs garde le geste rapide.

**Comment s'écrit un chemin distant.** A **(R)** : une adresse `type://connexion/chemin` (`sftp://vps-prod/var/www/site`, `s3://aws-perso/photos-famille/2026`, `ftp://ovh-perso/www`), où `connexion` est le nom donné ; une connexion d'un jour s'écrit avec l'hôte (`sftp://deploy@203.0.113.10/var`). SMB reste un chemin UNC (`\\nas\photos`). B : l'hôte toujours, sans nom. A donne des chemins courts et stables (historique, favoris, session) même quand l'hôte change ; c'est la forme de rustyfiles et de Total Commander, avec un nom au lieu de l'hôte.

**Où vivent les secrets.** A **(R)** : le Gestionnaire d'identification de Windows (`CredWriteW`, une cible par connexion et par secret : voir « Garanties et cas limites »). B : un fichier chiffré de Hold (DPAPI). C : jamais retenus. A est ce que Windows fait pour ses propres partages ; l'utilisateur les voit et les efface dans le Panneau de configuration.

## Design

### Écrans

| Écran | Fichier |
|---|---|
| Lecteurs et connexions (sombre, clair) | `Connexions.dc.html`, `ConnexionsClair.dc.html` |
| Paramètres › Connexions : liste par groupes et formulaire (sombre, clair), nouvelle connexion par le type d’abord, SMB, FTPS (tours 2 et 3) | `ReglagesSftp`, `ReglagesClair`, `ReglagesType` (choix du type), `ReglagesNouvelle` (formulaire S3), `ReglagesSmb`, `ReglagesFtp` |
| `\\serveur` tapé sans connexion : ses partages ; identifiants demandés (tour 2) | `SmbPartages`, `SmbIdentifiants` |
| Alternative non retenue au tour 2 : fenêtre « Nouvelle connexion » à sélecteur de type (SMB, S3, S3 compatible, SFTP sombre et clair, FTP) | `NouvelleSmb`, `NouvelleS3`, `NouvelleS3Compatible`, `NouvelleSftp`, `NouvelleSftpClair`, `NouvelleFtp` |
| Volet SFTP (sombre, clair), S3, FTPS | `Sftp`, `SftpClair`, `S3`, `Ftp` |
| Connexion en cours, mot de passe refusé, première connexion, empreinte changée (sombre, clair) | `Connexion`, `MotDePasse`, `HoteInconnu`, `Empreinte`, `EmpreinteClair` |
| Connexion perdue, serveur lent, hôte injoignable, accès refusé, dossier vide, 41 000 objets | `Perdue`, `Lent`, `Injoignable`, `Refus`, `Vide`, `Beaucoup` |
| F5 vers SFTP, fenêtre des copies (sombre, clair) | `Copier`, `Copies`, `CopiesClair` |
| Certificat FTPS invalide (refus par défaut), modifications F4 non renvoyées après un plantage | `Certificat`, `NonRenvoyes` |

Tous les écrans sont des états d'un même composant, `Distant.dc.html` (réglages `theme` et `scene`), qui reprend la fenêtre réelle des lots 1 à 3 : barre de titre, volets, ligne de commande, barre des touches.

### Lecteurs et connexions

- La fenêtre des lecteurs du lot 1 (sous la puce du lecteur, Alt F1, Alt F2) passe de 320 à 340 px et reçoit, après un trait, la rubrique **CONNEXIONS** : une ligne de 44 px par connexion enregistrée, dans l'ordre où elles ont été créées **(R)**.
- Une ligne : le chiffre qui la choisit (1 à 9, comme la lettre d'un lecteur), l'icône du type, le nom, le type en encre secondaire (« SFTP »), « connectée » à droite si une session est ouverte, la coche si c'est la connexion du volet ; en dessous, en Geist Mono 11 px, l'adresse (`deploy@vps-prod.exemple.fr`, `photos-famille · eu-west-3`, `\\nas\photos · NAS\jdupont`), coupée par « … ».
- Icônes de 16 px, au trait de la maquette : SMB celle du lecteur réseau, SFTP une invite de terminal, FTP un globe, S3 un seau.
- Les deux dernières lignes, **« Nouvelle connexion… »** (N) et **« Gérer les connexions… »** (G), ouvrent Paramètres › Connexions (tour 2).
- Clavier dans la fenêtre : une lettre choisit un lecteur, un chiffre une connexion, ↑ ↓ et Entrée aussi ; **F4** ouvre la connexion sous le curseur dans Paramètres, **Suppr** la retire (« Retirer la connexion vps-prod ? Son mot de passe retenu est effacé aussi. », boutons « Annuler » et « Retirer ») ; Échap ferme. Ce sont des touches de contexte (règle de `docs/shortcuts.md`).
- Choisir une connexion l'ouvre dans ce volet, à son dossier de départ (dans un nouvel onglet si l'onglet est verrouillé).
- Un partage SMB **avec une lettre** reste un lecteur réseau de LECTEURS (lot 1) ; sans lettre, il est dans CONNEXIONS.
- Les connexions sont aussi des favoris possibles : « Ajouter le dossier courant » marche sur un volet distant et garde l'adresse (`sftp://vps-prod/var/www`).
- **Ctrl L**, `cd` et la destination de F5 acceptent les adresses. Une adresse qui ne correspond à aucune connexion **s'ouvre directement**, sans en créer (voir « Créer une connexion : le type d'abord »).

### Paramètres › Connexions (tour 2)

Demandé le 2026-12-23 par le propriétaire : « avoir [les connexions] dans les réglages afin de facilement pouvoir les gérer/modifier/organiser ». Écrans `ReglagesSftp`, `ReglagesNouvelle`, `ReglagesSmb`, `ReglagesFtp`, `ReglagesClair` (composant `Reglages.dc.html`, la fenêtre Paramètres de `canvas/Raccourcis.dc.html`).

- **Une rubrique « Connexions »** dans Paramètres (Ctrl ,), après « Volets et onglets ». C'est là qu'on **gère** : créer, modifier, dupliquer, supprimer, ranger, tester. La fenêtre des lecteurs sous la puce reste l'endroit où l'on **ouvre** (geste fréquent, au clavier, sans quitter le volet).
- **À gauche, la liste** (340 px) : « Nouvelle connexion » (corail), un champ « Filtrer » (nom, adresse, type), puis les connexions par **groupes** repliables (TRAVAIL, PERSO…) ; une ligne de 48 px : poignée, icône du type, nom, type, adresse en Geist Mono 11 px. **Ranger** : glisser une ligne (dans un groupe, ou vers un autre), ou Alt ↑ / Alt ↓ au clavier. L'ordre et les groupes sont ceux de la fenêtre des lecteurs. Un groupe se crée, se renomme et se supprime par son menu (clic droit) ; supprimer un groupe garde ses connexions, sans groupe.
- **À droite, le formulaire** de la connexion choisie : le nom (16 px, en tête), « Dupliquer », « Supprimer… » (voir « Changements non appliqués, sessions ouvertes »), puis **l'adresse** et les seuls champs de son type, et « Groupe ». En bas : « Tester » et son résultat sur la même ligne, « Ouvrir dans le volet », « Annuler », « Appliquer » (« Créer » pour une nouvelle). Les champs de chaque type sont ceux du tableau de « Nouvelle connexion » ci-dessous, moins ceux que l'adresse porte.
- **Une connexion neuve** (ligne en italique) n'a ni « Dupliquer » ni « Supprimer… » ; « Créer » l'enregistre. La quitter sans créer (autre ligne, fermeture de Paramètres) la retire, en demandant si un champ a été rempli (« Abandonner la nouvelle connexion ? »). Échap : voir « Créer une connexion : le type d'abord ».

#### Changements non appliqués, sessions ouvertes

- **Formulaire modifié et non appliqué** : choisir une autre ligne, « Nouvelle connexion », « Ouvrir dans le volet », Échap ou la croix de Paramètres demande : « Les changements de vps-prod ne sont pas appliqués. » ; « Appliquer », « Abandonner », « Rester » (par défaut). « Ouvrir dans le volet » ouvre toujours avec les réglages appliqués.
- **Appliquer sur une connexion ouverte** : le nom et le groupe changent tout de suite partout. Un changement qui touche la session (type, hôte, port, utilisateur, authentification, clé, compte, bucket, région) **ne touche pas la session ouverte** : ses onglets et ses copies en cours continuent avec les anciens réglages jusqu'à la déconnexion (`Ctrl Maj F`) ou la fin des copies ; ce qui s'ouvre ensuite prend les nouveaux. La ligne de résultat le dit : « Appliqué. La session ouverte garde les anciens réglages jusqu'à la déconnexion · 1 copie en cours continue. » ; la fenêtre des lecteurs montre « connectée · anciens réglages ».
- **Supprimer** (Paramètres ou Suppr dans la fenêtre des lecteurs) : la confirmation dit tout ce que touche la suppression : « Supprimer vps-prod ? 2 onglets y sont ouverts, 1 copie est en cours. Son mot de passe retenu est effacé. » ; « Supprimer » ferme la session après les copies en cours (elles finissent) ; les onglets reviennent au dernier dossier local de leur historique (comme `Ctrl Maj F`) ; les favoris qui la visaient restent, grisés. « Annuler » par défaut.
- ~~**« Importer depuis Total Commander »** en tête de rubrique : les connexions FTP de `wcx_ftp.ini`, sans mot de passe (Question 9).~~ *(retiré le 2026-12-25 à la demande du propriétaire (décision de coord sur recommandation))*
- **Depuis la fenêtre des lecteurs** : sous CONNEXIONS, « Nouvelle connexion… » (N) et « Gérer les connexions… » (G) ouvrent Paramètres › Connexions, sur une connexion neuve ou sur la liste ; F4 sur une connexion l'ouvre dans Paramètres ; Suppr la supprime après confirmation, sans quitter la fenêtre.
- Groupes dans la fenêtre des lecteurs : un titre gris de 11 px par groupe, sous CONNEXIONS ; les chiffres 1 à 9 suivent l'ordre affiché.

### Créer une connexion : le type d'abord (tours 2 et 3)

Le propriétaire a demandé de remettre en cause la fenêtre unique avec un sélecteur de type. Quatre façons ont été pesées :

| | Comment | Pour | Contre |
|---|---|---|---|
| A. Fenêtre unique, sélecteur de type (tour 1, `Nouvelle*.dc.html`) | Quatre boutons SMB / S3 / SFTP / FTP, puis les champs du type | Tout est visible | Il faut savoir le type avant de commencer ; on retape en champs séparés une adresse qu'on a souvent déjà (courriel d'un hébergeur, `ssh deploy@…`) ; une fenêtre modale ne sert pas à ranger |
| B. L'adresse d'abord (recommandée au tour 2, non retenue) | Un champ « Adresse » en tête ; le type se **déduit** (`sftp://`, `ftp://`, `ftps://`, `s3://`, `https://…` d'un service S3, `\\serveur`) ; ne restent que les champs que l'adresse ne dit pas | On colle ce qu'on a ; une seule grammaire, celle de la ligne du chemin et de Ctrl L ; moins de champs ; le type se change si la déduction se trompe | Un utilisateur sans adresse doit choisir le type dans la liste à droite du champ |
| **C. Le type d'abord, puis un formulaire propre — retenu par le propriétaire le 2026-12-23** | Une première étape « Quel serveur ? », puis le formulaire | Formulaires très clairs | Une étape de plus à chaque création, rien de gagné à la modification |
| D. Formulaire seul dans Paramètres, sans raccourci | Pas de création depuis le volet | Un seul endroit | Rompt le geste « je tape une adresse et j'y vais » |

**Retenu : C, le type d'abord, dans Paramètres › Connexions, plus l'adresse tapée dans le volet** (décision du propriétaire, 2026-12-23). Deux chemins :
- **Dans le volet** : taper une adresse dans Ctrl L, la ligne du chemin ou `cd` (`sftp://deploy@vps-prod.exemple.fr/var/www`, `ftps://…`, `s3://photos-famille`, `\\serveur\partage`) **ouvre directement**, sans créer de connexion : Hold demande ce qui manque (mot de passe, empreinte, profil AWS) dans les fenêtres d'état existantes. Après une ouverture réussie d'une adresse SFTP, FTP ou S3, la ligne d'alerte propose une fois « Garder vps-prod.exemple.fr comme connexion » (bouton), qui ouvre Paramètres › Connexions pré-rempli **(R, Question 16)**.
- **Dans Paramètres** (`ReglagesType`, puis `ReglagesNouvelle`) : « Nouvelle connexion » ajoute une ligne « Nouvelle connexion » en italique (« type à choisir ») et montre d'abord **le choix du type** : quatre cartes, « Partage SMB » (Windows, NAS, Samba), « S3 » (Amazon S3 ou service compatible), « SFTP » (fichiers par SSH), « FTP » (FTP ou FTPS), chacune avec un exemple d'adresse ; touches 1 à 4 ou ← → ↑ ↓ puis Entrée, ou un clic ; « Continuer » et « Annuler » en bas, sans « Tester » ni « Ouvrir dans le volet ». Sous les cartes : « Pour ouvrir un serveur une seule fois, tapez son adresse dans la ligne du chemin du volet : rien n'est enregistré. » Ensuite vient **le formulaire du type**, celui d'une connexion existante : le type ne se change plus (il faut une nouvelle connexion) ; rien ne s'affiche à droite de l'adresse (décision du propriétaire, tour 4) : pour S3, Amazon ou un service compatible se choisit dans le champ « Service » du formulaire ; une adresse collée dans « Adresse » remplit les champs qu'elle porte (hôte, utilisateur, port, bucket) ; « Nom » est proposé d'après l'hôte ou le bucket. À l'ouverture de l'étape, le focus est sur les cartes (sur S3, la dernière carte choisie) : 1 à 4 choisissent une carte, ils ne vont pas dans « Filtrer ». **Échap** au choix du type retire la ligne neuve, sans demande ; Échap au formulaire revient au choix du type, en demandant « Abandonner les champs remplis ? » (« Abandonner », « Rester » par défaut) si un champ a été rempli : les champs sont alors perdus. « Garder … comme connexion » (Question 16) saute le choix du type : il est connu.
- La fenêtre modale « Nouvelle connexion » du tour 1 disparaît : le choix du type vit dans Paramètres. Ses écrans restent sur la toile, marqués « alternative non retenue ».

### Un partage SMB sans connexion (tour 2)

Demandé par le propriétaire : « dans le fil d'ariane "\\srv.exemple.lan" doit se connecter en samba automatiquement et si crédentials nécessaire, me le demander ». Écrans `SmbPartages`, `SmbIdentifiants`.

- **Ce que le lot 1 fait déjà** (spec du lot 1 et code de `main`) : Ctrl L, la ligne du chemin et `cd` acceptent `\\serveur\partage\…` ; la puce montre la racine du partage ; le serveur est sondé 2 s au plus (`hold-win/src/netprobe.rs`, ports 445 et 139), et un serveur muet donne « \\serveur\partage ne répond pas. » ; un refus donne « Accès refusé : … ». Le lot 1 **ne sait ni lister les partages d'un serveur seul, ni demander un compte**. Ce sont les deux ajouts.
- **`\\serveur` seul** : Hold liste ses partages (`NetShareEnum`, comme `rf-win/src/network.rs`), comme des dossiers, taille « <PARTAGE> », sans date ; les partages cachés (`C$`, `ADMIN$`, `IPC$`) ne sont pas montrés ; Ctrl H les montre **(R)**. La puce porte `\\serveur`, le résumé « 5 partages sur srv.exemple.lan ». Entrée ouvre un partage ; Retour arrière sur un partage revient à la liste du serveur. La liste du serveur n'a pas de ligne « .. » : c'est une racine, comme celle d'un lecteur ; Retour arrière et Haut n'y font rien. On n'y crée, ne copie, ne déplace, ne renomme ni ne supprime de partage : F5, F6, F7, F8, Maj F6 et Suppr y donnent la ligne d'alerte « Un partage ne se crée ni ne se supprime depuis Hold : ouvrez-le pour en gérer le contenu. » ; F2 et Ctrl R relisent la liste.
- **WSL** (demandé par le propriétaire le 2026-12-23) : `\\wsl.localhost` ou `\\wsl$` seul liste les distributions Linux de l'utilisateur, lues dans le registre (`HKCU\Software\Microsoft\Windows\CurrentVersion\Lxss`) sans en démarrer aucune ; ce n'est pas un vrai serveur, `NetShareEnum` et la sonde ne lui sont pas adressés. Taille « <LINUX> », résumé « 3 distributions Linux », et « Une distribution Linux ne se crée ni ne se supprime depuis Hold : ouvrez-la pour en gérer le contenu. » Dans la fenêtre des lecteurs, une ligne « Linux (WSL) » suit les lettres quand il y a une distribution, sans lettre ni jauge, avec l'icône de l'invite de terminal.
- **Livré d'abord, seul** (décision du propriétaire, 2026-12-23) : la liste des partages et WSL, sans les identifiants, qui restent à la PR 1. D'ici là, un serveur qui refuse sa liste donne « nas ne donne pas la liste de ses partages : tapez \\nas\partage. » Pas de menu contextuel ni de propriétés sur un partage ; une copie vers `\\nas` seul est refusée dans sa fenêtre : « Indiquez un dossier de ce serveur : \\nas\partage. »
- **Identifiants demandés** : quand Windows refuse l'accès avec le compte de la session (`ERROR_ACCESS_DENIED`, `ERROR_LOGON_FAILURE`, `ERROR_BAD_USERNAME` sur le partage ou sur `IPC$` pour la liste), Hold ouvre « Se connecter à srv.exemple.lan » : « Le serveur refuse l'accès avec votre compte Windows. Indiquez un compte autorisé sur \\srv.exemple.lan : », Utilisateur (`DOMAINE\utilisateur` ou `utilisateur@domaine`, prérempli du dernier compte utilisé pour ce serveur), Mot de passe, « Retenir dans le Gestionnaire d'identification de Windows » (cochée, Question 3), « Annuler », « Se connecter ». Hold appelle `WNetAddConnection2W` sur le partage (ou `\\serveur\IPC$` pour la liste), sans lettre, puis relit.
  - Refusé : la fenêtre reste, « Identifiants refusés par srv.exemple.lan. » en corail.
  - **Retenir** écrit un identifiant Windows du serveur (`CRED_TYPE_DOMAIN_PASSWORD`, cible `srv.exemple.lan`), celui que l'Explorateur écrit avec « Mémoriser mes informations » : Windows le réutilise seul pour tous les partages de ce serveur, dans Hold comme dans l'Explorateur. C'est une exception voulue à la règle « un secret par connexion » : il n'y a pas de connexion **(R, Question 17)**.
  - Annuler : l'onglet reste où il était, comme pour un serveur muet.
  - Windows n'accepte qu'un compte par serveur et par session (`ERROR_SESSION_CREDENTIAL_CONFLICT`). Deux cas :
    - L'autre accès est **à Hold** (dans sa liste) : « Hold est déjà connecté à srv.exemple.lan avec DEV\autre. » ; « Fermer cet accès et réessayer » (onglets de ce serveur revenus au local, copies de ce serveur finies d'abord), « Annuler ».
    - L'autre accès **n'est pas à Hold** (Explorateur, lecteur réseau, autre programme) : « Windows est déjà connecté à srv.exemple.lan avec un autre compte (lecteur Z: ou un autre programme). Hold ne ferme pas cet accès. » ; « Ouvrir avec le compte déjà connecté » (par défaut), « Annuler ». Le lecteur est nommé quand `WNetGetConnection` en trouve un sur ce serveur.
- **Livré ensuite : la fenêtre d'identifiants** (`feat/server-account`, 2026-12-23), avant le reste de la PR 1. Elle s'ouvre quand le serveur refuse sa liste ou un partage ; un dossier refusé dans un partage qui s'ouvre reste « Accès refusé ». Écarts avec ce qui précède, à reprendre avec la PR 1 :
  - Un autre compte déjà connecté (`ERROR_SESSION_CREDENTIAL_CONFLICT`) : une phrase sous les champs, sans les boutons « Fermer cet accès et réessayer » ni « Ouvrir avec le compte déjà connecté », et sans nommer le lecteur. Un accès ouvert par Hold est fermé avant d'en ouvrir un autre au même serveur, sauf s'il sert encore.
  - Le dernier utilisateur n'est gardé que jusqu'à la fermeture de Hold.
  - Pas d'étapes (« Sonde du serveur »…) : la fenêtre dit « Connexion à nas… ».
  - Une copie vers un partage jamais ouvert ne demande pas de compte : il faut l'ouvrir d'abord dans un volet.
- **Sans figer la fenêtre** : la sonde, l'énumération, l'appel à Windows et la relecture tournent hors du fil de la fenêtre, comme au lot 1 ; la fenêtre d'identifiants est un état de l'instantané. « Connexion à srv.exemple.lan… » s'affiche dès 300 ms, avec l'étape (« Sonde du serveur », « Windows demande des identifiants », « Lecture des partages »).
- **Historique, favoris, session, onglets** : ils gardent le chemin UNC tel quel, comme au lot 1 ; rouvert plus tard, il suit le même chemin (identifiants retenus par Windows, sinon redemandés). La ligne de commande (`cd \\serveur\partage`) et la barre de titre montrent le chemin UNC.
- **Garder comme connexion ?** Non proposé pour SMB **(R, Question 15)** : le chemin UNC, l'historique, les favoris (Ctrl D) et l'identifiant retenu par Windows suffisent ; une connexion SMB dans Paramètres sert seulement à un nom, un groupe, une lettre de lecteur, ou à un compte différent **pour ce serveur** (Windows n'accepte qu'un compte par serveur : deux connexions SMB sur le même serveur avec deux comptes sont refusées à l'enregistrement, « \\nas a déjà une connexion avec NAS\jdupont : Windows n'accepte qu'un compte par serveur. »).
- **Un seul magasin pour SMB** : le mot de passe d'une connexion SMB, comme celui d'un partage ouvert par son adresse, est l'identifiant Windows **du serveur** (`CRED_TYPE_DOMAIN_PASSWORD`, cible le nom du serveur), jamais un secret `Hold/<id>`. C'est l'exception SMB à « un secret par connexion ». Supprimer une connexion SMB **n'efface pas** cet identifiant, que l'Explorateur utilise aussi : la confirmation propose une case « Oublier aussi le mot de passe de nas retenu par Windows », décochée.
- **Les accès de Hold** : Hold tient lui-même la liste des accès qu'il a ouverts par `WNetAddConnection2W` (serveur, partage, compte), car Windows les rattache à la session d'ouverture et non au programme ; il les ferme à sa fermeture, sauf une lettre de lecteur demandée par l'utilisateur.

### Les champs de chaque type

Tour 1 : la fenêtre modale ci-dessous n'est plus retenue (voir « Créer une connexion : le type d'abord ») ; ses champs, textes et refus restent ceux du formulaire de Paramètres.

- La fenêtre modale des lots 2 et 3 (rayon 16 px, fond `--at-card`, voile), à 560 px de large. Titre « Nouvelle connexion », ou « Modifier la connexion » avec F4.
- En haut, le choix du type : quatre boutons en segments, « Partage SMB », « S3 », « SFTP », « FTP » (fond `--at-well`, l'actif en `--at-raise`). Changer de type garde le nom et l'utilisateur.
- Les champs suivent, libellé à gauche (128 px, encre secondaire), champ à droite (34 px, Geist Mono 12 px, fond du champ), une aide de 12 px en dessous quand il le faut. **Nom** est en Geist et prend le focus ; il est rempli à partir de l'hôte.

| Type | Champs |
|---|---|
| Partage SMB | Partage (`\\nas\photos` ; `\\nas` seul montre ses partages) · Compte : « Mon compte Windows » ou « Un autre compte » · Utilisateur (`domaine\utilisateur` ou `utilisateur@domaine`) · Mot de passe · Lettre de lecteur (« Aucune » par défaut) |
| S3 | Service : « Amazon S3 » ou « Autre service compatible S3 » · Point d'accès (compatible seulement) · Région (liste pour Amazon, champ libre sinon) · « Adresse avec le bucket dans le chemin » (compatible seulement) · Bucket (vide : tous les buckets du compte, comme des dossiers) · Accès : « Profil AWS » (liste lue dans `%USERPROFILE%\.aws`, Hold ne copie pas ses clés) ou « Clés d'accès » (clé d'accès, clé secrète) |
| SFTP | Hôte et Port (22 ; un nom de `~/.ssh/config` marche) · Utilisateur · Authentification : « Agent SSH » (par défaut), « Clé » (chemin et « Parcourir… »), « Mot de passe » · Dossier de départ (vide : le dossier personnel) · Empreinte de l'hôte (lecture seule, remplie après un test ou une connexion) |
| FTP | Hôte et Port (21) · Chiffrement : « FTPS explicite » (par défaut), « FTPS implicite », « Aucun : FTP simple » · Utilisateur et « Anonyme » · Mot de passe · Mode : « Passif » (par défaut) ou « Actif » |

- FTP sans chiffrement écrit sous le choix, en corail : « Sans chiffrement, le mot de passe et les fichiers passent en clair sur le réseau. »
- Une case « Retenir le mot de passe dans le Gestionnaire d'identification de Windows » (« la clé secrète » pour S3) apparaît quand il y a un secret ; cochée par défaut **(R)**.
- Boutons : « Tester » à gauche, « Annuler », « Enregistrer et ouvrir » (corail, Entrée). « Tester » se connecte, liste le dossier de départ et le dit sur une ligne : « Connexion réussie en 0,4 s. », « Connexion réussie : 3 buckets visibles, photos-famille accessible. », ou l'erreur en corail. Pendant le test, le bouton dit « Test… » et la fenêtre reste utilisable.
- Refus sous le champ, en corail, la fenêtre restant ouverte : « Indiquez un nom. », « Ce nom est déjà pris. », « Indiquez un hôte. », « Le port est un nombre de 1 à 65535. », « Indiquez \\serveur ou \\serveur\partage. ».

### Le volet sur une source distante

- **Onglet** : le nom du dossier, ou celui de la connexion à sa racine ; devant le titre, l'icône du type en 12 px, à la place où l'onglet verrouillé met son cadenas **(R)**.
- **Ligne du chemin** : la puce porte l'icône du type et le nom de la connexion (elle ouvre lecteurs et connexions) ; les segments sont séparés par `/` ; `*.*` à la fin. À droite, à la place de l'espace libre : `sftp · 48,2 Go libres` (si le serveur le donne, sinon `sftp`), `s3 · eu-west-3`, `ftps` ou `ftp` ; un partage SMB garde l'espace libre du lot 1.
- **Barre de titre et ligne de commande** montrent l'adresse (`sftp://vps-prod/var/www/site`).
- **Résumé** : celui du lot 2, suivi de « · sur vps-prod » (« · bucket s3 » pour S3) ; « · hors ligne » quand la connexion est perdue.
- Colonnes, tri, marques, filtre, saut rapide, onglets, historique, favoris et session marchent comme ailleurs. Les noms qui commencent par un point sont des fichiers cachés (Ctrl H) sur SFTP, FTP et S3 **(R)**.
- Les dates sont montrées à l'heure de Windows. FTP sans `MLSD` ne donne que la minute.
- **Entrée** sur un fichier le reçoit dans une copie temporaire en lecture seule, puis l'ouvre (comme une archive au lot 4 : carte « Recevoir index.html pour l'ouvrir » au-delà de 600 ms).
- **F4** reçoit le fichier, l'ouvre dans l'éditeur, surveille la copie et la **renvoie** à chaque enregistrement, par une carte « Renvoyer nginx.conf → vps-prod » ; un fichier changé sur le serveur entre-temps demande avant d'écraser **(R)**.
- **Ctrl Q, F3** lisent au plus 2 Mo d'un texte et 16 Mo d'une image distante **(R)** ; au-delà, la fiche. L'aperçu attend 300 ms d'arrêt du curseur au lieu de 80 ms, pour ne pas charger le serveur à chaque ligne **(R)**.
- **Ctrl Alt T** sur un volet SFTP ouvre le Terminal de Windows avec `ssh` sur ce serveur, dans ce dossier **(R)**. C'est la seule place de SSH hors de SFTP.
- La ligne de commande ne comprend que `cd` sur une source distante ; un autre mot donne « Sur vps-prod, la ligne de commande ne comprend que cd. » **(R)**.
- La liste ne suit pas les changements faits par d'autres sur le serveur : Ctrl R la relit. Ceux de Hold y arrivent tout de suite.

### Ce qui change selon le type

| | SMB | SFTP | FTP | S3 |
|---|---|---|---|---|
| Parcourir, copier, déplacer, F7 | oui, par Windows | oui | oui | oui ; F7 crée un dossier vide (un objet `nom/`) |
| Renommer (Maj F6) | oui | oui | oui | un fichier : copie puis suppression sur le serveur ; un dossier : refusé |
| Dupliquer (Maj F5) | oui | refusé | refusé | oui, copie sur le serveur |
| F8, Suppr | « Supprimer définitivement » (lot 3) | définitivement | définitivement | définitivement |
| Ctrl Z | comme le lot 3 | annule un renommage, une création, un envoi (en supprimant) ; pas une suppression | idem | idem |
| Taille d'un dossier (Espace) | oui | oui | oui | oui, en listant tous ses objets |
| Ctrl C, Ctrl X vers d'autres programmes | oui | refusé | refusé | refusé |
| Clic droit | menu de l'Explorateur | articles de Hold seulement | idem | idem |
| Dates gardées à la copie | oui | oui | si le serveur le permet (`MFMT`) | dans une métadonnée `mtime` de l'objet **(R)** |

- Textes des refus, dans la ligne d'alerte : « Un dossier S3 ne se renomme pas : copiez-le sous le nouveau nom, puis supprimez l'ancien. » ; « vps-prod ne sait pas dupliquer un fichier : copiez-le vers l'autre volet, puis renvoyez-le. » ; « Pour sortir ces fichiers de vps-prod, copiez-les vers l'autre volet. » (Ctrl C, Ctrl X, comme le lot 4).
- Un objet S3 archivé (Glacier) : « Ce fichier est archivé : il faut le restaurer dans la console S3 avant de le lire. »
- Le clic droit d'un volet distant montre : Ouvrir, Voir, Copier vers l'autre volet, Renommer, Supprimer, Copier l'adresse, Propriétés (fiche de Hold : taille, dates, droits pour SFTP, classe de stockage et ETag pour S3).

### Copier entre local et distant

- F5, F6, Ctrl V depuis un volet local vers un volet distant, ou l'inverse, ou d'une source distante à une autre (les octets passent par ce PC : le détail le dit). La fenêtre « Copier » est celle du lot 3, la destination écrite en adresse.
- Sous « Si un fichier existe », une ligne en encre secondaire quand la destination est distante : « Sur vps-prod, un fichier remplacé ne va pas à la corbeille : il est perdu. » « Remplacer » suit les garanties par type de « Garanties et cas limites ».
- **Voies** : chaque connexion est sa propre voie, une opération à la fois par serveur ; deux serveurs différents avancent ensemble ; un disque local garde ses règles **(R : le lot 3 dit « une seule voie réseau » ; elle reste pour les chemins UNC)**. Raison affichée : « vps-prod, une copie à la fois ».
- Cartes : titres du lot 3 avec l'adresse (`3 dossiers → sftp://vps-prod/var/www/site`) ; une réception dit sa source en tête du détail (`depuis aws-perso · 24,6 Mo/s · encore 0:04`).
- Envoi d'un gros fichier : S3 par morceaux (multipart), SFTP et FTP à la suite ; une copie interrompue reprend selon les règles de « Garanties et cas limites », sinon recommence le fichier.

### États

Rien ne fige la fenêtre : la connexion, l'authentification et les listages tournent sur les fils de `hold-engine`, et l'onglet qui attend laisse l'autre volet, les autres onglets et les copies avancer.

| État | Ce qu'on voit |
|---|---|
| Connexion en cours | Dès 300 ms, au milieu de la liste : un cercle, « Connexion à vps-prod… », l'adresse en Geist Mono, l'étape (« Résolution du nom », « Connexion », « Vérification de l'hôte », « Authentification par la clé id_ed25519 », « Lecture du dossier ») et « Annuler ». Résumé « Connexion… ». Échap annule aussi. |
| Mot de passe demandé ou refusé | Fenêtre « Se connecter à vps-prod » : ce qui n'a pas suffi (« La clé id_ed25519 n'a pas suffi. »), le champ, la case « Retenir… » ; refusé : « Mot de passe refusé par vps-prod. » en corail, la fenêtre reste ouverte. Une phrase de passe de clé passe par la même fenêtre (« Phrase de passe de id_ed25519 »). Annuler laisse l'onglet où il était. |
| Première connexion SFTP | « Première connexion à vps-prod » : l'hôte, son adresse, l'algorithme et l'empreinte SHA-256, comme `ssh` les écrit ; « Faire confiance l'ajoute à C:\Users\moi\.ssh\known_hosts, comme le fait ssh. » Boutons « Annuler », « Faire confiance et se connecter ». |
| Empreinte changée | « L'empreinte de vps-prod a changé », triangle corail : le texte, l'empreinte connue et la reçue (en corail), « Hold ne s'est pas connecté. » « Ne pas se connecter » est le bouton par défaut (Entrée, Échap) ; « Remplacer l'empreinte… » à gauche, discret, demande une seconde confirmation dans la même fenêtre (« Remplacer », rouge) **(R)**. |
| Hôte injoignable, nom introuvable | Ligne d'alerte, l'onglet reste où il était (lot 1) : « vps-prod.exemple.fr ne répond pas (délai de 15 s dépassé). » ; « Nom d'hôte introuvable : vps-prd.exemple.fr » ; bouton « Réessayer ». |
| Connexion perdue | Ligne d'alerte « La connexion à vps-prod est perdue. Nouvel essai dans 5 s. » et « Reconnecter » ; la liste reste, à 50 % ; point corail sur la puce ; résumé « · hors ligne ». Trois essais (2 s, 5 s, 15 s), puis « Reconnecter » seul. Les copies de ce serveur passent « en pause » (corail), détail « connexion perdue · reprise au retour », et reprennent seules. |
| Lenteur | Le listage arrive par pages : « Lecture… 1 200 éléments » (lot 1) ; après 3 s sans réponse, « · vps-prod répond lentement ». Une copie lente l'est dans sa carte et l'indicateur (« encore 2 h 40 »). |
| Accès refusé | Ligne d'alerte « Accès refusé : sftp://vps-prod/var/www/backups », comme le lot 1. |
| Dossier vide | « Ce dossier est vide. » (lot 1). |
| Beaucoup d'éléments | Pages de 1 000 objets pour S3, listage par morceaux pour SFTP et FTP : « Lecture… 41 000 éléments · bucket s3 », la liste utilisable pendant ce temps. |

### Raccourcis

Total Commander : `Ctrl F` se connecte à un serveur FTP (sa liste de connexions), `Ctrl Maj F` se déconnecte, `Ctrl N` crée une connexion FTP. Dans Hold, `Ctrl F` est déjà « Rechercher partout » (spec générale, lot 5) et `Ctrl N` « Nouvelle fenêtre ».

| Action | Touche par défaut | Note |
|---|---|---|
| Lecteurs et connexions, volet gauche, droit | `Alt F1`, `Alt F2` | existantes, la fenêtre gagne CONNEXIONS |
| Se déconnecter de la source du volet | `Ctrl Maj F` | comme Total Commander ; ferme la session de la connexion du volet, pour tous ses onglets (voir « Déconnexion et sessions partagées ») **(R)** |
| Nouvelle connexion, gérer les connexions | aucune | `Ctrl N` est pris ; dans la fenêtre des lecteurs, `N` et `G` ; Paramètres par `Ctrl ,` |
| Dans la fenêtre des lecteurs : choisir, ouvrir dans Paramètres, supprimer | `1`…`9`, `F4`, `Suppr` | touches de contexte |
| Dans Paramètres › Connexions : monter, descendre la connexion choisie | `Alt ↑`, `Alt ↓` | touches de contexte (ailleurs, `Alt ↓` reste l'historique des dossiers) |
| Dans Paramètres › Connexions, au choix du type : choisir SMB, S3, SFTP, FTP | `1`…`4`, flèches, `Entrée` | touches de contexte, focus sur les cartes |
| Dans Paramètres › Connexions : aller au champ « Filtrer » | `Ctrl F` | touche de contexte ; taper dans la liste y va aussi |

Écart à Total Commander : `Ctrl F` ne se connecte pas (Question 4). `docs/shortcuts.md` n'est pas changé par cette spec : le test `keymap.rs` exige que chaque ligne y soit une action codée (112). Ces lignes et cet écart s'y écrivent avec leur code, dans le même commit (règle d'`AGENTS.md`).

### Données et secrets

- `settings.json` reçoit la clé `connections`, une liste sans secret, versionnée avec le reste :

```json
{ "id": "c1", "name": "vps-prod", "kind": "sftp", "host": "vps-prod.exemple.fr", "port": 22, "user": "deploy",
  "auth": "key", "key": "C:\\Users\\moi\\.ssh\\id_ed25519", "start": "/var/www/site" }
```

  S3 : `service`, `endpoint`, `region`, `pathStyle`, `bucket`, `access` (`profile` ou `keys`), `profile`, `accessKeyId`. FTP : `tls` (`explicit`, `implicit`, `none`), `passive`. SMB : `share`, `account` (`windows` ou `other`), `user`, `letter`.
- Mots de passe, clés secrètes S3 et phrases de passe retenus : **Gestionnaire d'identification de Windows**, une cible par connexion (voir « Garanties et cas limites »). Non retenus : en mémoire jusqu'à la fermeture de Hold, comme le mot de passe d'une archive (lot 4). Jamais dans le journal, l'instantané ni la ligne de commande.
- SMB avec un autre compte : `WNetAddConnection2W` avec ce compte (et la lettre s'il y en a une) ; voir « Garanties et cas limites » pour ce qui est retenu.
- Empreintes SFTP : `~/.ssh/known_hosts`, lu et écrit comme le fait `ssh` (rustyfiles fait de même).
- Retirer une connexion efface son secret du Gestionnaire.

### Ce qui tourne hors du fil de la fenêtre

- Une **session par connexion** dans `hold-engine`, sur son propre fil : connexion, authentification, garde en vie (30 s), fermeture après 15 min sans usage **(R)**, reconnexion. Un canal pour les listages et un autre pour les transferts, pour qu'on parcoure pendant une copie (canaux SSH ; seconde connexion de contrôle en FTP ; S3 est en HTTP).
- Délais : 15 s pour se connecter (comme rustyfiles), 20 s par requête ; « répond lentement » après 3 s.
- Le listage distant passe par le même `DirSource` que les dossiers et les archives (lots 1 et 4) : les morceaux, la génération et le protocole des lignes de l'ADR 0005 ne changent pas.
- Les questions (mot de passe, empreinte) sont des états de l'instantané auxquels la vue répond par une intention ; la session attend sans bloquer d'autre fil.

## Garanties et cas limites

Ajoutée après la revue du 2026-12-23 (review-qa). Règle commune : **dans le doute, Hold ne supprime rien et ne remplace rien** ; il le dit sur la carte et laisse l'utilisateur choisir.

### Contrôler, puis agir : ce que chaque serveur garantit

Deux choses différentes : **savoir** qu'un fichier n'a pas changé (une identité fiable) et **agir à condition** qu'il n'ait pas changé, en une seule opération que le serveur refuse sinon. Un contrôle suivi d'une action ne ferme pas la course : quelqu'un peut écrire entre les deux. Hold n'agit seul (supprimer une source, remplacer un fichier sans redemander) **que là où l'action conditionnelle existe**. Ailleurs, il garde le fichier et fait décider l'utilisateur, en lui disant la limite.

| Où est le fichier | Identité fiable | Action conditionnelle |
|---|---|---|
| Disque local (NTFS), SMB | Numéro de fichier, taille, date à 100 ns, USN (local) | **Oui** : Hold ouvre le fichier sans partage d'écriture ni de suppression, relit l'identité, puis supprime ou remplace par ce même accès ; personne ne peut écrire entre les deux |
| S3 avec écriture et suppression conditionnelles (`If-Match`) | ETag | **Oui**, si le service accepte `If-Match` sur `PutObject` et `DeleteObject` (Hold le vérifie au premier usage et le note dans la connexion) |
| S3 sans conditions (beaucoup de services compatibles) | ETag | **Non** |
| SFTP avec `check-file` | Hachage du contenu | **Non** : SFTP n'a ni verrou ni suppression conditionnelle |
| SFTP sans `check-file`, FTP | **Aucune** | **Non** |

### Reprise d'une copie

- **Réception depuis S3** : reprise par plage avec `If-Match` sur l'ETag noté au départ ; le service refuse si l'objet a changé, et le fichier recommence.
- **Envoi vers S3** : reprise de l'envoi en morceaux tant que le même `UploadId` existe et que la source locale a la même identité.
- **Envoi vers SFTP** : la partie écrite est sous un nom temporaire de Hold ; un nom unique n'empêche pas un autre client d'y écrire. Reprise seulement si le serveur a `check-file` et que le hachage de la partie écrite égale celui des mêmes octets de la source locale (de même identité) ; sinon, **le fichier recommence**.
- **Envoi vers FTP**, **réception depuis SFTP ou FTP** : **jamais de reprise** ; le fichier recommence. La carte le dit : « repris depuis le début ».
- **Vérification** quand un fichier est fini : S3 compare la somme de contrôle que le service rend ; SFTP avec `check-file` compare les hachages ; ailleurs, la taille seule, et Hold ne dit jamais « vérifié » (la carte dit « copié »).

### Déplacer (F6) et renommer sur S3

- F6 ne supprime une source qu'après sa copie finie, fichier par fichier, comme le lot 3 ; annulé, interrompu ou en erreur, rien n'est supprimé de ce qui n'est pas fini (« 3 éléments non déplacés : la source est gardée »).
- **Source avec action conditionnelle** (disque, SMB, S3 avec `If-Match`) : Hold la supprime seul, à condition qu'elle ait encore l'identité notée **au départ de sa copie** ; refusé par le système ou le service, elle est gardée et la carte la nomme (« rapport.pdf a changé pendant la copie : il est gardé »).
- **Source sans action conditionnelle** (SFTP, même avec `check-file`, FTP, S3 sans `If-Match`) : F6 copie, puis **ne supprime pas seul**. La carte finit par « Copie faite. Les 3 sources sur vps-prod sont gardées. » et un bouton « Supprimer les sources sur vps-prod… », qui ouvre la fenêtre « Supprimer définitivement » du lot 3 avec la limite écrite : « vps-prod ne permet pas de supprimer à condition. Une modification faite sur ces fichiers depuis la copie serait perdue. » Avec `check-file`, Hold recontrôle juste avant et retire de la liste ceux qui ont changé, sans présenter ce contrôle comme une garantie **(R, Question 13)**.
- **Bucket S3 qui garde les versions** : supprimer une source, c'est une suppression ordinaire (`DeleteObject` sans `VersionId`), qui pose un marqueur de suppression et **garde toutes les versions**, récupérables dans la console S3. Hold ne supprime jamais une version précise. Résultats :
  - la version copiée est la version courante : elle est cachée par le marqueur, et reste récupérable ;
  - une nouvelle version a été écrite depuis la copie : avec `If-Match`, la suppression est refusée et rien ne change ; sans `If-Match`, Hold n'a pas supprimé seul (règle ci-dessus) ;
  - la carte dit « déplacé · les versions restent dans le bucket ».
- **Renommer un fichier sur S3** (copie sur le serveur, puis suppression) : la copie porte `x-amz-copy-source-if-match` ; l'ancien n'est supprimé seul qu'avec `If-Match`. Sans, le renommage laisse les deux objets et la ligne d'alerte propose « Supprimer l'ancien… » (même fenêtre, même limite).

### Remplacer, publier, annuler

| Type | Comment « Remplacer » publie | Garantie |
|---|---|---|
| SMB | Comme le lot 3 : nom temporaire, remplacement d'un seul coup, destination ouverte sans partage d'écriture | Conditionnelle |
| S3 avec `If-Match` | Écriture d'un seul coup, conditionnelle à l'ETag vu à la question | Conditionnelle ; l'ancien est perdu sauf si le bucket garde les versions |
| S3 sans conditions, bucket qui garde les versions | Écriture d'un seul coup | Non conditionnelle, mais l'ancien reste comme version : rien n'est perdu |
| S3 sans conditions, sans versions | Écriture d'un seul coup, **après une confirmation à chaque publication** | **Non conditionnelle** : une écriture concurrente est perdue |
| SFTP, FTP, avec renommage sans écrasement | Une seule séquence : écrire le nouveau sous un nom temporaire ; renommer l'ancien de côté ; renommer le nouveau sous le nom final **par un renommage qui échoue si le nom existe** | Rien n'est perdu : l'ancien est gardé de côté, et une entrée créée entre-temps sous le nom final fait échouer le renommage au lieu d'être écrasée |
| SFTP, FTP, sans renommage sûr | Même séquence | **Non garantie** : une entrée créée sous le nom final entre les deux renommages peut être écrasée ; confirmation à chaque remplacement |

- **SFTP et FTP : l'ancien n'est jamais supprimé seul.** Un renommage déplace le fichier tel qu'il est à cet instant, écritures concurrentes comprises ; la copie de côté `.<nom>.hold-<copie>-ancien` est donc le seul endroit sûr où les garder. Hold ne la supprime pas, même si taille, date ou hachage paraissent inchangés (une écriture peut toujours venir entre le contrôle et la suppression). La carte finit par « rapport.pdf remplacé · l'ancien est gardé sous .rapport.pdf.hold-…-ancien » et un bouton « Supprimer l'ancien… », qui ouvre la fenêtre « Supprimer définitivement » du lot 3 avec la limite : « vps-prod ne permet pas de supprimer à condition : une modification faite sur l'ancien depuis le remplacement serait perdue. » Avec plusieurs fichiers, un seul bouton « Supprimer les 12 anciens… ». Les anciens gardés sont aussi listés dans Paramètres, rubrique « Anciens fichiers gardés sur les serveurs », avec leur chemin, « Ouvrir le dossier » et « Supprimer… » **(R, Question 14)**.
- **Renommage sans écrasement** : SFTP version 3 définit `SSH_FXP_RENAME` comme un échec si la destination existe (OpenSSH le fait par lien puis suppression) ; FTP (`RNFR`/`RNTO`) dépend du serveur. Hold ne le suppose pas : au premier remplacement sur une connexion, il essaie de renommer un fichier caché de test sur un autre (`.hold-test-<n>`, créés puis supprimés par lui) et note dans la connexion si le serveur refuse d'écraser. Le résultat est revérifié si le serveur change de version annoncée. Le renommage `posix-rename` (qui écrase) n'est jamais utilisé.
- **Entrée apparue sous le nom final pendant le remplacement** (le renommage final échoue) : Hold ne touche à rien. Les trois restent : la nouvelle entrée sous le nom final, l'ancien de côté, le nouveau sous son nom temporaire. La carte dit « Un autre rapport.pdf est apparu sur vps-prod pendant l'envoi. Rien n'a été écrasé. » ; « Garder les trois » (par défaut : le nouveau devient `rapport (2).pdf`, l'ancien reste de côté), « Ouvrir le dossier ».
- **Sans renommage sûr** (serveur qui écrase) : la fenêtre « Si un fichier existe » le dit à la place de la ligne ci-dessous : « Sur ovh-perso, un fichier créé par quelqu'un d'autre pendant l'envoi pourrait être écrasé. » ; « Remplacer » y demande une confirmation par copie, comme S3 sans conditions. Garder les deux reste sans risque.
- **Remettre l'ancien** (Ctrl Z, publication pas faite) passe aussi par le renommage sans écrasement : si le nom final a été repris entre-temps, l'ancien n'est pas remis, il reste de côté et la carte le dit. Sans renommage sûr, Hold ne le remet pas seul : il propose « Remettre l'ancien… » avec la limite.
- **La limite est dite au moment du choix** : la fenêtre « Si un fichier existe » montre sous le choix, pour SFTP et FTP : « Sur vps-prod, l'ancien fichier est gardé à côté sous un nom caché ; vous pourrez le supprimer ensuite. »
- **S3 sans conditions et sans versions : une confirmation avant chaque publication**, qu'elle vienne de F5, F6 ou d'un renvoi F4. Fenêtre « Remplacer sur aws-compat » : « aws-compat ne permet pas de remplacer à condition, et ce bucket ne garde pas les versions. Si photo.jpg change entre cette question et la fin de l'envoi, ce changement sera perdu. » ; « Remplacer », « Garder les deux », « Annuler » (par défaut). Pour un renvoi F4, une case « Ne plus demander pour nginx.conf jusqu'à la fin de cette édition » ; elle est décochée par défaut et oubliée à la fermeture de l'éditeur. Pour une copie de plusieurs fichiers, une seule confirmation qui les nomme. Juste avant l'écriture, Hold relit l'ETag : changé depuis la confirmation, il redemande ; changé après cette relecture, le changement est perdu, comme la fenêtre l'a dit.
- **Reconnexion, S3 sans conditions** : une écriture coupée peut avoir été appliquée sans que la réponse arrive. Hold ne suppose rien : il relit l'objet (ETag et somme de contrôle) et compare à l'ancien noté et au nouveau envoyé (Hold garde la somme du nouveau calculée à l'envoi).
  - Égal au nouveau : la publication a eu lieu ; la carte dit « photo.jpg remplacé (confirmé après la coupure) ».
  - Égal à l'ancien : elle n'a pas eu lieu ; la carte dit « photo.jpg n'a pas été remplacé », et une nouvelle publication repasse par la confirmation.
  - Ni l'un ni l'autre, ou illisible : **indéterminé**. « Hold ne sait pas si photo.jpg a été remplacé : l'objet sur aws-compat n'est ni l'ancien ni le nouveau. » Rien n'est republié ni supprimé seul ; la source est gardée (F6 ne la supprime pas) ; boutons « Republier… » (confirmation avec la limite) et « Laisser ».
- **Noms temporaires** : `.<nom>.hold-<copie>-<n>` et `.<nom>.hold-<copie>-ancien`, `<copie>` étant 8 caractères aléatoires propres à la copie ; création exclusive ; noms notés au journal de la copie avant d'être écrits. Unique ne veut pas dire protégé : leur contenu n'est jamais pris pour sûr sans hachage.
- **Destination changée entre la question et la publication** : juste avant de publier, Hold relit l'identité de la destination ; différente, il redemande (« rapport.pdf a changé sur vps-prod depuis la question. »).
- **Coupure pendant la publication** : à la reconnexion, Hold réconcilie avant toute autre action sur ce fichier, d'après le journal (quelles étapes ont été confirmées) et la liste des noms.
  - Le nouveau n'est reconnu en place que si son hachage (`check-file`, ou somme S3) égale celui de la source. Sinon, l'état est **indéterminé**.
  - Indéterminé : Hold ne supprime rien, ni l'ancien mis de côté ni le temporaire ; la carte dit « Hold ne sait pas si rapport.pdf a été remplacé sur vps-prod. Les fichiers .rapport.pdf.hold-… sont gardés. » avec « Ouvrir le dossier ».
  - Publication sûrement pas faite (l'étape de renommage n'a pas été envoyée, d'après le journal) : l'ancien est remis sous son nom s'il avait été mis de côté ; la carte propose « Supprimer le fichier temporaire ».
- **Ctrl Z d'un envoi** : il supprime ce que l'envoi a créé, par la fenêtre « Supprimer définitivement » du lot 3. Un fichier que l'envoi a **remplacé** ne revient pas : la fenêtre le dit (« L'ancien rapport.pdf a été remplacé : il ne peut pas revenir. Le nouveau reste. »), sauf s'il a été gardé de côté, auquel cas elle propose de le remettre à sa place (le nouveau étant alors mis de côté à son tour, jamais supprimé seul). Un fichier qui n'a plus l'identité laissée par l'envoi, ou dont l'identité n'est pas fiable, n'est pas supprimé seul : la fenêtre le nomme avec la limite.

### Tests des garanties

Contre des serveurs en conteneurs et MinIO (avec et sans `If-Match`, avec et sans versions), avec un mandataire réseau qui coupe à la demande et un second client qui écrit :
- contenu changé **à taille et date égales** : pendant une coupure (pas de reprise), dans le temporaire d'un envoi SFTP (pas de reprise), après une publication coupée (état indéterminé, rien supprimé) ;
- écriture du second client **entre le contrôle et l'action** : F6 depuis SFTP (rien supprimé seul), remplacement SFTP et FTP (ancien gardé, jamais supprimé seul), S3 avec `If-Match` (refusé), S3 sans (confirmation montrée, puis relecture de l'ETag) ;
- écriture du second client **à taille et date égales**, et **entre un hachage `check-file` et une suppression** : l'ancien mis de côté n'est jamais supprimé sans le bouton ; renvois F4 répétés sur SFTP et FTP (un ancien gardé par renvoi) ;
- S3 sans conditions ni versions : confirmation avant chaque publication F5, F6 et F4 ; coupure après la confirmation (nouvelle confirmation au retour) ; objet changé entre la confirmation et l'écriture (redemande) ;
- coupure **après application mais avant la réponse** (S3 sans conditions : « remplacé, confirmé après la coupure » ; objet réécrit par un tiers : indéterminé, rien republié) ;
- **création concurrente du nom final** entre les deux renommages SFTP et FTP : serveur qui refuse d'écraser (rien écrasé, trois entrées gardées) et serveur qui écrase (confirmation montrée avant) ; nom final repris avant de remettre l'ancien (ancien laissé de côté) ;
- F6 dans un bucket versionné : version courante, nouvelle version concurrente ; toutes les versions restent ;
- renommage S3 avec l'ancien réécrit entre copie et suppression ; deux copies qui visent le même nom.

### Secrets

- Chaque connexion a un `id` stable (créé une fois, jamais réutilisé). Chaque secret a sa propre cible dans le Gestionnaire : `Hold/<id>/password`, `Hold/<id>/secret-key`, `Hold/<id>/passphrase`. Deux connexions sur le même hôte et le même compte ont donc chacune leur secret ; rien n'est partagé **(R)**.
- Modifier une connexion garde ses cibles ; changer le mot de passe réécrit la sienne seulement. Retirer une connexion efface ses cibles, et elles seules.
- Une erreur du Gestionnaire (plein, refus, profil itinérant indisponible) ne bloque pas : la connexion s'ouvre avec le secret tapé, gardé en mémoire, et la ligne d'alerte dit « Le mot de passe n'a pas pu être retenu : Windows a répondu … ». Une cible illisible au démarrage fait redemander le secret.
- **SMB** : ~~Hold retient lui-même le mot de passe dans sa cible, avec ou sans lettre, et le passe à `WNetAddConnection2W` à chaque connexion.~~ *(2026-12-27, décision 51 : le mot de passe retenu est l'identifiant Windows du serveur, décisions 17 et 23 ; Windows le reprend seul à la connexion.)* ~~Avec une lettre, la lettre n'est recréée par Windows au démarrage que si l'utilisateur coche « Reconnecter la lettre à l'ouverture de session » (`CONNECT_UPDATE_PROFILE`) ; sinon Hold la recrée quand il en a besoin.~~ *(2026-12-26, décision 28 : la case est retirée.)* Avec une lettre, Hold la crée pour la session seulement (`CONNECT_TEMPORARY`) quand il en a besoin, et la retire à sa fermeture ; jamais `CONNECT_UPDATE_PROFILE`.
- Tests : secrets de deux connexions au même hôte indépendants ; retrait de l'une sans toucher l'autre ; redémarrage de Hold et de Windows avec et sans « Retenir », avec et sans lettre SMB.

### Adresses, noms et identifiants

- Dans l'état, les favoris, l'historique, la session, les onglets et la file, une source distante est désignée par `id` de connexion et chemin, jamais par son nom. L'adresse `sftp://vps-prod/…` n'est qu'une **écriture** pour l'utilisateur.
- Renommer une connexion change ce qu'on voit partout (onglets, favoris, titres) sans rien casser. La retirer laisse les favoris qui la visent, grisés, avec l'info-bulle « Connexion retirée » ; les onglets ouverts dessus retournent à leur dernier dossier local.
- Un nom est unique sans casse, et ne contient ni `/`, ni `:`, ni `@`, ni espace au début ou à la fin (refus « Ce nom est déjà pris. », « Un nom de connexion ne peut pas contenir / : @ »).
- Lire une adresse tapée : `type://nom/chemin` cherche le nom parmi les connexions de ce type ; `type://utilisateur@hôte[:port]/chemin` cherche une connexion de mêmes hôte, port et utilisateur, ~~et ouvre « Nouvelle connexion » remplie s'il n'y en a pas,~~ ou la liste des candidates s'il y en a plusieurs. *(Note du 2026-12-26 : sans connexion, l'adresse s'ouvre directement comme connexion d'un jour, puis propose une fois « Garder », comme le dit « Dans le volet » ; voir la décision 165. Tranché par pilot-lead le 26/12, sur recommandation de design-ux.)* Après `type://nom/`, le chemin est pris **tel quel**, sans aucun décodage : `%20` reste les trois caractères `%20`, une espace s'écrit comme une espace. Un chemin s'écrit donc et se relit à l'identique (aller-retour). Un caractère de contrôle n'est pas tapable ; une clé S3 qui en contient s'ouvre par la liste, pas par une adresse.
- S3 : une seule forme, toujours avec le bucket : `s3://nom/bucket/clé`. Une connexion à bucket fixé l'ouvre à `s3://aws-perso/photos-famille/` et écrit ses adresses de la même façon ; une adresse vers un autre bucket est refusée : « aws-perso est limitée au bucket photos-famille. »
  - Aller-retour, sans bucket fixé : la clé `2026/Noël 01.jpg` du bucket `photos-famille` s'écrit `s3://aws-perso/photos-famille/2026/Noël 01.jpg`, et cette adresse rouvre cette clé.
  - Avec bucket fixé `photos-famille` : la même clé s'écrit à l'identique ; `s3://aws-perso/2026/Noël 01.jpg` est refusée (bucket `2026` différent), jamais lue comme une clé du bucket fixé.
  - Une clé `rapport%20final.pdf` s'écrit `s3://aws-perso/docs/rapport%20final.pdf` et reste cette clé.

### Déconnexion et sessions partagées

- Une session sert tous les onglets et toutes les copies de sa connexion.
- `Ctrl Maj F` porte sur la connexion du volet actif. Si des copies de cette connexion sont en cours, une fenêtre le demande : « 2 copies avec vps-prod sont en cours. » ; « Continuer les copies » (par défaut), « Mettre en pause et se déconnecter ». Les copies mises en pause reprennent à la reconnexion selon la règle de reprise.
- Après la déconnexion, **chaque** onglet ouvert sur cette connexion retourne au dernier dossier local de son historique, ou, s'il n'en a pas, au dossier ouvert de l'autre volet ; son historique distant reste (Alt ← y revient en se reconnectant).

### S3 : buckets, préfixes et objets

- Si le compte ne peut pas lister les buckets (`AccessDenied`), la racine ne montre rien et dit dans la ligne d'alerte : « Ce compte ne peut pas lister les buckets : indiquez le bucket dans la connexion. » Un bucket indiqué est ouvert directement, sans liste.
- Un préfixe (`photos/`) est un dossier. Un objet de clé `photos/` **vide** est un marqueur : il n'est pas montré, il fait seulement exister le dossier vide. Un objet `photos/` **non vide** n'a pas d'équivalent sur un disque : il est montré dans le dossier comme une ligne grisée « (objet photos/) » avec sa taille, et ne se convertit jamais seul. Copier le dossier vers un disque ou un autre type de source donne, pour cet objet, un conflit nommé : « photos/ contient aussi un objet S3 de 12 Ko qui n'a pas d'équivalent sur le disque. » ; « Ignorer cet objet » (par défaut, il reste dans le bucket), « L'enregistrer sous… » (nom choisi par l'utilisateur, fichier ordinaire). Un fichier ordinaire, quel que soit son nom, redevient toujours un objet ordinaire au retour : rien n'est réinterprété. Copier vers un autre emplacement S3 garde l'objet tel quel. F6 d'un dossier qui contient un tel objet ignoré garde l'objet et donc le préfixe ; la carte le dit.
- Un objet `photos` sans barre et un préfixe `photos/` qui coexistent sont deux lignes : le dossier et le fichier, comme dans la console S3. Copiés ensemble vers le disque, ils donnent un conflit de noms du lot 3.
- Supprimer un dossier supprime les objets du préfixe, son marqueur et son objet non vide, tous nommés dans la confirmation (« dont l'objet photos/ de 12 Ko »), et rien d'autre (pas l'objet `photos` voisin).
- **Liste incomplète** : une page refusée au milieu laisse ce qui est lu, avec « Lecture incomplète : accès refusé à une partie de ce dossier. » Toute opération **récursive** (F8, F6, taille d'un dossier, copie de dossier) énumère d'abord tout ce qu'elle va toucher, sous-dossiers compris :
  - F8 et F6 : si une partie ne peut pas être listée, l'opération est refusée avant d'avoir rien supprimé : « Une partie de photos/ ne peut pas être lue : rien n'est supprimé. »
  - Copie (F5) : elle copie ce qui est lisible, puis la carte dit « Copie incomplète : 2 parties de photos/ n'ont pas pu être lues » avec leur liste.
  - Taille : « au moins 1,2 Go ».
- Tests contre MinIO : compte limité à un bucket, objet et préfixe de même nom, marqueur seul, objet `photos/` non vide à côté d'un objet `photos/_x` et d'un fichier local de même nom (conflit, rien de réinterprété), liste refusée dans un sous-dossier avant F8, F6 et F5.

### Certificats TLS (FTPS, S3)

- Les certificats sont vérifiés par le magasin de certificats de Windows : nom, date, autorité. Aucune exception enregistrée par défaut.
- En cas d'échec, la connexion n'a pas lieu et une fenêtre « Le certificat de ftp.exemple.fr n'est pas valide » dit pourquoi (« expiré le 12/11/2026 », « émis pour *.autre.fr », « autorité inconnue ») avec l'empreinte SHA-256 complète (32 octets, sur deux lignes, sélectionnable ; Ctrl C la copie) ; boutons « Ne pas se connecter » (par défaut) et « Faire confiance à ce certificat… » (seconde confirmation, comme l'empreinte SSH). Une confiance ainsi donnée est notée dans la connexion (empreinte du certificat) et redemandée s'il change **(R)**.
- **Jamais de repli vers FTP en clair** : une connexion FTPS qui échoue reste en échec. FTPS explicite qui ne trouve pas `AUTH TLS` : « Ce serveur ne propose pas le chiffrement. » ; passer à « Aucun » est un choix de l'utilisateur dans la connexion.

### Formulaire SMB

- Le champ Partage accepte `\\serveur` ou `\\serveur\partage`. Une connexion `\\serveur` s'enregistre : sa racine montre les partages du serveur (`NetShareEnum`), comme des dossiers. « Tester » liste les partages (ou le partage). Énumération refusée : la racine dit « nas ne donne pas la liste de ses partages : tapez \\nas\partage. » et Ctrl L reste ouvert sur `\\nas\`.

### Hauteur, défilement, plus de neuf connexions

- La fenêtre des lecteurs et connexions ne dépasse pas la hauteur du volet moins 16 px ; au-delà, elle défile (molette, ↑ ↓, PgPréc, PgSuiv, Début, Fin), les titres LECTEURS et CONNEXIONS restant en haut de leur partie.
- Les connexions 1 à 9 ont un chiffre ; les suivantes n'en ont pas et se choisissent aux flèches, ou en tapant les premières lettres de leur nom après `/` (le curseur va à la première qui commence ainsi) **(R)**.
- « Nouvelle connexion » : le contenu défile entre le titre et les boutons quand la fenêtre de Hold est trop basse (moins de 760 px) ; le titre, le choix du type et les boutons restent visibles. Avec le texte agrandi (Ctrl =), même règle.

### Copies temporaires et F4

- **Entrée, Ctrl Q, F3** : le fichier reçu vit sous `%TEMP%\Hold\<instance>\<id de connexion>\`, comme les copies d'archive du lot 4 (accès réservé à l'utilisateur par l'ACL du dossier temporaire du profil, lecture seule). Effacé à la fermeture ; les dossiers d'un Hold qui n'existe plus sont effacés au lancement suivant. Ces copies ne sont jamais renvoyées : les effacer ne perd rien.
- **F4** : la copie à modifier vit **ailleurs**, sous `%LOCALAPPDATA%\Hold\Édition\<id d'édition>\`, que le nettoyage du dossier temporaire ne touche jamais.
- **Journal d'édition** : un fichier `edition.json` **par édition**, dans son propre dossier (`%LOCALAPPDATA%\Hold\Édition\<id d'édition>\edition.json`), écrit sur disque (fichier à côté, vidage, remplacement d'un seul coup) **avant** d'ouvrir l'éditeur. Deux instances de Hold n'écrivent donc jamais le même journal. Il note : connexion (`id`), chemin distant, identité distante à la réception, nom de la copie, hachage SHA-256 et taille à la réception, puis à chaque renvoi l'état (`à renvoyer`, `renvoi en cours`, `renvoyé`), le hachage envoyé et l'identité distante obtenue. Un dossier d'édition appartient à l'instance qui l'a créé tant qu'elle vit (verrou sur un fichier `.instance` du dossier).
- **Ce qui est effacé** : une copie d'édition n'est effacée que si son journal se lit, dit `renvoyé` et que son hachage est celui du dernier renvoi, ou dit qu'elle n'a jamais changé et que son hachage est celui de la réception. **Dans tout autre cas** (journal absent ou illisible, dossier sans copie ou avec des fichiers en plus, fichier verrouillé par l'éditeur, hachage qui ne correspond à rien), le dossier est **gardé** et jamais effacé sans un choix de l'utilisateur.
- **À la fermeture** : si une copie a changé sans être renvoyée, Hold demande : « nginx.conf modifié n'a pas été renvoyé à vps-prod. » ; « Renvoyer » (par défaut), « Garder la copie », « Abandonner les changements » (confirmation).
- **Au lancement**, avant tout nettoyage, Hold parcourt `%LOCALAPPDATA%\Hold\Édition\` (en sautant les dossiers verrouillés par une autre instance vivante) et montre la fenêtre « Modifications non renvoyées » pour chaque dossier gardé :
  - avec journal lisible : fichier, connexion, chemin distant, heure de la dernière modification, chemin de la copie ; un état `renvoi en cours` dit « Le renvoi a peut-être eu lieu : comparez avant de renvoyer. » ; boutons « Renvoyer… » (par défaut, passe par le contrôle du serveur ci-dessous), « Ouvrir la copie », « Garder pour plus tard » ; « Abandonner… » à gauche, avec confirmation ;
  - **sans journal lisible** : « Copie d'édition sans journal », le chemin du dossier, la liste de ses fichiers et leur date ; boutons « Ouvrir le dossier » (par défaut), « Garder pour plus tard », « Supprimer le dossier… » à gauche, avec confirmation. Hold ne sait pas où la renvoyer et ne le devine pas.
  - « Garder pour plus tard » fait revenir la fenêtre au lancement suivant ; la même liste est dans Paramètres, rubrique « Modifications non renvoyées », avec les mêmes actions et le chemin de chaque copie.
- **Enregistrements rapides** : un seul renvoi à la fois par fichier ; un enregistrement pendant un renvoi attend sa fin, et seul le dernier état part. Pendant une coupure, les renvois attendent (« en pause : connexion perdue ») et partent au retour, avec le contrôle ci-dessous.
- **Changement sur le serveur** : avant chaque renvoi, Hold compare le fichier distant à l'identité notée à la réception ou au dernier renvoi (ETag S3, hachage `check-file`, sinon relecture du fichier et SHA-256 s'il fait 16 Mo au plus). Changé : « nginx.conf a changé sur vps-prod depuis que vous l'avez ouvert. » ; « Remplacer quand même », « Garder les deux » (renvoie `nginx (2).conf`), « Annuler » (par défaut). Impossible à savoir (plus de 16 Mo sans identité) : Hold **demande à chaque renvoi** (« Hold ne peut pas savoir si nginx.conf a changé sur vps-prod. »).
- **Publication du renvoi** : celle de « Remplacer, publier, annuler ». S3 avec `If-Match` : refusée si le fichier a changé entre le contrôle et l'écriture, et la question « a changé » s'affiche. S3 sans conditions : versions gardées, renvoi sans question ; sans versions, la confirmation de chaque publication ci-dessus. SFTP et FTP : chaque renvoi garde l'ancien de côté ; à la fin de l'édition (éditeur fermé et dernier renvoi fait), la carte « nginx.conf renvoyé 4 fois · 4 anciens gardés sur vps-prod » propose « Supprimer les 4 anciens… » avec la limite. La carte « Recevoir nginx.conf pour le modifier » le dit dès l'ouverture : « Sur vps-prod, chaque renvoi garde l'ancien fichier à côté, sous un nom caché. »
- Tests : plantage simulé après la réception, après l'écriture du journal, pendant l'enregistrement de l'éditeur, pendant le renvoi, entre le renvoi et la mise à jour du journal ; à chaque fois, la copie modifiée est retrouvée et rien n'est effacé. Aussi : journal tronqué ou supprimé, dossier d'édition sans journal, deux instances de Hold qui éditent en même temps puis dont l'une plante ; une écriture d'un autre client pendant un renvoi SFTP (ancien gardé de côté).

## Architecture

- **hold-core** : `Location` distant (type, connexion, chemin) à côté du disque et de l'archive ; lecture et écriture des adresses ; la liste `connections` et ses migrations ; ce que chaque type permet et les textes des refus ; les voies par connexion ; les états de connexion et les questions.
- **hold-remote** (nouvelle crate, testée sous Linux contre des serveurs de test) : SFTP adapté de `rf-win/src/sftp.rs` et `remote.rs` (avec leur mention MIT) ; FTP et FTPS ; S3.
- **hold-engine** : les sessions, les canaux, le listage par `DirSource`, les transferts dans la file du lot 3, la reprise.
- **hold-win** : `WNetAddConnection2W`, `NetShareEnum` (de `rf-win/src/network.rs`), le Gestionnaire d'identification (`CredReadW`, `CredWriteW`, `CredDeleteW`), le lancement de `ssh` dans le Terminal.
- **L'application** : la rubrique CONNEXIONS, Paramètres › Connexions, la fenêtre d'identifiants SMB, les fenêtres de mot de passe et d'empreinte, les états du volet.
- Un **ADR 0008** choisit les bibliothèques : SFTP (`russh` comme rustyfiles), FTPS (WinINet ne le fait pas : une bibliothèque Rust à choisir), S3 (SDK d'AWS ou plus léger), et leur poids sur la taille de `hold.exe`. Aucune n'est vérifiée ici.

## Découpage proposé

En PR empilées, comme le lot 4 **(R)** :

1. Le cadre commun et **SMB** : `connections`, la rubrique CONNEXIONS de la fenêtre des lecteurs, la rubrique « Connexions » de la fenêtre Paramètres (la fenêtre arrive avant, au lot 6), le choix du type puis le formulaire, les adresses tapées, le Gestionnaire d'identification, les états du volet ; SMB : `\\serveur` et sa liste de partages, la fenêtre d'identifiants, le conflit de comptes. **La liste des partages et WSL sortent avant, dans une petite PR (`feat/server-shares`).**
2. **SFTP** : la copie de rustyfiles, empreintes, agent, clés, F4 avec renvoi.
3. **S3**.
4. **FTP et FTPS**.

## Mesures

| Mesure | Cible |
|---|---|
| Une touche jusqu'au curseur dessiné, pendant qu'un serveur ne répond pas | < 16 ms au 95e centile (comme le lot 1) |
| Ouvrir un dossier SFTP de 1 000 fichiers, session ouverte, réseau local | premières lignes < 300 ms |
| Lister 100 000 objets S3 | la liste utilisable dès la première page |
| Envoyer un fichier de 1 Go en SFTP sur réseau local | au moins 80 % du débit de `scp` |

## Tests

- Sous Linux : lecture et écriture des adresses ; refus par type ; voies par connexion ; migrations de `connections` ; aucun secret dans `settings.json` ni l'instantané ; SFTP et FTP contre des serveurs en conteneurs (sur un réseau Docker au sous-réseau déclaré, règle de l'équipe), S3 contre MinIO ; connexion coupée au milieu d'une copie et reprise ; empreinte changée refusée.
- Sous Windows : SMB avec un autre compte et une lettre, Gestionnaire d'identification, FTPS d'un vrai hébergeur.
- À la main : une fiche de recette et les captures contre la maquette.

## Décisions du propriétaire (2026-12-23)

Toutes les questions des tours 1 et 2 sont tranchées comme recommandé, sauf la 9 (oui) et la 18 (le type d'abord) ; la 12 a été tranchée au tour 4, comme recommandé.

1. **Le lot.** La feuille de route met FTP et SFTP au lot 8. Décidé : en faire un lot à part, découpé en quatre PR (SMB d'abord) ; d'abord prévu juste après le lot 4, il passe après les lots 5, 6 et 7 (décision du 2026-12-23, 12:41). Écarté : le laisser au lot 8.
2. **Où vivent les connexions** (mise à jour au tour 2). Décidé : gérer dans Paramètres › Connexions (groupes, ordre, formulaire), ouvrir sous la puce du lecteur, et ouvrir une adresse tapée sans connexion. Écarté : tout dans la fenêtre des lecteurs (tour 1).
3. **Les secrets.** Décidé : le Gestionnaire d'identification de Windows, case « Retenir » cochée par défaut. Écarté : décochée par défaut, ou jamais retenus.
4. **Ctrl F.** Total Commander s'en sert pour se connecter ; Hold pour la recherche (lot 5). Décidé : garder la recherche, se connecter par Alt F1 et Alt F2, et `Ctrl Maj F` pour se déconnecter comme Total Commander.
5. **Empreinte changée.** Décidé : refuser par défaut, permettre de remplacer après une seconde confirmation. Écarté : refuser toujours, comme rustyfiles (il faut alors éditer `known_hosts` à la main).
6. **`known_hosts`.** Décidé : celui d'OpenSSH (`~/.ssh/known_hosts`), partagé avec `ssh`. Écarté : un fichier propre à Hold.
7. **F4 sur un fichier distant.** Décidé : renvoyer à chaque enregistrement, demander seulement si le fichier a changé sur le serveur. Écarté : demander à chaque fois.
8. **Voies.** Décidé : une voie par connexion. Écarté : garder la seule voie « réseau » du lot 3 pour tout.
9. ~~**Import.** Décidé : oui par défaut, les connexions FTP de Total Commander (`wcx_ftp.ini`), sans mot de passe, par « Importer depuis Total Commander » dans Paramètres › Connexions.~~ *(Retiré le 2026-12-25 à la demande du propriétaire (décision de coord sur recommandation).)*
10. **Certificats TLS.** Décidé : refuser un certificat invalide, permettre de lui faire confiance après une seconde confirmation, jamais de repli vers FTP en clair. Écarté : refuser toujours.
11. **Secrets partagés.** Décidé : un secret par connexion, même sur le même hôte et le même compte. Écarté : un secret partagé par hôte et compte.
12. **S3 : dates des fichiers.** Décidé (tour 4) : la date du fichier est gardée dans une métadonnée `mtime` (`x-amz-meta-mtime`, secondes depuis 1970 avec décimales, format de rclone), écrite par F5 et F6 vers S3 et **lue seulement quand elle sert**. Le listage (`ListObjectsV2`) ne renvoie pas les métadonnées : le volet montre toujours `LastModified`, la date d'envoi ; `mtime` est lue (un `HeadObject` par objet) pour F3 et les propriétés, pour la comparaison et la synchronisation par date (avec leur progression), et pour la copie de S3 vers un disque, qui rend au fichier sa date. Coût accepté : la colonne Date du volet montre la date d'envoi ; une comparaison par date sur un gros dossier fait une requête facturée par fichier ; changer seulement la date d'un objet demande `CopyObject` sur lui-même. Écarté : lire `mtime` en arrière-plan pour tout le volet ; montrer seulement la date d'envoi.
13. **F6 sans suppression conditionnelle** (SFTP, FTP, S3 sans `If-Match`). Décidé : copier, puis proposer de supprimer les sources par un bouton de la carte, avec la limite écrite. Écarté : les supprimer seules après un contrôle, en acceptant qu'une écriture faite entre le contrôle et la suppression soit perdue.
14. **Anciens fichiers gardés sur SFTP et FTP.** Décidé : toujours garder l'ancien d'un remplacement et le supprimer par un bouton, quitte à laisser des fichiers cachés sur le serveur. Écarté : le supprimer seul après un contrôle, en acceptant qu'une écriture concurrente soit perdue.
15. **Garder un partage SMB ouvert par son adresse ?** Décidé : ne rien proposer ; l'historique, les favoris et l'identifiant retenu par Windows suffisent. Écarté : proposer « Garder comme connexion » comme pour SFTP.
16. **Garder une adresse SFTP, FTP ou S3 tapée.** Décidé : proposer une fois, dans la ligne d'alerte, « Garder … comme connexion ». Écarté : ne rien proposer, ou l'enregistrer d'office.
17. **Identifiants SMB retenus.** Décidé : l'identifiant Windows du serveur, partagé avec l'Explorateur (comme « Mémoriser mes informations »). Écarté : un secret propre à Hold, que l'Explorateur ne voit pas.
18. **Création d'une connexion.** Décidé : le type d'abord (C), puis le formulaire du type. Non retenus : l'adresse d'abord (B), le sélecteur de type en fenêtre modale (A).

## Décisions prises par Ledge

Ajoutées le 2026-12-26. Le plan `docs/plans/2026-12-26-hold-sources-distantes.md` les détaille, et l'ADR 0008 donne les raisons et ce qui est écarté. Chaque PR ajoute les siennes, avec un numéro de son bloc.

19. **Découpage** (confirmé par pilot-lead le 2026-12-26). Quatorze PR au lieu des quatre du « Découpage proposé » : back et front séparés ; le cadre commun coupé en socle, Paramètres › Connexions et barre latérale, juste après SMB ; F4 dans sa propre PR ; une PR de recette à la fin.
20. **SMB** (confirmé par pilot-lead le 2026-12-26). Par l'API de Windows (`WNetAddConnection2W` avec `CONNECT_TEMPORARY`, `NetShareEnum`). Écarté : un client SMB en Rust. La lettre de lecteur : décision 28.
21. **SFTP** (confirmé par pilot-lead le 2026-12-26). `russh` et `russh-sftp` sur `ring`, comme rustyfiles. Écarté : `ssh2`.
22. **S3** (confirmé par pilot-lead le 2026-12-26). `aws-sdk-s3` et `aws-config`, sous trois conditions vérifiées au début de la PR 10 ; sinon un client mince, annoncé avant d'être écrit. Écartés : `rust-s3`, `object_store`.
23. **Les secrets** (confirmé par pilot-lead le 2026-12-26, d'après la décision 3). Dans le Gestionnaire d'identification de Windows, cibles `Hold/<id>/password`, `Hold/<id>/secret-key`, `Hold/<id>/passphrase` ; SMB garde l'identifiant Windows du serveur (décision 17). Écarté : un fichier chiffré par DPAPI.
24. **Hors du fil de la fenêtre** (confirmé par pilot-lead le 2026-12-26). Un runtime `tokio` à deux fils dans la crate `hold-remote`, une tâche par session, une interface bloquante pour `hold-engine`. Écart de forme avec « Ce qui tourne hors du fil de la fenêtre » : une tâche au lieu d'un fil du système, avec la même garantie. Écartés : un fil par session, un processus d'aide.
25. **TLS et FTP** (confirmé par pilot-lead le 2026-12-26). `rustls` et `rustls-platform-verifier` (le magasin de certificats de Windows), enveloppés pour rendre la raison d'un échec et l'empreinte ; FTP par `suppaftp` avec rustls. Écartés : WinINet, `native-tls`.
26. **Empreintes et sondes** (confirmé par pilot-lead le 2026-12-26). Empreintes SSH dans `~/.ssh/known_hosts` (décision 6) ; empreinte d'un certificat de confiance dans la connexion (`trustedCert`) ; ce que Hold sonde dans la connexion (`probed`) ; en mémoire pour une adresse tapée.
27. **Modèle et touches** (confirmé par pilot-lead le 2026-12-26). `Location` distant désigné par l'`id` de connexion ; une voie par connexion (décision 8) ; `connections` dans `settings.json` sans changer `SETTINGS_VERSION`. Les touches entrent dans `docs/shortcuts.md` avec la PR qui les code.
28. **La lettre de lecteur SMB : la case « Reconnecter la lettre à l'ouverture de session » est retirée** (tranché par coord le 2026-12-26, option A recommandée). Écart avec « Secrets », point SMB, de cette spec : la case y demandait `CONNECT_UPDATE_PROFILE`, qui fait écrire par Windows un lecteur réseau persistant dans `HKCU\Network`. Raison : la règle de la propriétaire du 2026-12-25 (« rien dans le registre ni dans le shell, pas de lecteur réseau mappé persistant ») prime sur cette spec du 2026-12-23. La lettre d'une connexion SMB ne vaut que pendant la session de Hold : Hold la crée avec `CONNECT_TEMPORARY` quand il en a besoin et la retire à sa fermeture. Qui veut une lettre permanente la crée dans l'Explorateur (« Connecter un lecteur réseau »). Aucune maquette ne dessinait la case. Écartés : garder la case décochée par défaut (B) ; retirer aussi le champ « Lettre de lecteur » (C).
34. **Le `Location` distant est `remote::RemoteLocation`** (Ledge, dev-rust3, PR 2). `main` n'a pas de type `Location` : l'équivalent est `archive::Place` (disque, archive, résultats). Le socle ajoute `RemoteLocation { kind, connection, path }` dans `hold-core::remote`, sans encore en faire une variante de `Place`. Raison : une variante sans constructeur toucherait les neuf `match` sur `Place` sans rien montrer ; elle entre avec la PR qui ouvre un volet distant. Écarté : `Place::Remote` dès la PR 2. Revenir dessus : ajouter la variante, qui porte un `RemoteLocation`.
35. **`connections` dans `settings.json` : trois clés** (Ledge, dev-rust3, PR 2). `connections`, la liste de la spec (ordre de la fenêtre des lecteurs) ; `connectionGroups`, les groupes dans leur ordre, vides compris ; `nextConnectionId`, le numéro du prochain `c<n>`. Raison : la spec veut une liste ; un groupe vide doit survivre ; un `id` déduit du plus grand redonnerait celui d'une connexion supprimée, donc sa cible `Hold/<id>/…`. Les trois sont absentes tant qu'aucune connexion n'est écrite, et une version d'avant les garde. Écartés : un seul objet `connections: { list, groups, next }` ; l'`id` déduit du plus grand. Revenir dessus : `Book::read` et `Book::write`.
36. **Réparations à la lecture de `connections`** (Ledge, dev-rust3, PR 2). Une entrée sans `id` lisible ou d'un type inconnu est gardée telle quelle, à la fin ; une seconde entrée au même `id` reçoit un `id` neuf ; un nom avec `/ : @` voit ces caractères remplacés par `-`, un nom vide devient son `id`, un nom répété reçoit « (2) » ; un groupe absent de la liste y est ajouté ; `nextConnectionId` passe au-dessus de tout `id` écrit. Raison : un fichier écrit à la main ne doit ni se perdre ni casser l'unicité des noms dont dépendent les adresses. Écarté : refuser tout le fichier. Revenir dessus : `Book::read`.
37. **Espaces au bord d'un nom : retirés, pas refusés** (Ledge, dev-rust3, PR 2). La spec interdit l'espace au début et à la fin sans donner de refus ; « Créer » et « Appliquer » enlèvent ces espaces (même chose pour un groupe). Un nom vide après coup donne « Indiquez un nom. ». Écarté : refuser avec « Un nom de connexion ne peut pas contenir / : @ », qui ne parle pas d'espace. Revenir dessus : `check_name`.
38. **Ordre affiché des connexions** (Ledge, dev-rust3, PR 2). Les connexions sans groupe d'abord, sans titre, puis chaque groupe dans son ordre ; les chiffres 1 à 9 suivent cet ordre. Raison : la spec ne place pas les connexions sans groupe. Écarté : sans groupe à la fin. Revenir dessus : `Book::displayed`, avant la PR 4.
39. **« Dupliquer »** (Ledge, dev-rust3, PR 2). La copie prend tous les champs, un `id` neuf, le nom suivi de « (2) », « (3) »…, et se place juste après l'original. Son secret n'est pas copié (demandé à la première connexion) ; ce que Hold a sondé (`probed`) non plus. Raison : un secret par connexion (décision 11) ; copier un secret, c'est le relire du Gestionnaire. Écarté : copier le secret. Revenir dessus : `Book::duplicate`.
40. **`Alt ↑` et `Alt ↓` restent dans le groupe** (Ledge, dev-rust3, PR 2). Changer de groupe se fait en glissant la ligne ou par le champ « Groupe ». Écarté : passer au groupe voisin au bord. Revenir dessus : `Book::move_by`.
41. **Refus d'un nom de groupe** (Ledge, dev-rust3, PR 2). « Indiquez un nom. » (repris de la spec) et « Un groupe porte déjà ce nom. » (sans casse ; texte de design-ux, 2026-12-26, sur le modèle de la décision 193 du lot 8). Un groupe nommé dans le formulaire qui n'existe pas est créé à la fin. Revenir dessus : `check_group`.
42. **Une seule question de suppression** (Ledge, dev-rust3, PR 2). Paramètres et `Suppr` dans la fenêtre des lecteurs posent la même question, celle de « Changements non appliqués » (« Supprimer vps-prod ? 2 onglets y sont ouverts, 1 copie est en cours. Son mot de passe retenu est effacé. »), et non « Retirer la connexion… » du premier tour. Les phrases vides sont omises ; « Sa clé secrète retenue est effacée. », « Sa phrase de passe retenue est effacée. » pour les autres secrets ; deux secrets sont nommés (« Son mot de passe et sa phrase de passe retenus sont effacés. ») ; « Ses secrets retenus sont effacés. » à partir de trois (textes de design-ux, 2026-12-26). Revenir dessus : `delete_question`.
43. **Le secret dans le Gestionnaire : UTF-16, sans son NUL** (Ledge, dev-rust3, PR 2). `CRED_TYPE_GENERIC`, `CRED_PERSIST_LOCAL_MACHINE`, sans `UserName`. Un secret de plus de 2 560 octets (1 280 caractères UTF-16) est refusé : « Le mot de passe n'a pas pu être retenu : il est trop long pour Windows (1 280 caractères au plus). », dans la ligne d'alerte de la spec (texte de design-ux, 2026-12-26). Effacement de mémoire par `zeroize` (déjà dans `Cargo.lock`), à la main dans `hold-win` pour les tampons de Windows. Écarté : UTF-8. Revenir dessus : `hold-win/src/credentials.rs`.
44. **Un secret que Windows n'efface pas ne retient pas la suppression** (Ledge, dev-rust3, PR 2). La connexion est supprimée ; la ligne d'alerte nomme le secret et dit où il reste : « Le mot de passe retenu n'a pas pu être effacé : Windows a répondu Accès refusé (5). Il reste dans le Gestionnaire d'identification de Windows. » (« La clé secrète retenue », « La phrase de passe retenue », « Les secrets retenus n'ont pas pu être effacés » ; texte de design-ux, 2026-12-26). Raison : même règle que « une erreur du Gestionnaire ne bloque pas ». Écarté : garder la connexion. Revenir dessus : `Book::delete`.
45. **Écriture des adresses** (Ledge, dev-rust3, PR 2). Une connexion enregistrée s'écrit toujours `ftp://nom/…`, même chiffrée (comme `ftp://ovh-perso/www` de la spec) ; `ftps://` se lit comme FTP avec FTPS explicite, pour une adresse tapée. Schémas en minuscules seulement. Un hôte IPv6 s'écrit entre crochets. L'utilisateur va jusqu'au dernier `@` (une adresse de courriel comme utilisateur). Un caractère de contrôle donne « L'adresse contient un caractère invisible (tabulation ou retour à la ligne) : retirez-le. » (texte de design-ux, 2026-12-26 : la cause est presque toujours un collage). Revenir dessus : `remote/address.rs`.
46. **Connexion d'un jour : `t<n>`** (Ledge, dev-rust3, PR 2). L'`id` d'une adresse tapée sans connexion est `t1`, `t2`…, en mémoire, jamais écrit dans `settings.json` ; une entrée `t<n>` dans le fichier n'est pas lue. Écarté : un `c<n>` non enregistré, qui pourrait croiser un `c<n>` futur. Revenir dessus : `ConnectionId`.
47. **Quelle connexion nomme une adresse tapée** (Ledge, dev-rust3, PR 2). `type://x/…` sans utilisateur ni port cherche d'abord un nom de connexion de ce type (sans casse) ; sinon, comme `type://utilisateur@hôte[:port]`, une connexion de même type, hôte (sans casse), port (22 ou 21 par défaut) et utilisateur (tout utilisateur s'il n'est pas tapé). S3 et SMB ne se cherchent que par leur nom. Revenir dessus : `Book::resolve`.
48. **Voies d'une connexion** (Ledge, dev-rust3, PR 2). `Lanes.connections` : une opération à la fois par connexion. Une copie entre une connexion et un disque local tient les deux ; une connexion ne prend pas la voie réseau des chemins UNC. Quand plusieurs voies retiennent une opération, la carte dit le disque, puis le réseau, puis la connexion (« vps-prod, une copie à la fois »). Revenir dessus : `ops/queue.rs`.
49. **« Appliquer » sur une connexion ouverte : toute session en cours garde ses réglages** (Ledge, dev-back, PR 3, comble un trou de la PR 2). Une session en connexion, ouverte, lente ou perdue (qui réessaie) garde les réglages avec lesquels elle a commencé jusqu'à la déconnexion ; « Reconnecter » aussi. Seuls le nom et le groupe la suivent tout de suite, puisqu'ils changent « partout ». La ligne de résultat dit « La session ouverte garde les anciens réglages… » dès qu'une telle session existe et que le changement touche la session. Ce qui s'ouvre après la déconnexion prend les nouveaux réglages. Écarté : ne compter que l'état ouvert (une session qui réessaie repartirait sans le dire avec les anciens réglages). Revenir dessus : `Core::session_takes_names`, `connection_apply`.
50. **Le second compte sur un serveur, refusé à l'enregistrement** (Ledge, dev-back, PR 3). Une connexion SMB avec « Un autre compte » est refusée sous le champ Partage quand une autre connexion SMB avec « Un autre compte » vise le même serveur (sans casse) avec un autre utilisateur (sans casse) : « \\nas a déjà une connexion avec NAS\jdupont : Windows n'accepte qu'un compte par serveur. » Le même utilisateur sur deux partages du serveur est accepté. « Mon compte Windows » n'est pas comparé : le compte de la session ne se lit pas sans Windows, et le conflit éventuel se dit à la connexion (`ERROR_SESSION_CREDENTIAL_CONFLICT`). Écarté : refuser aussi « Mon compte Windows » à côté d'un autre compte (refuserait un cas qui marche quand l'autre compte est celui de la session). Revenir dessus : `Book::second_account`.
51. **Le mot de passe SMB retenu est celui de Windows pour le serveur, aussi depuis le formulaire** (Ledge, dev-back, PR 3, corrige le texte de « Secrets » qui contredisait les décisions 17 et 23). Une connexion SMB n'a pas de cible `Hold/<id>` : « Retenir » écrit l'identifiant Windows du serveur (`CRED_TYPE_DOMAIN_PASSWORD`, cible le nom du serveur tel qu'écrit dans le partage, pour l'utilisateur de la connexion), dans la fenêtre « Se connecter à nas » comme à « Créer » et « Appliquer » du formulaire (`Core::connection_remember`, demandé pour la PR 5). Windows le reprend seul à chaque connexion ; Hold ne le relit pas. « Mon compte Windows » ou un utilisateur vide n'écrivent rien. Un refus de Windows donne la ligne d'alerte « Le mot de passe de nas n'a pas pu être retenu par Windows : … » et n'empêche pas l'enregistrement. Écarté : une cible `Hold/<id>/password` passée à `WNetAddConnection2W` (deux mots de passe pour un même serveur, que l'Explorateur ne voit pas). Revenir dessus : `Core::connection_remember`, `SecretStore::keep_server`.
159. **Un secret retenu ne va qu'à son serveur** (Ledge, dev-rust3, PR 2a, sur constat de review-qa2). Chaque secret retenu porte le serveur pour lequel il a été tapé (`type://utilisateur@hôte:port`, ou la clé d'accès, le service, le point d'accès et la région pour S3), dans le champ `Comment` de l'entrée du Gestionnaire, qui n'est pas un secret. Lu pour un autre serveur (un identifiant redonné après un `settings.json` remis à zéro ou restauré), il est effacé et traité comme absent : Hold le redemande, sans jamais l'envoyer. Une connexion d'un jour (`t<n>`, décision 46) ne retient rien : son secret reste en mémoire, puisque ses identifiants repartent de 1 à chaque lancement. `Secret` n'a plus de `Serialize` : l'écrire par mégarde ne compile pas. Le serveur est comparé tel quel : changer le port, l'utilisateur ou même la casse de l'hôte efface le secret retenu, que Hold redemande (le côté sûr). Windows limite `Comment` à 255 caractères (256 avec le zéro final) : un serveur plus long (un point d'accès S3 très long) y est gardé par son début, `…#` et son empreinte BLAKE3, au lieu de faire échouer l'écriture. Écarté : effacer seulement les cibles d'un nouvel identifiant à la création (ne couvre pas le secret que Windows n'a pas effacé). Revenir dessus : `remember`, `recall`, `SecretStore::get`.
160. **Un mot de passe écrit dans l'adresse est refusé** (Ledge, dev-rust3, PR 2a, sur constat de review-qa2). `sftp://deploy:hunter2@hôte/…` donne « Retirez le mot de passe de l'adresse : Hold le demande à la connexion s'il le faut. » (texte de design-ux, 2026-12-26 : l'action d'abord, et Hold ne le demande pas toujours), pour qu'un mot de passe n'arrive jamais dans le chemin d'un onglet, l'historique, l'instantané ou le journal. Un `:` dans la partie avant le dernier `@` suffit. Écarté : lire ce mot de passe et ne le garder qu'en mémoire (plus de code, et un choix de produit). Revenir dessus : `Address::parse`.
161. **Le carnet vit dans l'état, le magasin des secrets est un service de l'environnement** (Ledge, dev-rust3, PR 2b). `Core` garde le carnet, lu avec `settings.json` et écrit avec lui ; une modification du fichier faite hors de Hold le relit. Les intentions (créer, appliquer, dupliquer, supprimer, ranger, grouper) sont des méthodes de `Core`, qui rendent le refus sous les champs. Le magasin des secrets est donné à `Core` dans `Env`, comme les messages de Windows : le Gestionnaire d'identification sur Windows, un magasin en mémoire pour les tests et Linux. Retenir et effacer un secret se font tout de suite, sous le verrou de l'état : ce sont des appels locaux, sans réseau. Le refus de Windows ne bloque jamais et donne la ligne d'alerte de l'onglet actif. L'instantané porte la liste des connexions et les groupes (`connections`), jamais un secret ; rien ne les montre avant les vues des PR des types. Limite connue : une connexion retirée de `settings.json` hors de Hold laisse ses secrets `Hold/c<n>/…` orphelins dans le Gestionnaire. C'est sans danger, puisqu'un identifiant n'est jamais redonné et que `Comment` lie chaque secret à son serveur ; ils sont à nettoyer plus tard. Écarté : passer chaque secret par un effet traité hors du verrou (un aller-retour de plus pour un appel local, et le secret dans `Effects`). Revenir dessus : `Env::secrets`, `state/connections.rs`.
162. **Le chemin d'un dossier distant nomme la connexion par son identifiant** (Ledge, dev-rust3, PR 2c). Dans un onglet, l'historique et la session, un dossier SFTP, FTP ou S3 a pour chemin `<sftp c1>/var/www`, avec le type, l'identifiant de la connexion et le chemin sur le serveur tel quel, comme les résultats ont `<résultats 3>`. Renommer la connexion ne change donc aucun chemin gardé. L'adresse avec le nom (`sftp://vps-prod/var/www`) n'est que ce que la personne lit et tape. SMB garde ses chemins UNC. Écarté : l'adresse avec le nom comme chemin (cassée par un renommage), et une variante de `PathBuf` propre (tout le code des onglets passe par des chemins). Revenir dessus : `RemoteLocation::to_path`, `from_path`.
163. **Une session par connexion, que l'onglet attend** (Ledge, dev-rust3, PR 2c). Un onglet envoyé vers un dossier distant dont la connexion n'est pas ouverte attend, comme pour « Se connecter à nas » : l'état demande la session à `hold-engine`, qui l'ouvre sur un fil à lui (jamais celui de la fenêtre ni sous le verrou de l'état) et rapporte chaque étape, puis la réponse. Ouverte, le listage part ; un autre onglet ou un autre dossier de la même connexion liste aussitôt. Refusée (« vps-prod.exemple.fr ne répond pas (délai de 15 s dépassé). », « Nom d'hôte introuvable : vps-prd.exemple.fr », l'hôte en Geist Mono), l'onglet revient où il était avec la ligne d'alerte, et la session disparaît. Une réponse d'une tentative plus ancienne est ignorée. Le secret retenu pour le serveur (décision 159) est lu sous le verrou et passe dans la demande, comme le mot de passe d'un compte SMB ; il ne va jamais dans l'instantané. L'instantané porte, par connexion, l'état (en connexion avec l'étape, ouverte, lente, perdue avec ses essais) et ses textes : « Connexion à vps-prod… », « La connexion à vps-prod est perdue. Nouvel essai dans 5 s. » (2 s, 5 s, 15 s ; ensuite « La connexion à vps-prod est perdue. » et « Reconnecter » seul), « · vps-prod répond lentement ». Perdue, les listages attendent son retour. Les essais et leur minutage appartiennent à la session de chaque type, qui rapporte son état ; un refus du serveur (« vps-prod a refusé la connexion : … ») reprend ses mots, sans secret. Un chemin distant tapé ou gardé (`<sftp c1>/…`) n'est lu que si son type est offert. Écarté : se connecter dans le `DirSource` au premier listage (les questions du mot de passe et de l'empreinte ont besoin de l'état). Revenir dessus : `state/sessions.rs`, `Hub::open_session`.
164. **Ce que demande le serveur est une question de la session, pas une fenêtre de l'état** (Ledge, dev-rust3, PR 2c). Le mot de passe, la phrase de passe ou la clé secrète demandés (ou refusés), la première connexion à un hôte et l'empreinte changée sont portés par la session de la connexion, dans l'instantané (`connections.sessions[].question`), avec les textes de la maquette ; la vue y répond par une intention (« Se connecter », « Faire confiance et se connecter », « Remplacer l'empreinte… » puis « Remplacer », « Annuler »), avec la tentative de la question : une réponse à une question plus ancienne est ignorée. Le secret tapé repart vers le serveur et n'est retenu (case cochée, connexion enregistrée) qu'une fois accepté ; il ne va jamais dans l'instantané. Avec l'agent SSH, un mot de passe tapé se retient comme mot de passe du serveur, comme `ssh` se replie. L'empreinte changée se remplace en deux temps, Entrée et Échap ne se connectant pas. Annuler ramène chaque onglet qui attendait là où il était, sans alerte. Écarté : une fenêtre `DialogView` de l'état (elle a déjà 17 constructeurs, et la question appartient à la connexion, que plusieurs onglets peuvent attendre, et non à un onglet). Revenir dessus : `state/sessions.rs` (`remote_submit`, `remote_trust`, `remote_cancel`).
165. **Une adresse tapée sans connexion s'ouvre comme connexion d'un jour** (Ledge, dev-rust3, PR 2c). Tapée dans le volet (Ctrl L, la ligne du chemin, `cd`), une adresse SFTP, FTP ou S3 qui ne nomme aucune connexion enregistrée (ni par son nom, ni par ses hôte, port et utilisateur) s'ouvre aussitôt sous un identifiant `t<n>`, en mémoire jusqu'à la fermeture de Hold, nommée d'après son hôte (ou son bucket), avec ce que dit l'adresse et les valeurs par défaut du formulaire pour le reste : SFTP essaie les clés de l'agent SSH puis demande un mot de passe, comme `ssh` ; `ftp://` est du FTP simple et `ftps://` du FTPS explicite, comme tapé, anonyme sans utilisateur ; S3 est limité au bucket tapé. Retapée, la même adresse reprend la même connexion d'un jour. Une fois sa session ouverte, elle propose une seule fois « Garder backup.exemple.fr comme connexion » (`connections.sessions[].keep`, décision 16) ; le bouton rend « Nouvelle connexion » remplie, à créer dans Paramètres › Connexions, et fermer l'offre ne la fait pas revenir. Une fois gardée, l'adresse ouvre la connexion enregistrée. Jamais pour SMB (décision 15). Plusieurs connexions enregistrées sur le même serveur : l'onglet reste où il est, la liste des candidates vient avec la vue (PR 9). Cette décision suit « Dans le volet » (tour 2, l'adresse ouvre directement) là où « Adresses, noms et identifiants » dit encore « ouvre « Nouvelle connexion » remplie ». Écarté : ouvrir le formulaire avant de se connecter (contraire à la question 16), ou une connexion d'un jour par onglet (le même serveur aurait deux sessions). Revenir dessus : `state/typed.rs`, `Connection::typed`.
166. **Se déconnecter est une intention de l'état, sans touche pour l'instant** (Ledge, dev-rust3, PR 2c). `Core::remote_disconnect` porte sur la connexion du dossier de l'onglet actif : sa session se ferme et chaque onglet ouvert dessus, dans les deux volets, revient au dernier dossier local de son historique, sinon au dossier de l'autre volet, son historique distant gardé ; un onglet verrouillé revient aussi, à sa place, sans ouvrir d'onglet à côté. Avec des copies de cette connexion en cours, la question de la session le demande d'abord (« Se déconnecter de vps-prod », « 2 copies avec vps-prod sont en cours. », « Continuer les copies » par défaut, « Mettre en pause et se déconnecter ») ; mettre en pause ne touche que les copies déjà lancées, celles qui attendent rouvriront la session à leur tour. Pendant la connexion, se déconnecter l'abandonne, comme « Annuler ». Supprimer une connexion renvoie ses onglets de la même façon, et sa question compte maintenant les onglets ouverts dessus. `Ctrl Maj F` et sa ligne de `docs/shortcuts.md` viennent avec la PR 7, qui code la touche ; la reprise des copies à la reconnexion aussi. Écarté : une fenêtre `DialogView` pour la question (même raison que la décision 164). Revenir dessus : `state/sessions.rs` (`remote_disconnect`, `remote_leave`, `tabs_back`).
167. **« Tester » ouvre une session à lui, qui ne demande rien** (Ledge, dev-rust3, PR 2c). `Core::connection_test` envoie à `hold-engine` les champs du formulaire tels quels (non appliqués), avec le secret tapé dans le formulaire, sinon celui retenu pour la connexion enregistrée si le formulaire vise encore son serveur (décision 159) ; un formulaire changé vers un autre serveur n'en reçoit aucun et n'efface rien, l'effacement de la 159 restant réservé à la connexion appliquée ; l'engine ouvre une session à part (jamais celle des onglets), liste le dossier de départ, la ferme, et rapporte le temps pris. L'instantané porte `connections.trial` : « Test… » pendant l'essai (la fenêtre reste utilisable), puis « Connexion réussie en 0,4 s. », ou l'erreur en corail : les refus de la décision 163, le dossier introuvable par son adresse (« Ce dossier n'existe plus : sftp://vps-prod/var/www »), et, puisqu'un test ne pose aucune question, « Mot de passe demandé par vps-prod : indiquez-le ci-dessus pour tester. » (quand le formulaire a le champ : mot de passe, clé secrète S3 ; sinon « Phrase de passe demandée par vps-prod. »), « Mot de passe refusé par vps-prod. », « Première connexion à vps-prod : ouvrez-la dans le volet pour vérifier son empreinte. », « L'empreinte de vps-prod a changé : Hold ne s'est pas connecté. ». Un nouvel essai remplace le précédent ; une réponse ancienne est ignorée ; fermer le formulaire ou changer un champ efface la ligne. Le secret ne va jamais dans l'instantané ; rien n'est retenu. Le détail par type (« 3 buckets visibles, photos-famille accessible. ») vient avec chaque type. Écarté : tester par la session des onglets (un test changerait ce qu'ils voient), ou poser les questions pendant un test (une fenêtre de plus par-dessus Paramètres ; le volet les pose). Revenir dessus : `state/trial.rs`, `RemoteDirs::trial`.
