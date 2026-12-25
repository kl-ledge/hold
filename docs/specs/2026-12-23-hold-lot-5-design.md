# Hold, lot 5 : la recherche

Date : 2026-12-23 · État : **validée par le propriétaire le 2026-12-23** (maquettes et questions 1 à 10 comme recommandé) ; les choix marqués **(R)** se revoient à la recette · Spec générale : [`2026-12-21-hold-design.md`](2026-12-21-hold-design.md) (§ Recherche) · Lot 4 : [`2026-12-22-hold-lot-4-design.md`](2026-12-22-hold-lot-4-design.md) · Maquettes : [`docs/mockups/lot-5/`](../mockups/lot-5/)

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
- Lire le journal de ReFS (identifiants de 128 bits) : plus tard ; au lot 5, ReFS est suivi par un observateur et reparcouru au lancement.

## Anti-objectifs

- Une lettre tapée qui attend l'index.
- Un résultat qui montre un fichier que l'utilisateur n'a pas le droit de voir (voir « Sécurité »).
- Un index qui lit tout le disque à chaque démarrage, ou qui grossit sans limite en mémoire.
- Une recherche avancée qui ouvre ou lance un fichier, ou télécharge un fichier en ligne seulement (OneDrive) pour lire son contenu.

## Approches

**Place du champ.** La spec générale laisse la place ouverte, avec la barre de titre comme candidate. A **(R)** : un champ « Rechercher partout » au milieu de la barre de titre, comme dans le prototype (`canvas/Prototype.dc.html`) ; ses résultats tombent dessous, au-dessus des volets. B : une fenêtre de recherche au milieu, comme la palette de Berth, sans place dans la barre de titre ; plus de place pour les résultats, mais rien ne dit qu'elle existe. C : un onglet de résultats dans le volet actif à chaque frappe ; il bouge le volet pendant qu'on tape. A garde la recherche visible et le volet tranquille.

**Index.** A **(R)** : le moteur de rustyfiles tel qu'il tourne par défaut (`nameindex.rs`, `usn.rs`, `indexer.rs`) : un parcours des dossiers, puis le journal USN sur NTFS, lu **sans droits d'administrateur** ; un observateur de dossiers ailleurs, ReFS compris au lot 5. B : lire la MFT : la première construction est plus rapide (C: en 9 s au lieu de 23 s, chiffres de rustyfiles), mais elle demande les droits d'administrateur, donc un assistant élevé que le lot 3 a écarté, et rustyfiles lui-même ne s'en sert pas pour la recherche. C : le service de recherche de Windows (`wsearch.rs`) : il n'indexe que ce que Windows a choisi. D : Everything, s'il est installé : absent le plus souvent. **La spec générale (« MFT et journal USN sur NTFS ») est corrigée en conséquence.**

**Résultats d'Alt F7.** A **(R)** : un onglet de résultats dans le volet actif, comme le « Mettre dans le panneau » de Total Commander, mais d'office. B : une liste dans la fenêtre d'Alt F7, puis « Mettre dans le volet » : une étape de plus, sans rien gagner au clavier.

## Partie 1 : Ctrl F, chercher pendant la frappe

### Le champ

> **Modifié le 2026-12-24** par [`2026-12-24-hold-clavier-recherche-volets-design.md`](2026-12-24-hold-clavier-recherche-volets-design.md) : Ctrl F s'ouvre sur le dossier ouvert et ses sous-dossiers, Tab passe à « Partout » et retour, une pastille dit la portée. Ce qui suit vaut pour « Partout ».
>
> **Modifié le 2026-12-24** à la demande du propriétaire : la barre de titre ne montre plus le chemin du volet actif, que la ligne du chemin dit déjà, et le champ est au milieu de la fenêtre. Quand la pastille de mise à jour et l'indicateur de copies prennent trop de place à droite, il se décale vers la gauche, puis rétrécit.

- Dans la barre de titre, entre « Fichiers » et le chemin du volet actif : un champ de 280 px, 28 px de haut, rayon 8, loupe à gauche, texte d'attente « Rechercher partout », et à droite la touche `Ctrl F` en Geist Mono 11 px, grise. Il passe à 480 px quand il a le curseur. Le chemin du volet se raccourcit par le milieu pour lui laisser la place ; sous 960 px de large, le champ devient une loupe de 32 px, qui l'ouvre. *(Le chemin ne figure plus dans la barre de titre : retiré par décision du propriétaire du 2026-12-24 (qitem-20261224140221-245b869ac1a4d7ba) ; il reste dans la ligne du chemin du volet et dans l'en-tête des résultats de recherche. Le raccourcissement du chemin par le milieu, à côté du champ ouvert, n'a donc plus d'objet.)*
- **Ctrl F**, partout dans la fenêtre (volet, aperçu, visionneuse), y met le curseur et sélectionne ce qui y est déjà. Une fenêtre modale ouverte (Alt F7, copie, confirmation) garde ses touches : Ctrl F n'y fait rien. Dans Paramètres (lot 6), Ctrl F reste une touche de contexte de la rubrique (« Filtrer » dans Paramètres › Connexions). Aujourd'hui Ctrl F est avalé comme touche du WebView (`apps/hold/src/lib/keyboard.ts`, `webViewKeyInField`) : il devient une touche de Hold, dans `keymap` comme les autres.
- Échap vide le champ s'il a du texte, puis rend le curseur au volet. Tab change la portée (2026-12-24).

### Les résultats

- Une liste tombe sous le champ, alignée sur lui, 640 px de large, au plus 12 lignes de 36 px, fond `--card`, ombre des menus. Chaque ligne : icône, nom (la partie trouvée en corail, gras), dossier parent en Geist Mono 11 px gris, raccourci par le milieu ; à droite la taille ou « Dossier », et la date.
- En tête : « 1 284 résultats » à gauche, l'état de l'index à droite (« Index à jour · 3 lecteurs »). En pied : « Entrée ouvrir · Ctrl Entrée dans l'autre volet · Maj Entrée tout dans un volet · Alt F7 recherche avancée ». **Dans la PR 2**, qui n'a ni Alt F7 ni l'onglet de résultats, le pied dit seulement « Entrée ouvrir · Ctrl Entrée dans l'autre volet » et Maj Entrée n'est pas dans le `keymap` ; le reste arrive avec la PR 3. Quand la borne de 10 000 est atteinte, l'en-tête dit « Plus de 10 000 résultats ».
- **Ce qu'on tape** **(R)** : des mots séparés par des espaces, tous dans le nom, dans n'importe quel ordre, sans tenir compte de la casse ni des accents : toutes les lettres accentuées sont pliées (`é`, `ô`, `ï`, `œ`…), plus largement que rustyfiles qui n'en plie qu'une partie **(R)** ; `*` et `?` comme jokers (`*.pdf`) ; un mot avec `\` cherche dans le chemin entier (`projets\ facture`). Rien d'autre au lot 5.
- **Ordre** **(R)** : le nom exact, puis le nom qui commence par le texte, puis le reste ; à égalité, les dossiers d'abord, puis le chemin le plus court. Les dossiers de Windows et des programmes (`C:\Windows`, `Program Files`) passent après le reste, sans être cachés.
- ↑ ↓ choisissent, PgPréc PgSuiv par 12, la liste défile au-delà de 12. **Entrée** ouvre le dossier du résultat dans le volet actif, curseur sur le résultat (sur un dossier : le dossier parent, curseur sur lui). **Ctrl Entrée** fait de même dans l'autre volet (et passe en deux volets s'il le faut). **Maj Entrée** met les résultats dans un onglet de résultats (Partie 3), jusqu'à 10 000 ; sa ligne d'état dit alors « 37 trouvés dans l'index » (« 1 trouvé dans l'index » au singulier), sans durée puisque rien n'est lu ; au-delà, la ligne d'état de l'onglet dit « Les 10 000 premiers résultats : précisez la recherche. » Un clic fait comme Entrée.
- La liste se met à jour à chaque lettre ; une lettre arrivée pendant une recherche l'annule (la dernière demande gagne). Rien ne montre une liste plus ancienne que le texte du champ.
- **Aucun résultat** : « Aucun nom ne contient « facture 2025 ». » ; à partir de la PR 3, dessous, « Chercher aussi dans le contenu (Alt Maj F7) », qui ouvre Alt F7 rempli ; le pied dit « Entrée chercher dans le contenu · Alt F7 recherche avancée ».
- **Historique** : gardé avec la session, d'un démarrage à l'autre. Le champ vide avec le curseur montre les 8 dernières recherches ouvertes (une recherche compte quand on a ouvert un de ses résultats), ↑ ↓ et Entrée les reprennent, Suppr en retire une ; chaque ligne porte sa date à droite, le pied dit « Entrée reprendre · Suppr retirer de la liste ».

### L'index

L'état se lit en tête de la liste, et dans une info-bulle sur le champ. Un seul état à la fois, par ordre de priorité : lecteur en échec, index à reprendre, parcours abandonné, première construction, à jour. Les dates s'écrivent `20/12/2026 15:33`, les pourcentages avec une espace insécable (`62 %`).

| État | En tête de liste | Ce qui se passe |
|---|---|---|
| À jour | « Index à jour · 3 lecteurs » (gris) | Tout répond |
| Première construction (20 à 40 s) | « Index en construction : D: 62 % » et une barre fine corail sous l'en-tête | Les résultats viennent déjà des lecteurs prêts et de la partie parcourue des autres ; la liste grandit sans que la ligne choisie bouge **(R, Question 4)** |
| Lecteurs non indexés | Quand l'index est à jour, ce texte remplace « Index à jour · N lecteurs » : « 2 lecteurs indexés · E: et F: non indexés » + « Indexer E: (clé USB) » ; dans les autres états, il ne s'affiche pas | Un lecteur hors des défauts s'ajoute d'un clic, jusqu'au lot 6. Ne plus proposer un lecteur se choisira au lot 6, dans Paramètres › Recherche et index |
| Dossiers exclus | Une ligne grise en tête : « AppData, node_modules et .git ne sont pas indexés » | Elle s'affiche une fois par session, à la première recherche, comme dans la maquette `Limite` |
| Lecteur retiré | Rien | Sort des résultats tout de suite ; son observateur est lâché |
| Index à reprendre | « Index de D: à reprendre : journal perdu. » | Le journal recréé ou incomplet, ou plus de 200 000 dossiers changés : reparcours quand le PC est inactif ; l'ancien index répond en attendant |
| Parcours abandonné | « Index de D: incomplet : parcours trop long, repris dans 10 min. » | Lecteur sans journal seulement (clé exFAT ou FAT, partage) : un parcours de plus de 5 minutes s'arrête ; ce qui a été parcouru reste cherchable ; il repart seul 10 minutes plus tard, à basse priorité. Sur NTFS, et sur ReFS (Dev Drive) bien qu'il soit suivi sans journal, le parcours va jusqu'au bout |
| Lecteur en échec | « D: non indexé : lecture refusée. » + « Réessayer » | La racine ne se liste pas, ou le journal est refusé : un index gardé de ce lecteur répond encore (marqué « ancien » dans l'info-bulle), sinon rien de ce lecteur ; « Réessayer » relance, et le démarrage suivant aussi |

- **Construire** : un parcours en parallèle, à basse priorité, un seul fil sur un disque dur ; environ 60 000 entrées par seconde à froid (C: d'1,4 million d'entrées en 23 s, chiffres de rustyfiles). Il démarre après que la fenêtre est dessinée. Sur un lecteur sans journal (clé exFAT ou FAT, partage), un parcours de plus de 5 minutes est abandonné, et le lecteur laissé 10 minutes. Sur NTFS, le parcours va jusqu'au bout : abandonné, il ne se rattraperait pas par le journal, et un gros disque pourrait recommencer sans fin. Sur ReFS (Dev Drive), suivi sans journal au lot 5, le parcours va aussi jusqu'au bout : la limite ne vaut que pour les clés et les partages (décision du propriétaire, 2026-12-23).
- **Rester à jour** : sur NTFS, le journal USN est lu chaque seconde et les dossiers changés sont relistés. Ailleurs (ReFS, FAT, exFAT, réseau, nuage), un observateur note les dossiers changés tant que Hold est ouvert. ReFS (Dev Drive) a un journal, mais il donne des identifiants de 128 bits que l'index ne garde pas (64 bits) : au lot 5, un disque ReFS est donc reparcouru au lancement suivant, quand le PC est inactif, et ce qui a changé pendant que Hold était fermé n'apparaît qu'après ce reparcours (décision du propriétaire, 2026-12-23). Les partages et les disques nuage sont en plus reparcourus toutes les 30 minutes.
- **Garder** : un fichier par racine dans `%LOCALAPPDATA%\dev.hold.app\index\`, avec la position du journal ; au démarrage, l'index gardé répond tout de suite et, sur NTFS, le journal rattrape la fermeture (ailleurs, ReFS compris, un reparcours quand le PC est inactif). Le fichier entier s'écrit au plus toutes les 30 minutes, la position toutes les 5. C'est un cache : le perdre ne coûte qu'un parcours.
- **L'index n'a que des noms** : la taille et la date des 12 lignes visibles se lisent à l'affichage, hors du fil, et arrivent un instant après le nom ; leur lecture est bornée à 2 s par ligne (lecteur réseau lent) : au-delà, les cases restent vides.
- **Lecteurs indexés par défaut** **(R, Question 2)** : les disques fixes internes NTFS et ReFS qui ne sont pas des disques durs ; un disque dur, une clé USB, un lecteur réseau ou un disque nuage s'ajoutent à la demande.
- **Cachés** : Ctrl F ne montre pas les fichiers et dossiers cachés, sauf quand l'affichage des fichiers cachés est allumé (le réglage de Hold, pour tous les volets) ; Alt F7 suit sa case « Fichiers cachés et système ». Les jonctions et liens symboliques sont listés, pas parcourus. Les dossiers OneDrive sont parcourus sans rien télécharger.

## Partie 2 : Alt F7, la recherche avancée

### La fenêtre

Une fenêtre modale de 640 px (rayon 16, fond `--card`, voile), « Recherche avancée », comme celle de Total Commander mais réduite à ce qui sert :

- **Rechercher** : le nom, mêmes règles que Ctrl F (jokers, mots) ; vide = tous les fichiers. Liste des 20 derniers (↓) : un nom est retenu quand la recherche part, le plus récent en premier, sans doublon (casse ignorée, la dernière écriture gardée) ; un nom vide n'est pas retenu ; la liste est gardée avec la session, séparée de l'historique de Ctrl F, sans Suppr.
- **Dans** : le dossier du volet actif par défaut (Geist Mono). La liste s'ouvre par ↓ ou le chevron ; ses lignes, dans cet ordre : « Tous les lecteurs indexés » ; les lecteurs prêts de la barre des lecteurs, dans son ordre, écrits `C:\` avec le nom de volume en gris à droite ; l'autre volet, son dossier en entier avec « Autre volet » en gris (pour un onglet de résultats, le dossier d'avant la recherche ; dans une archive, le dossier de l'archive sur le disque ; absente avec un seul volet) ; la sélection, les dossiers marqués du volet actif, sinon le dossier sous le curseur, joints par `;`, avec « Sélection » en gris (fichiers marqués ignorés ; absente sans dossier, dans un onglet de résultats ou une archive). Choisir une ligne remplace le champ. « Parcourir… » est un bouton à droite du champ (lettre P, comme la maquette `Avancee`), pas une ligne de la liste : il ouvre le choix de dossier de Windows dans le premier dossier du champ ; le dossier choisi remplace le champ, Annuler ne change rien. Plusieurs dossiers se tapent à la main, séparés par `;`. « Dans » vide : « Choisissez où chercher. » sous le champ, et la fenêtre reste ouverte. « Tous les lecteurs indexés » ne sert qu'au nom seul, et ne voit pas les dossiers exclus : l'onglet de résultats porte alors la même ligne grise que Ctrl F (« AppData, node_modules et .git ne sont pas cherchés : choisissez un dossier pour y chercher. ») ; avec un contenu, une taille ou une date, il faut des dossiers (« Choisissez où chercher : le contenu, la taille et la date se lisent dossier par dossier. »).
- **Contenu** : un texte, vide par défaut. Avec lui : « Respecter la casse », « Mots entiers », « Expression régulière » (cases) ; l'encodage est reconnu seul (UTF-8, UTF-16, la page de code de Windows) **(R)**. **Alt Maj F7** ouvre la fenêtre avec le curseur ici. Une expression régulière refusée s'écrit sous Contenu, et la fenêtre reste ouverte : invalide, « Expression régulière invalide : vérifiez les parenthèses, crochets et barres obliques inverses. » ; plus d'1 Mio une fois compilée, « Expression régulière trop lourde : simplifiez-la. » Dans une expression régulière, `^` et `$` valent pour chaque ligne, comme dans Total Commander et grep.
- **Taille** : « Toute taille » (par défaut), « Plus de » ou « Moins de » + nombre + unité (o, Ko, Mo, Go).
- **Modifié** : « Toute date » (par défaut), « Depuis » une date, ou « Ces derniers » + nombre + jours / mois.
- Taille et date mal écrites : la virgule et le point décimaux sont acceptés (« 1,5 » Go) ; le reste est refusé sous la ligne concernée, et la fenêtre reste ouverte : sous Taille, « Taille invalide : écrivez un nombre, par exemple 1,5. » ; sous Modifié, « Depuis » sans date, « Date invalide : choisissez une date. », et « Ces derniers » vide ou à 0, « Nombre invalide : écrivez un nombre de jours ou de mois. »
- **Options** : « Sous-dossiers » (coché) ; « Dans les archives » (décoché) ; « Fichiers cachés et système » (suit l'affichage du volet) ; « Dossiers aussi » (coché).
- Boutons : « Effacer », « Annuler », « Rechercher » (Entrée, primaire). Alt + la lettre soulignée va à chaque champ (celles de la maquette `Avancee`) ; « Rechercher » n'en a pas : c'est le bouton d'Entrée. « Effacer » remet « Dans » au dossier du volet actif et vide le reste.

### Ce qui se passe

- « Rechercher » ferme la fenêtre et ouvre l'onglet de résultats dans le volet actif (Partie 3), qui se remplit pendant la recherche.
- Avec le nom seul, sur des lecteurs indexés, la recherche passe par l'index (instantanée). Avec une taille ou une date, elle parcourt le dossier choisi et ses sous-dossiers (`search.rs` de rustyfiles : parcours parallèle, basse priorité, résultats par lots de 200), hors du fil de la fenêtre. Avec un contenu, Hold lit les fichiers lui-même, comme Total Commander **(R, Question 6)** : rustyfiles n'a pas de recherche de contenu à lui (il passe par la recherche de Windows, et seulement dans les dossiers qu'elle indexe).
- Le contenu se lit fichier par fichier, sans ouvrir de programme ; un fichier en ligne seulement (OneDrive, attribut « hors connexion ») est sauté et compté (« 12 fichiers en ligne non lus ») ; un fichier verrouillé ou refusé est compté aussi, jamais affiché comme une erreur bloquante.
- Dans les archives : une archive en ligne seulement (OneDrive : `is_online_only` de `hold-win/src/read.rs`) est sautée et comptée **avant** toute lecture, même de ses premiers octets ; sinon les **noms** seulement, par la table d'archive de `hold-archive` (lot 4) **(R, Question 7)** ; un résultat dans une archive s'ouvre comme un dossier d'archive. Le contenu demanderait d'extraire chaque entrée.

## Partie 3 : l'onglet de résultats

- Un onglet de plus dans le volet actif, titré « Recherche : *.pdf » (« Recherche : tous les fichiers » quand Rechercher est vide) (loupe à la place de l'icône de lecteur), avec son × pour le fermer comme tout onglet. La puce du chemin montre une loupe et « Résultats » ; le fil d'Ariane montre la requête en clair (« *.pdf · contenu « facture » · dans D:\Projets »). Elle s'écrit en minuscules, critères séparés par « · » : nom vide, « tous les fichiers » ; taille, « plus de 10 Mo », « moins de 500 Ko » ; date, « depuis le 01/12/2026 », « ces 7 derniers jours », « ces 3 derniers mois », au singulier « le dernier jour », « le dernier mois » ; lieux, « dans tous les lecteurs indexés », plusieurs dossiers « dans D:\Projets ; E:\Archives ». Par exemple : « *.pdf · plus de 10 Mo · ces 7 derniers jours · dans D:\Projets ».
- La liste est celle d'un dossier : le Nom sans extension, l'extension dans la colonne Ext., comme dans les dossiers ; avec une colonne **Dossier** de plus (après le nom, Geist Mono, raccourcie par le milieu) : le chemin sous le dossier cherché (`2024\client-moreau\factures`), le chemin entier dans l'info-bulle ; avec plusieurs dossiers ou tous les lecteurs, le chemin entier. Tri par chaque colonne ; Ctrl S filtre.
- Pendant la recherche : la ligne d'état dit « Recherche… 12 430 fichiers lus · 37 trouvés · D:\Projets\2024\… » et une barre fine corail court sous les onglets (un segment qui va et vient : le total n'est pas connu) ; les lignes arrivent sans bouger le curseur. **Échap** l'arrête (« Arrêtée : 37 trouvés »). À la fin : « 37 trouvés dans 12 430 fichiers, en 4,2 s » et, s'il y en a, « · 12 en ligne non lus · 3 refusés ». Un nom seul cherché par l'index, sans lecture de fichiers, finit par « 37 trouvés dans l'index, en 0,1 s ». Au singulier : « 1 trouvé », « 1 fichier lu », « 1 en ligne non lu », « 1 refusé », « Arrêtée : 1 trouvé » ; à zéro : « Aucun trouvé dans 12 430 fichiers, en 4,2 s », « Arrêtée : aucun trouvé ». Alt F7 s'arrête à 10 000 résultats, comme Maj Entrée : la ligne d'état dit alors « Les 10 000 premiers résultats : précisez la recherche. », à la place de la ligne de fin.
- Les touches de fichier marchent : F3, F4, Ctrl Q, F5 et F6 vers l'autre volet, F8, Maj F6 ou F2 (renommer), la sélection, le menu contextuel. **Entrée** fait ce qu'il fait partout : sur un dossier, y entre ; sur un fichier, l'ouvre avec son programme. **Ctrl PgPréc** va au dossier du résultat, curseur dessus **(R, Question 10)**. **Ctrl ←** et **Ctrl →** ouvrent le dossier du résultat dans le volet gauche ou droit, curseur dessus, comme partout dans Hold. Une fois sorti des résultats, **Retour arrière** (ou Ctrl PgPréc) y revient tant qu'on n'a pas quitté le dossier atteint ; les résultats restent en mémoire tant que l'onglet est ouvert. Le bouton ‹ est actif dans l'onglet de résultats, comme Alt ←.
- L'invite de la ligne de commande montre le dossier du résultat sous le curseur (`D:\Projets\2024\client>`), et une commande tapée y tourne ; pour un résultat dans une archive, c'est le dossier dans l'archive, comme au lot 4 ; sans résultat sous le curseur, c'est le dossier où l'onglet était avant la recherche.
- Quand l'autre volet est un onglet de résultats, F5, Alt F5 et Alt F9 proposent comme destination le dossier où cet onglet était avant la recherche, jamais le dossier d'un résultat.
- F5 sur une sélection qui mêle plusieurs archives, ou des archives et le disque, est refusé dans la ligne d'alerte : « Copiez les résultats d'une archive à la fois. » Sur des résultats d'une même archive mais de plusieurs de ses dossiers (`D:\a.zip\photos\x.jpg` et `D:\a.zip\docs\y.pdf`), F5 est refusé aussi : « Copiez les résultats d'un dossier de l'archive à la fois. »
- Un fichier supprimé ou déplacé par F6 ou F8 sort de la liste ; renommé, il se met à jour.
- **Alt F7** depuis cet onglet rouvre la fenêtre remplie de cette recherche. **Ctrl R** la relance.
- L'onglet ne se garde pas dans la session : au redémarrage, il redevient le dossier où l'onglet était avant **(R)**.
- Ce qui n'y a pas de sens est refusé dans la ligne d'alerte : F7 (« Pas de nouveau dossier dans des résultats de recherche. »), Maj F4 (« Pas de nouveau fichier dans des résultats de recherche. »).

## Raccourcis

| Action | Touche | Note |
|---|---|---|
| Rechercher partout (index) | `Ctrl F` | devient une touche de Hold (n'est plus avalée) |
| Dans la liste de Ctrl F : ouvrir, dans l'autre volet, tout dans un volet | `Entrée`, `Ctrl Entrée`, `Maj Entrée` | touches de contexte |
| Recherche avancée | `Alt F7` | déjà dans `docs/shortcuts.md` |
| Recherche avancée, sur le contenu | `Alt Maj F7` | déjà dans `docs/shortcuts.md` |
| Dans la liste de Ctrl F : choisir, par page, changer de portée | `↑` `↓`, `PgPréc` `PgSuiv`, `Tab` | touches de contexte |
| Dans l'historique de Ctrl F : retirer une recherche | `Suppr` | touche de contexte |
| Dans l'onglet de résultats : ouvrir, aller au dossier du résultat, l'ouvrir dans le volet gauche ou droit, revenir aux résultats | `Entrée`, `Ctrl PgPréc`, `Ctrl ←` `Ctrl →`, `Retour arrière` | touches de contexte |
| Arrêter une recherche | `Échap` | dans l'onglet de résultats |
| Relancer | `Ctrl R` | dans l'onglet de résultats (comme Relire) |
| Renommer sur place | `Maj F6`, `F2` | `F2` devient la seconde touche de Renommer, dans les dossiers et l'onglet de résultats ; il quitte Actualiser, qui garde `Ctrl R` seul ; `F2` dans la fenêtre Copier ne change pas |

Les touches de contexte s'ajoutent à `docs/shortcuts.md` avec leur code, dans la PR qui les livre (le test de `keymap.rs` compte les actions codées).

## Sécurité

1. L'index se construit avec les droits de l'utilisateur : un dossier qu'il ne peut pas lister n'y entre pas. Aucune élévation n'est demandée pour la recherche.
2. L'index sur disque est dans `%LOCALAPPDATA%` de l'utilisateur ; il ne contient que des noms, des parents et des drapeaux.
3. La recherche de contenu ne lance rien et ne suit pas les liens symboliques ni les jonctions hors du dossier cherché.
4. Une expression régulière trop lourde est arrêtée (temps par fichier borné) : « Expression trop lente sur facture.pdf : sautée. » ; sur plusieurs fichiers, « Expression trop lente sur facture.pdf et 3 autres : sautés. »

## Architecture

D'après la note de dev-rust (lecture de `vendor/rustyfiles` au commit `00303a5` : `nameindex.rs`, `mft.rs`, `usn.rs`, `indexer.rs`, `search.rs`, `wsearch.rs`).

- **hold-core** : la requête (texte tapé, critères d'Alt F7) et l'état de la recherche (résultats visibles, ligne choisie, état de l'index par lecteur), en modèle pur. L'onglet de résultats est un nouveau lieu d'onglet, à côté du disque et de l'archive : il touche `PaneView` et `TabView` (`crates/hold-core/src/snapshot.rs`) — requête, colonne Dossier, progression, compteurs. Les textes et les refus.
- **hold-engine** : l'index (structure de `nameindex.rs` : par entrée le parent, le nom et des drapeaux, environ 9 octets, chaque nom stocké une fois ; recherche par sous-chaîne ou masque, en millisecondes), son rafraîchissement et son enregistrement, et le service qui le tient à jour, sur ses propres fils, jamais sur le fil de la fenêtre ni sous le verrou de l'état ; la recherche avancée ; l'onglet de résultats par le même `DirSource` que les dossiers et les archives (ADR 0005) **(R)**. Le disque passe par un trait (lister avec les identifiants de fichier, lire le journal, disque dur ou non, inactivité), pour tester sous Linux.
- **hold-win** : tout le Win32 et l'`unsafe` (`GetFileInformationByHandleEx`, IOCTL USN dont `FSCTL_READ_UNPRIVILEGED_USN_JOURNAL`, priorité des fils, `GetLastInputInfo`) ; `seek_penalty` (`hold-win/src/disk.rs`) et l'observateur `notify` existent déjà.
- **L'application** : le champ de la barre de titre, la liste des résultats, la fenêtre d'Alt F7, la colonne Dossier. Ctrl F est aujourd'hui avalé comme touche du WebView (`apps/hold/src/lib/keyboard.ts`) : il passe dans `keymap`.
- Les résultats passent par l'instantané par morceaux bornés (les 12 visibles pour Ctrl F, la fenêtre visible pour l'onglet), jamais la liste entière.
- Dépendances : `rayon` et `parking_lot` (celles de rustyfiles), à reprendre ou à remplacer par les fils et verrous de Hold : choix du plan. La MFT (`mft.rs`) n'est pas reprise.

## Les PR empilées

| PR | Branche | Base | Contenu |
|---|---|---|---|
| 1 | `docs/lot-5` | `main` | Cette spec, les maquettes, le plan, la feuille de route |
| 2 | `feat/lot-5-index` | PR 1 | L'index (parcours, journal USN, observateur, disque) et Ctrl F |
| 3 | `feat/lot-5-advanced` | PR 2 | Alt F7, Alt Maj F7 et l'onglet de résultats |

## Mesures

| Mesure | Cible |
|---|---|
| Une lettre jusqu'aux résultats affichés, index d'un million de noms | < 100 ms au 95e centile |
| Une touche jusqu'au curseur dessiné, index en construction | < 16 ms au 95e centile |
| Première construction de l'index, 1,4 million d'entrées (parcours) | < 30 s, à basse priorité (rustyfiles : 23 s) |
| Redémarrage, index gardé | répond tout de suite ; à jour par le journal en < 5 s |
| Fichier créé jusqu'à sa présence dans les résultats | < 2 s |
| Mémoire de l'index | environ 20 à 25 Mo pour 1,4 million d'entrées, 60 à 70 Mo pour 5 millions (calcul) ; la cible de 150 Mo au repos pour tout Hold est à surveiller (Question 8) |

## Tests

- Sous Linux : le texte tapé (mots, jokers, `\`), l'ordre, la dernière demande gagnante, l'état de l'index, les règles d'Alt F7 (taille, date, contenu, encodages, expression lente), l'onglet de résultats (tri, Entrée, Retour arrière, fichiers qui disparaissent), les refus.
- Sous Linux aussi : l'index entier sur un faux arbre (construction, recherche, masques, exclus, cachés, rafraîchissement, enregistrement et relecture), la décision « rattraper ou reparcourir », les garde-fous de temps.
- Sous Windows : le journal USN réel (créer, renommer, supprimer, déplacer entre volumes), exFAT, clé retirée, réseau, sans droits d'administrateur, OneDrive en ligne seulement, temps et mémoire sur un vrai disque.
- À la main : une fiche de recette `docs/recette/` et les captures contre la maquette. Les états non dessinés (index à reprendre, parcours abandonné, lecteur en échec, recherche arrêtée, refus F7, champ réduit sous 960 px, liste « Dans » ouverte) se vérifient sur les captures d'implémentation, contre les textes de cette spec.

## Décisions du propriétaire (2026-12-23)

Toutes les questions sont tranchées comme recommandé ; le texte de chacune est gardé ci-dessous.

1. **MFT ou pas.** Recommandé (dev-rust et design) : pas de MFT ; parcours et journal USN, sans droits d'administrateur. La première construction prend 23 s au lieu de 9 s sur C:. Ou lire la MFT par un assistant élevé.
2. **Lecteurs indexés par défaut.** Recommandé : les disques fixes internes NTFS et ReFS qui ne sont pas des disques durs ; le reste en un clic (« Indexer E: »), puis dans Paramètres au lot 6. Ou tous les disques fixes, disques durs compris.
3. **Dossiers exclus par défaut.** Recommandé : la liste de rustyfiles (`AppData`, `node_modules`, `.git`, `$Recycle.Bin`, caches de développement…), le dossier lui-même restant trouvable, avec la ligne grise qui le dit ; modifiable au lot 6. Ou tout indexer, au prix de la mémoire et du bruit.
4. **Pendant la première construction.** Recommandé : chercher dans ce qui est déjà construit, avec l'état et la barre. Ou chercher en plus par un parcours du dossier ouvert.
5. **Place du champ.** Recommandé : au milieu de la barre de titre (A). Ou une fenêtre de recherche au milieu de l'écran (B).
6. **Le contenu dans Alt F7.** Recommandé : Hold lit les fichiers lui-même, partout, comme Total Commander (plus lent). Ou la recherche de Windows (rapide, seulement dans ses dossiers indexés, si elle est active), ou les deux.
7. **Dans les archives.** Recommandé : les noms seulement. Ou aussi le contenu (chaque entrée extraite).
8. **Mémoire.** Recommandé : accepter environ 60 à 70 Mo d'index pour 5 millions d'entrées. Ou réduire (exclusions plus larges, disques à la demande).
9. **Résultats d'Alt F7.** Recommandé : d'office dans un onglet du volet actif. Ou une liste dans la fenêtre, puis « Mettre dans le volet ».
10. **Entrée dans l'onglet de résultats.** Recommandé : comme partout (entrer dans un dossier, ouvrir un fichier), et Ctrl PgPréc pour aller au dossier du résultat. Ou Entrée va au dossier du résultat, curseur dessus (comme dans la liste de Ctrl F), et le fichier s'ouvre une fois là.
11. **Plafond d'Alt F7** (décidé à 16:29Z). Retenu : Alt F7 s'arrête à 10 000 résultats, comme Maj Entrée, avec « Les 10 000 premiers résultats : précisez la recherche. » dans la ligne d'état de l'onglet.
12. **Noms dans l'onglet de résultats** (décidé à 17:02Z). Retenu : le Nom sans extension, l'extension dans la colonne Ext., comme dans les dossiers.
13. **Fermer l'onglet de résultats** (décidé à 17:02Z). Retenu : l'onglet garde son ×.
14. **F2 renomme** (décidé à 17:02Z), dans les dossiers et dans l'onglet de résultats ; le champ montre le nom avec son extension, le nom sans l'extension sélectionné, comme depuis le lot 3. `Maj F6` reste la touche principale ; F2 quitte Actualiser, qui garde `Ctrl R`.
