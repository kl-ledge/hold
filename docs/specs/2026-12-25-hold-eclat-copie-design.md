# Un éclat sur ce qui vient d'être copié

Demandé et validé par le propriétaire le 2026-12-25.

**Pourquoi.** Copier un chemin (Ctrl Maj C, « Copier le chemin ») ou des noms (Ctrl Alt C) ne montrait rien ; un refus du presse-papiers n'allait que dans le journal.

**Ce qui se passe.**

- Une fois le texte dans le presse-papiers, le fond des lignes copiées s'éclaire en vert une fois et s'estompe en 0,6 s, en Détails comme en Icônes. Copier à nouveau relance l'éclat.
- Le chemin du dossier ouvert (sur `..`, ou par le menu du fond de la liste) : la ligne de chemin s'éclaire.
- Refus du presse-papiers : pas d'éclat, la ligne d'alerte dit « Le chemin n'a pas pu être copié. » (« Les chemins… », « Le nom… », « Les noms… »).
- Animations réduites dans Windows : la couleur apparaît puis disparaît, sans fondu.
- Un changement de dossier ou de marques éteint l'éclat. Une ligne hors de l'écran ne montre rien : accepté.
- Ctrl C et Ctrl X sur les fichiers : inchangés.

**Approches.** Un message de 3 s sous la liste (écarté : du texte à lire, loin du regard) ; une bulle flottante (écartée : elle cache des fichiers) ; la couleur du nom (écartée : les règles de couleur s'en servent) ; le fond de la ligne, retenu.
