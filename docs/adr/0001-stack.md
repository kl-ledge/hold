# ADR 0001 : Tauri 2, Rust et React, comme Berth

Date : 2026-12-21 · État : proposé

## Contexte

Hold doit ressembler à Berth et s'y brancher : même design system (Ledge, palette « Établi », Geist), même façon de construire, de tester et de livrer. rustyfiles, dont Hold reprend le moteur, dessine son interface avec GPUI (le framework de Zed), dans un fork maintenu par son auteur.

Deux voies :

| | Voie | Ce qu'elle donne | Ce qu'elle coûte |
|---|---|---|---|
| **A (proposée)** | Tauri 2 + React pour l'interface, Rust pour tout le reste, comme Berth | Les composants, jetons et outils de Berth servent tels quels ; une seule pile pour le propriétaire ; les maquettes sont déjà en HTML | Une liste de 100 000 fichiers dans une WebView demande une liste virtualisée et un protocole compact entre Rust et la vue ; l'interface de rustyfiles est à réécrire |
| B | Partir du fork GPUI de rustyfiles | La vitesse de rustyfiles d'emblée, son interface entière | Une seconde pile à maîtriser ; le design de Berth à refaire en GPUI ; dépendre d'un fork de GPUI |

## Décision

A. Le moteur (listage, copies, archives, icônes, index) reste en Rust, repris de rustyfiles ; la vue est en React et ne fait que dessiner un instantané et renvoyer des intentions, comme dans Berth (ADR 0001 de Berth : l'état vit en Rust).

## Conséquences

- La liste des fichiers est virtualisée : seules les lignes visibles existent dans le DOM.
- Le listage est envoyé par morceaux, en binaire ou en JSON compact, sans attendre la fin ; la vue n'attend jamais le disque.
- Un banc mesure, dès le lot 1, l'ouverture d'un dossier de 100 000 fichiers ; le chiffre de rustyfiles (0,1 s) sert de repère, pas de promesse.
- Si le banc montre que la WebView ne tient pas, la voie B redevient possible : le moteur repris de rustyfiles n'en dépend pas.
