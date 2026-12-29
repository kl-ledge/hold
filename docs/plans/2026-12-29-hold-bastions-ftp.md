# FTP à travers un bastion ou le proxy du PC : plan (PR 2)

**But :** une connexion FTP passe, commandes et transferts, par le bastion choisi ou par le proxy HTTP du PC, jamais en direct.
**Spec :** [`2026-12-29-hold-bastions-s3-ftp-design.md`](../specs/2026-12-29-hold-bastions-s3-ftp-design.md). Suit la [PR S3](2026-12-29-hold-bastions-s3.md).

1. **La voie** (`hold-remote` : `ftp/way.rs`). `Route` (les réglages) ouvre `Way` (directe, proxy, bastion), partagée par toute la session. Un transfert va à l'hôte de la connexion, au port annoncé.
2. **La fin d'un fichier** (`bastion.rs`, `Gate::tcp_to`). Chaque sens finit à part ; une coupure réinitialise la connexion.
3. **Les réglages et les textes** (`hold-core`). `proxy` dans une connexion FTP ; `AtProxy`, `PassiveOnly` ; le mot de passe lié au bastion.
4. **Le formulaire.** « Passer par », « Proxy », « Actif » grisé avec l'un ou l'autre.
5. **Vérifier.** `tests/ftp_way.rs` (tailles aux bords des tampons, coupure en pleine copie, port refusé, proxy qui refuse ou demande un compte) ; proftpd et vsftpd, en clair et chiffrés, derrière l'OpenSSH de `tools/remote-test`.
