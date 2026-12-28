# Hold, sources distantes : plan de développement

> **Pour un agent :** ce plan se lit avec la spec et les maquettes. Les maquettes font foi pour les textes, les mesures et les comportements ; la spec pour ce que les maquettes ne dessinent pas ; ce plan dit comment le réaliser, dans quel ordre, et tranche ce que la spec laisse à l'équipe. Les règles d'`AGENTS.md` valent partout.

**But :** parcourir un partage SMB, un serveur SFTP, un bucket S3 (ou compatible) ou un serveur FTP/FTPS comme un dossier, dans un volet de Hold, et copier entre ces sources et les disques par la file des copies (issue #15).
- Ouvrir une connexion depuis la fenêtre des lecteurs (Alt F1, Alt F2) et depuis la barre latérale.
- La gérer dans Paramètres › Connexions : créer par le type d'abord, modifier, ranger, tester.
- Ouvrir une adresse tapée sans créer de connexion.
- Parcourir, trier, marquer, copier, déplacer, renommer, supprimer, avec ce que chaque type permet.
- Copier dans les deux sens, avec les garanties de remplacement et de reprise de la spec.
- F4 sur un fichier distant, renvoyé à chaque enregistrement.

**Retiré, pas planifié :** l'import des connexions FTP de Total Commander (`wcx_ftp.ini`, décision 9), retiré le 2026-12-25.

**Architecture :**
- `hold-core` garde l'état pur : le `Location` distant, les adresses, la liste `connections`, ce que chaque type permet, les voies, les états de connexion et les questions.
- `hold-remote` (nouvelle crate) parle SFTP, S3 et FTP. Elle se teste sous Linux contre des serveurs en conteneurs.
- `hold-engine` tient les sessions, le listage par `DirSource` et les transferts dans la file du lot 3.
- `hold-win` fait le Win32 : `WNetAddConnection2W`, `NetShareEnum`, le Gestionnaire d'identification, le Terminal.
- Le code de rustyfiles est recopié avec son en-tête MIT (ADR 0002), jamais compilé depuis `vendor/rustyfiles`.
- Rien n'est écrit dans le registre ni dans le shell de Windows.

**Spec :** [`2026-12-23-hold-sources-distantes-design.md`](../specs/2026-12-23-hold-sources-distantes-design.md) · **Maquettes :** [`docs/mockups/sources-distantes/`](../mockups/sources-distantes/) · **Barre latérale :** [`2026-12-25-hold-barre-laterale-design.md`](../specs/2026-12-25-hold-barre-laterale-design.md), section Connexions.

**Ordre :** SMB d'abord, avec le socle commun ; puis Paramètres › Connexions et la barre latérale, sans quoi une connexion ne se crée pas ; puis SFTP, S3, FTP et FTPS ; la recette Windows en dernier.

## État de départ (main 3350e9a5)

- **Déjà sur main :** la liste des partages d'un serveur et les distributions WSL (`hold-win/src/shares.rs`, sortie en 0.3.1) ; la fenêtre d'identifiants SMB (`feat/server-account`, `hold-win/src/accounts.rs`), qui appelle déjà `WNetAddConnection2W` avec `CONNECT_TEMPORARY` et écrit l'identifiant du serveur par `CredWriteW` (`CRED_TYPE_DOMAIN_PASSWORD`, décision 17). Ses écarts avec la spec (conflit de comptes sans boutons, dernier utilisateur oublié à la fermeture, pas d'étapes) sont repris par la PR 3.
- **La sonde réseau** de 2 s (`hold-win/src/netprobe.rs`) et le listage par `DirSource` (`hold-engine/src/lister.rs`, ADR 0005) servent tels quels.
- **Les voies** de la file : `Lanes { disks, network }` (`hold-core/src/ops/queue.rs`). La voie réseau unique reste pour les chemins UNC ; les connexions SFTP, S3 et FTP gagnent chacune la leur.
- **Les réglages** gardent les clés inconnues et leur ordre à l'enregistrement (`settings/document.rs`) : une version d'avant qui réécrit `settings.json` ne perd pas `connections`. La barre latérale garde déjà une section inconnue `connections` telle qu'écrite (`prefs.rs`, test `unknown_sections_come_back_as_written`).
- **rustyfiles** (`vendor/rustyfiles`, `rf-win`) a du code réutilisable :
  - `sftp.rs` (1 106 lignes) : SFTP en Rust pur sur `russh` 0.66 et `russh-sftp` 4, avec `ring` ; agent OpenSSH, clés de `~/.ssh`, mot de passe ; `known_hosts` ; délais 15 s et 20 s ; un runtime `tokio` à plusieurs fils, appelé par `block_on`. **Repris.**
  - `remote.rs` (118 lignes) : l'interface commune lister, renommer, supprimer, créer, envoyer, recevoir. **Repris** comme point de départ du trait de `hold-remote`.
  - `network.rs` : `NetShareEnum`. **Déjà repris** dans `hold-win/src/shares.rs`.
  - `ftp.rs` (420 lignes) : FTP par WinINet. **Pas repris** : WinINet ne fait pas FTPS, et il ne tourne pas sous Linux pour les tests.
  - Rien pour S3, rien pour un client SMB : SMB passe par Windows.

## Contraintes du travail

- **Pas de question au propriétaire.** Une question avec une recommandation va à pilot-lead, qui la tranche ; sans recommandation nette, à coord. Chaque décision entre dans une nouvelle section « Décisions prises par Ledge » de la spec, après « Décisions du propriétaire », dans la PR qui la met en œuvre, avec un numéro de son bloc (voir « Les numéros de décisions »).
- **Aucun secret en clair.** Ni dans le dépôt, ni dans `settings.json`, ni dans le journal, l'instantané, la ligne de commande, un message d'erreur ou un test enregistré. Les secrets vont au Gestionnaire d'identification de Windows (choix 4).
- **Aucune écriture dans le registre ni dans le shell.** Aucun `Reg*` écrit par Hold. Aucun lecteur réseau persistant : jamais `CONNECT_UPDATE_PROFILE` (décision 28 de la spec). Aucun enregistrement d'extension, de protocole (`sftp:`, `s3:`) ni de menu de l'Explorateur.
  - Lire `HKCU\…\Lxss` pour WSL (déjà sur main) reste une lecture.
  - Le Gestionnaire d'identification n'est pas le registre au sens de cette règle : c'est un coffre de Windows, chiffré par DPAPI dans le profil, que l'utilisateur voit et vide dans le Panneau de configuration. Hold n'y écrit que par `CredWriteW` et n'y lit que ses propres cibles.
- **Aucune élévation.**
- **Rien de réseau sur le fil de la fenêtre** : un serveur muet ne bloque que son onglet.
- **Inerte sur main** : chaque PR passe la CI seule et ne montre rien tant que sa vue n'est pas là. Chaque section de PR dit comment. Le mécanisme commun : `hold-core` porte la liste des types proposés (`offered_kinds`), vide au départ ; chaque PR de vue y ajoute son type. Un type non proposé n'a ni carte au choix du type, ni adresse reconnue (une adresse `sftp://` donne le refus d'un chemin introuvable, comme aujourd'hui), ni ligne dans la fenêtre des lecteurs.

## Les portes

Avant chaque commit :
- `pnpm -s format:check` sur tout le dépôt, jamais Prettier fichier par fichier.
- `cargo test -p <crate>` et `cargo clippy -p <crate> --all-targets -- -D warnings` pour chaque crate touchée.
  - Une PR qui touche `hold-core` lance aussi `hold-engine` (ses tests passent par les intentions).
  - Une PR qui change `docs/shortcuts.md` lance `cargo test -p hold-core` (test `keymap.rs`).
  - `hold-remote` : `cargo test -p hold-remote` sans conteneur (doubles en mémoire) ; les tests contre les serveurs avec `HOLD_REMOTE_TESTS=1` (voir « Les tests sans vrai serveur »).
- `pnpm -r exec tsc --noEmit` pour toute PR qui touche le front ou des types partagés, sur la branche seule et sur sa fusion avec `main`.
- `pnpm --filter @hold/app test <fichier>` pour un test ciblé ; `tools/check.sh` en entier avant de rendre la PR.
- `tools/win/hold-build` pour tout ce qui touche `hold-win` ou `src-tauri`. La vérification croisée sous Linux (`--target windows-msvc`) ne lie pas : relire le code et le dire.

Compilation :
- Toujours par `~/.cache/hold-dev/cargo-slot`, avec `CARGO_BUILD_JOBS=3` (deux compilations au plus pour toute l'équipe) et `~/.cargo/bin` dans le `PATH`.
- `CARGO_TARGET_DIR=~/.cache/hold-<siège>-<sujet>`, jamais sous `/tmp` (tmpfs du rig).
- Chaque worktree a son `.hold-build.env` et son miroir Windows.
- Exemple : `PATH=$HOME/.cargo/bin:$PATH CARGO_TARGET_DIR=$HOME/.cache/hold-dev-rust-remote-core ~/.cache/hold-dev/cargo-slot cargo test -p hold-core`.

## Les PR

Chaque PR passe la CI seule. « Back » veut dire dev-rust, « front » dev-front.

| PR | Branche | Qui | Contenu | Dépend de |
|---|---|---|---|---|
| 1 | `docs/sources-distantes-plan` | design-ux | Ce plan ; l'ADR 0008 (bibliothèques, runtime, secrets) d'après les choix 1 à 7 ; les décisions 19 à 28 de la spec | — |
| 2 | `feat/remote-core` | back | Le socle : `Location` distant, adresses, `connections` et ses intentions (créer, modifier, dupliquer, supprimer, ranger, grouper), validation des noms, types proposés, voies par connexion, états et questions, magasin des secrets, `DirSource` distant et doubles en mémoire | 1 |
| 3 | `feat/remote-smb` | back | Connexions SMB : `\\serveur` et `\\serveur\partage` enregistrés, autre compte, lettre de la session, conflit de comptes complet, accès de Hold fermés à sa fermeture, refus à l'enregistrement d'un second compte | 2 |
| 4 | `feat/remote-view` | front | Le volet distant commun (onglet, puce, résumé, états, alertes) ; CONNEXIONS dans la fenêtre des lecteurs ; la fenêtre d'identifiants SMB complète ; les cartes de copie avec l'adresse | 2, 3 |
| 5 | `feat/remote-settings-view` | front | Paramètres › Connexions : liste par groupes, filtre, glisser et Alt ↑ ↓, choix du type, formulaire SMB, changements non appliqués, suppression qui dit ce qu'elle touche, « Tester » | 2, 3, 4 |
| 6 | `feat/remote-sidebar` | front (+ `hold-core`) | La section Connexions de la barre latérale ; `SectionId::Connections` | 5 |
| 7 | `feat/remote-sftp` | back | `hold-remote` et SFTP : copie de `sftp.rs`, runtime, sessions et canaux, `known_hosts`, agent, clés, phrase de passe, transferts, reprise, garanties de remplacement, F6 sans suppression seule, `Ctrl Alt T` | 2 |
| 8 | `feat/remote-edit` | back | Entrée, F3 et Ctrl Q par copie temporaire ; F4 avec renvoi : journal d'édition, contrôle du serveur, « Modifications non renvoyées » ; « Anciens fichiers gardés » | 7 |
| 9 | `feat/remote-sftp-view` | front | Volet SFTP, mot de passe et phrase de passe, première connexion, empreinte changée, cartes « Supprimer l'ancien… » et F4, rubriques de Paramètres des modifications non renvoyées et des anciens fichiers, formulaire SFTP, « Garder … comme connexion » | 4, 5, 7, 8 |
| 10 | `feat/remote-s3` | back | S3 : buckets, préfixes, objets `photos/`, pages de 1 000, `If-Match` sondé, versions, envoi en morceaux et reprise, `mtime`, renommage par copie, confirmation avant publication, réconciliation ; la vérification TLS par Windows et la confiance donnée à un certificat | 7 |
| 11 | `feat/remote-s3-view` | front | Volet S3, 41 000 objets, formulaire S3 (Amazon ou compatible, profil ou clés), « Remplacer sur aws-compat », conflit d'objet `photos/`, états indéterminés, fenêtre du certificat invalide | 9, 10 |
| 12 | `feat/remote-ftp` | back | FTP et FTPS explicite et implicite, passif et actif, `MLSD` ou `LIST`, `MFMT`, seconde connexion de contrôle, renommage sans écrasement sondé, jamais de repli en clair | 10 |
| 13 | `feat/remote-ftp-view` | front | Volet FTPS, formulaire FTP et son avertissement en clair | 11, 12 |
| 14 | — | dev-rust + dev-front, review-qa | **Build de validation + fiche de recette** | 2 à 13 |

**Parallèle possible :**
- Après la PR 2, la 3 (SMB) et la 7 (SFTP) avancent en même temps chez deux sièges back ; la 7 ne dépend pas de SMB.
- dev-front commence la 4 dès la 3 ouverte, en suivant le socle de la 2 ; puis la 5, la 6.
- La 8 suit la 7 ; la 10 suit la 7 (elle reprend `hold-remote` et son runtime) ; la 12 suit la 10 (elle reprend la vérification TLS).
- Les vues 9, 11 et 13 suivent chacune leur PR back, dans cet ordre.

## Écarts avec le « Découpage proposé » de la spec

La spec propose quatre PR empilées : le cadre commun et SMB, SFTP, S3, FTP et FTPS. Ce plan les garde dans cet ordre, avec trois écarts :
1. **Back et front séparés**, comme au lot 8 : chaque type a sa PR back et sa PR de vue. Raison : deux sièges, et des PR back qui passent la CI sans attendre la vue.
2. **Le cadre commun est coupé en trois** : le socle (PR 2), Paramètres › Connexions (PR 5) et la barre latérale (PR 6). Raison : la PR 1 de la spec mêle `hold-core`, `hold-win` et quatre surfaces ; trop gros pour une revue. La barre latérale n'existait pas quand la spec a été écrite (elle date du 2026-12-25) ; sa spec dit que sa section Connexions vient avec les sources distantes.
3. **F4 a sa propre PR** (8), au lieu d'être dans SFTP. Raison : le journal d'édition, la reprise après plantage et les rubriques de Paramètres valent pour les trois types ; SFTP est seulement le premier à s'en servir.

Paramètres › Connexions et la barre latérale viennent juste après SMB, avant SFTP. Raison : sans eux, une connexion ne se crée pas, et la PR SMB ne se verrait pas.

La liste des partages, WSL et la fenêtre d'identifiants sont déjà sur main : la PR 3 ne reprend que leurs écarts.

## Laissé à l'équipe : ce que je tranche

Pilot-lead confirme chaque recommandation, ou la fait trancher par coord quand elle n'est pas nette. **Confirmés par pilot-lead le 2026-12-26 :** le découpage et les choix 1 à 9, tels qu'écrits ici ; ils sont dans l'ADR 0008 et les décisions 19 à 27 de la spec. Les versions ont été lues sur crates.io le 2026-12-26 (`cargo search`) ; leurs fonctions et leur poids sont à confirmer dans l'ADR 0008, au début de chaque PR back.

1. **SMB : l'API de Windows, pas de client SMB en Rust.**
   - Les chemins UNC, `WNetAddConnection2W` avec `CONNECT_TEMPORARY` (sans lettre, ou avec la lettre de la connexion pour la session seulement), `WNetCancelConnection2W` à la fermeture, `NetShareEnum`. C'est ce que `hold-win/src/accounts.rs` et `shares.rs` font déjà.
   - Raisons : l'identifiant du serveur est partagé avec l'Explorateur (décision 17) ; Kerberos, NTLM, la signature, DFS et le chiffrement SMB 3 viennent de Windows ; la copie et la suppression conditionnelles du lot 3 (fichier ouvert sans partage d'écriture) marchent telles quelles ; rien de plus à compiler.
   - **Écarté :** la crate `smb` (0.13, Rust pur). Jeune ; elle doublerait l'authentification de Windows, ne partagerait pas l'identifiant de l'Explorateur et ne donnerait pas les poignées NTFS sur lesquelles repose la garantie « contrôler, puis agir ».
   - Conséquence : SMB ne se teste que sous Windows.
2. **SFTP : `russh` et `russh-sftp`, comme rustyfiles.**
   - `russh` 0.66 (crates.io : 0.67.1) sans les fonctions par défaut, avec `ring` et les mêmes fonctions que rustyfiles ; `russh-sftp` 4.0.0. On part de 0.66 pour coller au code recopié, puis on passe à la dernière dans la même PR si les tests passent.
   - Raisons : Rust pur, `ring` est déjà dans `Cargo.lock` (par `rustls`), pas de CMake ni de NASM (le défaut `aws-lc-rs` en demande) ; 1 100 lignes déjà écrites et éprouvées.
   - **À vérifier dans la PR 7 :** `russh-sftp` expose les extensions `check-file` et `statvfs@openssh.com` (espace libre de la puce) ; l'agent OpenSSH de Windows (`\\.\pipe\openssh-ssh-agent`) marche comme dans rustyfiles.
   - **Écarté :** `ssh2` (libssh2 en C, OpenSSL sous Windows) : une chaîne C à construire sous MSVC, et rien de repris.
3. **S3 : le SDK d'AWS (`aws-sdk-s3` et `aws-config`).**
   - `aws-sdk-s3` 1.167.0 sur crates.io. Client HTTP sur `rustls` avec `ring`, et la vérification TLS du choix 6.
   - Raisons : la spec demande des en-têtes précis (`If-Match` sur `PutObject` et `DeleteObject`, `x-amz-copy-source-if-match`, `Range` avec `If-Match`, `UploadId` repris par `ListParts`, sommes de contrôle rendues par le service, `GetBucketVersioning`) ; le SDK les porte tous. `aws-config` lit tous les profils de `%USERPROFILE%\.aws` (clés, SSO, rôle, `credential_process`) sans que Hold copie une clé.
   - **À vérifier au début de la PR 10, sinon repli :** le SDK se construit sans `aws-lc-rs` ; il accepte un connecteur HTTP fourni par Hold (vérificateur de Windows et certificat de confiance) ; il ajoute moins de 6 Mo à `hold.exe`. Si l'un manque : un client mince sur `reqwest` (déjà dans `Cargo.lock`), la signature par `aws-sigv4` et `quick-xml`, avec les profils à clés et `credential_process` seulement. Le dire à pilot-lead avant d'écrire le repli.
   - **Écarté :** `rust-s3` (0.39.1) : en-têtes conditionnels et reprise par `UploadId` mal couverts, profils SSO absents ; `object_store` (0.14.3) : pas de liste des buckets, pas de suppression conditionnelle, et son abstraction cache les en-têtes dont dépendent les garanties.
4. **Les secrets : le Gestionnaire d'identification de Windows** (décision 3 du propriétaire).
   - `CredWriteW`, `CredReadW`, `CredDeleteW`, type `CRED_TYPE_GENERIC`, persistance `CRED_PERSIST_LOCAL_MACHINE` (le secret reste sur ce PC, il ne suit pas un profil itinérant).
   - Cibles de la spec : `Hold/<id>/password`, `Hold/<id>/secret-key`, `Hold/<id>/passphrase`, `<id>` étant l'identifiant stable de la connexion, jamais son nom. La spec fixe `Hold/…` ; on n'utilise pas `Hold:…`.
   - SMB garde son exception : l'identifiant Windows du serveur (`CRED_TYPE_DOMAIN_PASSWORD`, cible le nom du serveur), déjà écrit par `accounts.rs`.
   - Dans le code, un secret est un type `Secret` dont `Debug` et `Serialize` écrivent `•••` ; il est effacé de la mémoire à sa sortie (`zeroize` ou équivalent écrit à la main). Il ne passe jamais dans l'instantané : la vue envoie le texte tapé par une intention, et l'instantané ne dit que « retenu » ou non.
   - **Écarté :** un fichier chiffré par DPAPI (`CryptProtectData`). L'utilisateur ne le voit pas dans Windows et ne peut pas l'effacer sans Hold ; c'est l'option B que la spec a écartée.
   - Sous Linux, le magasin est un trait de `hold-core` avec un double en mémoire, pour les tests.
5. **Ce qui tourne hors du fil de la fenêtre : un runtime `tokio` dans `hold-remote`, pas de processus d'aide.**
   - `hold-remote` démarre à la première connexion distante un runtime `tokio` à deux fils de travail (`tokio` est déjà dans l'espace de travail, pour `hold-mcp`). Chaque session est une tâche qui possède la connexion, avec deux canaux : listage et transferts (canaux SSH ; seconde connexion de contrôle en FTP ; requêtes HTTP en S3).
   - `hold-remote` présente une interface **bloquante** à `hold-engine`, comme rustyfiles (`block_on` depuis un fil du moteur) : le `DirSource` et la file des copies restent sur leurs fils actuels, sans `async` dans `hold-engine` ni dans `hold-core`.
   - SMB n'utilise pas ce runtime : il reste en Win32 synchrone sur les fils du moteur, comme au lot 1.
   - Écart de forme avec la spec (« une session par connexion, sur son propre fil ») : une tâche au lieu d'un fil du système. La garantie est la même : un serveur muet ne retient que sa tâche, et les délais (15 s, 20 s, 3 s) s'appliquent par session.
   - **Écarté :** un fil du système par session (`russh` et le SDK d'AWS sont asynchrones, il faudrait un runtime par fil) ; un processus d'aide comme `--convert-helper` du lot 8 (rien de natif qui puisse planter, et les secrets resteraient à passer d'un processus à l'autre).
6. **TLS (FTPS et S3) : `rustls` et le vérificateur de Windows.**
   - `rustls` 0.23 avec `ring`, et `rustls-platform-verifier` 0.7 (tous deux déjà dans `Cargo.lock`, par `tauri-plugin-updater`) : nom, date et autorité vérifiés par le magasin de certificats de Windows.
   - Hold enveloppe ce vérificateur : en cas d'échec, il rend la raison (« expiré le… », « émis pour… », « autorité inconnue ») et l'empreinte SHA-256 du certificat ; un certificat de confiance n'est accepté que si son empreinte est celle notée dans la connexion.
   - FTP : `suppaftp` 13.1.0, avec ses fonctions `rustls`. Version asynchrone sur le runtime du choix 5 si elle accepte une `ClientConfig` fournie ; sinon la version synchrone sur un fil du moteur. À trancher au début de la PR 12.
   - **Écarté :** WinINet (pas de FTPS, pas de tests sous Linux) ; `native-tls` (Schannel) : il vérifie aussi par Windows, mais donne mal la raison d'un échec et ne permet pas d'accepter un seul certificat par son empreinte.
7. **Où vont les empreintes et ce que Hold apprend d'un serveur.**
   - Empreinte d'hôte SSH : `~/.ssh/known_hosts` d'OpenSSH, lu et écrit comme `ssh` (décision 6). Écriture par fichier à côté puis remplacement d'un coup ; une ligne hachée (`|1|…`) se lit.
   - Certificat TLS de confiance : son empreinte SHA-256 dans la connexion (`settings.json`, clé `trustedCert`). Une empreinte n'est pas un secret. Pour une adresse tapée sans connexion : en mémoire jusqu'à la fermeture de Hold.
   - Ce que Hold sonde au premier usage (S3 accepte `If-Match` ; le serveur SFTP ou FTP refuse d'écraser au renommage ; version annoncée du serveur) : dans la connexion, clé `probed`. Pour une adresse tapée : en mémoire.
8. **Le modèle dans `hold-core`.**
   - `Location` gagne une variante distante `{ kind, connection, path }` à côté du disque et de l'archive. `connection` est l'`id` stable (`c1`, `c2`… jamais réutilisé), ou une connexion d'un jour, en mémoire, pour une adresse tapée.
   - Les adresses s'écrivent et se lisent dans `hold-core` seul, avec un test d'aller-retour par propriété (`proptest`) : chemin pris tel quel, sans décodage.
   - `Lanes` gagne `connections: Vec<ConnectionId>` : deux opérations sur la même connexion ne tournent pas ensemble ; deux connexions différentes, oui. Les chemins UNC gardent `network`.
   - `connections` entre dans le schéma des réglages sans changer `SETTINGS_VERSION` : une clé de plus, gardée par une version d'avant (voir « État de départ »).
9. **Les actions et `docs/shortcuts.md`.** `Ctrl Maj F` (se déconnecter) entre avec la PR 7, qui la code ; les touches de contexte de la fenêtre des lecteurs (`1`…`9`, `F4`, `Suppr`, `N`, `G`) avec la PR 4 ; celles de Paramètres › Connexions (`Alt ↑`, `Alt ↓`, `1`…`4`, `Ctrl F`) avec la PR 5. L'écart à Total Commander sur `Ctrl F` s'écrit avec la PR 7. Le compte « N actions au total. » se met à jour au merge, d'après `main`.

## Les tests sans vrai serveur

**Doubles en mémoire** (`cargo test`, sans réseau, en CI) :
- `hold-core` : adresses (aller-retour, refus, S3 à bucket fixé), noms de connexion, migrations de `connections`, types proposés, voies, refus par type, états et questions, magasin de secrets en mémoire ; « aucun secret dans `settings.json` ni l'instantané » (le test sérialise les deux et cherche le secret).
- `hold-remote` : un faux serveur par type, en mémoire, qui sait refuser, couper, répondre lentement, écraser ou non au renommage, accepter ou non `If-Match`. Toutes les garanties de « Remplacer, publier, annuler » s'y testent d'abord.
- `hold-engine` : le `DirSource` distant et les transferts dans la file, contre le faux serveur.

**Serveurs en conteneurs** (tests marqués `#[ignore]`, lancés avec `HOLD_REMOTE_TESTS=1`) :
- SFTP : `atmoz/sftp` (OpenSSH), avec un compte à clé et un compte à mot de passe.
- S3 : un S3 qui respecte `If-Match` à l'écriture et à la suppression (en test : Versity S3 Gateway) ; un S3 qui ne le respecte pas à la suppression (en test : MinIO, qui supprime malgré un mauvais ETag), avec un bucket avec versions et un sans ; un compte limité à un bucket. Un service qui refuse ces en-têtes (`501 NotImplemented`) est simulé par le mandataire ci-dessous.
- FTP et FTPS : `pure-ftpd` (ou `vsftpd`), explicite et implicite, avec un certificat auto-signé pour les tests de certificat.
- Un mandataire TCP écrit dans les tests de `hold-remote`, qui coupe à la demande, ralentit, ou coupe après l'écriture et avant la réponse ; et un second client qui écrit pendant une copie (tests de la spec, « Tests des garanties »).
- Samba n'est **pas** utilisé : le SMB de Hold passe par Windows, que Linux ne teste pas.

**Le réseau Docker** (règle de l'équipe : le sous-réseau est toujours déclaré, jamais choisi par Docker) :
- Lister d'abord les réseaux et leurs sous-réseaux :
  ```sh
  docker network ls
  docker network inspect --format '{{.Name}} {{range .IPAM.Config}}{{.Subnet}} {{end}}' $(docker network ls -q)
  ```
- Puis créer le réseau avec un sous-réseau libre, hors des deux plages :
  ```sh
  docker network create --driver bridge --subnet 10.80.15.0/24 --gateway 10.80.15.1 hold-remote-test
  ```
- Le fichier `tools/remote-test/compose.yaml` (PR 7) déclare lui aussi ce sous-réseau dans `networks.*.ipam.config`, pour que Compose ne le choisisse jamais seul. Le script qui le lance refuse de démarrer si `10.80.15.0/24` est déjà pris, et le dit.

**Ce qui tourne où :**
- **CI Linux** (`ci.yml`) : tous les doubles en mémoire ; une tâche `remote` ajoutée par la PR 7 lance les conteneurs et `HOLD_REMOTE_TESTS=1 cargo test -p hold-remote`. Coord suit la CI : pas de `gh run watch` ni de boucle `gh`.
- **Windows seulement** (`ci-windows.yml` pour ce qui se teste sans serveur, la recette pour le reste) : SMB par `WNetAddConnection2W` (autre compte, lettre de la session, conflit de comptes) ; le Gestionnaire d'identification (écrire, relire après redémarrage de Hold et de Windows, effacer) ; l'agent OpenSSH de Windows ; le vérificateur de certificats de Windows ; `Ctrl Alt T` vers le Terminal ; FTPS d'un vrai hébergeur.
- **À préciser dans la PR 3 :** le serveur SMB de la recette. Le Samba d'un conteneur WSL n'est pas joignable sur le port 445 depuis Windows ; il faut un partage d'une autre machine (un NAS), choisi avec pilot-lead. Aucun compte local n'est créé sur le PC du propriétaire.

## Points à surveiller en revue

- Aucun accès réseau depuis le fil de la fenêtre ; aucun `block_on` sur ce fil.
- Aucun secret dans un `Debug`, un `format!`, le journal, l'instantané ou `settings.json`. Chercher `password`, `secret`, `passphrase` dans le diff.
- Jamais `CONNECT_UPDATE_PROFILE`, jamais un `Reg*` en écriture.
- Une suppression ou un remplacement distant n'agit seul que là où l'action conditionnelle existe (table « Contrôler, puis agir »). Sinon, le bouton de la carte.
- `posix-rename@openssh.com` n'est jamais appelé.
- Jamais de repli de FTPS vers FTP en clair.
- Une source distante est désignée par `id` de connexion partout ; le nom n'est qu'un affichage.
- Les classes CSS communes (fenêtres, listes de Paramètres) servent aussi d'autres rubriques : vérifier tous leurs usages avant de les changer.

## Les numéros de décisions

La spec a sa propre table, « Décisions du propriétaire (2026-12-23) », numérotée de 1 à 18. **Premier numéro libre : 19.** Les décisions de l'équipe vont dans une nouvelle section « Décisions prises par Ledge », après celle-ci. Ces numéros sont propres à cette spec ; ils ne croisent pas ceux du lot 8.

| PR | Bloc |
|---|---|
| 1 (ce plan : choix 1 à 9 confirmés, et la question ci-dessous) | 19 à 33 |
| 2 | 34 à 48 |
| 3 | 49 à 63 |
| 4 | 64 à 68 |
| 5 | 69 à 73 |
| 6 | 74 à 78 |
| 7 | 79 à 93 |
| 8 | 94 à 108 |
| 9 | 109 à 113 |
| 10 | 114 à 128 |
| 11 | 129 à 133 |
| 12 | 134 à 148 |
| 13 | 149 à 153 |
| 14 | 154 à 158 |

Prochain bloc libre après ce plan : 159. Un bloc épuisé se complète par pilot-lead, jamais en prenant celui d'une autre PR.

## Contrat de l'instantané : la limite de « Remplacer »

Ajouté le 2026-12-28 (pilot-lead, qitem-20261228023042), pour dev-front et hold-pc. Spec, « Remplacer, publier, annuler », l.311 et l.314. Ce sont des données seulement, et la vue écrit les textes de la spec.

- `QuestionView::Conflict` (`kind: "conflict"`) a un champ de plus, `limit` : `null`, ou `{ "kind": "overwrites" | "noConditions", "server": "<nom de la connexion>", "sendBack": <bool> }`.
  - `null` : le disque, SMB, ou un serveur dont le renommage refuse un nom pris. « Remplacer » y est sûr, et la fenêtre garde sa ligne habituelle.
  - `overwrites` : SFTP ou FTP dont le renommage écrase (`Session::refuses_taken_names()` faux, sondé une fois par connexion). La fenêtre « Si un fichier existe » affiche alors, à la place de la ligne sous le choix : « Sur <server>, un fichier créé par quelqu'un d'autre pendant l'envoi pourrait être écrasé. » « Remplacer » y demande une confirmation par copie. Ce cas est de la release 15.
  - `noConditions` : S3 sans `If-Match` ni versions. C'est la fenêtre « Remplacer sur <server> » de l.314, avec une seule confirmation qui nomme les fichiers. Le moteur ne le remplit qu'avec la PR 10 et ne remplace pas avant. Ce cas n'est pas émis en release 15.
  - `server` : le nom de la connexion tel que la personne l'a donné (`vps-prod`). Si la connexion a été supprimée entre-temps, c'est son numéro.
  - `sendBack` : la copie est un renvoi de F4. La fenêtre propose alors la case « Ne plus demander pour <nom> jusqu'à la fin de cette édition », décochée par défaut. Le champ est toujours faux tant que le renvoi de F4 ne passe pas par cette question.
- Le nom du fichier, et les noms des autres fichiers en conflit, restent ceux de la question (`text`, `forRest`, et les conflits suivants).
- « Remplacer » choisi d'avance dans la fenêtre Copier ou Déplacer (`OnConflict::Replace`, et la règle `replace` d'un agent) n'écrase jamais en silence sur un serveur qui écrase : le moteur pose alors la question `conflict` avec sa `limit`, comme pour « Demander ». Tous les conflits de la copie arrivent ensemble, ce qui permet la confirmation par copie ou une seule confirmation qui nomme les fichiers. Sur un serveur sûr, et pour « Garder les deux » ou « Ignorer » choisis d'avance, rien n'est demandé. (Revue de feat/conflict-limit, décision du lead du 2026-12-28.)
- `DialogView` (la fenêtre Copier ou Déplacer) a aussi un champ `limit`, de la même forme. Il n'est rempli que pour Copier et Déplacer, quand le champ de destination est sur un serveur, et vaut `null` ailleurs. La fenêtre affiche alors sous « Si un fichier existe » la ligne « Sur <server>, un fichier créé par quelqu'un d'autre pendant l'envoi pourrait être écrasé. ». Il suit la destination tapée, comme `note`.
  - L'état apprend si le serveur écrase par une sonde lancée à l'ouverture de la fenêtre Copier ou Déplacer vers ce serveur, une seule fois par session, dans le dossier de destination. L'effet est `Effects.probe_names` (`NamesJob { connection, attempt, folder }`). Le hub appelle `Session::refuses_taken_names_in(folder)` sur un fil à part et le dit par l'intention interne `on_remote_names(id, attempt, overwrites)`. Parcourir un serveur ne sonde jamais, puisque la sonde écrit deux noms de test (décision du lead du 2026-12-28, m1).
  - Tant qu'il ne le sait pas (session pas ouverte, sonde pas revenue, ou copie lancée sans la fenêtre), la limite est dite, prudemment. Sans la fenêtre (agent, glisser), le moteur sonde au premier conflit, dans le dossier de destination. Elle disparaît dès que la sonde dit que le renommage refuse un nom pris.
  - En release 15, `kind` y vaut toujours `overwrites` et `sendBack` faux.
- Côté moteur, `hold_core::state::Conflict` porte `limit: Option<ReplaceLimit { kind: LimitKind, connection: ConnectionId, send_back: bool }>`. `remote_copy` le remplit pour une destination sur un serveur dont `refuses_taken_names()` est faux. Le code Windows de la copie sur disque et SMB met `None`.

# PR 1 : ce plan et l'ADR 0008 (`docs/sources-distantes-plan`) — doc

- [x] Ce plan.
- [x] `docs/adr/0008-remote-sources.md` : les choix 1 à 7, avec ce qui est écarté et ce qui reste à confirmer ; les PR 7, 10 et 12 y ajoutent la version retenue et le poids mesuré sur `hold.exe`.
- [x] Les choix confirmés entrent dans la spec, décisions 19 à 27.
- [x] La réponse à la question entre dans la spec, décision 28 (tranchée par coord le 2026-12-26 : A).

# PR 2 à 6 : le socle, SMB, Paramètres, la barre latérale

- **PR 2 (socle, back).**
  - [x] `Location` distant et `ConnectionId` ; lecture et écriture des adresses (`type://nom/chemin`, `type://utilisateur@hôte[:port]/chemin`, S3 toujours avec le bucket) ; aller-retour sans décodage.
  - [x] `connections` dans `settings.json`, sans secret, avec les champs de la spec par type ; groupes et ordre ; migrations ; `id` jamais réutilisé.
  - [x] Intentions : créer, modifier, appliquer, dupliquer, supprimer (avec le compte des onglets ouverts et des copies en cours), ranger, grouper, tester. Les noms : uniques sans casse, sans `/ : @`, sans espace au bord ; les refus de la spec, mot pour mot.
  - [x] Appliquer sur une connexion ouverte : nom et groupe partout tout de suite ; un changement de session ne touche pas la session ouverte (« anciens réglages »). (Trou relevé le 2026-12-26, comblé sur `feat/remote-smb`, décision 49 ; l’indication « connectée · anciens réglages » de la fenêtre des lecteurs reste à porter dans l’instantané, avec la PR 4.)
  - [x] `offered_kinds`, vide ; ce que chaque type permet et les textes des refus (table « Ce qui change selon le type »).
  - [x] `Lanes.connections` et la raison « vps-prod, une copie à la fois ».
  - [x] Les états de connexion (en cours avec l'étape, mot de passe, première connexion, empreinte changée, certificat, perdue avec ses trois essais, lente, injoignable, refusée) et les questions, comme états de l'instantané auxquels la vue répond par une intention.
  - [x] « Garder … comme connexion » une fois après une adresse SFTP, FTP ou S3 ouverte (décision 16) ; jamais pour SMB (décision 15).
  - [x] `Ctrl Maj F` et le retour de chaque onglet au dernier dossier local ; la confirmation quand des copies sont en cours. (l’intention `remote_disconnect` et sa question ; la touche entre avec la PR 7, point 9)
  - [x] Le trait du magasin de secrets, son double en mémoire, et `hold-win/src/credentials.rs` (`CRED_TYPE_GENERIC`, cibles `Hold/<id>/…`) ; une erreur du Gestionnaire ne bloque pas (ligne d'alerte de la spec).
  - [x] Le trait `RemoteSource` dans `hold-engine` et le `DirSource` distant, contre un double en mémoire ; la session et ses états, sans aucun type réel.
  - [x] **Inerte :** `offered_kinds` est vide ; aucune adresse distante n'est reconnue ; `connections` est lu et gardé, rien ne le montre.
- **PR 3 (SMB, back).**
  - [x] Connexion SMB : `share`, `account` (`windows` ou `other`), `user`, `letter` ; `\\serveur` seul montre ses partages.
  - [x] `WNetAddConnection2W` avec `CONNECT_TEMPORARY`, avec la lettre si la connexion en a une, pour la session seulement ; jamais `CONNECT_UPDATE_PROFILE` (la lettre après un compte tapé dans la fenêtre d'identifiants ; à l'ouverture d'une connexion, par `connection_letter` : PR 4).
  - [x] Le mot de passe SMB est l'identifiant Windows du serveur (exception SMB) ; supprimer une connexion SMB ne l'efface que si la case « Oublier aussi… » est cochée.
  - [x] Le refus d'un second compte sur le même serveur, à l'enregistrement (décision 50).
  - [x] Les écarts de `feat/server-account` repris : les deux cas de `ERROR_SESSION_CREDENTIAL_CONFLICT` avec leurs boutons, le lecteur nommé par `WNetGetConnection` ; les étapes (« Sonde du serveur », « Windows demande des identifiants », « Lecture des partages ») ; une copie vers un partage jamais ouvert demande le compte.
  - [x] Test `ci-windows` des parties sans serveur ; le reste à la recette.
  - [x] **Inerte :** SMB n'est pas encore dans `offered_kinds` ; les chemins UNC se comportent comme sur main.
- **PR 4 (volet distant et fenêtre des lecteurs, front).** Maquettes : `Connexions`, `ConnexionsClair`, `SmbPartages`, `SmbIdentifiants`, `Connexion`, `Perdue`, `Lent`, `Injoignable`, `Refus`, `Vide`, `Copier`, `Copies`, `CopiesClair`.
  - [ ] CONNEXIONS dans la fenêtre des lecteurs (340 px, lignes de 44 px, groupes, chiffres 1 à 9, `/` et les premières lettres au-delà de neuf, défilement) ; « Nouvelle connexion… » et « Gérer les connexions… » ; `F4`, `Suppr` et sa confirmation.
  - [x] Le volet : icône du type dans l'onglet et la puce, segments séparés par `/`, type et espace libre à droite, résumé « · sur vps-prod », « · hors ligne ».
  - [x] Les états : connexion en cours dès 300 ms avec l'étape et « Annuler », perdue (liste à 50 %, point corail, essais), lente, injoignable, refusée, vide.
  - [x] La fenêtre d'identifiants SMB avec les deux cas du conflit.
  - [x] Les cartes de copie avec l'adresse, la source en tête du détail, la ligne « un fichier remplacé ne va pas à la corbeille ».
  - ~~SMB entre dans `offered_kinds`.~~ Déplacé dans la PR 5 (décision 69, pilot-lead, 2026-12-27).
  - [x] **Inerte jusqu'à la PR 5 :** CONNEXIONS ne s'affiche que s'il y a une connexion, et aucune ne peut encore être créée ; « Nouvelle connexion… » et « Gérer… » attendent la rubrique de Paramètres (champ `connectionsSettings` de l'instantané, faux jusqu'à la PR 5).
- **PR 5 (Paramètres › Connexions, front).** Maquettes : `ReglagesSftp`, `ReglagesClair`, `ReglagesType`, `ReglagesNouvelle`, `ReglagesSmb`.
  - [x] La rubrique après « Volets et onglets » : liste de 340 px, « Nouvelle connexion », « Filtrer », groupes repliables, lignes de 48 px, glisser et `Alt ↑` `Alt ↓`, menu du groupe.
  - [x] Le choix du type : une carte par type de `offered_kinds` seulement (SMB ici), touches `1`…`4`, flèches, Entrée ; Échap retire la ligne neuve.
  - [x] Le formulaire SMB, l'adresse collée qui remplit les champs, le nom proposé, « Tester » sur la même ligne, « Ouvrir dans le volet », « Créer » ou « Appliquer ».
  - [x] Changements non appliqués (« Appliquer », « Abandonner », « Rester ») ; suppression qui dit les onglets, les copies et le secret.
  - [ ] Hauteur sous 760 px et texte agrandi.
  - [x] `connectionsSettings` passe à vrai.
  - [x] SMB entre dans `offered_kinds` (venu de la PR 4, décision 69).
  - [x] La question de suppression demande au magasin quels secrets il garde par `SecretStore::holds(target, server)`, qui compare `Comment` sans lire le blob, à la place de `recall` dans `kept_slots` (remarque 1 de review-qa2 sur la PR 2b).
  - [x] Une création écrit `settings.json` tout de suite : sinon une relecture du fichier, modifié hors de Hold avant l'écriture, la perd (remarque 4 de review-qa2 sur la PR 2b).
- **PR 6 (barre latérale, front et `hold-core`).** Spec de la barre latérale, ligne « Connexions ».
  - [ ] `SectionId::Connections`, décochée par défaut, proposée seulement si `offered_kinds` n'est pas vide (section, menu, réglage) ; une section `connections` déjà écrite par un autre Hold est reprise.
  - [ ] Les lignes : icône du type, nom, type ; « + » ouvre Paramètres › Connexions ; la ligne éclairée quand le volet actif est sur cette connexion.
  - [ ] Captures sombre et clair, un et deux volets, sous 800 px.

# PR 7 à 9 : SFTP et F4

- **PR 7 (SFTP, back).**
  - [x] La crate `hold-remote` : le trait de `remote.rs`, le runtime du choix 5, `sftp.rs` recopié avec l'en-tête MIT et le commit de `PROVENANCE.md` ; ses textes turcs deviennent ceux de la spec.
  - [x] Session : 15 s pour se connecter, 20 s par requête, « répond lentement » après 3 s, garde en vie 30 s, fermeture après 15 min sans usage ; un canal de listage et un de transfert.
  - [x] Authentification : agent, puis clés sans phrase, puis la clé de la connexion (phrase demandée), puis mot de passe ; `~/.ssh/config` lu pour l'hôte.
  - [x] `known_hosts` : inconnue → question ; changée → refus par défaut, remplacement après seconde confirmation (décision 5).
  - [x] Listage par morceaux dans le `DirSource` ; fichiers commençant par un point cachés ; espace libre par `statvfs` si le serveur le donne.
  - [x] Transferts dans la file, voie de la connexion ; reprise d'un envoi seulement avec `check-file` et des hachages égaux ; jamais de reprise en réception ; vérification et « copié » ou « vérifié ».
  - [x] Remplacer : la séquence à trois noms, le renommage sans écrasement sondé une fois par connexion, l'ancien toujours gardé, la réconciliation après coupure d'après le journal de la copie ; noms temporaires `.<nom>.hold-<copie>-<n>`.
  - [x] F6 sans suppression seule, et le bouton « Supprimer les sources sur vps-prod… » (décision 13) : le moteur garde les sources et les donne (`Outcome.kept_sources`) ; le bouton est la carte de la PR 9.
  - [x] Ctrl Z d'un renommage, d'une création, d'un envoi (« Remettre l'ancien… » d'un fichier remplacé : PR 9).
  - [x] `Ctrl Alt T` : le Terminal de Windows avec `ssh` sur l'hôte, dans le dossier.
  - [x] `tools/remote-test/` (Compose, sous-réseau `10.80.15.0/24`), la tâche `remote` de la CI, le mandataire qui coupe.
  - [x] Tests de la spec contre `atmoz/sftp` : empreinte changée refusée, coupure au milieu d'une copie, écriture concurrente, création du nom final entre deux renommages (`crates/hold-remote/tests/atmoz.rs`, au niveau de la session : la séquence du moteur autour d'eux se teste contre le double en mémoire).
  - [x] Poids sur `hold.exe` noté dans l'ADR 0008 : non mesurable tant que l'application ne dépend pas de `hold-remote` (PR 9), ni sans Windows.
  - [x] **Inerte :** SFTP n'est pas dans `offered_kinds`.
- **PR 8 (F4 et copies temporaires, back).**
  - Coupée en deux par pilot-lead le 2026-12-27, chacune complète et verte seule : **PR 8a** (`feat/remote-edit`) les copies temporaires d'Entrée, F3 et Ctrl Q, et le journal d'édition avec ses règles d'effacement ; **PR 8b**, empilée sur la 8a, le renvoi de F4, la question à la fermeture, « Modifications non renvoyées » au lancement et la liste des anciens gardés.
  - La 8b est coupée à son tour par pilot-lead le 2026-12-27, chacune inerte jusqu'à la PR 9 : **PR 8b1** (`feat/remote-resend`, empilée sur la 8a) F4, la surveillance de la copie, le contrôle du serveur, le renvoi et les questions « a changé » et « ne peut pas savoir » ; **PR 8b2**, empilée sur la 8b1, la question à la fermeture, « Modifications non renvoyées » au lancement et la liste des anciens gardés. Condition : la 8b1 ne perd aucune modification si Hold se ferme entre deux ; le journal d'édition garde ce qui n'est pas renvoyé, que la 8b2 montre au lancement. La 8b2 est coupée par pilot-lead le 2026-12-27 : **PR 8b2** (`feat/remote-unsent`) « Modifications non renvoyées » au lancement seulement ; **PR 8b3** la liste des anciens gardés (registre `anciens.json`, rubrique de Paramètres, « Supprimer… » avec la limite, `delete_on_server` pour les cartes de la PR 9) et la question à la fermeture, après le branchement de `hold-remote` dans l'application.
  - [x] Entrée, F3, Ctrl Q : copie sous `%TEMP%\Hold\<instance>\<id>\`, en lecture seule, effacée à la fermeture ; 2 Mo de texte et 16 Mo d'image au plus ; l'aperçu attend 300 ms. *(PR 8a : Entrée reçoit la copie ; Ctrl Q et F3 lisent en mémoire, sans rien écrire sur le disque. L'application branche le dossier temporaire et la marque de zone dans la PR 9.)*
  - [x] F4 : copie sous `%LOCALAPPDATA%\dev.hold.app\Édition\<id d'édition>\`, `edition.json` écrit avant l'éditeur, verrou `.instance`. *(PR 8b1.)*
  - [x] Renvoi à chaque enregistrement, un à la fois, contrôle du serveur avant (ETag, `check-file`, ou relecture et SHA-256 jusqu'à 16 Mo), les trois réponses de la spec. *(PR 8b1.)*
  - [x] Ce qui est effacé, et seulement cela ; la question à la fermeture ; « Modifications non renvoyées » au lancement, avec et sans journal. *(PR 8b2 : « Modifications non renvoyées » au lancement, avec et sans journal. PR 8b3 : la question à la fermeture, en données et intentions, selon la maquette `fermeture-non-renvoyes` validée : une fenêtre pour toutes les copies, Échap et la croix valent « Garder », un renvoi en échec garde la copie et ferme. Elle n'est posée qu'une fois la fenêtre de la PR 9 annoncée (`close_unsent_shown`) ; d'ici là Hold ferme comme avant.)*
  - [x] La liste des « Anciens fichiers gardés sur les serveurs » (décision 14). *(PR 8b3 : registre `anciens.json`, connexions enregistrées seulement ; rubrique par serveur, « Supprimer… » et la limite, « déjà absent » ; `op_delete_kept` pour les cartes de la PR 9. Les anciens d'un renvoi F4 y entrent aussi. Une connexion supprimée est signalée (`connectionGone`), son affichage attend une maquette. La suppression des sources gardées ne refait pas encore le contrôle de `check-file` de la décision 13.)*
  - [x] Tests : les plantages simulés de la spec, à chaque étape ; deux instances. *(PR 8b1 ; la 8b2 ajoute ceux de la lecture au lancement.)*
  - [ ] **Inerte :** rien ne l'atteint tant qu'aucun type n'est proposé.
- **PR 9 (SFTP, front).** Maquettes : `Sftp`, `SftpClair`, `MotDePasse`, `HoteInconnu`, `Empreinte`, `EmpreinteClair`, `NonRenvoyes`, `Copier`.
  - [ ] Le volet SFTP et la carte « Renvoyer nginx.conf → vps-prod ».
  - [ ] Les fenêtres « Se connecter à vps-prod » (mot de passe, phrase de passe), « Première connexion », « L'empreinte a changé » avec sa seconde confirmation.
  - [ ] Les cartes « Supprimer l'ancien… », « Supprimer les sources… », « Un autre rapport.pdf est apparu… ».
  - [ ] Ctrl Z d'un envoi qui a remplacé un fichier (spec, « Ctrl Z d'un envoi ») : dans la fenêtre « Supprimer définitivement », la ligne « L'ancien rapport.pdf a été remplacé : il ne peut pas revenir. Le nouveau reste. », ou, l'ancien gardé de côté, « Remettre l'ancien… » (le nouveau mis de côté à son tour). Complément de maquette de `design-ux` à demander. Reporté de la PR 7 par le lead (qitem-20261227004109-c9c7383077ac21e0) : la PR 7 fait le Ctrl Z du renommage, et celui d'une création ou d'un envoi par la fenêtre existante, sans nouveau texte ; le moteur garde l'ancien de côté et le dit dans `Outcome.kept_old`.
  - [ ] La fenêtre « Modifications non renvoyées » et les deux rubriques de Paramètres.
  - [ ] Le formulaire SFTP de Paramètres (`ReglagesSftp`), « Garder … comme connexion ».
  - [ ] SFTP entre dans `offered_kinds`.

# PR 10 et 11 : S3

- **PR 10 (S3, back).**
  - [ ] Le SDK (choix 3) et ses trois vérifications, ou le repli dit à pilot-lead.
  - [ ] Service Amazon ou compatible, point d'accès, région, adresse avec le bucket dans le chemin ; profil AWS ou clés d'accès (clé secrète au Gestionnaire).
    - Région vide (décision de l'équipe, pilot-lead, 2026-12-28 ; la spec ne dit rien) : celle du profil AWS, sinon `us-east-1`. Sur Amazon avec un bucket fixé, si le bucket est dans une autre région, Hold prend celle qu'Amazon renvoie (`x-amz-bucket-region`, sur la réponse de `HeadBucket`), au lieu d'échouer. Sans bucket fixé, les buckets d'une autre région ne sont pas suivis.
    - Aide du formulaire (design-ux, (b'), 2026-12-28 ; accord du lead) : après le collage de `s3://bucket` sous « Amazon S3 », la vue appelle `s3_bucket_region(bucket) -> string | null`. La commande fait un `HEAD /<bucket>` sans compte sur `s3.amazonaws.com` et lit `x-amz-bucket-region`, qu'Amazon renvoie même sur un refus : aucun secret ni profil ne part. `null` pour toute erreur, jamais de texte ; une région choisie à la main n'est pas écrasée (vue).
  - [ ] Liste des buckets, refusée → la ligne d'alerte de la spec ; bucket fixé ; préfixes, marqueurs, objet `photos/` non vide, objet et préfixe de même nom.
  - [ ] Pages de 1 000 ; liste incomplète et opérations récursives qui énumèrent d'abord.
  - [ ] `If-Match` sondé au premier usage et gardé en mémoire pour la session, comme les noms pris de SFTP (décision du 2026-12-28 ; l'écrire dans `probed` de la connexion sera une tâche à part, pour SFTP comme pour S3) ; versions du bucket lues ; les quatre lignes de « Remplacer » pour S3 ; confirmation avant chaque publication sans conditions ni versions, ETag relu juste avant.
  - [ ] Envoi par morceaux, reprise par `UploadId` ; réception par plage avec `If-Match` ; somme de contrôle rendue par le service.
  - [ ] `x-amz-meta-mtime` écrite par F5 et F6, lue seulement quand elle sert (décision 12).
  - [ ] Renommer un fichier par copie conditionnelle puis suppression ; refus pour un dossier ; Maj F5 par copie sur le serveur ; objet archivé (Glacier) refusé avec son texte.
    - Limites connues de Maj F5 (revue de review-qa, 2026-12-28) :
      - MinIO ignore `If-None-Match` sur `CopyObject` (Versity le respecte ; les deux le respectent sur `CompleteMultipartUpload`). Sur un tel service, seule la vérification du nom protège une copie d'un seul tenant : un objet créé par un autre client entre cette vérification et la copie est écrasé, dans une fenêtre de quelques millisecondes, la même que celle du renommage. Quand `If-None-Match` refuse, l'erreur dit « a changé depuis la question » et non « le nom est déjà pris sur le serveur » (`PreconditionFailed` donne `Changed`) ; cela n'arrive qu'en cas de course.
      - Au-delà de 5 Gio, la copie en morceaux (`UploadPartCopy`) ne reporte que les métadonnées et le type : `Content-Encoding`, `Content-Disposition`, `Cache-Control`, `Content-Language`, les étiquettes et la classe de stockage sont perdus. « Gardé tel quel » ne vaut donc qu'en dessous de 5 Gio.
      - Non éprouvé : `x-amz-copy-source-if-match` quand la source change entre la lecture et la copie.
  - [ ] La réconciliation après coupure (remplacé, pas remplacé, indéterminé).
  - [x] La vérification TLS du choix 6, partagée avec FTP ; la confiance donnée à un certificat, notée par son empreinte. (Sortie de la PR 10 sur `feat/remote-tls`, avant elle ; essayée sous Windows : `docs/recette/2026-12-27-tls-windows.md`.)
  - [ ] Tests contre MinIO de la spec (« S3 : buckets, préfixes et objets », « Tests des garanties »).
  - [ ] Poids sur `hold.exe` noté dans l'ADR 0008.
  - [ ] **Inerte :** S3 n'est pas dans `offered_kinds`.
- **PR 11 (S3, front).** Maquettes : `S3`, `Beaucoup`, `ReglagesNouvelle`, `Certificat`.
  - [ ] Le volet S3, `s3 · eu-west-3`, la ligne grisée « (objet photos/) », « Lecture… 41 000 éléments ».
  - [ ] Le formulaire S3 : « Service », profils lus dans `%USERPROFILE%\.aws`.
  - [ ] La fenêtre « Remplacer sur aws-compat », la case d'un renvoi F4.
  - [ ] Le conflit « photos/ contient aussi un objet S3… » et ses deux choix ; les cartes « indéterminé » et « Republier… ».
  - [ ] La fenêtre « Le certificat de … n'est pas valide », empreinte sur deux lignes, Ctrl C, seconde confirmation.
  - [ ] S3 entre dans `offered_kinds`.

# PR 12 et 13 : FTP et FTPS

- **PR 12 (FTP, back).**
  - [x] `suppaftp` (choix 6) : FTPS explicite par défaut, implicite, simple sur choix de l'utilisateur ; « Ce serveur ne propose pas le chiffrement. » ; jamais de repli en clair. *(FTP simple et le refus sans `AUTH TLS` faits ; FTPS explicite et implicite sur la vérification TLS commune, `feat/remote-tls`, en TLS 1.2 : les connexions des fichiers reprennent la session TLS de la connexion de contrôle ; en implicite, `PBSZ 0` et `PROT P` demandés par Hold.)*
  - [x] Passif par défaut, actif ; seconde connexion de contrôle pour parcourir pendant une copie.
  - [x] `MLSD` si le serveur le donne, sinon `LIST` (dates à la minute) ; `MFMT` pour garder la date (`Session::set_modified`, posé sur le temporaire avant sa publication).
  - [x] Renommage sans écrasement sondé (`RNFR`/`RNTO`) ; l'ancien toujours gardé ; confirmation à chaque remplacement si le serveur écrase.
  - [x] Jamais de reprise ; « repris depuis le début ».
  - [x] Tests contre `pure-ftpd` ou `vsftpd`, en FTPS avec un certificat auto-signé (refusé, puis accepté par son empreinte). *(FTP simple contre `proftpd` et `vsftpd` dans `tools/remote-test` : le `pure-ftpd` d'Alpine n'a ni `FEAT`, ni `MLSD`, ni `MFMT`. FTPS contre `proftpd` (explicite, chiffrement exigé) et `vsftpd` (implicite, port 990), certificat auto-signé de `ftps.exemple.lan` : refusé, accepté par son empreinte, refusé quand la confiance change ; fichiers en passif et actif.)*
  - [x] Poids sur `hold.exe` noté dans l'ADR 0008.
  - [x] **Inerte :** FTP n'est pas dans `offered_kinds`.
  - Limites connues (sans `MLST`, l'existence d'un nom vient de `SIZE`, sondé une fois par session, ou du listing de son dossier) :
    - un `SIZE` interdit dans certains dossiers seulement n'est pas couvert par la sonde : une fois `SIZE` jugé fiable, son `550` y vaut « absent » ;
    - le listing compare les noms à la casse près : sur un serveur insensible à la casse, sans `MLST` ni `SIZE` fiable, « a.txt » à côté de « A.txt » serait lu absent (très rare).
  - Écart voulu pour cette release : le résultat de la sonde de renommage sans écrasement reste en mémoire pour la session, comme pour SFTP (PR 7), et n'est pas noté dans la clé `probed` de la connexion, ce que demandent la spec (« Renommage sans écrasement » : « note dans la connexion ») et l'ADR 0008 (« dans la connexion, clé `probed` »). La sonde est donc refaite à chaque session : deux fichiers vides à noms propres à Hold (`.hold-probe-…`) créés dans le dossier, l'un renommé sur l'autre, puis tous deux supprimés ; aucun fichier de la personne n'est touché. Tâche à venir, à part : écrire ce résultat dans `probed`, revérifié si la version annoncée par le serveur change.
    - Le dossier sondé est celui de destination du renommage ; hors renommage (la question posée par la copie), le dossier d'accueil de la connexion.
    - Si les fichiers de sonde ne peuvent pas être créés, rien n'est gardé : Hold vérifie le nom avant ce renommage et sonde de nouveau au suivant. Si une suppression échoue, un fichier `.hold-probe-…` vide peut rester dans le dossier.
- **PR 13 (FTP, front).** Maquettes : `Ftp`, `ReglagesFtp`.
  - [ ] Le volet FTPS, `ftps` ou `ftp` à droite de la puce.
  - [ ] Le formulaire FTP, « Anonyme », et l'avertissement corail sans chiffrement.
  - [ ] FTP entre dans `offered_kinds`.

# PR 14 : build de validation + fiche de recette

- [ ] Un build de validation depuis `main` après la PR 13, installé sur le PC de test Windows.
- [ ] `docs/recette/sources-distantes.md` : une section par type, avec les cas de la spec (états, garanties, secrets, F4, déconnexion) ; chaque ligne a son résultat et sa capture.
- [ ] Sous Windows : SMB avec un autre compte et une lettre de session, le conflit de comptes, le Gestionnaire d'identification avant et après redémarrage de Hold et de Windows, avec et sans « Retenir » ; l'agent OpenSSH ; `Ctrl Alt T` ; FTPS d'un vrai hébergeur ; un certificat invalide.
- [ ] Vérifier qu'aucune clé n'a été écrite dans le registre (`HKCU\Network` inchangé) et qu'aucun secret n'est dans `settings.json` ni le journal.
- [ ] Les mesures de la spec : touche sous 16 ms pendant qu'un serveur se tait, premières lignes SFTP sous 300 ms, liste S3 utilisable dès la première page, 80 % du débit de `scp`.
- [ ] Les captures d'implémentation contre les maquettes, en clair et en sombre, à 1180 et 720 px.
- [ ] La section « Décisions prises par Ledge » de la spec est relue et complète.
- [ ] Tout ce qui n'a pas été vérifié est listé dans la livraison.

## Question pour pilot-lead

**La lettre de lecteur SMB à l'ouverture de session.** La spec (« Secrets », point SMB) prévoit une case « Reconnecter la lettre à l'ouverture de session », qui passe `CONNECT_UPDATE_PROFILE` à `WNetAddConnection2W`. Windows écrit alors un lecteur réseau persistant dans `HKCU\Network\<lettre>`. C'est ce que la règle du lot interdit : « rien dans le registre ni dans le shell, pas de lecteur réseau mappé persistant ». La spec et la règle se contredisent ; il faut choisir avant la PR 3.

- **A. Retirer la case.** La lettre d'une connexion SMB ne vaut que pour la session de Hold : Hold la crée quand il en a besoin (`CONNECT_TEMPORARY`) et la retire à sa fermeture. Qui veut une lettre permanente la crée dans l'Explorateur (« Connecter un lecteur réseau »).
- **B. Garder la case, décochée par défaut.** L'écriture dans le registre est faite par Windows, à la demande explicite de l'utilisateur ; Hold n'appelle aucun `Reg*`.
- **C. Retirer aussi la lettre.** Une connexion SMB n'a plus de champ « Lettre de lecteur » ; le partage reste dans CONNEXIONS.

**Recommandation : A.** La règle est une limite forte de l'équipe, et B la contourne par Windows : le résultat est le même lecteur persistant, que Hold ne nettoie pas ensuite. A garde la lettre utile (des programmes qui ne comprennent pas les chemins UNC), et la spec le prévoit déjà sans la case (« sinon Hold la recrée quand il en a besoin »). C retire une fonction validée par le propriétaire sans raison. Aucune maquette ne dessine la case (`ReglagesSmb` n'a que « Lettre de lecteur ») : rien à redessiner. ~~Si A est tranché, la décision 19 l'écrit dans la spec.~~

*Note du 2026-12-26 :* **tranchée : A, décision 28.** Coord l'a tranchée le 2026-12-26 : la case est retirée, la règle de la propriétaire de ne rien écrire dans le registre (2026-12-25) prime sur la spec du 2026-12-23. La spec (« Secrets », point SMB) et l'ADR 0008 sont à jour.
