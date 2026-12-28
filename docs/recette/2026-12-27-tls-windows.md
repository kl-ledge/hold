# Recette de la vérification TLS sous Windows (choix 6, ADR 0008)

La vérification des certificats de `hold-remote::tls` (S3 avec la PR 10, FTPS avec la PR 12), essayée sur un vrai Windows :
le magasin de certificats de Windows, par `rustls-platform-verifier`, et la confiance donnée à un certificat par son empreinte SHA-256 (`trustedCert`).
Aucune fenêtre ici : celle du certificat vient avec la PR 11 (maquette `docs/mockups/sources-distantes/Certificat.dc.html`).
L'outil affiche les textes que cette fenêtre reprendra (`BadCertificate::title`, `text`, `valid`, `fingerprint_lines`).

## Le build

| | |
|---|---|
| Branche | `feat/remote-tls`, code de « feat(remote): TLS checked by Windows' store… » et l'outil `crates/hold-remote/examples/tls_check.rs` |
| Windows | 11, version 10.0.26300 |
| Bibliothèques | `rustls` 0.23.49 sur `ring`, `rustls-platform-verifier` 0.7.1 |
| Lancé par | `tools/win/hold-build cargo run -p hold-remote --example tls_check -- <adresse:port> <nom> [empreinte]` (cargo côté Windows) |

`tls_check` fait une poignée de main TLS par `hold_remote::tls::config`, puis dit « accepté » (code de sortie 0), ou le certificat refusé avec ses raisons et son empreinte (code 1).

## Les serveurs d'essai

Des serveurs `openssl s_server` dans WSL, joints depuis Windows par `127.0.0.1`, et des certificats faits pour l'essai, au nom inventé
`srv.exemple.lan`. L'autorité « Autorite d'essai Exemple » n'est pas dans le magasin de Windows : rien n'a été installé dans ce magasin.
Pour le certificat valide, `example.com`, le domaine réservé à la documentation, avec son vrai certificat.

```bash
# une autorité que Windows ne connaît pas
openssl req -x509 -newkey rsa:2048 -nodes -keyout ca.key -out ca.pem -days 3650 \
  -subj "/CN=Autorite d'essai Exemple" \
  -addext "basicConstraints=critical,CA:TRUE" -addext "keyUsage=critical,keyCertSign,cRLSign"
# deux certificats pour srv.exemple.lan signés par elle (openssl ca, -startdate et -enddate) :
#   inconnue.pem, du 01/12/2026 au 01/12/2028 ; expire.pem, du 01/12/2025 au 01/12/2026
# et un certificat signé par lui-même
openssl req -x509 -newkey rsa:2048 -nodes -keyout autosigne.key -out autosigne.pem -days 730 \
  -subj "/CN=srv.exemple.lan" -addext "subjectAltName=DNS:srv.exemple.lan"

openssl s_server -accept 8443 -www -cert autosigne.pem -key autosigne.key
openssl s_server -accept 8444 -www -cert inconnue.pem -key inconnue.key -cert_chain ca.pem
openssl s_server -accept 8445 -www -cert expire.pem -key expire.key -cert_chain ca.pem
```

Les empreintes ci-dessous sont celles des certificats de cet essai : refaits, ils en ont d'autres.

## Les cas, le 27/12/2026

- [x] **Certificat valide.** `tls_check -- example.com:443 example.com`

  ```
  accepté : la connexion à example.com est ouverte
  ```

- [x] **Certificat expiré.** `tls_check -- 127.0.0.1:8445 srv.exemple.lan`

  ```
  refusé : Le certificat de srv.exemple.lan n'est pas valide
  Le certificat a expiré le 01/12/2026. Le certificat vient d'une autorité que Windows ne connaît pas. Hold ne s'est pas connecté.
    Nom      srv.exemple.lan
    Valide   du 01/12/2025 au 01/12/2026  (en faute)
    SHA-256  25:59:C6:90:9E:A0:16:56:F1:57:DE:2F:7A:A0:ED:77
             86:0F:A3:C4:87:68:F8:2B:6B:9F:63:75:8F:7F:F7:14
  raisons : [Expired { on: "01/12/2026" }, UnknownAuthority]
  ```

  Windows nomme une raison, ici l'autorité inconnue (`CERT_E_UNTRUSTEDROOT`). L'expiration est lue dans le certificat lui-même, comme prévu.

- [x] **Autorité inconnue.** `tls_check -- 127.0.0.1:8444 srv.exemple.lan`

  ```
  refusé : Le certificat de srv.exemple.lan n'est pas valide
  Le certificat vient d'une autorité que Windows ne connaît pas. Hold ne s'est pas connecté.
    Nom      srv.exemple.lan
    Valide   du 01/12/2026 au 01/12/2028
    SHA-256  63:5F:A5:DD:B5:F3:D5:A3:83:53:D2:01:11:83:E6:55
             B6:30:FC:41:40:E5:FD:2E:9C:3E:2C:80:3D:A9:CB:2E
  raisons : [UnknownAuthority]
  ```

- [x] **Refusé, puis accepté par son empreinte.** Le certificat signé par lui-même, sans empreinte, puis avec la sienne, puis avec une autre.

  `tls_check -- 127.0.0.1:8443 srv.exemple.lan`

  ```
  refusé : Le certificat de srv.exemple.lan n'est pas valide
  Le certificat est signé par le serveur lui-même. Hold ne s'est pas connecté.
    Nom      srv.exemple.lan
    Valide   du 27/12/2026 au 26/12/2028
    SHA-256  54:95:00:45:59:E6:85:E3:AB:61:F7:73:F2:D0:11:BB
             BC:7B:3D:E4:7B:E4:63:6B:B7:AB:E0:4D:83:D6:EF:52
  raisons : [SelfSigned]
  ```

  `tls_check -- 127.0.0.1:8443 srv.exemple.lan 54:95:00:45:59:E6:85:E3:AB:61:F7:73:F2:D0:11:BB:BC:7B:3D:E4:7B:E4:63:6B:B7:AB:E0:4D:83:D6:EF:52`

  ```
  accepté : la connexion à srv.exemple.lan est ouverte
  ```

  `tls_check -- 127.0.0.1:8443 srv.exemple.lan 00:00:…:00` (32 octets nuls : la connexion faisait confiance à un autre certificat)

  ```
  refusé : Le certificat de srv.exemple.lan n'est pas valide
  Ce n'est plus le certificat auquel vous aviez fait confiance. Le certificat est signé par le serveur lui-même. Hold ne s'est pas connecté.
  raisons : [SelfSigned]
  ```

- [x] **En plus : mauvais nom.** `tls_check -- 127.0.0.1:8444 autre.exemple.lan`

  ```
  refusé : Le certificat de autre.exemple.lan n'est pas valide
  Le certificat est émis pour srv.exemple.lan, pas pour autre.exemple.lan. Le certificat vient d'une autorité que Windows ne connaît pas. Hold ne s'est pas connecté.
    Nom      srv.exemple.lan  (en faute)
  raisons : [WrongName { issued_for: "srv.exemple.lan", expected: "autre.exemple.lan" }, UnknownAuthority]
  ```

## Ce qui n'est pas vu

- Un certificat expiré, ou au mauvais nom, d'une autorité que Windows **connaît** : Windows dirait alors lui-même `CERT_E_EXPIRED` ou `CERT_E_CN_NO_MATCH`. Il faudrait installer une racine d'essai dans le magasin de Windows : pas fait sur ce PC.
- Un certificat révoqué, et un serveur qui n'envoie pas sa chaîne (chaîne incomplète, raison « Windows a refusé ce certificat : … (0x…) »).
- La fenêtre elle-même (PR 11) et FTPS (PR 12) : ils n'existent pas encore.
