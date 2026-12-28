# À la fermeture : copies F4 modifiées et pas renvoyées

**Validée par le propriétaire le 2026-12-28** (via coord, `qitem-20261228064814-823879eecfa6fd89`). Proposition de design-ux, 2026-12-28, pour `qitem-20261228014827-46f146342fbef7dd`
(pilot-lead ; contrat 8b3 de dev-back, PR 9). Aucune maquette validée ne dessine cette question. La fenêtre
« Modifications non renvoyées » de `NonRenvoyes` est celle du **lancement**, pas de la fermeture.

Textes de la spec (« Copies temporaires et F4 », À la fermeture) : « nginx.conf modifié n'a pas été renvoyé à
vps-prod. » ; « Renvoyer » (par défaut), « Garder la copie », « Abandonner les changements » (confirmation).
Les autres textes de cette fiche sont nouveaux.

La forme est celle de la fenêtre « Modifications non renvoyées » validée : titre avec le triangle corail, cadre
Fichier / Vers / Copie en Geist Mono, action à risque à gauche en discret, action par défaut à droite en corail.
`Distant.dc.html` n'est pas modifié ; seul le dialogue change dans les captures.

## Quand

À la demande de fermeture (Alt F4, croix), **avant** « Des copies sont en cours » (lot 3). Une fois la question
répondue, la fermeture continue.

## 1. Une copie (`1-une-copie`)

- Titre : « nginx.conf modifié n'a pas été renvoyé à vps-prod » (la phrase de la spec, sans le point final, comme
  les autres titres).
- Cadre : « Fichier » `nginx.conf · modifié à 09:41`, « Vers » `sftp://vps-prod/etc/nginx/nginx.conf`, « Copie »
  `%LOCALAPPDATA%\Hold\Édition\e7f2\nginx.conf` (encre secondaire), comme au lancement.
- Texte (nouveau) : « « Garder la copie » la laisse sur ce PC : Hold vous la remontrera au prochain lancement. »
- Boutons : « Abandonner les changements… » à gauche (discret, avec points de suspension puisqu'il demande une
  confirmation), « Garder la copie », « Renvoyer » (corail, par défaut, Entrée).
- Échap = « Garder la copie » : rien ne se perd, la fermeture continue. La croix de la fenêtre fait de même.

## 2. Plusieurs copies : une seule fenêtre (`2-plusieurs-copies`)

Le contrat 8b3 pose une question par copie. Je propose une seule fenêtre pour toutes : trois fenêtres de suite
pour quitter, c'est trop.
- Titre : « 3 fichiers modifiés n'ont pas été renvoyés ».
- Cadre : une ligne par fichier, `nginx.conf · à vps-prod · modifié à 09:41`, dans l'ordre des modifications. Au-delà
  de 6 lignes, le cadre défile.
- Texte : « « Garder les copies » les laisse sur ce PC : Hold vous les remontrera au prochain lancement. »
- Boutons : « Abandonner les changements… », « Garder les copies », « Tout renvoyer » (par défaut).
- Pas de choix fichier par fichier ici. Pour un choix différent selon le fichier : « Garder les copies », puis la
  fenêtre du lancement, ou Paramètres › Modifications non renvoyées, qui traite chaque copie.

## 3. Confirmation de « Abandonner les changements… » (`3-…`, `4-…`)

- Une copie : « Abandonner les changements de nginx.conf ? » ; « La copie modifiée sera effacée. vps-prod garde
  nginx.conf tel qu'il était avant vos changements. »
- Plusieurs : « Abandonner les changements des 3 fichiers ? » ; « Les 3 copies modifiées seront effacées. vps-prod et
  ovh-perso gardent ces fichiers tels qu'ils étaient avant vos changements. »
- Boutons : « Abandonner les changements » à gauche, texte corail ; « Annuler » à droite, par défaut. Annuler
  revient à la question.

## Décisions du propriétaire (2026-12-28)

Les trois propositions sont retenues :
1. **Renvoi qui échoue à la fermeture** (serveur injoignable, fichier changé sur le serveur entre-temps) : la copie
   est gardée, Hold se ferme, et la fenêtre validée du lancement la remontre. Pendant le renvoi, la fenêtre affiche
   « Renvoi de nginx.conf à vps-prod… », et ses boutons sont désactivés.
2. **La croix de la fenêtre** fait comme Échap : « Garder la copie » (ou « Garder les copies »), et la fermeture
   continue.
3. **Une seule fenêtre pour plusieurs copies (2)**, au lieu d'une question par copie comme dans le contrat 8b3, qui
   est à mettre à jour.

## Refaire les captures

```
node render.cjs <polices de Hold : apps/hold/dist/assets>
```
