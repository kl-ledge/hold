# « Modifications non renvoyées » : renvoi en cours, connexion supprimée, copie absente

**Validée par le propriétaire le 2026-12-28** (via coord, `qitem-20261228064814-823879eecfa6fd89`). Proposition de design-ux, 2026-12-28, pour `qitem-20261228015439-24634f14`
(pilot-lead ; revue de la 8b2 par review-qa, `qitem-20261228015143-4ffac388`).

Complète deux maquettes validées, sans les modifier :
- la rubrique de Paramètres (`rubriques-f4`, validée le 2026-12-27) ;
- la fenêtre du lancement (`Distant.dc.html`, scène `non-renvoyes`).

Mêmes cartes, même cadre, même voix. Seuls la ligne sous le cadre et les boutons changent.

- `index.html` : la rubrique, avec les trois cartes (ouvrable sans serveur, polices incluses).
- `render.cjs` : les captures de la rubrique et de la fenêtre du lancement.
- `captures/` : `rubrique-etats-*`, `fenetre-1-…`, `fenetre-2-…`, `fenetre-3-…`, en sombre et en clair.

## 1. Renvoi en cours (`sending`)

- La carte reste jusqu'à la fin du renvoi. Une fois le renvoi fait, elle quitte la liste, comme aujourd'hui.
- Sous le cadre : « Renvoi à vps-prod… », en encre principale, avec le petit cercle de chargement de « Connexion à
  vps-prod… ».
- « Abandonner… » et « Renvoyer… » sont **grisés**, pas cachés : les boutons ne bougent pas, et le back refuse
  « Abandonner » pendant le renvoi. « Ouvrir la copie » reste actif.
- Fenêtre du lancement : pareil. « Garder pour plus tard » reste actif ; la fenêtre se ferme et le renvoi continue.
- Si le renvoi échoue, la carte revient comme avant, avec la ligne d'erreur du renvoi.

## 2. La connexion a été supprimée

- Icône corail, celle des copies sans journal.
- « Vers » montre le chemin seul : `/srv/app/.github/workflows/deploy.yml`.
- Ligne corail sous le cadre : « Sa connexion a été supprimée : Hold ne sait plus vers quel serveur le renvoyer. »
  C'est la voix de « Hold ne sait pas vers quel serveur la renvoyer » (copie sans journal, validée).
- Boutons : « Abandonner… » (discret), « Ouvrir le dossier », « Ouvrir la copie ». « Renvoyer… » disparaît : il n'a
  nulle part où aller.
- Fenêtre du lancement : les mêmes, plus « Garder pour plus tard ». « Ouvrir la copie » par défaut : la copie est ce
  qui compte, on peut en reprendre le contenu.
- Entrée dans la rubrique : ouvre la copie.

## 3. La copie est absente de son dossier (journal lisible)

- Icône corail.
- « Copie » se termine par « · absente » : `…\3c7e\site.conf · absente`.
- Ligne corail : « La copie n'est plus dans son dossier : il n'y a rien à renvoyer. »
- Boutons comme pour une copie sans journal : « Supprimer le dossier… » (discret, avec la confirmation déjà
  convenue), « Ouvrir le dossier ». Ni « Ouvrir la copie » ni « Renvoyer… ».
- Fenêtre du lancement : les mêmes, plus « Garder pour plus tard ». « Ouvrir le dossier » par défaut, comme pour une
  copie sans journal.
- Entrée dans la rubrique : ouvre le dossier.

La ligne du bas de la rubrique devient : « ↑ ↓ choisit · Entrée renvoie, ou ouvre la copie si la connexion a
disparu, ou le dossier si la copie manque · Suppr abandonne, ou supprime le dossier ».

## Décision du propriétaire (2026-12-28)

Cas 2 : **pas** de choix d'une autre connexion pour la renvoyer. Ce serait un nouveau choix, et l'utilisateur peut
ouvrir la copie et la copier lui-même.

## Refaire les captures

```
node render.cjs <polices de Hold : apps/hold/dist/assets>
```
