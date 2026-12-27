# Favoris distants : complément en texte de V2Favoris

**Validé par le propriétaire le 2026-12-27 à 16:23Z**, tel qu'écrit ci-dessous, sans image demandée
(question `qitem-20261227152425-3b4e02307e5f175e`, réponse `qitem-human-answer-238a9cc8`, relayée par pilot-lead).
Ne pas modifier sans nouvelle validation.

Complète `V2Favoris.dc.html` / `V2FavorisClair.dc.html`, la barre latérale (`../barre-laterale/`) et la spec des sources
distantes (`docs/specs/2026-12-23-hold-sources-distantes-design.md`, l.52, 83, 169, 349-350).

## Sans écran nouveau (suit la spec)

- **Paramètres › Favoris** : la ligne existante. Le nom est celui du dossier (le nom de la connexion à sa racine) ;
  la colonne du chemin, en Geist Mono, montre l'adresse : `sftp://vps-prod/var/www`, `\\nas\photos\2026` pour SMB.
  Renommer la connexion change l'adresse affichée.
- **Ctrl D, « Ajouter le dossier courant », l'étoile** sur un volet distant : mêmes écrans que pour un dossier local ;
  l'info-bulle de l'étoile dit l'adresse.

## 1. Favori d'une connexion retirée (spec l.350)

- **Paramètres › Favoris** : même forme que l'état « introuvable » existant, avec l'étiquette « connexion retirée ».
- **Barre latérale et menu Ctrl D** : ligne grisée, info-bulle « Connexion retirée », clic sans effet ; le clic droit
  garde « Retirer des favoris » ; la ligne reste atteignable au clavier.
- Pour le cœur : le favori garde le dernier nom et la dernière adresse de la connexion, pour avoir quoi afficher
  après le retrait.

## 2. Favori sur une connexion d'un jour (t<n>, décision 46)

- Étoile grisée, info-bulle « Gardez backup.exemple.fr comme connexion pour en faire un favori. »
  (le nom d'hôte est celui de la connexion d'un jour).
- Ctrl D montre ce même texte et n'ajoute rien.
- Raison : une connexion d'un jour n'est jamais écrite ; un favori casserait au relancement. Écarté : garder le favori
  par l'adresse avec l'hôte (contredit l.349, la référence par id).
