# ADR 0005 : la liste triée reste en Rust, la vue demande ses lignes

Date : 2026-12-21 · État : proposé

## Contexte

L'ADR 0001 garde la règle de Berth : un processus Rust possède l'état, la vue dessine un instantané typé et renvoie des intentions. Dans Berth l'instantané entier part à chaque changement, par un événement Tauri ; il pèse quelques Ko.

Un dossier de Hold peut compter 100 000 entrées, soit 10 à 15 Mo en JSON. L'envoyer à chaque morceau du listage, à chaque tri ou à chaque mouvement du curseur figerait la vue. L'ADR 0001 prévoyait « un protocole compact entre Rust et la vue ».

Trois voies :

| | Voie | Ce qu'elle donne | Ce qu'elle coûte |
|---|---|---|---|
| **A (proposée)** | Rust garde les entrées et l'ordre trié ; l'instantané ne porte que le nombre de lignes, le curseur et une génération ; la vue demande par une commande les lignes visibles, déjà formatées | Rien de gros ne traverse : une page de 100 lignes pèse environ 8 Ko ; le tri, le format et le curseur restent en Rust et se testent sous Linux | Une commande par page qui défile ; une page périmée à refuser |
| B | Rust envoie toutes les entrées en morceaux, la vue trie et filtre | Défilement sans aller-retour | 100 000 objets JS, l'état dédoublé, le tri naturel réécrit en TS ; la règle de Berth rompue |
| C | Un tampon binaire partagé (`ArrayBuffer`) | Le plus compact | Un format à maintenir de chaque côté, peu d'aide de Tauri |

## Décision

A.

- L'instantané (événement `hold://snapshot`) porte pour chaque onglet `rowCount`, `cursor`, `generation` et l'état du listage ; jamais les lignes.
- La commande `rows(tab, generation, start, count)` rend une page de lignes formatées, en tableaux plutôt qu'en objets (`[nom, ext, taille, date, genre, icône, drapeaux]`). Une génération qui n'est plus celle de l'onglet donne le refus `Stale` ; la vue redemande avec la génération de l'instantané suivant.
- La génération change quand le contenu ou l'ordre change (nouveau dossier, nouveau morceau, tri, cachés). Le curseur seul ne la change pas.
- Un clic porte la génération des lignes dessinées. Une marque ou une taille de dossier (lot 2) change la génération sans changer l'ordre : l'état garde la première génération de l'ordre en cours et prend un clic de toute génération depuis celle-là ; il refuse un clic d'avant le dernier changement d'ordre. `rows`, lui, refuse toujours toute autre génération que la courante.
- La vue garde un cache des pages de la génération en cours et demande la page voisine avant d'y arriver.
- Le tri d'un gros listage se fait sur le fil de travail du listage, hors du verrou de l'état ; l'état reçoit l'ordre fini et l'échange.

## Conséquences

- Les mots et les nombres que voit l'utilisateur sont formatés en Rust (`hold-core/src/format.rs`), testés sous Linux.
- Un mouvement du curseur envoie une intention et reçoit un instantané de quelques Ko ; le banc du lot 1 mesure ce trajet (cible : moins de 16 ms au 95e centile).
- La vue est virtualisée à hauteur de ligne fixe (28 px en Détails, une grille de cases fixes en Icônes) : elle sait quelles lignes demander sans les avoir.
- Les lots 2 à 5 suivent le même chemin : le marquage est un drapeau de ligne et un total dans l'instantané ; les résultats de recherche sont une liste comme une autre.
- Si le trajet du curseur ne tient pas la cible, le curseur peut passer côté vue avec un retour en intention ; la liste, elle, reste en Rust.
