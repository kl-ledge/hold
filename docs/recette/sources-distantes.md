# Recette des sources distantes (SMB, SFTP, FTP/FTPS, S3)

Spec : [`../specs/2026-12-23-hold-sources-distantes-design.md`](../specs/2026-12-23-hold-sources-distantes-design.md) · Plan : [`../plans/2026-12-26-hold-sources-distantes.md`](../plans/2026-12-26-hold-sources-distantes.md) (PR 14) · Maquettes : [`../mockups/sources-distantes/`](../mockups/sources-distantes/).

**Une case vide veut dire : pas encore vu dans la fenêtre.** Chaque ligne reçoit son résultat (« oui », « non : … » avec ce qui a été vu à la place) et, quand un écran est en jeu, le nom de sa capture. Les captures restent en local, hors git. Les tests sous Linux (doubles en mémoire, conteneurs) ne remplacent pas une ligne de cette fiche : ils disent ce qui est déjà prouvé côté code, la fiche dit ce qu'on voit sur Windows.

Noms : seulement des noms inventés, dans la fiche comme dans les captures. Les serveurs s'appellent `srv.exemple.lan`, `vps-prod`, `hebergeur-perso`, `s3-compat`, les adresses `192.0.2.x`, le compte de test `alice`. Une vraie adresse du réseau local, un vrai nom de machine ou un mot de passe n'entre jamais ici : une capture qui en montre un est refaite ou floutée avant d'être citée.

## Le build

| | |
|---|---|
| Commit (main ou branche de validation) | |
| Artefact (`hold-<sha court>-setup`) et version | |
| Types proposés (`offered_kinds`) dans ce build | |
| PC, Windows (version) | |
| Date, qui a joué la fiche | |

## Les serveurs d'essai

| Type | Serveur | Où | Noté dans la fiche comme |
|---|---|---|---|
| SMB | Samba, partages `photos` (garde les flux NTFS) et `sans-flux` (ne les garde pas), compte `alice`, fichiers fictifs | Machine du réseau local (adresse donnée hors fiche ; port 445 joint depuis le PC de test le 2026-12-28) | `\\srv.exemple.lan\photos`, `\\srv.exemple.lan\sans-flux` |
| SFTP | OpenSSH en conteneur (`tools/remote-test`, `10.80.15.0/24`) | WSL, joint depuis Windows par `127.0.0.1:2222` | `vps-prod` |
| FTP, FTPS | ProFTPD et vsftpd en conteneurs (`10.80.16.0/24`), certificats signés par le serveur lui-même pour `ftps.exemple.lan` et `127.0.0.1`, refaits à chaque démarrage | WSL, joints depuis Windows sur `127.0.0.1` : `2990` FTPS implicite (vsftpd) ; `2121` FTPS explicite (ProFTPD) ; `2122` FTPS explicite qui refuse `PROT P` (4.4) ; `2123` clair, vsftpd, écrase au renommage, sans `MLSD` (4.5, 4.7) ; `2124` clair, ProFTPD, sans `AUTH TLS`, `AllowOverwrite off` (4.3, 4.8). Compte inventé, ou anonyme en lecture | `hebergeur-perso` |
| FTPS réel | Un vrai hébergeur, compte du propriétaire | Internet | `hebergeur-perso` (jamais son nom) |
| S3 | MinIO et Versity en conteneurs (`hold-remote-test`, `10.80.15.0/24`) ; un bucket avec versions, un sans ; un compte limité à un bucket. Le service « sans `If-Match` » est celui que la sonde de Hold note ainsi ; s'il n'y en a aucun, 5.6c, 5.10 et 5.12 vont dans « Non vérifié » | WSL | `s3-compat` |

Le compte, le mot de passe et l'adresse de chaque serveur sont donnés à celui qui joue la fiche hors du dépôt. Aucun n'est écrit ici.

## 0. Contrôles d'ensemble (avant et après la fiche)

| | Geste | Attendu | Vu |
|---|---|---|---|
| 0.1 | Avant la fiche : `reg query HKCU\Network` | Noter la liste (souvent vide) | |
| 0.2 | Après la fiche, même commande | La même liste : aucune lettre persistante écrite (décision 28) | |
| 0.3 | Après la fiche : chercher chaque mot de passe et clé secrète utilisés dans `%APPDATA%\Hold\settings.json` | Absents ; `connections` ne porte que des champs sans secret | |
| 0.4 | Même recherche dans le journal de Hold et dans `trace.log` (lancé avec `HOLD_TRACE=1`) | Absents | |
| 0.5 | Gestionnaire d'identification (Panneau de configuration › Informations d'identification Windows) | Les cibles `Hold/<id>/password`, `Hold/<id>/secret-key`, `Hold/<id>/passphrase` des connexions retenues ; pour SMB, l'identifiant Windows du serveur, pas de cible `Hold/…` | |
| 0.6 | Aucune fenêtre UAC pendant toute la fiche (le service « Agent d'authentification OpenSSH » est démarré avant la fiche, ce qui demande une élévation à Windows, pas à Hold : le noter) | Aucune élévation demandée par Hold | |

## 1. Connexions : lecteurs et Paramètres

| | Geste | Attendu | Vu |
|---|---|---|---|
| 1.1 | Alt F1 | La fenêtre des lecteurs a la rubrique CONNEXIONS, avec « Nouvelle connexion… » (N) et « Gérer les connexions… » (G) ; maquette `fenetre-lecteurs` | |
| 1.2 | Ctrl , › Connexions sans aucune connexion | Le choix du type s'ouvre seul, carte 1 au focus, « Choisissez un type : 1, 2, 3 ou 4, ou un clic. » ; maquette `connexions-vide`, état A | |
| 1.2b | Puis « Annuler » ou Échap | « Aucune connexion enregistrée. », « Aucune connexion », bouton « Nouvelle connexion » ; maquette `connexions-vide`, état B | |
| 1.3 | « Nouvelle connexion » | Le choix du type : quatre cartes (seulement les types proposés par ce build), touches 1 à 4, Échap retire la ligne neuve sans demande | |
| 1.4 | Une carte, puis Échap dans le formulaire après avoir rempli un champ | « Abandonner les champs remplis ? », « Rester » par défaut | |
| 1.5 | Créer une connexion de chaque type proposé | Elle apparaît dans la liste et sous CONNEXIONS, avec son chiffre, son icône et son adresse en mono | |
| 1.6 | Nom déjà pris, nom avec `/`, port 70000 | « Ce nom est déjà pris. », « Un nom de connexion ne peut pas contenir / : @ », « Le port est un nombre de 1 à 65535. » | |
| 1.7 | « Tester » sur chaque type | « Connexion réussie en … s. » ou l'erreur en corail ; la fenêtre reste utilisable pendant « Test… » | |
| 1.8 | Modifier un champ sans appliquer, puis choisir une autre ligne | « Les changements de … ne sont pas appliqués. », « Rester » par défaut | |
| 1.9 | Appliquer un changement d'hôte sur une connexion ouverte | « Appliqué. La session ouverte garde les anciens réglages jusqu'à la déconnexion… » ; la fenêtre des lecteurs dit « connectée · anciens réglages » | |
| 1.10 | Ranger : glisser une connexion dans un groupe, Alt ↑ / Alt ↓ | L'ordre et les groupes suivent dans la fenêtre des lecteurs | |
| 1.11 | Supprimer une connexion avec 2 onglets ouverts dessus et une copie en cours | La confirmation le dit ; les onglets reviennent au local, la copie finit, les favoris restent grisés | |
| 1.12 | Plus de neuf connexions | Les suivantes n'ont pas de chiffre, `/` puis des lettres y mène | |
| 1.13 | Une adresse tapée (Ctrl L) sans connexion, puis ouverture réussie | La ligne d'alerte propose une fois « Garder … comme connexion » (pas pour SMB) ; la puce du volet et les phrases (« Sur …, ») nomment la connexion par son hôte, ou son bucket pour S3, jamais par un nom comme « t1 » | |

## 2. SMB

| | Geste | Attendu | Vu |
|---|---|---|---|
| 2.1 | Ctrl L `\\srv.exemple.lan` | Ses partages, taille « <PARTAGE> », sans les partages cachés ; Ctrl H les montre | |
| 2.2 | F5, F8 sur un partage | « Un partage ne se crée ni ne se supprime depuis Hold : ouvrez-le pour en gérer le contenu. » | |
| 2.3 | Ouvrir `photos` avec un compte Windows refusé | « Se connecter à srv.exemple.lan » ; maquette `SmbIdentifiants` | |
| 2.4 | Mauvais mot de passe | « Identifiants refusés par srv.exemple.lan. » en corail, la fenêtre reste | |
| 2.5 | `alice` et le bon mot de passe, « Retenir » cochée | Le partage s'ouvre ; un identifiant Windows du serveur est écrit (Gestionnaire) | |
| 2.6 | Connexion SMB enregistrée avec « Un autre compte » et une lettre | La lettre apparaît dans l'Explorateur pendant que Hold est ouvert | |
| 2.7 | Quitter Hold | La lettre disparaît ; `HKCU\Network` inchangé (0.2) | |
| 2.8 | Explorateur connecté au serveur avec un autre compte, puis Hold avec `alice` | « Windows est déjà connecté à srv.exemple.lan avec un autre compte (lecteur Z: ou un autre programme). Hold ne ferme pas cet accès. » ; « Ouvrir avec le compte déjà connecté » par défaut | |
| 2.9 | Hold déjà connecté avec un compte, puis un autre compte dans Hold | « Hold est déjà connecté à srv.exemple.lan avec … » ; « Fermer cet accès et réessayer » | |
| 2.10 | Une seconde connexion SMB sur le même serveur avec un autre compte | Refus à l'enregistrement : « `\\srv.exemple.lan` a déjà une connexion avec … : Windows n'accepte qu'un compte par serveur. » | |
| 2.11 | Copier vers `\\srv.exemple.lan` seul | « Indiquez un dossier de ce serveur : `\\srv.exemple.lan\partage`. » | |
| 2.12 | Serveur éteint ou injoignable | « `\\srv.exemple.lan\photos` ne répond pas. » en 2 s au plus ; la fenêtre ne fige pas | |
| 2.13 | Supprimer la connexion SMB | La case « Oublier aussi le mot de passe de srv.exemple.lan retenu par Windows », décochée | |
| 2.14 | Redémarrer Hold, puis Windows, et rouvrir `photos` (avec « Retenir ») | Ouvert sans redemander ; sans « Retenir », redemandé | |
| 2.15 | F5 d'un fichier local qui a un flux NTFS nommé (`note.txt:note`, pas seulement `Zone.Identifier`, jamais signalé) vers `\\srv.exemple.lan\photos` | Copié avec son flux, sans question ni alerte | |
| 2.16 | F5 du même fichier vers `\\srv.exemple.lan\sans-flux` (partage qui ne garde pas les flux) | Pas de question ; après la copie, la ligne d'alerte : « 1 fichier copié sans ses données annexes : … ne peut pas les garder. L'original les a encore. » | |
| 2.17 | F6 du même fichier vers `\\srv.exemple.lan\sans-flux` | La question « Données annexes perdues » (« … ne peut pas garder les données annexes de … »), « Annuler » ou « Déplacer quand même » ; rien n'est déplacé sans réponse | |

## 3. SFTP

| | Geste | Attendu | Vu |
|---|---|---|---|
| 3.1 | Première connexion à `vps-prod` | « Première connexion à vps-prod » avec l'empreinte SHA-256 ; « Faire confiance » l'ajoute à `known_hosts` ; maquette `HoteInconnu` | |
| 3.2 | Empreinte changée (conteneur recréé avec une autre clé) | « L'empreinte de vps-prod a changé », « Ne pas se connecter » par défaut, « Remplacer l'empreinte… » demande une seconde confirmation ; maquettes `Empreinte`, `EmpreinteClair` | |
| 3.3 | Authentification par l'agent OpenSSH de Windows (service lancé, clé chargée) | Connecté sans mot de passe ; l'étape « Authentification par … » s'affiche si c'est long | |
| 3.4 | Clé avec phrase de passe | « Phrase de passe de id_ed25519 » ; refusée : texte en corail, la fenêtre reste | |
| 3.5 | Mot de passe, « Retenir » cochée, puis redémarrage de Hold et de Windows | Pas redemandé ; sans « Retenir », redemandé après le redémarrage de Hold | |
| 3.5b | F6 d'un fichier local qui a un flux NTFS nommé vers un volet `vps-prod` | La question « Données annexes perdues » avec « vps-prod » à la place du lecteur, comme pour un disque FAT32 ; « Annuler » ne déplace rien ; « Déplacer quand même » déplace le fichier sans son flux, puis le message après le choix | |
| 3.6 | Parcourir, trier, marquer, F7, Maj F6, F8 | Comme un dossier local ; F8 dit « définitivement » | |
| 3.7 | Maj F5 | « vps-prod ne sait pas dupliquer un fichier : … » | |
| 3.8 | Ctrl C dans le volet SFTP | « Pour sortir ces fichiers de vps-prod, copiez-les vers l'autre volet. » | |
| 3.9 | `Ctrl Alt T` | Le Terminal de Windows avec `ssh` sur ce serveur, dans ce dossier | |
| 3.10 | Un mot autre que `cd` dans la ligne de commande | « Sur vps-prod, la ligne de commande ne comprend que cd. » | |
| 3.11 | Conteneur arrêté pendant un listage | « La connexion à vps-prod est perdue. Nouvel essai dans 5 s. », liste à 50 %, point corail sur la puce, « · hors ligne » ; maquette `Perdue` | |
| 3.11b | Conteneur laissé arrêté | Trois essais (2 s, 5 s, 15 s), puis « Reconnecter » seul | |
| 3.11c | Conteneur arrêté pendant un envoi vers `vps-prod`, puis relancé | La copie passe « en pause » (corail), détail « connexion perdue · reprise au retour », et reprend seule ; sans `check-file`, le fichier recommence (« repris depuis le début ») | |
| 3.11d | F6 d'un fichier de `vps-prod` vers le disque | La carte finit par « Copie faite. Les … sources sur vps-prod sont gardées. » et « Supprimer les sources sur vps-prod… », qui ouvre « Supprimer définitivement » avec « vps-prod ne permet pas de supprimer à condition. Une modification faite sur ces fichiers depuis la copie serait perdue. » | |
| 3.12 | Hôte inexistant | « Nom d'hôte introuvable : … » ; port fermé : « … ne répond pas (délai de 15 s dépassé). » | |

## 4. FTP et FTPS

| | Geste | Attendu | Vu |
|---|---|---|---|
| 4.1 | Formulaire FTP, choisir « FTPS implicite » | Le port passe de 21 à 990, avec l'aide « Le FTPS implicite utilise en général le port 990. » (seulement en implicite) ; revenu à « explicite », 21 ; un port écrit à la main est gardé ; maquette `ftps-implicite-port` | |
| 4.1b | Adresse avec `:21` tapé, puis « FTPS implicite » | Le port reste 21 | |
| 4.1c | Adresse sans port collée dans « Adresse » | Aucun port n'est ajouté à l'adresse ; le port utilisé est 21, ou 990 en implicite | |
| 4.2 | « Aucun : FTP simple » | « Sans chiffrement, le mot de passe et les fichiers passent en clair sur le réseau. » en corail | |
| 4.3 | FTPS explicite sur un serveur sans `AUTH TLS` | « Ce serveur ne propose pas le chiffrement. » ; jamais de repli en clair | |
| 4.4 | FTPS contre `ftps-noprot` (refuse `PROT P`) | « Ce serveur chiffre la connexion, mais refuse de chiffrer les fichiers : Hold ne s'est pas connecté. » | |
| 4.5 | Parcourir en passif, puis en actif (`2123`) | Les deux listent ; les dates à la minute, ce serveur n'ayant pas `MLSD` | |
| 4.6 | Envoyer un fichier, l'interrompre | La copie recommence le fichier : « repris depuis le début » | |
| 4.7 | Remplacer un fichier existant sur un serveur qui écrase au renommage (conteneur `ftp-vsftpd`) | Fenêtre « Remplacer sur hebergeur-perso » avec « … pourrait être écrasé. », « Annuler » par défaut ; maquette `remplacer-sans-condition` | |
| 4.8 | Remplacer sur un serveur qui refuse d'écraser (conteneur `ftp-proftpd`, `AllowOverwrite off`) | Pas de confirmation ; la carte finit par « … l'ancien est gardé sous .….hold-…-ancien » et « Supprimer l'ancien… » | |
| 4.8b | Ctrl , › « Anciens fichiers gardés sur les serveurs », après 4.8 | L'ancien gardé, avec son chemin, « Ouvrir le dossier » et « Supprimer… » | |
| 4.9 | FTPS d'un vrai hébergeur (compte du propriétaire) | Connexion, listage, envoi et réception d'un petit fichier ; certificat accepté par le magasin de Windows | |

## 5. S3

| | Geste | Attendu | Vu |
|---|---|---|---|
| 5.0 | Installer le build (sans aucune case de composant dans v0.9.12), puis le désinstaller | `hold-s3.exe` est dans le dossier de `hold.exe`, et une connexion S3 s'ouvre sans la phrase du composant absent (maquette `composant-s3`) ; la désinstallation le retire | |
| 5.1 | Connexion « Autre service compatible S3 », point d'accès MinIO, clés d'accès, « Retenir la clé secrète » | Ouverte ; la clé secrète est dans le Gestionnaire, pas dans `settings.json` | |
| 5.2 | Accès par « Profil AWS » (`%USERPROFILE%\.aws`) | La liste des profils ; Hold ne copie pas les clés | |
| 5.2b | Paramètres › Connexions › Nouvelle › Amazon S3 › « Profil AWS », avec le `.aws` de test | La liste montre les profils du `.aws` de test, sans erreur ni liste vide. Seule preuve possible : la CI ne lance pas la fenêtre, et Windows refuse une commande que l'ACL de Tauri n'autorise pas | |
| 5.3 | Compte limité à un bucket, sans bucket indiqué | « Ce compte ne peut pas lister les buckets : indiquez le bucket dans la connexion. » | |
| 5.4 | Bucket de 41 000 objets | « Lecture… 41 000 éléments · bucket s3 », la liste utilisable dès la première page ; maquette `Beaucoup` | |
| 5.5 | Objet `photos/` non vide à côté du préfixe `photos/` | Ligne grisée « (objet photos/) » avec sa taille ; copié vers le disque : le conflit nommé, « Ignorer cet objet » par défaut | |
| 5.6 | Maj F6 sur un dossier | « Un dossier S3 ne se renomme pas : copiez-le sous le nouveau nom, puis supprimez l'ancien. » | |
| 5.6b | Maj F6 sur un fichier, service avec `If-Match` | Renommé : l'ancien objet est supprimé | |
| 5.6c | Maj F6 sur un fichier, service sans `If-Match` | Les deux objets restent ; la ligne d'alerte propose « Supprimer l'ancien… » | |
| 5.7 | Maj F5 sur un fichier | Copie sur le serveur | |
| 5.8 | Objet Glacier (ou classe simulée) | « Ce fichier est archivé : il faut le restaurer dans la console S3 avant de le lire. » | |
| 5.9 | Envoi d'un gros fichier (plus de 100 Mo), coupé puis repris | Reprise par morceaux (même envoi) ; la carte dit « copié » ou « vérifié » selon la somme rendue | |
| 5.10 | Remplacer dans un bucket sans `If-Match` ni versions | Fenêtre « Remplacer sur s3-compat » : « s3-compat ne permet pas de remplacer à condition, et ce bucket ne garde pas les versions. … », « Annuler » par défaut | |
| 5.11 | Même chose dans un bucket qui garde les versions | Pas de confirmation ; l'ancien reste comme version | |
| 5.12 | F6 depuis S3 sans `If-Match` | « Copie faite. Les … sources sur s3-compat sont gardées. » et « Supprimer les sources sur s3-compat… » | |
| 5.13 | Date d'un fichier copié vers S3 puis revenu | La date d'origine (métadonnée `mtime`) | |
| 5.14 | Liste refusée dans un sous-dossier, puis F8 sur le dossier | « Une partie de photos/ ne peut pas être lue : rien n'est supprimé. » | |
| 5.15 | Clés d'accès, clé secrète fausse, avec puis sans bucket indiqué ; puis « Tester » | La connexion ne s'ouvre pas : « Clé secrète refusée par s3-compat. » et la clé est redemandée ; rien n'est retenu. « Tester » échoue avec les mêmes mots | |
| 5.16 | Clés d'accès, identifiant de clé inconnu | « Clé d'accès refusée par s3-compat : vérifiez-la dans la connexion. », rien n'est redemandé, la connexion ne s'ouvre pas | |
| 5.17 | « Profil AWS » dont la clé est refusée (fichier `.aws` de test) | « Clé du profil default refusée par s3-compat : vérifiez-la dans C:\Users\…\.aws\credentials. » (le chemin réel lu, seul en Geist Mono) ; aucune fenêtre de clé secrète | |
| 5.18 | Bucket indiqué que le compte n'a pas le droit de lire | « Accès refusé : s3://s3-compat/<bucket> » en ligne d'alerte, la connexion ne s'ouvre pas | |
| 5.19 | Même formulaire Amazon S3 : coller `s3://<bucket>` d'un bucket Amazon public existant (accès internet nécessaire : Hold envoie un seul `HEAD` à `s3.amazonaws.com`, sans compte) | La région se remplit seule, et c'est celle que rend `curl.exe -sI https://s3.amazonaws.com/<bucket>` (en-tête `x-amz-bucket-region`). Le nom du bucket ne s'écrit ni ici ni dans le rapport. Sans internet : non vérifié, avec la raison | |

## 6. TLS et certificat (FTPS, S3)

| | Geste | Attendu | Vu |
|---|---|---|---|
| 6.1 | Serveur avec un certificat d'une autorité inconnue | « Le certificat de srv.exemple.lan n'est pas valide », raison « autorité inconnue », empreinte SHA-256 sur deux lignes, sélectionnable, Ctrl C la copie ; « Ne pas se connecter » par défaut ; maquette `Certificat` | |
| 6.2 | « Faire confiance à ce certificat… » | Seconde confirmation ; puis connecté ; la confiance est notée dans la connexion | |
| 6.3 | Même serveur, nouveau certificat (redémarrer son conteneur FTPS en fait un) | Redemandé | |
| 6.4 | Certificat expiré | « expiré le … » | |
| 6.5 | Certificat émis pour `srv.exemple.lan` et `192.0.2.10`, joint par `192.0.2.99` | « Le certificat est émis pour srv.exemple.lan et 192.0.2.10, pas pour 192.0.2.99. » ; ligne « Nom » avec tous les noms ; maquette `certificat-ip` | |
| 6.6 | Certificat à quatre noms ou plus | « et 1 autre » au singulier, « et N autres » au-delà | |
| 6.7 | Certificat dont Hold ne lit pas les noms | « Le certificat n'est pas émis pour 192.0.2.99. », ligne « Nom » « Noms illisibles » en police normale, encre secondaire | |
| 6.8 | Certificat valide d'un vrai service | Accepté sans question | |

## 7. Ouvrir, modifier et renvoyer (Entrée, F3, F4)

| | Geste | Attendu | Vu |
|---|---|---|---|
| 7.1 | Entrée sur un fichier distant de plus de 600 ms à recevoir | Carte « Recevoir … pour l'ouvrir », puis ouvert en lecture seule | |
| 7.2 | F3 et Ctrl Q sur un texte de plus de 2 Mo | Ses 2 premiers Mo, avec la ligne « Début du fichier : 2 Mo sur … » (décision 82) | |
| 7.2b | F3 et Ctrl Q sur une image de plus de 16 Mo | Seulement sa fiche | |
| 7.3 | F4, modifier, enregistrer | Carte « Renvoyer … → vps-prod » ; le fichier change sur le serveur | |
| 7.4 | F4, le fichier change sur le serveur entre-temps, puis enregistrer | « … a changé sur vps-prod depuis que vous l'avez ouvert. », « Annuler » par défaut | |
| 7.5 | F4 sur SFTP ou FTP, quatre renvois, fermer l'éditeur | « … renvoyé 4 fois · 4 anciens gardés sur vps-prod » et « Supprimer les 4 anciens… » | |
| 7.6 | Fermer Hold avec une copie modifiée non renvoyée | La question de la maquette `fermeture-non-renvoyes`, avant « Des copies sont en cours » ; Échap vaut « Garder la copie » | |
| 7.7 | Tuer Hold (Gestionnaire des tâches) pendant une édition, le relancer | « Modifications non renvoyées » avec la copie ; maquettes `NonRenvoyes`, `non-renvoyes-etats` | |
| 7.8 | « Renvoyer… » dans cette fenêtre | « Renvoi à vps-prod… » ; pendant le renvoi, « Abandonner… » et « Renvoyer… » sont grisés, « Ouvrir la copie » et « Garder pour plus tard » restent actifs (ce dernier ferme la fenêtre, le renvoi continue) | |
| 7.9 | Supprimer la connexion de l'édition, puis relancer Hold | « Sa connexion a été supprimée : Hold ne sait plus vers quel serveur le renvoyer. » | |
| 7.10 | Effacer la copie d'édition de son dossier, puis relancer Hold | « La copie n'est plus dans son dossier : il n'y a rien à renvoyer. » | |

## 8. Copies et déconnexion

| | Geste | Attendu | Vu |
|---|---|---|---|
| 8.1 | F5 d'un fichier et d'un dossier du PC vers un volet `vps-prod` (SFTP), par la fenêtre « Copier » | La destination proposée en adresse est acceptée telle quelle, aussi pour une adresse tapée avec un utilisateur et un port ; sous « Si un fichier existe », la phrase du type (SFTP et FTP : « Sur vps-prod, l'ancien fichier est gardé à côté sous un nom caché ; vous pourrez le supprimer ensuite. » ; S3 : « Sur s3-compat, un fichier remplacé ne va pas à la corbeille : il est perdu. ») ; la copie arrive sur le serveur et le volet distant la montre tout de suite, sans Ctrl R | |
| 8.1b | Même F5 vers un volet `hebergeur-perso` (FTP), puis vers un volet `s3-compat` (S3) | Même chose pour chaque type | |
| 8.1c | F6 d'un fichier et d'un dossier du PC vers chacun des trois volets (SFTP, FTP, S3), par la fenêtre | Déplacés : présents sur le serveur, retirés du PC seulement après leur copie finie | |
| 8.2 | Deux copies vers deux serveurs différents | Elles avancent ensemble ; deux vers le même serveur : « vps-prod, une copie à la fois » | |
| 8.3 | Copie d'une source distante vers une autre | Le détail dit que les octets passent par ce PC | |
| 8.4 | `Ctrl Maj F` avec 2 copies en cours | « 2 copies avec vps-prod sont en cours. », « Continuer les copies » par défaut | |
| 8.5 | Après la déconnexion | Chaque onglet de la connexion revient au dernier dossier local ; Alt ← y revient en se reconnectant | |
| 8.6 | Un serveur muet pendant qu'on navigue dans l'autre volet | La fenêtre répond ; seul l'onglet de ce serveur attend | |

## 8b. Comparer deux fichiers (#48, dans la même release)

| | Geste | Attendu | Vu |
|---|---|---|---|
| 8b.1 | Marquer exactement deux fichiers du disque, Ctrl K › « Comparer deux fichiers par contenu » | La comparaison des deux s'ouvre | |
| 8b.2 | Clic droit sur deux fichiers marqués | Pas de « Comparer les deux fichiers » dans le menu : l'entrée est retirée de v0.9.12, car elle n'ouvrait rien (vu le 2026-12-28) | |
| 8b.3 | Paramètres › Raccourcis clavier, « Comparer deux fichiers par contenu » : lui donner une touche, l'essayer sur deux fichiers marqués | La touche ouvre la même comparaison | |

## 8c. Palette et usage disque (#52, #53, #55, hors équipe : rien ne casse)

Ces trois PR sont dans la release sans maquette ni revue de l'équipe. Ce passage dure cinq minutes et vérifie seulement que rien ne casse ; tout le reste de ces fonctions est « non vérifié, hors équipe ».

| | Geste | Attendu | Vu |
|---|---|---|---|
| 8c.1 | Ctrl K dans la fenêtre principale, puis choisir une action sans risque dans la liste | La palette s'ouvre, l'action se lance, la palette se referme ; Échap la referme sans rien faire | |
| 8c.2 | Ouvrir l'usage disque sur un lecteur, attendre le premier résultat, le refermer | Il s'ouvre, montre le lecteur, se referme, et le volet revient où il était | |

## 9. Mesures (règles du banc, `README.md`)

| | Mesure | Cible | 1 | 2 | 3 |
|---|---|---|---|---|---|
| 9.1 | Une touche jusqu'au curseur dessiné, pendant qu'un serveur ne répond pas (`intent to snapshot` pour la part de Rust) | < 16 ms au 95e centile | | | |
| 9.2 | Ouvrir un dossier SFTP de 1 000 fichiers, session ouverte (`first rows`) | premières lignes < 300 ms | | | |
| 9.3 | Lister 100 000 objets S3 | la liste utilisable dès la première page | | | |
| 9.4 | Envoyer un fichier de 1 Go en SFTP, rapporté à `scp` | au moins 80 % du débit de `scp` | | | |

La spec mesure 9.2 et 9.4 « sur réseau local ». Les conteneurs de ce PC sont dans WSL, joints par `127.0.0.1` : un tel chiffre se note comme un chiffre WSL, pas comme un chiffre de réseau local.

## 10. Captures contre les maquettes

En clair et en sombre, à 1180 et 720 px de large : fenêtre des lecteurs, Paramètres › Connexions (liste, choix du type, chaque formulaire), volet de chaque type, connexion en cours, mot de passe, première connexion, empreinte changée, certificat, connexion perdue, « Remplacer sur … », modifications non renvoyées. Un écart avec la maquette se note ici, avec la capture, et va à pilot-lead.

| Écran | Maquette | Clair 1180 | Sombre 1180 | Clair 720 | Sombre 720 | Écart |
|---|---|---|---|---|---|---|
| | | | | | | |

## 11. Relu

| | | Vu |
|---|---|---|
| 11.1 | La section « Décisions prises par Ledge » de la spec est relue et complète | |
| 11.2 | Toutes les lignes ci-dessus ont un résultat, ou sont dans « Non vérifié » | |

## Non vérifié

Ce qui n'a pas été joué, avec la raison (serveur absent, type non proposé dans ce build, compte manquant). Cette liste entre telle quelle dans le compte rendu de la livraison.

Prévu d'avance, à confirmer au moment de jouer la fiche :

- 2.14 et 3.5, le redémarrage de Windows : le PC de test porte aussi l'équipe et les conteneurs. À faire par le propriétaire, en dernier.
- 4.9 et 6.8, le FTPS d'un vrai hébergeur : il faut le compte du propriétaire.
- La section 5, les lignes S3 de la section 6 et 9.3 : seulement si la PR 10 entre dans le build. 5.8 (Glacier) : un MinIO sans palier d'archivage ne fait pas d'objet archivé.
- 6.4, 6.6 et 6.7 (certificat expiré, à quatre noms ou plus, aux noms illisibles) : aucun serveur de `tools/remote-test` n'a ces certificats. Leurs textes sont prouvés sous Windows par `tls_check`, pas dans l'application.
- 4.5 en mode actif : contre ces conteneurs, le serveur ne peut pas rappeler Windows (127.0.0.1 désigne le conteneur derrière la publication de ports de Docker). Cela tient au montage d'essai, pas à Hold. Le passif se joue.
- 9.2 et 9.4 : chiffres WSL, pas de réseau local.
