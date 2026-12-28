# « Remplacer » sans remplacement sûr : FTP sans renommage sûr, S3 sans conditions ni versions

**Validée par le propriétaire le 2026-12-28** (via coord, `qitem-20261228064814-823879eecfa6fd89`). Proposition de design-ux, 2026-12-28, pour `qitem-20261228022209-b245ad4dea892de0`
(pilot-lead). Le FTP fait partie de la release en cours ; S3 viendra avec la PR 11, à la release suivante.

Textes de la spec (sources distantes, « Remplacer un fichier ») :
- **l.311, FTP sans renommage sûr** : « Sur ovh-perso, un fichier créé par quelqu'un d'autre pendant l'envoi pourrait
  être écrasé. » ; « Remplacer y demande une confirmation par copie, comme S3 sans conditions. Garder les deux reste
  sans risque. »
- **l.314, S3** : la fenêtre « Remplacer sur aws-compat », avec son texte ; « Remplacer », « Garder les deux »,
  « Annuler » (par défaut). Pour un renvoi F4, la case « Ne plus demander pour nginx.conf jusqu'à la fin de cette
  édition », décochée par défaut. Pour plusieurs fichiers, une seule confirmation qui les nomme.

Les textes ci-dessous qui ne viennent pas de la spec sont marqués *nouveau*.

Dessiné à partir de `Distant.dc.html`, sans le modifier : seul le dialogue change. La forme est celle des fenêtres
validées : le triangle corail, le cadre en Geist Mono, l'action à risque discrète à gauche, le choix sûr en corail
à droite (comme « Faire confiance à ce certificat… » / « Ne pas se connecter »).

## FTP sans renommage sûr (release en cours)

1. **Fenêtre « Copier »** (`ftp-1-fenetre-copier`) : la scène `copier` validée, vers `ftp://ovh-perso/www/`.
   La ligne sous « Si un fichier existe » devient la phrase de la l.311.
2. **Confirmation d'un fichier** (`ftp-2-remplacer-un`) : demandée quand le choix est « Remplacer », une fois par copie.
   - Titre « Remplacer sur ovh-perso » (*nouveau*, sur le modèle de « Remplacer sur aws-compat »).
   - La phrase de la l.311, puis le fichier dans un cadre : `index.php · 18,6 Ko · du 22/12/2026 à 18:40`.
   - Puis « « Garder les deux » est sans risque : le nouveau prend un autre nom. » (*nouveau*, d'après la l.311).
   - Boutons « Remplacer », « Garder les deux », « Annuler » (par défaut).
3. **Plusieurs fichiers** (`ftp-3-remplacer-plusieurs`) : une seule confirmation.
   - Titre « Remplacer 3 fichiers sur ovh-perso » ; le cadre nomme les fichiers. Au-delà de 6 : les 5 premiers,
     puis « et 7 autres ».
   - Boutons « Remplacer les 3 », « Garder les deux », « Annuler ».
4. **Renvoi F4** (`ftp-4-renvoi-f4`) : la case de la l.314 vaut aussi pour FTP (*proposition* : la l.311 renvoie à
   « comme S3 »). « Ne plus demander pour index.php jusqu'à la fin de cette édition », décochée.
   - Boutons « Remplacer » et « Annuler » : pas de « Garder les deux » pour un renvoi, qui doit remplacer le fichier
     ouvert.

## S3 sans conditions ni versions (release suivante)

5. `s3-1-remplacer-un` : « Remplacer sur aws-compat » ; le texte de la l.314 ; le fichier ; la ligne « Garder les
   deux » ; les trois boutons.
6. `s3-2-remplacer-plusieurs` : « Remplacer 3 fichiers sur aws-compat » ; même texte, avec « Si l'un de ces fichiers
   change » (*nouveau*, pluriel de la l.314) ; les fichiers nommés ; « Remplacer les 3 ».
7. `s3-3-renvoi-f4` : le texte avec nginx.conf, la case de la l.314 décochée, « Remplacer » et « Annuler ».

Dans les captures S3, la connexion des maquettes validées est rebaptisée aws-compat, le nom de la spec. Le bandeau
« Un dossier S3 ne se renomme pas… » vient de la scène `s3` validée, sans rapport avec cette fenêtre.

## Décisions du propriétaire (2026-12-28)

1. Renvoi F4 : **pas** de « Garder les deux » (la l.314 liste trois boutons en général). Il créerait
   `nginx (2).conf` à côté du fichier que l'on édite.
2. FTP : la case « Ne plus demander … jusqu'à la fin de cette édition » du renvoi F4 vaut **aussi** pour FTP.

## Refaire les captures

```
node render.cjs <polices de Hold : apps/hold/dist/assets>
```
