# Formulaire FTP : le port suit le FTPS implicite (21 → 990)

**Validé par le propriétaire le 2026-12-27 vers 22:45Z** (« ok pour la maquette », `qitem-20261227224424-cee6fdeb23121167`,
transmis par pilot-lead, `qitem-20261227224832-84ac06bb2862ca07`), avec les deux règles 4 et 5 ci-dessous.
Ne pas modifier sans nouvel accord.

Complète deux maquettes validées, sans les modifier :
- `Distant.dc.html`, scène `nouvelle-ftp` (Nouvelle connexion FTP) : Chiffrement est une **liste**, le port est un champ
  à côté de l'hôte ;
- `Reglages.dc.html`, scène `ftp` (Paramètres › Connexions) : Chiffrement est un **segment**, le port est dans l'adresse.

Seuls le chiffrement, le port et l'aide changent. Tout le reste (noms, textes, clavier, focus) est celui des maquettes
validées.

## Comportement

1. Choisir **FTPS implicite** met le port à **990**. Revenir à **FTPS explicite** ou à **Aucun : FTP simple** remet **21**.
2. Cela vaut tant que le port n'a pas été modifié à la main : dans le champ Port (Nouvelle connexion) ou dans l'adresse
   (Paramètres). Un port modifié à la main ne bouge plus.
3. Sous Chiffrement, en encre secondaire, l'aide « Le FTPS implicite utilise en général le port 990. » apparaît
   **seulement** en FTPS implicite, même quand le port a été modifié à la main.
4. Un « :21 » tapé dans l'adresse compte comme un port modifié à la main : il ne passe pas à 990.
5. Une adresse sans port (`ftps://hôte/www`) : Hold n'y ajoute rien. Le port utilisé est 21 en FTPS explicite et
   990 en FTPS implicite.

En Paramètres, l'adresse affichée change avec le port : `…exemple.fr:21/www` devient `…exemple.fr:990/www`.

## Captures (`captures/`, sombre et clair, échelle 2)

Chaque écran existe en `<nom>-sombre.png` et `<nom>-clair.png`, plus `zoom-<nom>-<thème>.png` sur Hôte et port puis
Chiffrement (Nouvelle connexion), ou sur Adresse puis Chiffrement (Paramètres).

| Capture | Ce qu'elle montre |
|---|---|
| `valide-nouvelle-ftp` | La maquette validée telle quelle (liste sur « Aucun : FTP simple », port 21). |
| `valide-parametres-ftp` | La maquette validée telle quelle (segment sur FTPS explicite, `:21` dans l'adresse). |
| `reco-nouvelle-1-explicite-21` | FTPS explicite, port 21, pas d'aide. |
| `reco-nouvelle-2-implicite-990` | FTPS implicite : port 990 et aide. |
| `reco-nouvelle-3-port-a-la-main` | Port tapé à la main (2121, champ en focus) puis FTPS implicite : le port reste 2121, l'aide s'affiche. |
| `reco-parametres-1-explicite-21` | FTPS explicite, adresse `…:21/www`. |
| `reco-parametres-2-implicite-990` | FTPS implicite : adresse `…:990/www` et aide. |
| `reco-parametres-3-port-a-la-main` | Adresse avec `:2121` gardée en FTPS implicite. |

## Refaire les captures

`render.cjs` rend les maquettes validées avec un remplaçant de `support.js` (comme `tools/render/mockup.cjs`) et ne
change que le chiffrement, le port et l'aide :

```
node render.cjs <polices de Hold : apps/hold/dist/assets>
```

Il faut Playwright (`NODE_PATH` vers un `node_modules` qui l'a) et une compilation de `apps/hold` pour les polices.
