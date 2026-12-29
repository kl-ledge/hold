# S3 à travers un bastion : plan (PR 1)

**But :** une connexion S3 passe par le bastion choisi, jamais en direct.
**Spec :** [`2026-12-29-hold-bastions-s3-ftp-design.md`](../specs/2026-12-29-hold-bastions-s3-ftp-design.md). FTP a son propre plan, après cette PR.
**Architecture :** `hold-core` décide la route ; `hold.exe` donne le bastion et son secret à `hold-s3.exe` dans `Connect` ; `hold-s3.exe` ouvre le bastion avec `hold_remote::bastion::Door`, et son client HTTP ouvre chaque connexion par lui.

## Règles pour toutes les tâches

- Aucune dépendance nouvelle dans `Cargo.lock`. Aucun secret dans un `Debug`, une trace ou une ligne de commande.
- FTP et SMB ne changent pas : ils gardent `bastion` sans s'en servir.
- Textes en français dans l'interface, commentaires en anglais ; noms inventés seulement.

## Tâches

1. **La route** (`hold-core` : `remote/route.rs`, `state/sessions.rs`, `state/trial.rs`, `state/bastions.rs`, `remote/connection.rs`). `RemoteKind::goes_by_bastion()` : SFTP et S3. `route` pour S3 : le bastion choisi, sinon direct, sans lire `ProxyJump`. `server_by` d'une connexion S3 est `server()` : la clé reste retenue. Tests : `s3_goes_by_the_bastion_chosen_and_by_no_proxy_jump`, `an_s3_key_is_kept_whatever_the_bastion`, session et « Tester » avec un `HopJob`, bastion disparu refusé sans rien demander au moteur.
2. **La porte** (`hold-remote` : `Cargo.toml`, `lib.rs`, `bastion.rs`, `ssh.rs`, `ssh/hosts.rs` venu de `sftp/`). Fonctionnalité `ssh`, incluse dans `sftp`. `Door::open(&HopAccess, step)`, `Door::stream_to(host, port)` : rouvre une session perdue, une à la fois ; un refus qui n'est pas une coupure ferme la porte pour de bon ; `Door::refused()` le dit. Tests avec `common::sshd` : rouverte après une coupure, une seule ouverture pour dix demandes à la fois, un mot de passe refusé n'est pas réessayé.
3. **Le canal des deux programmes** (`companion/{mod,wire,serve}.rs`). `Connect.hop`, version 5. Tests : le bastion, son secret et sa confiance arrivent ; le secret n'est dans aucun `Debug` ; `AtBastion` revient entier.
4. **`hold-s3`** (`https.rs`, `s3.rs`). Un client pour le service, par la porte et sans proxy ; un autre pour le compte, comme aujourd'hui. Tests avec le programme lui-même, un faux service et `common::sshd` : nom connu du seul bastion, aucune connexion directe, `HTTPS_PROXY` non utilisé, bastion coupé puis revenu. Contre MinIO, derrière l'OpenSSH de `tools/remote-test`.
5. **Le formulaire** (`settings/via.tsx`, `settings/connections.tsx`). « Passer par » sous l'accès ; la phrase sans le terminal ; la clé secrète gardée quand le bastion change.
6. **Les documents** : ADR 0008, `docs/features.md`, `CHANGELOG.md`, recette. Taille de `hold-s3.exe` avant et après dans la PR.

## Ce qui risque de mordre

- La connexion HTTP gardée ouverte par le client, alors que le bastion est tombé : la requête suivante en ouvre une autre (tâche 4).
- Plusieurs requêtes à la fois au moment où le bastion revient : une seule authentification (tâche 2).
- Le mot de passe du bastion changé pendant une session : pas de rafale de tentatives, qui bloquerait le compte (tâche 2).
- Un nom de bucket en tête d'hôte (`photos.s3…`) : résolu par le bastion lui aussi (tâche 4).
- Une adresse IPv6 comme point d'accès : donnée sans ses crochets (tâche 4).
