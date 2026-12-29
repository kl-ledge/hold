# Agents : comparer deux dossiers, chercher les doublons

Deux outils de plus, `compare_folders` et `find_duplicates`, sur les moteurs de Maj F2 et des doublons. Suite de [renommer et mesurer](2026-12-29-hold-agents-renommer-mesurer-design.md) ; les règles de [Hold pour les agents](2026-12-24-hold-agents-design.md) restent. Les deux ne font que lire.

## Intention

« Ma sauvegarde est-elle complète ? » et « qu'est-ce que j'ai en double ? ». Lire le contenu de centaines de Go prend des minutes, un appel 60 secondes au plus : c'est le point qui décide de la forme.

## Approches

| | Quand le délai passe | Pour | Contre |
|---|---|---|---|
| A | Résultat partiel, comme `folder_sizes` | Simple | Un gros dossier n'aboutit jamais |
| **B, choisie par le propriétaire** | La recherche continue sous un numéro ; le même outil, rappelé avec lui, donne la suite | Aboutit toujours | Un peu plus de code |
| C | Une opération du panneau « Agents » | Visible | Le panneau montre ce qui change des fichiers |

## Une recherche qui continue

- L'appel attend `wait_s` secondes, 30 par défaut, 60 au plus. Pas finie : la réponse dit où elle en est et donne `search`, son numéro.
- Rappelé avec `search`, l'outil attend encore, puis donne la suite à partir de `offset`. `stop: true` l'arrête.
- Deux recherches en cours au plus par agent. Elles s'arrêtent quand l'agent part, ou après 5 minutes sans qu'il les suive. Les huit dernières finies se relisent.
- Rien dans le panneau « Agents » : ce sont des lectures.

## `compare_folders`

- `left` et `right` ; `subfolders` (oui par défaut), `contents` (non), `ignore_date` (non).
- Donne un compte par cas, puis les différences : seulement à gauche, seulement à droite, plus récent à gauche, plus récent à droite, taille différente, contenu différent, fichier contre dossier, lien d'un seul côté, illisible. Chemins relatifs aux deux dossiers. 200 par réponse, la suite sur demande ; 10 000 gardées, les autres seulement comptées. Un dossier présent d'un seul côté est une ligne, avec tout ce qu'il contient.
- Sans `contents`, taille et date suffisent, à 2 secondes près. La réponse le dit.
- Dans WSL, `a` et `A` sont deux fichiers : chacun va avec son nom exact d'abord. Corrige aussi Maj F2.
- Un lien n'est jamais dit identique : sa taille ne dit rien de ce qu'il montre. Deux liens du même nom sont comptés à part. Maj F2 ne change pas là-dessus.
- Un dossier trop profond pour être parcouru (256 niveaux) est dit.
- Refusé : deux fois le même dossier.

## `find_duplicates`

- `path`, et `min_size` en octets, 1 Mo par défaut.
- Donne la place récupérable, puis les groupes, le plus gros gain d'abord : la taille, et pour chaque copie son chemin et sa date. 50 groupes par réponse, 200 au plus, 20 copies nommées par groupe.
- Deux noms d'un même fichier (liens physiques) ne sont pas deux copies. Les fichiers de Windows et des programmes sont marqués « à laisser ».
- Ne supprime rien : l'agent propose, puis passe par `recycle`.

## Pour les deux

- Un fichier en ligne seulement n'est jamais téléchargé : il est compté à part, et dit.
- Refusés : un fichier, une archive, un serveur (SFTP, FTP, S3), la racine d'une distribution WSL.
- `PROTOCOL` passe de 3 à 4 : la version 3 est publiée avec la 0.13.0.
