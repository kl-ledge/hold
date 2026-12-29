# ADR 0008 : les sources distantes par Windows pour SMB, par des crates Rust pour SFTP, S3 et FTP

Date : 2026-12-26 · État : proposé

## Contexte

Les sources distantes ouvrent un partage SMB, un serveur SFTP, un bucket S3 (ou compatible) ou un serveur FTP/FTPS comme un dossier (`docs/specs/2026-12-23-hold-sources-distantes-design.md`, plan `docs/plans/2026-12-26-hold-sources-distantes.md`). Il faut choisir comment parler à chaque serveur, où faire tourner ces échanges sans bloquer la fenêtre, comment vérifier TLS et où garder les secrets et les empreintes.

Les choix ci-dessous sont ceux du plan (« Laissé à l'équipe », choix 1 à 7), confirmés par pilot-lead le 2026-12-26. Les versions ont été lues sur crates.io le 2026-12-26 (`cargo search`). Ce qui n'est pas encore mesuré est marqué **à confirmer** : la PR qui ajoute la crate y note la version retenue et le poids mesuré sur `hold.exe`.

## Décision

### SMB : l'API de Windows

- Chemins UNC, `WNetAddConnection2W` avec `CONNECT_TEMPORARY`, `WNetCancelConnection2W` à la fermeture, `NetShareEnum`. `hold-win/src/accounts.rs` et `shares.rs` le font déjà.
- Jamais `CONNECT_UPDATE_PROFILE` : Hold n'écrit aucun lecteur persistant (voir « La lettre de lecteur SMB »).
- Raisons : l'identifiant du serveur est partagé avec l'Explorateur (décision 17 du propriétaire) ; Kerberos, NTLM, la signature, DFS et le chiffrement SMB 3 viennent de Windows ; la copie et la suppression conditionnelles du lot 3 marchent telles quelles ; rien de plus à compiler.
- Écarté : la crate `smb` (0.13, Rust pur). Jeune, elle doublerait l'authentification de Windows et ne donnerait pas les poignées NTFS dont dépend « contrôler, puis agir ».
- Conséquence : SMB ne se teste que sous Windows.

### SFTP : `russh` et `russh-sftp`

- `russh` 0.66 sans les fonctions par défaut, avec `ring`, comme rustyfiles (dont le code est recopié selon l'ADR 0002) ; `russh-sftp` 4.0.0. Passage à la dernière version (0.67.1 sur crates.io) dans la même PR si les tests passent.
- Raisons : Rust pur ; `ring` est déjà dans `Cargo.lock` par `rustls` ; ni CMake ni NASM (le défaut `aws-lc-rs` en demande) ; 1 100 lignes déjà éprouvées.
- Écarté : `ssh2` (libssh2 en C, OpenSSL sous Windows), une chaîne C à construire sous MSVC.
- **À confirmer dans la PR 7 :**
  - `russh-sftp` expose les extensions `check-file` et `statvfs@openssh.com` (espace libre de la puce) ;
  - l'agent OpenSSH de Windows (`\\.\pipe\openssh-ssh-agent`) marche comme dans rustyfiles ;
  - version retenue et poids sur `hold.exe`.
- **Constaté dans la PR 7 (2026-12-27) :**
  - retenus : `russh` **0.67.1** (sans les fonctions par défaut : `ring`, AES-CTR et AES-GCM, ECDH et ML-KEM, clés ECDSA et RSA, clés chiffrées, SHA-1 pour les vieux serveurs) et `russh-sftp` **4.0.0** ; les tests passent avec 0.67.1, 0.66 n'a pas été gardée. Ils ajoutent 76 crates à `Cargo.lock`, toutes de licences permises par `deny.toml` ;
  - `russh-sftp` n'expose pas `check-file` en propre : Hold l'envoie par sa requête `extended` (« check-file-name », SHA-256) et lit la réponse lui-même. `statvfs@openssh.com` est exposé. OpenSSH (atmoz/sftp, `tools/remote-test`) a `statvfs` mais pas `check-file` : sans lui, un envoi coupé repart du début (« repris depuis le début »), jamais d'une reprise non vérifiée ;
  - le renommage simple d'OpenSSH refuse un nom pris : le sondage par connexion se fait dans le dossier du premier renommage (le dossier personnel d'un compte chrooté n'est pas inscriptible) ; `posix-rename@openssh.com`, qui remplace, n'est jamais appelé ;
  - **poids sur `hold.exe` : non mesuré.** Il ne se mesure qu'en construisant `hold.exe` sous Windows, et l'application ne dépend pas encore de `hold-remote` (la PR 7 est inerte) : le poids arrivera avec la PR qui l'y branche (PR 9, qui met SFTP dans `offered_kinds`), mesuré par sa construction `ci-windows` ;
  - **non vérifié ici :** l'agent OpenSSH de Windows (`\\.\pipe\openssh-ssh-agent`), faute de Windows sur la machine de l'équipe ; `ci-windows` compile ce chemin, la recette l'essaie.

### S3 : le SDK d'AWS

- `aws-sdk-s3` (1.167.0 sur crates.io) et `aws-config`, client HTTP sur `rustls` avec `ring`, vérification TLS ci-dessous.
- Raisons : la spec demande `If-Match` sur `PutObject` et `DeleteObject`, `x-amz-copy-source-if-match`, `Range` avec `If-Match`, la reprise par `UploadId` et `ListParts`, les sommes de contrôle du service et `GetBucketVersioning` ; le SDK les porte tous. `aws-config` lit tous les profils de `%USERPROFILE%\.aws` (clés, SSO, rôle, `credential_process`) sans que Hold copie une clé.
- Écartés : `rust-s3` (0.39.1 : en-têtes conditionnels et reprise mal couverts, pas de SSO) ; `object_store` (0.14.3 : pas de liste des buckets ni de suppression conditionnelle, et son abstraction cache les en-têtes dont dépendent les garanties).
- **À confirmer au début de la PR 10 :**
  - le SDK se construit sans `aws-lc-rs` ;
  - il accepte un connecteur HTTP fourni par Hold (vérificateur de Windows, certificat de confiance) ;
  - il ajoute moins de 6 Mo à `hold.exe`.
- **Repli** si l'un des trois manque : un client mince sur `reqwest` (déjà dans `Cargo.lock`), la signature par `aws-sigv4` et `quick-xml`, avec les profils à clés et `credential_process` seulement. Il est annoncé à pilot-lead avant d'être écrit, et cet ADR est alors mis à jour.
- **Changé avant la PR 10 (choix du propriétaire, 2026-12-27) :** le SDK et les sessions S3 tournent dans un programme à part, `hold-s3.exe`, posé à côté de `hold.exe` ; `hold.exe` ne lie pas le SDK. Voir « Le compagnon S3 ». Dans la v0.9.12, l'installeur pose toujours `hold-s3.exe` avec `hold.exe`, sans case ni écran (décision du 2026-12-28) ; sans lui, une connexion S3 dit que le composant est absent (`Refusal::ComponentMissing`) et rien ne démarre.
- **Constaté dans la PR 10 (2026-12-28) :**
  - sans `aws-lc-rs` : vrai. Le SDK est pris sans ses fonctions par défaut (son client HTTPS par défaut est sur `aws-lc-rs`), avec `hyper-rustls` sur `ring` ; aucune crate `aws-lc` dans `Cargo.lock` ;
  - le connecteur HTTP de Hold : vrai. `crates/hold-s3/src/https.rs` donne au SDK un connecteur dont les certificats sont vérifiés par `hold_remote::tls` (vérificateur de Windows, certificat de confiance par son empreinte), comme FTPS ;
  - le proxy (2026-12-29) : le connecteur et la recherche de la région d'un bucket passent par celui de `HTTPS_PROXY` (sinon `ALL_PROXY`), sauf pour les hôtes de `NO_PROXY`, comme l'AWS CLI (`crates/hold-remote/src/proxy.rs`). Le PC lui-même et les adresses `http://` restent joints directement. Seul un proxy `http://` est pris ; les réglages de proxy de Windows et son script automatique (PAC) ne sont pas lus ;
  - retenus : `aws-sdk-s3` **1.167.0** et `aws-config` **1.15.0** ;
  - le poids : il ne porte plus sur `hold.exe`, qui ne lie pas le SDK, mais sur `hold-s3.exe`. Mesuré le 2026-12-28 sur ce PC par une construction release comme `release.yml` (sans la clé de mise à jour), chaque arbre dans son propre dossier cible : `cargo build --release --locked -p hold-mcp -p hold-s3`, puis, dans `apps/hold`, `pnpm exec tauri build --bundles nsis --config src-tauri/tauri.bundle.conf.json`. Sans S3, sur `main` `350e1049` ; avec S3, sur la tête de la PR 10 `21f6618d` et l'empaquetage de `hold-s3.exe` au-dessus :
    - **`hold-s3.exe` : 13,49 Mio** (14 145 024 octets), au-delà des 6 Mo prévus pour `hold.exe`, mais dans un programme à part ;
    - `hold.exe` : 39 325 184 octets sans S3, 39 122 432 avec. S3 ne lui ajoute rien de mesurable : les 198 Kio de moins viennent des autres changements de la PR, que ce relevé ne sépare pas ;
    - l'installeur NSIS : de 11 359 940 à 14 973 513 octets (+3,45 Mio), `hold-s3.exe` compressé.

### FTP et FTPS : `suppaftp`

- `suppaftp` 13.1.0, avec ses fonctions `rustls`. Jamais de repli de FTPS vers FTP en clair (décision 10 du propriétaire).
- Écarté : WinINet (pas de FTPS, pas de tests sous Linux).
- **À confirmer au début de la PR 12 :** la version asynchrone, sur le runtime ci-dessous, si elle accepte une `ClientConfig` fournie par Hold ; sinon la version synchrone sur un fil du moteur. Version retenue et poids sur `hold.exe`.
- **Confirmé par la PR 12 (2026-12-27) :**
  - retenu : `suppaftp` **13.1.0**, sa version **asynchrone** sur le runtime ci-dessous, sans les fonctions par défaut, avec `tokio` et `tokio-rustls-ring` (`ring`, jamais `aws-lc-rs`). `into_secure` prend un `TlsConnector` construit sur une `rustls::ClientConfig` fournie par Hold : FTPS passera par la vérification TLS commune, sans vérification propre au FTP. FTPS implicite demandera aussi la fonction `deprecated` de la crate (`connect_secure_implicit_with_stream`) ;
  - il ajoute 5 crates à `Cargo.lock` (`suppaftp`, `lazy-regex` et sa macro, `pin-project` et sa macro), sous licence MIT ou Apache-2.0, permises par `deny.toml` ;
  - Hold lit `MLSD` lui-même (le lecteur de la crate refuse `type=OS.unix=slink`) et n'utilise celui de la crate que pour `LIST` ;
  - **poids sur `hold.exe` : +1,33 Mio** (1 397 248 octets, de 33 389 056 à 34 786 304), sous la limite de 6 Mo. Mesuré le 2026-12-27 sur ce PC par `tools/win/hold-build cargo build --release -p hold` (profil `release` du dépôt : `lto = "thin"`, `strip`), deux fois depuis le même arbre : tel quel, puis avec `hold-remote` relié à l'application par un appel à `Ftp::connect` gardé par `black_box`. Ce relais n'a pas été commité : l'application ne dépend pas encore de `hold-remote`. Le chiffre compte tout ce que FTP apporte et que `hold.exe` n'avait pas (`suppaftp`, le module `ftp`, `rustls` et `ring` côté client, le runtime de `hold-remote`), sans SFTP ni S3.

### Le compagnon S3 : `hold-s3.exe` et son protocole

- `hold.exe` démarre `hold-s3.exe` à la première connexion S3 : le programme est cherché à côté de `hold.exe`, lancé sans console (`CREATE_NO_WINDOW`), sa sortie d'erreur jetée. S'il meurt, la connexion suivante le relance. `hold_remote::companion::Companion` est la `RemoteSource` de `hold.exe` pour S3 : les sessions sont celles du programme, portées par le protocole.
- Le protocole (`hold_remote::companion::wire`) passe par l'entrée et la sortie standard du programme. Chaque trame est une ligne JSON, suivie, quand elle l'annonce, d'un morceau de fichier brut (256 Kio au plus). Chaque requête a son numéro, que portent ses réponses, ses morceaux et leurs accusés. Huit morceaux au plus partent devant leurs accusés, dans les deux sens : aucun côté n'en garde beaucoup en mémoire, et un fichier lent n'arrête pas les autres.
- Sa version, `wire::VERSION`, est **3**. Les versions 1 et 2 n'ont jamais été livrées : la 2 est montée avec Maj F5 sur S3 (`Duplicate`) et la reprise des envois, la 3 avec la trame `Alive`. `hold.exe` envoie `Hello` avec sa version, et le programme répond `Hi` avec la sienne : un programme d'une autre version n'est pas utilisé. Sans réponse à `Hello` en 5 s, le composant est muet (`Refusal::ComponentSilent`). Une requête sans trame pendant 60 s fait tenir le programme pour perdu : les délais du service (20 s par requête) tiennent dedans, et une requête longue envoie `Alive` toutes les 15 s.
- Le seul secret du protocole est la clé secrète que porte `Connect`, sur le tube entre les deux programmes : jamais en ligne de commande, dans un fichier ou un journal.

### TLS : `rustls` et le vérificateur de Windows

- `rustls` 0.23 avec `ring`, et `rustls-platform-verifier` 0.7, tous deux déjà dans `Cargo.lock` par `tauri-plugin-updater` : nom, date et autorité vérifiés par le magasin de certificats de Windows.
- Hold enveloppe ce vérificateur. En cas d'échec, il rend la raison (« expiré le… », « émis pour… », « autorité inconnue ») et l'empreinte SHA-256 du certificat. Un certificat de confiance n'est accepté que si son empreinte est celle notée dans la connexion.
- FTPS est en TLS 1.2 seul (`tls::config_tls12`) : les connexions des fichiers reprennent la session TLS de la connexion de contrôle, ce que `proftpd` et `vsftpd` exigent par défaut, et `rustls` ne sert chaque ticket TLS 1.3 qu'une fois (le troisième transfert était refusé). S3 garde les versions par défaut. Un serveur FTPS en TLS 1.3 seul serait refusé.
- Écarté : `native-tls` (Schannel). Il vérifie aussi par Windows, mais rend mal la raison d'un échec et ne permet pas d'accepter un seul certificat par son empreinte.

### Le runtime : `tokio` dans `hold-remote`, sans processus d'aide

- Une nouvelle crate `hold-remote` démarre, à la première connexion distante, un runtime `tokio` à deux fils de travail (`tokio` est déjà dans l'espace de travail pour `hold-mcp`). Chaque session est une tâche qui possède la connexion, avec un canal pour le listage et un pour les transferts.
- `hold-remote` présente une interface **bloquante** à `hold-engine` (`block_on` depuis un fil du moteur, jamais depuis le fil de la fenêtre). Ni `hold-engine` ni `hold-core` ne deviennent `async`.
- SMB n'utilise pas ce runtime : il reste en Win32 synchrone sur les fils du moteur.
- Écart de forme avec la spec (« une session par connexion, sur son propre fil ») : une tâche au lieu d'un fil du système. La garantie est la même : un serveur muet ne retient que sa tâche, et les délais s'appliquent par session.
- Écartés : un fil du système par session (`russh` et le SDK d'AWS sont asynchrones : il faudrait un runtime par fil) ; un processus d'aide comme `--convert-helper` (rien de natif qui puisse planter, et les secrets passeraient d'un processus à l'autre).
- **Revu pour S3 (choix du propriétaire, 2026-12-27) :** S3 tourne dans un programme à part, `hold-s3.exe` (« Le compagnon S3 »), pour que `hold.exe` ne porte pas le SDK. La clé secrète passe donc d'un processus à l'autre, sur le tube entre les deux seulement. `hold-s3.exe` fait tourner le même runtime de `hold-remote`. SMB, SFTP et FTP restent dans `hold.exe`.

### Les secrets : le Gestionnaire d'identification de Windows

- Décision 3 du propriétaire. `CredWriteW`, `CredReadW`, `CredDeleteW`, type `CRED_TYPE_GENERIC`, persistance `CRED_PERSIST_LOCAL_MACHINE`.
- Cibles : `Hold/<id>/password`, `Hold/<id>/secret-key`, `Hold/<id>/passphrase`, où `<id>` est l'identifiant stable de la connexion, jamais son nom.
- SMB garde son exception : l'identifiant Windows du serveur (`CRED_TYPE_DOMAIN_PASSWORD`), déjà écrit par `accounts.rs` (décision 17).
- Dans le code, un type `Secret` dont `Debug` et `Serialize` écrivent `•••`, effacé de la mémoire à sa sortie. Il ne passe jamais dans l'instantané ni dans `settings.json`.
- Sous Linux, le magasin est un trait de `hold-core` avec un double en mémoire pour les tests.
- Écarté : un fichier chiffré par DPAPI, que l'utilisateur ne voit pas dans Windows et ne peut pas effacer sans Hold.

### Les empreintes et ce que Hold apprend d'un serveur

- Empreinte d'hôte SSH : `~/.ssh/known_hosts` d'OpenSSH, lu et écrit comme `ssh` (décision 6 du propriétaire). Écriture par fichier à côté puis remplacement d'un coup ; les lignes hachées (`|1|…`) se lisent.
- Certificat TLS de confiance : son empreinte SHA-256 dans la connexion (`settings.json`, clé `trustedCert`). Une empreinte n'est pas un secret.
- Ce que Hold sonde au premier usage (S3 accepte `If-Match`, le serveur refuse d'écraser au renommage, version annoncée) : dans la connexion, clé `probed`.
- Précisé le 2026-12-28 : le refus d'écraser au renommage se sonde à la première copie vers la connexion (fenêtre Copier ou Déplacer vers ce serveur, sinon premier conflit), dans le dossier de destination. Jamais en parcourant un serveur, puisque la sonde y écrit deux noms de test.
- Pour une adresse tapée sans connexion : tout cela reste en mémoire jusqu'à la fermeture de Hold.

### Les bastions SSH (2026-12-29)

Spec : [`2026-12-29-hold-bastions-design.md`](../specs/2026-12-29-hold-bastions-design.md).

- **Une liste à part** (`bastions` dans `settings.json`), et non une connexion SFTP qui en servirait une autre : un bastion ne s'ouvre pas en dossier. La connexion le désigne par `bastion`, champ commun à tous les types, que tous lisent sauf SMB. Un seul endroit (`hold_core::remote::route`) décide du chemin, et aucun bastion choisi, disparu ou en échec ne devient une connexion directe.
- **Une session de bastion par connexion** (`hold_remote::bastion::Gate`), ouverte et fermée avec celle du serveur, sans partage entre connexions. Le bastion rend un flux `direct-tcpip` ; `sftp` le prend à la place de la connexion TCP. Aucune dépendance nouvelle : `russh` ouvre ce canal.
- **Le nom du serveur est résolu par le bastion**, jamais par le PC.
- **Le secret est lié à son bastion** : celui du bastion à l'adresse du bastion, celui du serveur à son adresse et à celle du bastion (décision 159). Sans bastion, les secrets déjà retenus restent valables.
- **Exception à la décision 167 :** « Tester » un bastion peut demander (empreinte à vérifier, phrase de passe, mot de passe). Un bastion ne s'ouvre jamais dans un volet, où ces questions se posent d'habitude.
- **Limites acceptées :** `ProxyJump` n'est pas lu sous `Match` ni dans un `Include` (le lecteur de `~/.ssh/config` ne les lit pas), et ces hôtes restent joints en direct comme avant ; un seul bastion, sans chaîne ; aucune authentification `keyboard-interactive`, ni clé puis mot de passe. Le terminal ne peut pas recevoir une clé dont le chemin contient `%`, `${`, un guillemet ou un caractère de contrôle, ou finit par `\`.
- **`ProxyCommand` de `~/.ssh/config`** ([spec](../specs/2026-12-29-hold-proxycommand-design.md)) : `hold_remote::ssh::dial` lance son programme, comme `ssh`, pour un serveur sans bastion et pour un bastion. Sans interpréteur de commandes, donc une ligne avec un tube, une redirection ou un fichier `.bat` est refusée. Un programme absent ou qui s'arrête ne devient jamais une connexion directe. Hold lance ainsi un programme nommé dans ce fichier, sans question : `ssh` le fait déjà. Seul ce programme est arrêté avec la session, pas ceux qu'il lancerait. `HTTPS_PROXY`, que S3 suit, n'est pas utilisé pour SSH : il ferait passer par le proxy des serveurs internes joints en direct.
- **S3 passe par un bastion** ([spec](../specs/2026-12-29-hold-bastions-s3-ftp-design.md)) : `hold-s3.exe` l'ouvre lui-même (`hold_remote::bastion::Door`), avec le code de SFTP ; `hold.exe` lui donne le bastion et son secret par leur canal. L'autre voie, garder la session dans `hold.exe` et lui relayer les octets, ferait passer chaque octet deux fois de plus d'un programme à l'autre. Seul le service passe par le bastion, sans proxy de l'environnement ; le compte (SSO, STS) est joint comme sans lui. La clé secrète, jamais envoyée, reste retenue quand le bastion change. Un bastion perdu est rouvert à la demande ; s'il refuse alors, il n'est pas réessayé.
- **FTP passe par un bastion ou par le proxy HTTP du PC** (`hold_remote::ftp::way`) : une seule voie pour les deux connexions de contrôle et pour chaque transfert, vers l'hôte de la connexion, en passif seulement. `suppaftp` veut une connexion TCP : pour un bastion, Hold en relie une à lui-même sur `127.0.0.1`, le port n'étant ouvert que pour elle. Chaque sens y finit à part, et un canal coupé la réinitialise : une coupure ne se lit jamais comme la fin d'un fichier. Un port de transfert est essayé à l'ouverture, beaucoup de proxys ne laissant passer que le port 21. Le proxy se choisit dans la connexion, au contraire de S3 : suivi d'office, il couperait les serveurs internes absents de `NO_PROXY`.

## Conséquences

- Nouvelles dépendances : `russh`, `russh-sftp`, `aws-sdk-s3`, `aws-config` (dans `hold-s3.exe` seulement), `suppaftp`. Leurs licences sont vérifiées par `cargo deny` dans la PR qui les ajoute ; une licence non permise remonte à pilot-lead.
- Tout reste sur `ring` : aucune chaîne C de plus à construire sous MSVC, sauf si une PR le mesure autrement.
- Les tests sans Windows passent par des doubles en mémoire et par des conteneurs locaux sur le sous-réseau `10.80.15.0/24`, déclaré à la main (règle de l'équipe).

## La lettre de lecteur SMB (tranché)

La spec du 2026-12-23 prévoyait une case « Reconnecter la lettre à l'ouverture de session », qui demandait `CONNECT_UPDATE_PROFILE`, donc un lecteur persistant écrit par Windows dans `HKCU\Network`. La règle de la propriétaire du 2026-12-25 l'interdit. Tranché par coord le 2026-12-26 (option A, décision 28 de la spec) : la case est retirée ; la lettre ne vaut que pendant la session de Hold, créée avec `CONNECT_TEMPORARY`. Jamais `CONNECT_UPDATE_PROFILE`.
