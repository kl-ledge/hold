# Hold, lot 5 : la recherche

Date : 2026-12-23 · État : à valider par le propriétaire ; les choix marqués **(R)** se revoient à la recette · Spec générale : [`2026-12-21-hold-design.md`](2026-12-21-hold-design.md) (§ Recherche) · Lot 4 : [`2026-12-22-hold-lot-4-design.md`](2026-12-22-hold-lot-4-design.md) · Maquettes : [`docs/mockups/lot-5/`](../mockups/lot-5/)

## Intention

Trouver un fichier par son nom, sur tous les lecteurs, pendant qu'on tape, sans savoir où il est. Ctrl F place le curseur dans le champ de la barre de titre, les résultats viennent à chaque lettre, Entrée ouvre le dossier du résultat avec le curseur dessus. Pour chercher autrement (contenu, taille, date, dans les archives), Alt F7 ouvre la recherche avancée de Total Commander, dont les résultats remplissent un volet où toutes les touches de fichier marchent.

Décidé par le propriétaire le 2026-12-23 : le lot 5 est le prochain lot ; les sources distantes passent après le lot 7.

## Objectifs

- La première liste de résultats en moins de 100 ms après une lettre, sur un index d'un million de noms.
- Un index qui reste juste tout seul : un fichier créé, renommé ou supprimé apparaît dans la recherche en moins de 2 s, sans relire le disque.
- Une recherche avancée qui ne fige jamais Hold et s'arrête avec Échap.
- Des résultats qui se manient comme des fichiers : F3, F4, F5, F6, F8, Ctrl Q, la sélection, le menu contextuel.

## Non-objectifs

- La fenêtre Paramètres et sa rubrique « Recherche et index » : lot 6. Au lot 5, les réglages de l'index ont leurs valeurs par défaut, et ce qui doit se choisir passe par la ligne d'alerte (voir « L'index »).
- Chercher sur les sources distantes (SMB, SFTP, S3, FTP) : leur lot. Un partage réseau n'est pas indexé ; Alt F7 le parcourt.
- La recherche de Windows (`Windows.Search`) et le contenu des fichiers indexé à l'avance : Alt F7 lit le contenu à la demande **(R)**.
- Chercher dans l'aperçu ou la visionneuse (texte d'un PDF) **(R)**.
- Des recherches enregistrées et des modèles nommés comme ceux de Total Commander **(R)** : l'historique des dernières recherches suffit au lot 5.
- Les doublons, la synchronisation des dossiers : lot 8.

## Anti-objectifs

- Une lettre tapée qui attend l'index.
- Un résultat qui montre un fichier que l'utilisateur n'a pas le droit de voir (voir « Sécurité »).
- Un index qui lit tout le disque à chaque démarrage, ou qui grossit sans limite en mémoire.
- Une recherche avancée qui ouvre ou lance un fichier, ou télécharge un fichier en ligne seulement (OneDrive) pour lire son contenu.

## Approches

**Place du champ.** La spec générale laisse la place ouverte, avec la barre de titre comme candidate. A **(R)** : un champ « Rechercher partout » au milieu de la barre de titre, comme dans le prototype (`canvas/Prototype.dc.html`) ; ses résultats tombent dessous, au-dessus des volets. B : une fenêtre de recherche au milieu, comme la palette de Berth, sans place dans la barre de titre ; plus de place pour les résultats, mais rien ne dit qu'elle existe. C : un onglet de résultats dans le volet actif à chaque frappe ; il bouge le volet pendant qu'on tape. A garde la recherche visible et le volet tranquille.

**Index.** A **(R, en attente de la note de dev-rust)** : l'index de rustyfiles (`nameindex.rs`, `mft.rs`, `usn.rs`) : la MFT lue une fois par volume NTFS, puis tenue à jour par le journal USN ; un parcours des dossiers ailleurs. B : le service de recherche de Windows (`wsearch.rs`) : rien à lire, mais il n'indexe que ce que Windows a choisi, et répond lentement aux préfixes. C : Everything, s'il est installé (`everything.rs`) : parfait quand il est là, absent le plus souvent. La question de l'élévation est la Question 1.

**Résultats d'Alt F7.** A **(R)** : un onglet de résultats dans le volet actif, comme le « Mettre dans le panneau » de Total Commander, mais d'office. B : une liste dans la fenêtre d'Alt F7, puis « Mettre dans le volet » : une étape de plus, sans rien gagner au clavier.

## Partie 1 : Ctrl F, chercher pendant la frappe

### Le champ

- Dans la barre de titre, entre « Fichiers » et le chemin du volet actif : un champ de 280 px, 28 px de haut, rayon 8, loupe à gauche, texte d'attente « Rechercher partout », et à droite la touche `Ctrl F` en Geist Mono 11 px, grise. Il passe à 480 px quand il a le curseur. Le chemin du volet se raccourcit par le milieu pour lui laisser la place ; sous 960 px de large, le champ devient une loupe de 32 px, qui l'ouvre.
- **Ctrl F**, partout dans la fenêtre (volet, aperçu, visionneuse), y met le curseur et sélectionne ce qui y est déjà. Aujourd'hui Ctrl F est avalé comme touche du WebView (`apps/hold/src/lib/keyboard.ts`, `webViewKeyInField`) : il devient une touche de Hold, dans `keymap` comme les autres.
- Échap vide le champ s'il a du texte, puis rend le curseur au volet. Tab aussi rend le curseur au volet.

### Les résultats

- Une liste tombe sous le champ, alignée sur lui, 640 px de large, au plus 12 lignes de 36 px, fond `--card`, ombre des menus. Chaque ligne : icône, nom (la partie trouvée en corail, gras), dossier parent en Geist Mono 11 px gris, raccourci par le milieu ; à droite la taille ou « Dossier », et la date.
- En tête : « 1 284 résultats » à gauche, l'état de l'index à droite (« Index à jour · 3 lecteurs »). En pied : « Entrée ouvrir · Ctrl Entrée dans l'autre volet · Maj Entrée tout dans un volet · Alt F7 recherche avancée ».
- **Ce qu'on tape** **(R)** : des mots séparés par des espaces, tous dans le nom, dans n'importe quel ordre, sans tenir compte de la casse ni des accents ; `*` et `?` comme jokers (`*.pdf`) ; un mot avec `\` cherche dans le chemin entier (`projets\ facture`). Rien d'autre au lot 5.
- **Ordre** **(R)** : le nom exact, puis le nom qui commence par le texte, puis le reste ; à égalité, les dossiers d'abord, puis le plus récent. Les dossiers de Windows et des programmes (`C:\Windows`, `Program Files`, `AppData`) passent après le reste, sans être cachés.
- ↑ ↓ choisissent, PgPréc PgSuiv par 12, la liste défile au-delà de 12. **Entrée** ouvre le dossier du résultat dans le volet actif, curseur sur le résultat (sur un dossier : le dossier parent, curseur sur lui). **Ctrl Entrée** fait de même dans l'autre volet (et passe en deux volets s'il le faut). **Maj Entrée** met tous les résultats dans un onglet de résultats (Partie 3). Un clic fait comme Entrée.
- La liste se met à jour à chaque lettre ; une lettre arrivée pendant une recherche l'annule (la dernière demande gagne). Rien ne montre une liste plus ancienne que le texte du champ.
- **Aucun résultat** : « Aucun nom ne contient « facture 2025 ». » et, dessous, « Chercher aussi dans le contenu (Alt Maj F7) », qui ouvre Alt F7 rempli.
- **Historique** : le champ vide avec le curseur montre les 8 dernières recherches ouvertes (une recherche compte quand on a ouvert un de ses résultats), ↑ ↓ et Entrée les reprennent, Suppr en retire une.

### L'index

L'état se lit en tête de la liste, et dans une info-bulle sur le champ.

| État | En tête de liste | Ce qui se passe |
|---|---|---|
| À jour | « Index à jour · 3 lecteurs » (gris) | Tout répond |
| En construction | « Index en construction : D: 62 % » et une barre fine corail sous l'en-tête | Les résultats viennent déjà des lecteurs prêts, et de la partie lue des autres ; la liste grandit sans que la ligne choisie bouge |
| Un lecteur sans index rapide | « E: (exFAT) parcouru : plus lent » | Le parcours (pas de MFT) ; mis à jour en surveillant les dossiers **(R)** |
| MFT illisible sans droits d'administrateur | « C: et D: : index limité à votre dossier personnel » + bouton « Indexer tout » | Voir Question 1 |
| Lecteur réseau, lecteur retiré | Rien | Pas indexé ; un lecteur retiré sort des résultats tout de suite |
| Index arrêté par une erreur | « Index de D: arrêté : journal USN perdu. Relecture… » | Relu seul, une fois ; sinon « Réessayer » |

- L'index se garde sur disque (`%LOCALAPPDATA%\Hold\Index`), par volume, avec le numéro de journal USN : au démarrage suivant, Hold relit le journal depuis ce numéro au lieu de la MFT. Il démarre après que la fenêtre est dessinée, à basse priorité.
- Lecteurs indexés par défaut **(R, Question 2)** : les lecteurs fixes, NTFS ou non ; pas les clés USB ni les lecteurs réseau.

## Partie 2 : Alt F7, la recherche avancée

### La fenêtre

Une fenêtre modale de 640 px (rayon 16, fond `--card`, voile), « Recherche avancée », comme celle de Total Commander mais réduite à ce qui sert :

- **Rechercher** : le nom, mêmes règles que Ctrl F (jokers, mots) ; vide = tous les fichiers. Liste des 20 derniers (↓).
- **Dans** : le dossier du volet actif par défaut (Geist Mono) ; une liste propose « Tous les lecteurs indexés », les lecteurs, l'autre volet, la sélection ; « Parcourir… ». Plusieurs dossiers se séparent par `;`.
- **Contenu** : un texte, vide par défaut. Avec lui : « Respecter la casse », « Mots entiers », « Expression régulière » (cases) ; l'encodage est reconnu seul (UTF-8, UTF-16, la page de code de Windows) **(R)**. **Alt Maj F7** ouvre la fenêtre avec le curseur ici.
- **Taille** : « Plus de » / « Moins de » + nombre + unité (o, Ko, Mo, Go).
- **Modifié** : « Depuis » une date, ou « Ces derniers » + nombre + jours / mois.
- **Options** : « Sous-dossiers » (coché) ; « Dans les archives » (décoché) ; « Fichiers cachés et système » (suit l'affichage du volet) ; « Dossiers aussi » (coché).
- Boutons : « Effacer », « Annuler », « Rechercher » (Entrée, primaire). Alt + la lettre soulignée va à chaque champ.

### Ce qui se passe

- « Rechercher » ferme la fenêtre et ouvre l'onglet de résultats dans le volet actif (Partie 3), qui se remplit pendant la recherche.
- Sans contenu ni archives, sur des lecteurs indexés, la recherche passe par l'index (instantanée) ; sinon elle parcourt les dossiers, hors du fil de la fenêtre.
- Le contenu se lit fichier par fichier, sans ouvrir de programme ; un fichier en ligne seulement (OneDrive, attribut « hors connexion ») est sauté et compté (« 12 fichiers en ligne non lus ») ; un fichier verrouillé ou refusé est compté aussi, jamais affiché comme une erreur bloquante.
- Dans les archives : par `hold-archive` (lot 4), noms et contenu, dans les limites de l'aperçu ; un résultat dans une archive s'ouvre comme un dossier d'archive.

## Partie 3 : l'onglet de résultats

- Un onglet de plus dans le volet actif, titré « Recherche : *.pdf » (loupe à la place de l'icône de lecteur). La puce du chemin montre une loupe et « Résultats » ; le fil d'Ariane montre la requête en clair (« *.pdf · contenu « facture » · dans D:\Projets »).
- La liste est celle d'un dossier, avec une colonne **Dossier** de plus (après le nom, Geist Mono, raccourcie par le milieu) ; tri par chaque colonne ; Ctrl S filtre.
- Pendant la recherche : la ligne d'état dit « Recherche… 12 430 fichiers lus · 37 trouvés · D:\Projets\2024\… » et une barre fine corail court sous les onglets ; les lignes arrivent sans bouger le curseur. **Échap** l'arrête (« Arrêtée : 37 trouvés »). À la fin : « 37 trouvés dans 12 430 fichiers, en 4,2 s » et, s'il y en a, « · 12 en ligne non lus · 3 refusés ».
- Les touches de fichier marchent : F3, F4, Ctrl Q, F5 et F6 vers l'autre volet, F8, F2, la sélection, le menu contextuel. **Entrée** ouvre le dossier du résultat dans le même onglet, curseur dessus ; **Retour arrière** revient aux résultats (ils restent en mémoire tant que l'onglet est ouvert). **Ctrl PgHaut** de même.
- Un fichier supprimé ou déplacé par F6 ou F8 sort de la liste ; renommé, il se met à jour.
- **Alt F7** depuis cet onglet rouvre la fenêtre remplie de cette recherche. **Ctrl R** la relance.
- L'onglet ne se garde pas dans la session : au redémarrage, il redevient le dossier où l'onglet était avant **(R)**.
- Ce qui n'y a pas de sens est refusé dans la ligne d'alerte : F7 (« Pas de nouveau dossier dans des résultats de recherche. »), Maj F4.

## Raccourcis

| Action | Touche | Note |
|---|---|---|
| Rechercher partout (index) | `Ctrl F` | devient une touche de Hold (n'est plus avalée) |
| Dans la liste de Ctrl F : ouvrir, dans l'autre volet, tout dans un volet | `Entrée`, `Ctrl Entrée`, `Maj Entrée` | touches de contexte |
| Recherche avancée | `Alt F7` | déjà dans `docs/shortcuts.md` |
| Recherche avancée, sur le contenu | `Alt Maj F7` | déjà dans `docs/shortcuts.md` |
| Arrêter une recherche | `Échap` | dans l'onglet de résultats |
| Relancer | `Ctrl R` | dans l'onglet de résultats (comme Relire) |

Les touches de contexte s'ajoutent à `docs/shortcuts.md` avec leur code, dans la PR qui les livre (le test de `keymap.rs` compte les actions codées).

## Sécurité

1. L'index lu par la MFT voit tous les noms du volume, y compris ceux des autres comptes et des dossiers interdits. Hold ne montre un résultat que si l'utilisateur peut lister son dossier : vérifié à l'affichage (avec un cache par dossier), et en tête de liste « 12 résultats cachés : dossiers sans droit » **(R)**.
2. L'index sur disque est dans `%LOCALAPPDATA%` de l'utilisateur, lisible par lui seul ; il ne contient que des noms et des numéros de fichier.
3. La recherche de contenu ne lance rien et ne suit pas les liens symboliques ni les jonctions hors du dossier cherché.
4. Une expression régulière trop lourde est arrêtée (temps par fichier borné) : « Expression trop lente sur facture.pdf : sautée. »

## Architecture

À compléter avec la note de dev-rust@hold-dev (moteur de rustyfiles, droits sur la MFT, journal USN, mémoire).

- **hold-core** : l'état de la recherche (texte, résultats visibles, ligne choisie, état de l'index par volume) dans l'instantané ; l'onglet de résultats comme un nouveau lieu d'onglet, à côté du disque et de l'archive : il touche `PaneView` et `TabView` (`crates/hold-core/src/snapshot.rs`) — colonne Dossier, requête, progression, compteurs. Les textes et les refus.
- **hold-engine** : le service de recherche (la dernière demande gagne), la recherche avancée hors du fil, l'onglet de résultats par le même `DirSource` que les dossiers et les archives (ADR 0005) **(R)**.
- **hold-win** : la MFT, le journal USN, le parcours, la surveillance des dossiers, les droits ; tout l'`unsafe`.
- **L'application** : le champ de la barre de titre, la liste des résultats, la fenêtre d'Alt F7, la colonne Dossier ; Ctrl F retiré des touches avalées de `keyboard.ts`.
- Les résultats passent par l'instantané par morceaux bornés (les 12 visibles pour Ctrl F, la fenêtre visible pour l'onglet), jamais la liste entière.

## Les PR empilées

| PR | Branche | Base | Contenu |
|---|---|---|---|
| 1 | `docs/lot-5` | `main` | Cette spec, les maquettes, le plan, la feuille de route |
| 2 | `feat/lot-5-index` | PR 1 | L'index (MFT, USN, parcours, disque) et Ctrl F |
| 3 | `feat/lot-5-advanced` | PR 2 | Alt F7, Alt Maj F7 et l'onglet de résultats |

## Mesures

| Mesure | Cible |
|---|---|
| Une lettre jusqu'aux résultats affichés, index d'un million de noms | < 100 ms au 95e centile |
| Une touche jusqu'au curseur dessiné, index en construction | < 16 ms au 95e centile |
| Première construction de l'index, volume NTFS d'un million de fichiers | < 30 s, à basse priorité |
| Redémarrage, index sur disque | à jour en < 2 s |
| Fichier créé jusqu'à sa présence dans les résultats | < 2 s |
| Mémoire de l'index, un million de noms | à fixer avec dev-rust |

## Tests

- Sous Linux : le texte tapé (mots, jokers, `\`), l'ordre, la dernière demande gagnante, l'état de l'index, les règles d'Alt F7 (taille, date, contenu, encodages, expression lente), l'onglet de résultats (tri, Entrée, Retour arrière, fichiers qui disparaissent), les refus.
- Sous Windows : MFT et USN (créer, renommer, supprimer, déplacer entre volumes), exFAT, clé retirée, sans droits d'administrateur, OneDrive en ligne seulement, droits sur un dossier.
- À la main : une fiche de recette `docs/recette/` et les captures contre la maquette.

## Questions ouvertes

1. **Lire la MFT demande les droits d'administrateur.** Recommandé : en attente de la note de dev-rust. Choix possibles : demander l'élévation une fois (UAC) pour un petit service d'index ; ou n'indexer sans droits que le dossier personnel, avec « Indexer tout » qui demande l'élévation ; ou parcourir tout sans droits (plus lent).
2. **Lecteurs indexés par défaut.** Recommandé : les lecteurs fixes ; pas les clés USB ni le réseau. Le réglage vient au lot 6 (Paramètres › Recherche et index).
3. **Place du champ.** Recommandé : au milieu de la barre de titre (A). Ou une fenêtre de recherche au milieu de l'écran (B).
4. **Résultats d'Alt F7.** Recommandé : d'office dans un onglet du volet actif. Ou une liste dans la fenêtre, puis « Mettre dans le volet ».
5. **Dossiers de Windows et des programmes.** Recommandé : dans les résultats, mais après le reste. Ou les cacher par défaut.
