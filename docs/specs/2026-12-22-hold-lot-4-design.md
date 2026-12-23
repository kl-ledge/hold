# Hold, lot 4 : l'aperçu et les archives

Date : 2026-12-22 · État : validée par le propriétaire le 2026-12-22 ; les choix marqués **(R)** se revoient à la recette · Spec générale : [`2026-12-21-hold-design.md`](2026-12-21-hold-design.md) · Lot 3 : [`2026-12-21-hold-lot-3-design.md`](2026-12-21-hold-lot-3-design.md)

## Intention

Regarder un fichier sans l'ouvrir, et entrer dans une archive comme dans un dossier. Ctrl Q montre le fichier du curseur à la place de l'autre volet, F3 le montre en grand, F4 l'ouvre dans l'éditeur. Une archive se parcourt, se copie vers l'autre volet, se crée et se teste avec les touches de Total Commander.

Décidé avec le propriétaire le 2026-12-22 : le lot commence avant la fin de la recette des lots 2 et 3, qui reste à faire ; les archives sont en lecture seule ; l'aperçu se construit d'abord, les archives ensuite, en PR empilées.

## Objectifs

- L'aperçu suit le curseur sans jamais le ralentir.
- Une archive s'ouvre avec Entrée et se quitte avec Retour arrière, comme un dossier.
- Copier hors d'une archive se fait avec F5, dans la file du lot 3, avec les mêmes conflits et le même Ctrl Z.
- Une archive piégée ou abîmée ne peut ni écrire hors de la destination, ni remplir le disque par un simple aperçu, ni figer Hold.

## Non-objectifs

- Modifier une archive (ajouter, supprimer, renommer), le son et la vidéo dans l'aperçu : lot 8.
- La recherche dans l'aperçu : lot 5. Les pages Paramètres › Visionneuse et Archives : lot 6.
- La coloration du code **(R)**.
- Sélectionner ou chercher du texte dans un PDF, ouvrir un PDF protégé par mot de passe.
- Entrer dans une archive contenue dans une archive **(R)** : elle se traite comme un fichier.
- Créer une archive avec mot de passe ou en plusieurs morceaux **(R)**. Les lire est dans le lot.

## Anti-objectifs

- Un curseur qui attend l'aperçu.
- Un aperçu qui télécharge un fichier en ligne seulement (OneDrive) ou qui lance quoi que ce soit.
- Un fichier modifié par erreur dans une copie temporaire, puis perdu.
- Un mot de passe écrit sur le disque, dans le journal ou dans l'instantané.

## Approches

**Découpage.** A : l'aperçu puis les archives, en PR empilées. B : les archives d'abord, le plus gros risque en premier, mais rien à essayer avant longtemps. C : une seule PR, comme le lot 3, mais une grosse revue. **Choisi par le propriétaire : A.**

**PDF.** Trois voies ; la première a été annoncée au propriétaire, sans objection :

| Voie | Pour | Contre |
|---|---|---|
| **`Windows.Data.Pdf` (retenue)** | Dans Windows, par la crate `windows` déjà présente ; des images, comme les icônes ; le clavier reste à Hold | Ni sélection ni recherche |
| La visionneuse de WebView2 | Complète | Prend le clavier, a sa propre barre d'outils, ouvre la CSP |
| pdf.js | Sélection et recherche | Une grosse dépendance JS, plus de mémoire |

**Chemin dans une archive.** Un chemin reste un texte ordinaire (`E:\Archives\sauvegarde.zip\photos`) ; le listage dit si c'est un dossier du disque ou l'intérieur d'une archive. L'autre voie, un type de chemin propre aux archives, toucherait l'historique, les favoris, la session et la ligne de commande sans rien donner à l'utilisateur.

## Partie 1 : l'aperçu

### Ctrl Q, l'aperçu rapide

- **Ctrl Q** met l'aperçu à la place du volet inactif. Avec un seul volet, l'aperçu prend la place du second. Ctrl Q à nouveau rend l'affichage d'avant. Le volet caché garde ses onglets, et reste la destination de F5 et F6.
- L'en-tête (36 px, prototype) : une icône, le nom du fichier, « Aperçu rapide » à droite.
- L'aperçu suit le curseur, 80 ms après son dernier mouvement **(R)**. Pendant ce temps il garde le contenu précédent ; après 300 ms sans réponse, il montre « Lecture… ». Un résultat arrivé trop tard est jeté.
- **Tab** donne le clavier à l'aperçu pour le faire défiler (flèches, PgPréc, PgSuiv, Début, Fin) ; Tab ou Échap le rend à la liste **(R)**. Échap dans la liste ne ferme pas l'aperçu : il y a déjà ses rôles.
- Une commande qui vise le volet caché (Ctrl ← ou →, Alt F1 ou F2 de son côté, « Ouvrir dans l'autre volet ») ferme l'aperçu et montre ce volet **(R)**. F5 et F6, qui ne font que le proposer comme destination, laissent l'aperçu ouvert.
- Ctrl F11 ferme l'aperçu et laisse deux volets ; Ctrl U ne fait rien tant qu'il est ouvert **(R)**. L'aperçu n'est pas rouvert au lancement suivant **(R)**.

### F3, la visionneuse

- **F3** ouvre le fichier du curseur en grand, d'après `Apercu.dc.html` pour l'intérieur (la maquette l'appelait « Aperçu ») ; la carte s'arrête à 32 px des bords de la fenêtre, plus grande que les 1000 × 640 px dessinés **(R : « plein cadre » dans `docs/features.md`)** ; voile derrière ; en-tête avec le nom, le dossier, « 9 / 32 », Précédent, Suivant, le bouton d'ouverture et Fermer ; à droite, la colonne INFORMATIONS de 240 px (type, taille, dimensions ou pages, date), cachée sous 900 px de large **(R)**.
- **↑ ↓** et **← →** passent au fichier voisin, dans l'ordre de la liste, en sautant les dossiers. Le curseur du volet suit, même après la fermeture. « 9 / 32 » compte les fichiers montrés par la liste.
- Le contenu défile avec PgPréc, PgSuiv, Espace, Début, Fin et la molette **(R : ↑ ↓ sont pris par les voisins, comme le veut la spec générale)**.
- **Entrée** et le bouton « Ouvrir » ouvrent avec le programme par défaut. **F4** ouvre l'éditeur. **Échap**, **F3**, **Ctrl Q**, « Fermer » et un clic sur le voile ferment.
- Aucune autre touche n'atteint les volets tant que la visionneuse est ouverte.
- Sur un dossier, F3 montre sa fiche. Sur `..`, rien. Les marques ne comptent pas.

### Ce qui se montre

| Contenu | Comment |
|---|---|
| Texte et code | Geist Mono, retour à la ligne. Reconnu à son contenu, pas à son extension : pas d'octet nul au début. UTF-8, UTF-16 avec marque, sinon Windows-1252. Les 2 premiers Mo, puis « Début du fichier : 2 Mo sur 480 Mo ». HTML et Markdown se montrent en source. La sélection à la souris et Ctrl C marchent |
| Images PNG, JPEG, GIF, WebP, BMP, ICO, SVG | Dessinées par la vue, dans une balise d'image (aucun script d'un SVG ne tourne), ajustées sans agrandir |
| Autres images (HEIC, TIFF, RAW, PSD…), et images de plus de 50 mégapixels ou 64 Mo | La miniature du shell en 2048 px, par le code du lot 1. Sans miniature : la fiche |
| PDF | Les pages l'une sous l'autre, dessinées à la largeur de la vue quand elles arrivent à l'écran ; au plus 8 pages gardées. Protégé : la fiche, avec « Ce PDF est protégé par un mot de passe. » |
| Dossier | La fiche : nombre de dossiers et de fichiers, taille si elle est connue |
| Archive | La fiche, puis son contenu résumé avec la partie 2 : « Archive zip, lue sans extraire : 3 dossiers, 120 fichiers » ; protégée ou abîmée, elle le dit, et le mot de passe n'est jamais demandé ici |
| Le reste | La fiche : icône, type, taille, dates |

- Un SVG se montre en image ; sa source se lit avec F4.
- **Zoom** (images et PDF, visionneuse seulement) : `+`, `-`, Ctrl molette ; `0` pour la taille réelle ; glisser pour se déplacer. Le zoom repart à l'ajustement au fichier suivant.
- Un fichier en ligne seulement n'est pas lu : fiche avec « Ce fichier est en ligne seulement. »
- Un échec se dit à la place du contenu : « Impossible de lire ce fichier : » suivi du message de Windows. Un fichier changé sur le disque se relit.

### F4, l'éditeur

- F4 ouvre le fichier du curseur dans l'éditeur, sans droits administrateur. Sur un dossier ou `..`, rien.
- `settings.json` reçoit la clé `"editor"` : le chemin d'un programme, absente par défaut. Sans elle, le Bloc-notes. Un programme introuvable le dit dans la ligne d'alerte.
- **Maj F4** ouvre le fichier créé dans l'éditeur **(R : le lot 3 l'attendait)**.

## Partie 2 : les archives

### Entrer et parcourir

- **Entrée** ou un double-clic sur une archive l'ouvre comme un dossier : zip, 7z, rar, tar et ses formes compressées, gz, xz, zst, bz2, iso, et les ensembles `.001` ou `.partN.rar`.
- Les fichiers qui sont des archives sans le dire (docx, xlsx, jar, apk, epub, et les bandes dessinées cbz, cbr, cb7, cbt) s'ouvrent avec leur programme **(R)** ; **Ctrl PgSuiv** y entre, en reconnaissant le contenu. Il entre aussi dans une archive ordinaire, et dans un dossier **(R)**.
- La ligne du chemin montre le chemin complet, segments cliquables, et « archive zip, lecture seule » à la place de l'espace libre. Le résumé finit par « · dans l'archive ».
- Tri, marques, filtre, saut rapide, onglets, historique, favoris, Ctrl L et session marchent comme ailleurs. `..` à la racine remonte au dossier de l'archive, le curseur sur elle. Une archive se trie avec les fichiers.
- Les icônes sont celles du type, sans miniature. La taille d'un dossier se calcule à la demande, depuis la table déjà lue.
- L'archive changée sur le disque se relit ; disparue, l'onglet remonte comme pour un dossier disparu. Devenue illisible, elle ne retient pas l'onglet : remonter mène au dossier de l'archive, le curseur sur elle, avec l'alerte.
- La table des 4 dernières archives lues reste en mémoire : passer d'un dossier à l'autre ne relit rien.

### Voir et ouvrir un fichier de l'archive

- Ctrl Q et F3 marchent : le fichier est décompressé, dans la limite de 64 Mo pour Ctrl Q et 512 Mo pour F3 **(R)** ; au-delà, la fiche. INFORMATIONS ajoute « Archive : lue sans extraire ». Bouger le curseur arrête la décompression.
- Jusqu'à 64 Mo, le contenu reste en mémoire. Au-delà, ou quand Windows veut un fichier (HEIC, RAW, PSD), il passe par une copie temporaire, effacée dès que l'aperçu change.
- **Entrée** sur un fichier l'extrait et l'ouvre ; dans la visionneuse le bouton dit « Extraire et ouvrir ». C'est une opération de la file **(R)** : si elle dure plus de 600 ms, sa carte « Extraire film.mkv pour l'ouvrir » donne l'avancement, Pause et Annuler ; la place libre est vérifiée avant. Elle n'entre pas dans l'historique de Ctrl Z.
- **Un programme ou un script n'est jamais lancé depuis une archive** (décision du propriétaire, 2026-12-22) : Entrée, le double-clic, « Extraire et ouvrir » et « Ouvrir » du menu disent « Ce programme est dans une archive : extrayez-le d'abord pour le lancer. » dans la ligne d'alerte, et rien n'est extrait. La règle regarde l'extension telle que Windows la lira : programmes, scripts, installateurs, raccourcis, fichiers qui changent un réglage de Windows, images de disque (iso, img, vhd, vhdx…), que Windows monterait hors de Hold, compléments et applications compilées d'Office (xlam, ppam, accde…), la liste `PATHEXT` de Windows et les types qu'il tient lui-même pour dangereux. Un document Office qui peut porter des macros (docm, xlsm…) s'ouvre, avec la marque d'Internet de l'archive. F5 les copie comme les autres fichiers.
- La copie temporaire est en lecture seule, pour que le programme ne laisse pas croire qu'il a enregistré dans l'archive. Elle vit sous `%TEMP%\Hold`, dans un dossier propre à chaque Hold lancé, vidé à la fermeture. Au lancement, Hold efface les dossiers dont le Hold n'existe plus, jamais ceux d'un autre encore ouvert ; une copie qu'un programme tient ouverte n'en retient aucune autre. Un nom trop long pour Windows (chemin de plus de 259 caractères) est raccourci, son extension entière ; si elle est trop longue à elle seule, le fichier ne s'ouvre pas et la carte dit de l'extraire.

### F5, extraire la sélection

- F5 ouvre la fenêtre « Copier » du lot 3 et passe par la file. Les chemins partent du dossier montré : `photos\a.jpg`, copié depuis `photos`, donne `a.jpg`.
- Mêmes règles que le lot 3 : dossiers fusionnés, conflits, place, remplacé mis à la corbeille, Pause, Annuler, Ctrl Z qui envoie les fichiers extraits à la corbeille.
- Ctrl Z ne prend que ce que l'extraction a écrit et que personne n'a touché : un fichier modifié, même pendant l'extraction, ou ajouté dans un dossier extrait reste, avec son dossier, et l'alerte le compte.
- « Copier quand même » commence et laisse un peu de place (1 Go, ou un dixième de ce qui est libre sur un petit disque). Un fichier utilisé par un autre programme n'ouvre aucune fenêtre de Windows : il est nommé sur la carte, les autres continuent.
- Une extraction annulée ne laisse aucun fichier à moitié écrit ; les fichiers finis restent.

### Ce qui est refusé

- Le texte « Cette archive est en lecture seule. » vient dans la ligne d'alerte pour F4, Maj F4, Maj F5, F6, Maj F6, F7, `md`, F8, Suppr, Maj Suppr, Ctrl X, Ctrl V et Alt F5 dans une archive.
- Vers une archive, F5 et F6 proposent le dossier qui la contient **(R)** ; un chemin d'archive tapé est refusé sous le champ par le même texte.
- Ctrl C dans une archive : « Pour sortir ces fichiers de l'archive, copiez-les vers l'autre volet. » **(R)**. Copier le chemin et les noms marche.
- Le clic droit montre les articles de Hold qui ont un sens : Ouvrir, Voir, Copier vers l'autre volet, Copier le chemin **(R)**. Alt Entrée ne fait rien.
- La ligne de commande lance ses programmes dans le dossier de l'archive **(R)**.

### Alt F5, Alt F9, Alt Maj F9

- **Alt F5** ouvre « Compresser » : le chemin de l'archive, rempli avec l'autre volet (comme Total Commander) et le nom de l'entrée seule ou du dossier ouvert ; le format zip (par défaut), 7z, tar.gz ou tar.zst, qui change l'extension. Un nom déjà pris donne `nom (2).zip` : rien n'est remplacé. L'archive s'écrit sous un nom temporaire et prend le sien à la fin. Ctrl Z l'envoie à la corbeille.
- **Alt F9** ouvre « Extraire » pour les archives marquées, sinon celle du curseur, sinon celle où l'on est : la destination et « Si un fichier existe ». Une archive qui a plusieurs éléments à sa racine reçoit un dossier à son nom ; une archive qui n'en a qu'un s'extrait directement **(R)**. Une ligne le dit sous le champ.
- **Alt Maj F9** teste les mêmes archives : tout est décompressé et vérifié, rien n'est écrit. La carte reste jusqu'à « Fermer » : « Archive en bon état : 1 204 fichiers », ou les fichiers abîmés sous « Détails ».
- Sans archive : « Placez le curseur sur une archive. » dans la ligne d'alerte.
- Titres des cartes : « Compresser → photos.zip », « Extraire photos.zip → D:\Images », « Tester photos.zip ».

### Mots de passe

- La fenêtre « Mot de passe » s'ouvre quand la liste, F3, Entrée, F5, Alt F9 ou le test en a besoin. Un mauvais mot de passe : « Mot de passe incorrect. », la fenêtre reste ouverte. Annuler laisse où l'on était.
- Ctrl Q ne la fait pas surgir : la fiche dit « Protégé par un mot de passe. »
- Le mot de passe est gardé en mémoire pour cette archive jusqu'à la fermeture de Hold **(R)**, nulle part ailleurs.

## Sécurité

1. La vue ne demande jamais un chemin : Rust lui donne un jeton pour le contenu en cours, et refuse tout autre jeton. La CSP ne s'ouvre qu'aux images de ce protocole.
2. Un nom absolu ou avec `..` ne se montre pas dans la liste. S'il fait partie de ce qu'on extrait, rien n'est écrit : « Cette archive contient un nom dangereux : rien n'a été extrait. » **(R : comme rustyfiles)**. Hold le vérifie sur la table, avant d'écrire. Un lien déjà présent dans la destination n'est jamais suivi. Les liens d'une archive sont sautés et comptés sur la carte.
3. Une archive venue d'Internet donne sa marque (`Zone.Identifier`) à tout ce qui en sort, copies temporaires comprises, avant que le fichier ait son nom, pour que Windows prévienne avant de lancer un programme une fois extrait, et que les programmes ouvrent les documents avec prudence. Hold, lui, ne lance aucun programme depuis une archive (décision du propriétaire, 2026-12-22 : une archive sans marque, venue d'une clé USB ou d'un partage, le lancerait sans avertissement).
4. Pour zip, 7z, rar, tar et iso, un fichier plus gros que ce que l'archive annonce arrête la décompression. gz, xz, zst et bz2 n'annoncent pas de taille sûre : l'aperçu s'arrête à sa limite, et une extraction demandée s'arrête avant de remplir le disque (1 Go gardé libre).
5. Une archive abîmée donne un message, jamais un plantage.

## Architecture

- **hold-core** : l'état de l'aperçu et de la visionneuse, le genre d'un contenu, le décodage du texte, les voisins ; le lieu d'un onglet (disque ou archive), rendu par le listage ; les refus ; les nouvelles opérations (extraire, compresser, tester) et leurs textes.
- **hold-archive** (nouvelle crate, testée sous Linux) : la copie adaptée de `rf-archive`, sans l'édition, la conversion ni la création de RAR.
- **hold-engine** : le service d'aperçu (la dernière demande gagne), la table des archives, le listage d'une archive par le même `DirSource` que les dossiers, les copies temporaires.
- **hold-win** : le PDF, la marque d'Internet, et tout l'`unsafe` de `rf-archive` (dates, pages de codes, place libre, renommage sans remplacement), selon la règle d'`AGENTS.md`.
- **L'application** : le protocole `hold-view` à côté de `hold-icon`, les vues de l'aperçu, de la visionneuse et des trois fenêtres.
- Les octets passent par le protocole, le texte par une commande, jamais par l'instantané (ADR 0005).
- Un **ADR 0007** note la crate d'archives, ses dépendances et le choix du PDF.

### Ce que `rf-archive` ne donne pas

Lu au commit `00303a5` : à écrire ou à changer dans la copie.

- Extraire en partant d'un sous-dossier, et rendre la liste des fichiers écrits (pour Ctrl Z).
- Mettre le fichier remplacé à la corbeille au lieu de l'effacer.
- Tester sans écrire ; lire un seul fichier en mémoire.
- Comparer la taille de chaque fichier à celle annoncée (seul un total facultatif existe).
- Reconnaître à leur contenu les archives au nom inconnu (docx, epub…).
- La pause (seule l'annulation existe) et la marque d'Internet.
- Des messages en français : ceux d'origine sont en turc.

### À vérifier en premier

- `zstd` compile du C : la vérification croisée depuis WSL (`cargo check --target x86_64-pc-windows-msvc`) peut ne plus passer. Si c'est le cas, elle se fait par `tools/win/hold-build` et `AGENTS.md` le dit.
- L'ISO repose sur les crates `hadris`, en version candidate (3.0.0-rc). Si elles ne tiennent pas, l'ISO sort du lot sans bloquer le reste.

## Les PR empilées

| PR | Branche | Base | Contenu |
|---|---|---|---|
| 1 | `docs/lot-4-spec` | `main` | Cette spec, le plan, l'état des lots mis à jour |
| 2 | `feat/lot-4-preview` | PR 1 | Partie 1 |
| 3 | `feat/lot-4-archives` | PR 2 | Entrer, parcourir, voir, ouvrir, F5, refus, mots de passe |
| 4 | `feat/lot-4-pack` | PR 3 | Alt F5, Alt F9, Alt Maj F9 |

La partie 2 fait deux PR pour rester lisible en revue **(R)**. Chaque PR passe la CI et laisse Hold utilisable. Elles se fusionnent dans l'ordre, sur le go du propriétaire.

Les touches du lot sont déjà dans `docs/shortcuts.md`. Y changent, avec leur code : ↑ ↓ comme autre combinaison des voisins ; F3 et Échap pour fermer la visionneuse ; F4 dans la visionneuse ; Tab vers l'aperçu ; le défilement (PgPréc, PgSuiv, Espace, Début, Fin) ; Ctrl PgSuiv sur un dossier. F3 et F4 ne sont plus grisés dans la barre des touches.

## Mesures

| Mesure | Cible |
|---|---|
| Une touche jusqu'au curseur dessiné, aperçu ouvert | < 16 ms au 95e centile |
| Curseur arrêté jusqu'à l'aperçu d'un texte ou d'une image de 5 Mo | < 200 ms |
| F3 jusqu'à la première page d'un PDF de 100 pages | < 500 ms |
| Entrer dans un zip de 10 000 fichiers | < 500 ms |
| Extraire un zip de 1 Go | au plus le temps de l'Explorateur |
| Mémoire, aperçu refermé depuis 10 s | au plus 20 Mo de plus qu'avant de l'ouvrir |

Les deux mesures du lot 2 au-dessus de leur cible ne sont pas traitées ici.

## Tests

- La CI et le tableau d'`AGENTS.md` nomment les crates testées sous Linux : `hold-archive` s'y ajoute.
- Sous Linux : genres et encodages, dernière demande gagnante, voisins, lieu d'un onglet, chaque refus ; pour chaque format, lister, extraire, mot de passe bon et mauvais ; archives piégées (`..`, lien, taille mensongère) et tronquées.
- Sous Windows : PDF, marque d'Internet, corbeille au remplacement, noms longs.
- À la main : une fiche de recette `docs/recette/`, comme aux lots précédents, et les captures contre la maquette.
