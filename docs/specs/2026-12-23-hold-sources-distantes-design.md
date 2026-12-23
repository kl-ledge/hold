# Hold : les sources distantes (SMB, S3, SFTP, FTP)

Date : 2026-12-23 · État : maquette et spec à valider par le propriétaire ; les choix marqués **(R)** sont des recommandations, reprises dans « Questions ouvertes » · Spec générale : [`2026-12-21-hold-design.md`](2026-12-21-hold-design.md) · Maquette : [`docs/mockups/sources-distantes/`](../mockups/sources-distantes/)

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

**Où vivent les connexions.** A **(R)** : sous la puce du lecteur, une rubrique CONNEXIONS après LECTEURS dans la même fenêtre (Alt F1, Alt F2). B : un menu de plus sous un bouton « Réseau » de la ligne du chemin. C : une fenêtre de gestion à part, comme celle de Total Commander (Ctrl F). A garde un seul endroit pour choisir « où » ouvrir un volet, comme le bouton de lecteur de Total Commander qui liste aussi le réseau ; B ajoute un bouton ; C ajoute une fenêtre pour un geste fréquent.

**Comment s'écrit un chemin distant.** A **(R)** : une adresse `type://connexion/chemin` (`sftp://vps-prod/var/www/site`, `s3://aws-perso/photos-famille/2026`, `ftp://ovh-perso/www`), où `connexion` est le nom donné ; une connexion d'un jour s'écrit avec l'hôte (`sftp://deploy@203.0.113.10/var`). SMB reste un chemin UNC (`\\nas\photos`). B : l'hôte toujours, sans nom. A donne des chemins courts et stables (historique, favoris, session) même quand l'hôte change ; c'est la forme de rustyfiles et de Total Commander, avec un nom au lieu de l'hôte.

**Où vivent les secrets.** A **(R)** : le Gestionnaire d'identification de Windows (`CredWriteW`, une cible par connexion et par secret : voir « Garanties et cas limites »). B : un fichier chiffré de Hold (DPAPI). C : jamais retenus. A est ce que Windows fait pour ses propres partages ; l'utilisateur les voit et les efface dans le Panneau de configuration.

## Design

### Écrans

| Écran | Fichier |
|---|---|
| Lecteurs et connexions (sombre, clair) | `Connexions.dc.html`, `ConnexionsClair.dc.html` |
| Nouvelle connexion : SMB, S3 (profil AWS), S3 compatible (clés), SFTP (sombre, clair), FTP | `NouvelleSmb`, `NouvelleS3`, `NouvelleS3Compatible`, `NouvelleSftp`, `NouvelleSftpClair`, `NouvelleFtp` |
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
- La dernière ligne, **« Nouvelle connexion… »** (N souligné), ouvre la fenêtre « Nouvelle connexion ».
- Clavier dans la fenêtre : une lettre choisit un lecteur, un chiffre une connexion, ↑ ↓ et Entrée aussi ; **F4** modifie la connexion sous le curseur, **Suppr** la retire (« Retirer la connexion vps-prod ? Son mot de passe retenu est effacé aussi. », boutons « Annuler » et « Retirer ») ; Échap ferme. Ce sont des touches de contexte (règle de `docs/shortcuts.md`).
- Choisir une connexion l'ouvre dans ce volet, à son dossier de départ (dans un nouvel onglet si l'onglet est verrouillé).
- Un partage SMB **avec une lettre** reste un lecteur réseau de LECTEURS (lot 1) ; sans lettre, il est dans CONNEXIONS.
- Les connexions sont aussi des favoris possibles : « Ajouter le dossier courant » marche sur un volet distant et garde l'adresse (`sftp://vps-prod/var/www`).
- **Ctrl L**, `cd` et la destination de F5 acceptent les adresses. Une adresse d'une connexion inconnue (`sftp://deploy@nouveau.exemple.fr/srv`) ouvre « Nouvelle connexion » remplie de ce qu'elle dit.

### Nouvelle connexion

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
| Nouvelle connexion | aucune | `Ctrl N` est pris ; dans la fenêtre des connexions, `N` |
| Dans la fenêtre des connexions : choisir, modifier, retirer | `1`…`9`, `F4`, `Suppr` | touches de contexte |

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

### Identité d'un fichier

Une copie, une reprise, une suppression de source ou un renvoi ne s'appuient que sur une **identité fiable** du fichier, c'est-à-dire une preuve que son contenu n'a pas changé. Taille et date seules n'en sont pas une : un fichier peut changer en gardant les deux.

| Où est le fichier | Identité fiable | Contrôle au moment d'agir |
|---|---|---|
| Disque local (NTFS) | Numéro de fichier, taille, date à 100 ns et numéro du journal des changements (USN) | Hold ouvre le fichier sans partage d'écriture, relit l'identité, puis agit par ce même accès : personne ne peut le changer entre les deux |
| S3 | ETag (et `VersionId` si le bucket garde les versions) | Lectures avec `If-Match` ; écriture et suppression conditionnelles (`If-Match`) quand le service les accepte, sinon relecture de l'ETag juste avant, et la fenêtre de course restante est dite plus bas |
| SFTP | Un hachage du contenu, si le serveur sait le calculer (extension `check-file`) | Hachage recalculé juste avant d'agir |
| SFTP sans `check-file`, FTP | **Aucune** : taille et date seulement | Voir les règles prudentes ci-dessous |
| SMB | Comme le disque local, par Windows (numéro de fichier, taille, date) | Accès sans partage d'écriture, comme le lot 3 |

### Reprise d'une copie

- **Réception depuis S3** : reprise par plage avec `If-Match` sur l'ETag noté au départ ; le service refuse si l'objet a changé, et le fichier recommence.
- **Envoi vers S3** : reprise de l'envoi en morceaux tant que le même `UploadId` existe et que la source locale a la même identité (USN compris).
- **Envoi vers SFTP ou FTP** depuis le disque : la partie déjà écrite est sous un nom temporaire que seul Hold écrit (voir « Noms temporaires ») ; reprise à sa fin si la source locale a la même identité et si la partie écrite a la taille notée. Sinon, elle recommence.
- **Réception depuis SFTP ou FTP** : **jamais de reprise**, faute d'identité fiable de la source ; le fichier recommence depuis le début. La carte le dit : « repris depuis le début ».
- **Vérification** quand un fichier est fini : S3 compare la somme de contrôle que le service rend (CRC ou MD5) ; SFTP avec `check-file` compare les hachages ; ailleurs, la **taille seule** est vérifiée, et Hold ne parle pas de vérification du contenu (la carte dit « copié », jamais « vérifié »).

### Déplacer (F6) et renommer sur S3

- F6 ne supprime une source qu'après sa copie finie, fichier par fichier, comme le lot 3 ; annulé, interrompu ou en erreur, rien n'est supprimé de ce qui n'est pas fini (« 3 éléments non déplacés : la source est gardée »).
- **Juste avant de supprimer** une source, Hold contrôle qu'elle a encore l'identité notée **au départ de sa copie** (tableau ci-dessus). Différente : la source n'est pas supprimée, la carte la nomme (« rapport.pdf a changé pendant la copie : il est gardé »).
- **Source sans identité fiable** (SFTP sans `check-file`, FTP) : F6 copie, puis **ne supprime pas tout seul**. La carte finit par « Copie faite. Les 3 sources sur vps-prod n'ont pas pu être vérifiées. » et un bouton « Supprimer les sources sur vps-prod » qui passe par la fenêtre « Supprimer définitivement » du lot 3 **(R, Question 13)**.
- **Renommer un fichier sur S3** (copie sur le serveur, puis suppression) : la copie porte `x-amz-copy-source-if-match` (l'ETag lu) ; la suppression de l'ancien est conditionnelle à ce même ETag quand le service l'accepte, sinon précédée d'une relecture. L'ancien a changé : il est gardé et la ligne d'alerte le dit ; les deux objets restent.
- Fenêtre de course restante, dite dans la spec et dans les tests : sur un service S3 sans suppression conditionnelle, un objet réécrit entre la relecture et la suppression est perdu. Avec un bucket qui garde les versions, la suppression vise le `VersionId` lu, et ce cas ne se produit pas.

### Remplacer, publier, annuler

| Type | Comment « Remplacer » publie | Ce que l'utilisateur sait |
|---|---|---|
| SMB | Comme le lot 3 sur un partage : nom temporaire, puis remplacement d'un seul coup | L'ancien est perdu (pas de corbeille réseau) |
| SFTP | Écrit sous un nom temporaire à côté, puis `posix-rename` qui remplace d'un seul coup si le serveur l'offre ; sinon renomme l'ancien sous un nom temporaire, place le nouveau, puis supprime l'ancien | L'ancien est perdu une fois le nouveau en place |
| FTP | Même suite que SFTP sans `posix-rename` | Idem |
| S3 | L'écriture d'un objet est d'un seul coup ; avec `If-Match` sur l'ETag vu à la question quand le service l'accepte | L'ancien est perdu, sauf si le bucket garde les versions |

- **Noms temporaires** : `.<nom>.hold-<copie>-<n>` (nouveau) et `.<nom>.hold-<copie>-ancien` (ancien), où `<copie>` est 8 caractères aléatoires propres à cette copie ; Hold ne crée jamais un nom qui existe déjà (création exclusive) et note chaque nom temporaire dans le journal de la copie avant de l'écrire.
- **Destination changée entre la question et la publication** : juste avant de publier, Hold relit l'identité de la destination et la compare à celle qu'il a montrée à la question. Différente : il redemande (« rapport.pdf a changé sur vps-prod depuis la question. »). Sans identité fiable, il compare taille et date et le dit : la fenêtre « Si un fichier existe » montre alors « vps-prod ne permet pas de savoir si un fichier a changé : Hold compare taille et date. »
- **Échec ou coupure pendant la publication** : à la reconnexion, Hold **réconcilie** avant toute autre action sur ce fichier : il liste le nom final et les noms temporaires notés au journal, et en déduit l'état (rien de fait, ancien de côté, nouveau en place). Il ne supprime l'ancien que si le nouveau est en place sous le nom final, avec la taille attendue (et le hachage si le serveur le donne).
  - État reconnu, publication pas faite : l'ancien est remis sous son nom ; la carte dit « rapport.pdf non remplacé : l'ancien est gardé » et propose « Supprimer le fichier temporaire ».
  - État **indéterminé** (noms inattendus, tailles qui ne collent pas) : Hold ne touche plus à rien ; la carte dit « Hold ne sait pas si rapport.pdf a été remplacé sur vps-prod. Les fichiers .rapport.pdf.hold-… sont gardés. » avec « Ouvrir le dossier ».
- **Ctrl Z d'un envoi** : il supprime ce que l'envoi a créé, par la fenêtre « Supprimer définitivement » du lot 3. Un fichier que l'envoi a **remplacé** n'est pas supprimé par Ctrl Z : l'ancien ne peut pas revenir, la fenêtre le dit (« L'ancien rapport.pdf a été remplacé : il ne peut pas revenir. Le nouveau reste. »). Un fichier qui n'a plus l'identité laissée par l'envoi, ou dont l'identité n'est pas fiable et dont taille ou date ont bougé, n'est pas supprimé : il est nommé dans la fenêtre et laissé.

### Tests des garanties

Contre des serveurs en conteneurs et MinIO, avec un mandataire réseau qui coupe à la demande : source changée **à taille et date égales** pendant une coupure (reprise refusée, F6 ne supprime pas) ; source changée entre la fin de la copie et sa suppression ; destination changée entre la question et la publication ; coupure avant, pendant et après chaque renommage de la publication (réconciliation, état indéterminé) ; renommage S3 avec l'ancien réécrit entre copie et suppression ; deux copies qui visent le même nom.

### Secrets

- Chaque connexion a un `id` stable (créé une fois, jamais réutilisé). Chaque secret a sa propre cible dans le Gestionnaire : `Hold/<id>/password`, `Hold/<id>/secret-key`, `Hold/<id>/passphrase`. Deux connexions sur le même hôte et le même compte ont donc chacune leur secret ; rien n'est partagé **(R)**.
- Modifier une connexion garde ses cibles ; changer le mot de passe réécrit la sienne seulement. Retirer une connexion efface ses cibles, et elles seules.
- Une erreur du Gestionnaire (plein, refus, profil itinérant indisponible) ne bloque pas : la connexion s'ouvre avec le secret tapé, gardé en mémoire, et la ligne d'alerte dit « Le mot de passe n'a pas pu être retenu : Windows a répondu … ». Une cible illisible au démarrage fait redemander le secret.
- **SMB** : Hold retient lui-même le mot de passe dans sa cible, avec ou sans lettre, et le passe à `WNetAddConnection2W` à chaque connexion. Avec une lettre, la lettre n'est recréée par Windows au démarrage que si l'utilisateur coche « Reconnecter la lettre à l'ouverture de session » (`CONNECT_UPDATE_PROFILE`) ; sinon Hold la recrée quand il en a besoin.
- Tests : secrets de deux connexions au même hôte indépendants ; retrait de l'une sans toucher l'autre ; redémarrage de Hold et de Windows avec et sans « Retenir », avec et sans lettre SMB.

### Adresses, noms et identifiants

- Dans l'état, les favoris, l'historique, la session, les onglets et la file, une source distante est désignée par `id` de connexion et chemin, jamais par son nom. L'adresse `sftp://vps-prod/…` n'est qu'une **écriture** pour l'utilisateur.
- Renommer une connexion change ce qu'on voit partout (onglets, favoris, titres) sans rien casser. La retirer laisse les favoris qui la visent, grisés, avec l'info-bulle « Connexion retirée » ; les onglets ouverts dessus retournent à leur dernier dossier local.
- Un nom est unique sans casse, et ne contient ni `/`, ni `:`, ni `@`, ni espace au début ou à la fin (refus « Ce nom est déjà pris. », « Un nom de connexion ne peut pas contenir / : @ »).
- Lire une adresse tapée : `type://nom/chemin` cherche le nom parmi les connexions de ce type ; `type://utilisateur@hôte[:port]/chemin` cherche une connexion de mêmes hôte, port et utilisateur, et ouvre « Nouvelle connexion » remplie s'il n'y en a pas, ou la liste des candidates s'il y en a plusieurs. Après `type://nom/`, le chemin est pris **tel quel**, sans aucun décodage : `%20` reste les trois caractères `%20`, une espace s'écrit comme une espace. Un chemin s'écrit donc et se relit à l'identique (aller-retour). Un caractère de contrôle n'est pas tapable ; une clé S3 qui en contient s'ouvre par la liste, pas par une adresse.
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
- Un préfixe (`photos/`) est un dossier. Un objet de clé `photos/` **vide** est un marqueur : il n'est pas montré, il fait seulement exister le dossier vide. Un objet `photos/` **non vide** est montré dans le dossier comme un fichier nommé « (objet photos/) », avec sa taille ; copié vers le disque, il devient le fichier `photos\_objet-dossier-s3` ; copié vers S3, il redevient l'objet `photos/` **(R)**.
- Un objet `photos` sans barre et un préfixe `photos/` qui coexistent sont deux lignes : le dossier et le fichier, comme dans la console S3. Copiés ensemble vers le disque, ils donnent un conflit de noms du lot 3.
- Supprimer un dossier supprime les objets du préfixe, son marqueur et son objet non vide, tous nommés dans la confirmation (« dont l'objet photos/ de 12 Ko »), et rien d'autre (pas l'objet `photos` voisin).
- **Liste incomplète** : une page refusée au milieu laisse ce qui est lu, avec « Lecture incomplète : accès refusé à une partie de ce dossier. » Toute opération **récursive** (F8, F6, taille d'un dossier, copie de dossier) énumère d'abord tout ce qu'elle va toucher, sous-dossiers compris :
  - F8 et F6 : si une partie ne peut pas être listée, l'opération est refusée avant d'avoir rien supprimé : « Une partie de photos/ ne peut pas être lue : rien n'est supprimé. »
  - Copie (F5) : elle copie ce qui est lisible, puis la carte dit « Copie incomplète : 2 parties de photos/ n'ont pas pu être lues » avec leur liste.
  - Taille : « au moins 1,2 Go ».
- Tests contre MinIO : compte limité à un bucket, objet et préfixe de même nom, marqueur seul, objet `photos/` non vide copié dans les deux sens, liste refusée dans un sous-dossier avant F8, F6 et F5.

### Certificats TLS (FTPS, S3)

- Les certificats sont vérifiés par le magasin de certificats de Windows : nom, date, autorité. Aucune exception enregistrée par défaut.
- En cas d'échec, la connexion n'a pas lieu et une fenêtre « Le certificat de ftp.exemple.fr n'est pas valide » dit pourquoi (« expiré le 12/11/2026 », « émis pour *.autre.fr », « autorité inconnue ») avec l'empreinte SHA-256 ; boutons « Ne pas se connecter » (par défaut) et « Faire confiance à ce certificat… » (seconde confirmation, comme l'empreinte SSH). Une confiance ainsi donnée est notée dans la connexion (empreinte du certificat) et redemandée s'il change **(R)**.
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
- **Journal d'édition** : `%LOCALAPPDATA%\Hold\edition.json`, écrit sur disque (écriture dans un fichier à côté, vidage, puis remplacement d'un seul coup) **avant** d'ouvrir l'éditeur. Pour chaque fichier : connexion (`id`), chemin distant, identité distante à la réception, chemin local, hachage SHA-256 et taille de la copie à la réception, puis, à chaque renvoi, l'état (`à renvoyer`, `renvoi en cours`, `renvoyé`) avec le hachage envoyé et l'identité distante obtenue.
- **Ce qui est effacé** : une copie d'édition n'est effacée que si le journal dit `renvoyé` et que son hachage est celui du dernier renvoi, ou s'il dit qu'elle n'a jamais changé et que son hachage est celui de la réception. **Dans tout autre cas**, y compris une entrée illisible, un fichier verrouillé par l'éditeur ou un hachage qui ne correspond à rien, elle est **gardée**.
- **À la fermeture** : si une copie a changé sans être renvoyée, Hold demande : « nginx.conf modifié n'a pas été renvoyé à vps-prod. » ; « Renvoyer » (par défaut), « Garder la copie », « Abandonner les changements » (confirmation).
- **Après un plantage** : au lancement suivant, avant tout nettoyage, Hold lit le journal et montre la fenêtre « Modifications non renvoyées » pour chaque copie gardée par la règle ci-dessus : fichier, connexion, chemin distant, heure de la dernière modification ; un état `renvoi en cours` dit « Le renvoi a peut-être eu lieu : comparez avant de renvoyer. » Boutons « Renvoyer… » (par défaut, passe par la vérification du serveur ci-dessous), « Ouvrir la copie », « Garder pour plus tard » ; « Abandonner » à gauche, avec confirmation. Rien n'est effacé sans un de ces choix.
- **Enregistrements rapides** : un seul renvoi à la fois par fichier ; un enregistrement pendant un renvoi attend sa fin, et seul le dernier état part. Pendant une coupure, les renvois attendent (« en pause : connexion perdue ») et partent au retour, avec la vérification ci-dessous.
- **Changement sur le serveur** : avant chaque renvoi, Hold compare le fichier distant à l'identité notée à la réception ou au dernier renvoi.
  - Identité fiable (S3, SFTP avec `check-file`) : même identité → renvoi sans question, publié avec `If-Match` sur S3 quand le service l'accepte.
  - Sans identité fiable mais fichier de 16 Mo au plus : Hold relit le fichier distant et compare son hachage SHA-256 à celui noté ; même contenu → renvoi sans question.
  - Sans identité fiable et plus de 16 Mo (FTP, SFTP sans `check-file`) : Hold **demande à chaque renvoi** : « Hold ne peut pas savoir si nginx.conf a changé sur vps-prod. » ; « Renvoyer », « Garder les deux », « Annuler ».
  - Changé : « nginx.conf a changé sur vps-prod depuis que vous l'avez ouvert. » ; « Remplacer quand même », « Garder les deux » (renvoie `nginx (2).conf`), « Annuler » (par défaut).
  - La publication suit « Remplacer, publier, annuler » : nom temporaire, relecture de taille et date juste avant de renommer, réconciliation après une coupure.
- Tests : plantage simulé après la réception, après l'écriture du journal, pendant l'enregistrement de l'éditeur, pendant le renvoi, entre le renvoi et la mise à jour du journal ; à chaque fois, la copie modifiée est retrouvée et rien n'est effacé.

## Architecture

- **hold-core** : `Location` distant (type, connexion, chemin) à côté du disque et de l'archive ; lecture et écriture des adresses ; la liste `connections` et ses migrations ; ce que chaque type permet et les textes des refus ; les voies par connexion ; les états de connexion et les questions.
- **hold-remote** (nouvelle crate, testée sous Linux contre des serveurs de test) : SFTP adapté de `rf-win/src/sftp.rs` et `remote.rs` (avec leur mention MIT) ; FTP et FTPS ; S3.
- **hold-engine** : les sessions, les canaux, le listage par `DirSource`, les transferts dans la file du lot 3, la reprise.
- **hold-win** : `WNetAddConnection2W`, `NetShareEnum` (de `rf-win/src/network.rs`), le Gestionnaire d'identification (`CredReadW`, `CredWriteW`, `CredDeleteW`), le lancement de `ssh` dans le Terminal.
- **L'application** : la rubrique CONNEXIONS, la fenêtre « Nouvelle connexion », les fenêtres de mot de passe et d'empreinte, les états du volet.
- Un **ADR 0008** choisit les bibliothèques : SFTP (`russh` comme rustyfiles), FTPS (WinINet ne le fait pas : une bibliothèque Rust à choisir), S3 (SDK d'AWS ou plus léger), et leur poids sur la taille de `hold.exe`. Aucune n'est vérifiée ici.

## Découpage proposé

En PR empilées, comme le lot 4 **(R)** :

1. Le cadre commun : `connections`, la rubrique CONNEXIONS, « Nouvelle connexion », les adresses, le Gestionnaire d'identification, les états du volet ; **SMB** avec un autre compte (Windows fait le reste).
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

## Questions ouvertes

1. **Le lot.** La feuille de route met FTP et SFTP au lot 8. Recommandé : en faire un lot à part, juste après le lot 4, découpé en quatre PR (SMB d'abord). Ou le laisser au lot 8.
2. **Où vivent les connexions.** Recommandé : sous la puce du lecteur, avec les lecteurs (approche A). Ou un bouton « Réseau », ou une fenêtre à part.
3. **Les secrets.** Recommandé : le Gestionnaire d'identification de Windows, case « Retenir » cochée par défaut. Ou décochée par défaut, ou jamais retenus.
4. **Ctrl F.** Total Commander s'en sert pour se connecter ; Hold pour la recherche (lot 5). Recommandé : garder la recherche, se connecter par Alt F1 et Alt F2, et `Ctrl Maj F` pour se déconnecter comme Total Commander.
5. **Empreinte changée.** Recommandé : refuser par défaut, permettre de remplacer après une seconde confirmation. Ou refuser toujours, comme rustyfiles (il faut alors éditer `known_hosts` à la main).
6. **`known_hosts`.** Recommandé : celui d'OpenSSH (`~/.ssh/known_hosts`), partagé avec `ssh`. Ou un fichier propre à Hold.
7. **F4 sur un fichier distant.** Recommandé : renvoyer à chaque enregistrement, demander seulement si le fichier a changé sur le serveur. Ou demander à chaque fois.
8. **Voies.** Recommandé : une voie par connexion. Ou garder la seule voie « réseau » du lot 3 pour tout.
9. **Import.** Reprendre les connexions FTP de Total Commander (`wcx_ftp.ini`) avec l'import du lot 6, sans leurs mots de passe ?
10. **Certificats TLS.** Recommandé : refuser un certificat invalide, permettre de lui faire confiance après une seconde confirmation, jamais de repli vers FTP en clair. Ou refuser toujours.
11. **Secrets partagés.** Recommandé : un secret par connexion, même sur le même hôte et le même compte. Ou un secret partagé par hôte et compte.
12. **S3 : dates.** Garder la date d'un fichier dans une métadonnée `mtime` (comme rclone), ou montrer seulement la date d'envoi ?
13. **F6 depuis SFTP ou FTP sans hachage.** Recommandé : copier, puis proposer de supprimer les sources par un bouton sur la carte. Ou les supprimer seules si taille et date n'ont pas bougé (plus rapide, moins sûr).
