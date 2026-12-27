# Recette de FTPS sous Windows (PR 12)

FTPS de `hold-remote::ftp`, essayé sur un vrai Windows : une connexion ouverte comme Hold l'ouvre (`Ftp::connect`),
avec la vérification TLS commune (`docs/recette/2026-12-27-tls-windows.md`), puis des dossiers listés et des fichiers lus,
chacun par sa propre connexion des fichiers, chiffrée. Aucune fenêtre ici : le volet et le formulaire FTP viennent avec la PR 13.

## Le build

| | |
|---|---|
| Branche | `feat/remote-ftp`, code de « feat(remote): FTPS explicit and implicit on the common TLS check » et l'outil `crates/hold-remote/examples/ftps_check.rs` |
| Bibliothèques | `suppaftp` 13.1, `rustls` 0.23.49 sur `ring` (TLS 1.2 pour FTPS), `rustls-platform-verifier` 0.7.1 |
| Lancé par | `tools/win/hold-build cargo run -p hold-remote --example ftps_check -- <hôte> <port> <explicit\|implicit> [empreinte]` (cargo côté Windows) |

`ftps_check` se connecte en anonyme et en passif, puis liste `/` et chaque dossier trouvé, et lit chaque fichier.
Il sort avec 0 quand tout est venu, 1 quand le certificat est refusé (avec ce que Hold en dirait et son empreinte), 2 sinon.

## Le serveur d'essai

Le `vsftpd` de `tools/remote-test` (image `hold-remote-test-ftp`) en FTPS implicite, lancé à part pour être joint depuis Windows :
ses ports publiés sur `127.0.0.1` seulement (WSL en réseau « mirrored » partage `127.0.0.1` avec Windows), et son adresse passive `127.0.0.1`.
Son certificat est signé par lui-même, au nom inventé `ftps.exemple.lan`, fait à son démarrage. Il exige le chiffrement des connexions
des fichiers et la reprise de la session TLS de la connexion de contrôle (`require_ssl_reuse`).

```bash
docker run -d --name hold-ftps-windows --init --network hold-remote-ftp --ip 10.80.16.14 \
  -p 127.0.0.1:2990:990 -p 127.0.0.1:31000-31099:31000-31099 \
  -e HOLD_FTP_PASSWORD=… hold-remote-test-ftp vsftpd-tls 127.0.0.1
# quelques fichiers pour l'anonyme : /pub/lisez-moi.txt, /pub/docs/b.txt, /pub/docs/donnees.bin (200 000 octets)
```

Le `proftpd` (FTPS explicite) n'a pas été joint depuis Windows : son adresse passive est celle de son conteneur, que Windows n'atteint pas.

## Les cas

| Cas | Commande | Résultat |
|---|---|---|
| Certificat signé par le serveur lui-même | `ftps_check 127.0.0.1 2990 implicit` | Refusé (code 1). « Le certificat de 127.0.0.1 n'est pas valide », « Le certificat est signé par le serveur lui-même. Hold ne s'est pas connecté. », raisons `[SelfSigned]`, empreinte `61:B4:…:7E:B8` |
| Le même, son empreinte en confiance | `… implicit 61:B4:B7:32:…:7E:B8` | Accepté (code 0) : `/`, `/pub`, `/pub/docs` listés, 3 fichiers lus (25, 2 et 200 000 octets) ; « 6 connexion(s) des fichiers chiffrées, toutes ouvertes » |
| Une autre empreinte en confiance | `… implicit 00:00:…:00` | Refusé (code 1) : « Ce n'est plus le certificat auquel vous aviez fait confiance. Le certificat est signé par le serveur lui-même. » |

Les textes cités sont ceux de `CertFor::Other`, que l'outil affichait lors de l'essai ; il affiche depuis ceux de FTPS (`CertFor::Ftp`),
que la fenêtre dira : « Hold ne s'est pas connecté, et ne passe jamais en FTP sans chiffrement à votre place. »

Six connexions des fichiers ont repris la session TLS de la connexion de contrôle : c'est ce que TLS 1.2 permet, là où un
ticket TLS 1.3 ne sert qu'une fois (le troisième transfert était refusé par `proftpd`, d'où le choix de TLS 1.2 pour FTPS).

## Non vérifié sous Windows

- FTPS explicite (`AUTH TLS`) : vérifié contre `proftpd` sous Linux seulement (`crates/hold-remote/tests/ftp.rs`).
- Le mode actif, l'écriture, le renommage et `MFMT` en FTPS : sous Linux seulement.
- Un vrai hébergeur en FTPS, avec un certificat d'une autorité connue (plan, recette Windows de la mission).
