# Quoi de neuf : présenter les nouveautés après une mise à jour

Date : 2026-12-29 · État : **validée par le propriétaire le 2026-12-29.** Codée, sort avec la 0.14.0. Rien n'a été essayé à la main sous Windows : l'essai automatique de l'application installée ouvre la page, lit un clip, clique sur sa barre et la ferme. Plan : [`docs/plans/2026-12-29-hold-quoi-de-neuf.md`](../plans/2026-12-29-hold-quoi-de-neuf.md).

Maquette : [`docs/mockups/quoi-de-neuf/index.html`](../mockups/quoi-de-neuf/index.html), cliquable, à ouvrir dans un navigateur. Modèles, livrés : la page « What's up ? » de Ledge pour la forme et les clips **(P)** (`docs/whats-up/README.md` et `apps/desktop/src/whats-up/` de `kl-ledge/ledge`), la fenêtre « Quoi de neuf » de Berth pour la dernière version vue.

**(P)** marque ce que le propriétaire a demandé, **(E)** un choix proposé, à corriger s'il ne convient pas.

## Intention

Hold se met à jour et rien ne dit ce qui a changé : une nouveauté passe inaperçue. Au premier démarrage d'une version qui en apporte, Hold la montre une fois, en courte vidéo, avec un titre et une ou deux phrases en français. **(P)**

- On peut la revoir depuis Paramètres › À propos. **(P)**
- Une release porte ses notes, et ne peut pas les oublier. **(P)**
- Hors du lot : les corrections (elles restent dans `CHANGELOG.md`), l'historique complet des versions, tout accès au réseau.

Ce serait un échec si la page s'ouvrait dans un Hold lancé par un agent, si elle revenait après avoir été fermée, ou si ses vidéos ne se lisaient pas sur la version installée.

## Approches

| Approche | Pour | Contre |
|---|---|---|
| **A. Une page posée dans la fenêtre de Hold, comme Ledge (retenue)** | Même forme que les autres dialogues ; rien à créer du côté de Windows ; un Hold caché ne peut pas la montrer | Couvre les volets jusqu'à ce qu'on la ferme |
| B. Une fenêtre à part, comme Berth | Les volets restent libres | Une fenêtre qui peut se perdre derrière, une capability, un suivi de thème et de taille. Berth n'a pas de fenêtre principale, Hold si |

**Un clip par nouveauté, comme Ledge (P)**, et non une vidéo par version comme Berth : chaque clip se tourne avec sa fonctionnalité, aucun montage ne retarde la release.

## La page

- En-tête : « Quoi de neuf dans Hold 0.12.0 » (la version **des notes**, parfois plus ancienne que la version installée), le nombre de nouveautés et la durée totale. À plusieurs versions, le titre est sans numéro et la ligne dit d'où vient la personne.
- Le clip en 16:10, sans son ; dessous, lecture ou pause, barre d'avancement cliquable, temps ; puis le titre et une ou deux phrases, au vouvoiement.
- À droite, la liste des nouveautés avec leur durée : celle en cours, celles vues (✓). Groupée par version, la plus récente d'abord. Pas de liste pour une seule nouveauté.
- Le premier clip part seul ; à la fin, le suivant enchaîne ; le dernier reste sur sa dernière image. Quand Windows coupe les animations, rien ne part seul : une image et « Lire ». **(E)**
- Boutons : « Précédente », « Passer », « Suivante », « Terminer » sur la dernière, « Fermer » s'il n'y en a qu'une. ← → changent de clip, Espace lit ou met en pause, Échap ferme.
- Case « Ne plus afficher pour cette version », cochée d'avance : décochée, la page revient au démarrage suivant.
- Vidéo illisible : un message à sa place ; le texte et la navigation restent.
- Le focus arrive dans la page et y reste, puis revient au volet. Les touches de Hold n'agissent pas sur les volets pendant ce temps.
- Elle tient dans la plus petite fenêtre (720 × 420) : le clip se réduit, le reste défile, les boutons restent.
- Si un autre dialogue est ouvert au démarrage, elle attend qu'il se ferme. Une question qui arrive ensuite passe devant elle et met le clip en pause.

## Quand elle s'ouvre

Hold garde `lastSeenVersion` dans `settings.json`. La décision est une fonction pure de `hold-core`, testée sous Linux.

| Situation | Ce que voit la personne | `lastSeenVersion` |
|---|---|---|
| Mise à jour | Les nouveautés des versions après la dernière vue, jusqu'à la version installée (les trois dernières versions à nouveautés au plus, celles que le programme embarque) | La version installée, à la fermeture, case cochée |
| Mise à jour sans notes dans l'intervalle | Rien | La version installée, au démarrage |
| Réglages d'avant ce champ, ou valeur illisible | Les notes les plus récentes, jusqu'à la version installée : une seule version | La version installée, à la fermeture, case cochée |
| **Première installation** (pas de `settings.json`) | Rien : tout est nouveau pour elle | La version installée, dès la première écriture des réglages |
| Réglages illisibles, mis de côté | Rien | La version installée |
| Réglages d'un Hold plus récent, ou fichier qu'on ne peut pas lire | Rien : Hold n'y écrit pas, la page reviendrait à chaque démarrage | Inchangé |
| Même version, ou retour à une version plus ancienne | Rien | Ne descend jamais |
| **Hold lancé par un agent** (`--background`) | Rien, et rien n'est marqué vu | Inchangé (sauf première installation) |
| Ce Hold caché, quand un agent lui demande de montrer un dossier ou un fichier | Ce que l'agent montre, sans la page par-dessus. Elle vient au prochain démarrage | Inchangé |
| Ce Hold caché, quand la personne ouvre sa fenêtre | La page, comme à un démarrage ordinaire | Comme ci-dessus |
| Hold quitté sans fermer la page, ou case décochée | Elle revient au démarrage suivant | Inchangé |

La fenêtre qu'une question d'agent met dans la barre des tâches compte comme cachée tant que la personne ne l'a pas ouverte. La décision se prend donc là où commence un Hold ordinaire : `Core::start`, que `window::begin` appelle aussi quand un Hold caché est ouvert.

**Pas de nouvelle version des réglages (E), à la différence de Berth.** Dans Hold, un champ ajouté avec une valeur par défaut n'en demande pas (`schema.rs`), et un ancien Hold refuse d'écrire un fichier de version supérieure : revenir en arrière ferait perdre l'enregistrement des réglages.

## Rouvrir depuis À propos

Une ligne « Quoi de neuf » sous « Mises à jour » : un bouton « Revoir », la version des notes, et les titres des nouveautés en dessous. « Revoir » ouvre la même page dans Paramètres, sur les notes les plus récentes jusqu'à la version installée, sans la case. Cela ne change pas `lastSeenVersion`. Sans notes, pas de ligne. Rien d'autre ne change dans À propos.

## Les notes et les clips

Un dossier par version, `apps/hold/whats-new/<x.y.z>/` : `notes.json`, et pour chaque nouveauté `<id>.webm`, `<id>.webp` (l'image fixe) et `<id>.story.mjs` (le scénario qui la filme, non embarqué).

```json
{ "version": "0.12.0", "features": [{ "id": "bastion", "seconds": 20, "title": "Un serveur derrière un bastion SSH", "text": "Dans une connexion SFTP…" }] }
```

- **Textes** : le `build.rs` de `hold-core` embarque les `notes.json`, et la vue les reçoit de Rust avec l'état. Aucun `fetch()`, que la CSP de production refuse (piège de Berth).
- **Clips** : Vite les embarque par `import.meta.glob` (adresses seulement), servis par l'application, sans réseau. **La CSP change** : `media-src` ne permet aujourd'hui que `hold-view`, il lui faut `'self'`. Sans cela, les clips marcheraient en développement et seraient refusés sur la version installée. Un test lit `tauri.conf.json` et le vérifie.
- **Avancer dans un clip** : Tauri sert ses fichiers entiers, sans tenir compte de `Range`, et un clic sur la barre ferait repartir la vidéo du début. Les deux fenêtres complètent donc sa réponse pour les `.webm` (`apps/hold/src-tauri/src/clips.rs`) : 206 pour une plage, 416 hors du fichier, le fichier entier sinon.
- **Format (E)** : WebM VP8, 864 × 540, 30 images par seconde, sans son, 45 s et 3 Mo au plus, aussi court que possible. Ledge fait du MP4 H.264, que le Chromium des tests ne lit pas ; WebView2 lit les deux. Le VP9 des premiers clips (0.14.0) était décodé par la carte graphique, et l'une d'elles échouait : « La vidéo ne se lit pas ». Le VP8 est décodé par WebView2 lui-même. Les clips d'exemple font moins de 300 Ko.
- **Trois versions au plus** dans le dossier, pour la taille de l'installeur : la plus ancienne sort quand une nouvelle entre, l'historique git la garde.
- **Contenu** : la vraie interface, en français, avec des données inventées (« Anonymize everything » vaut pour chaque image), un pointeur et une légende courte par étape.
- **Tournage** : `pnpm whats-new:record <x.y.z> <id>`, tiré des outils de Ledge, filme les vues construites avec le faux pont de `tools/render`. `ffmpeg` est nécessaire sur la machine qui filme, pas dans la CI.
- Un test vérifie chaque dossier : nom égal à `version`, au moins une nouveauté, `id` uniques, textes non vides, fichiers présents et sous 3 Mo.

`seconds` est la durée du clip, écrite par l'outil de tournage : la liste et l'en-tête la montrent avant que la vidéo soit chargée.

**Les premiers clips sont ceux de la 0.14.0**, la version qui sort avec ce lot : la vue à plat, les connexions en dossiers, le bastion en un champ, les Paramètres. Une personne déjà installée n'a pas de `lastSeenVersion` et ne voit que les notes les plus récentes : ce qui est sorti avant (le bastion et la comparaison avec un serveur, 0.12.0) n'a donc pas de notes, elles ne s'ouvriraient jamais seules. Les clips sont filmés dans les vraies vues ; ceux de la maquette viennent des maquettes, pour l'exemple.

## La release

- Une fonctionnalité visible apporte son clip dans la même pull request, dans le dossier de la prochaine version. Le propriétaire valide le clip avec elle. Une correction n'en a pas. `AGENTS.md` et `CONTRIBUTING.md` le disent.
- `pnpm release-version X.Y.Z` s'arrête avant d'écrire si une version finale a un `feat:` depuis la précédente et pas de dossier. `--no-notes` passe outre, pour un `feat:` que personne ne verra. Rien n'est demandé aux corrections seules ni aux préversions. **(E)** `release.yml` ne change pas.
- Le test de l'application installée (`tools/smoke/smoke.ps1`) écrit des réglages sans `lastSeenVersion` : la page s'y ouvrirait et prendrait le clavier. Il reçoit ce champ, et une étape vérifie la page : ouverte avec d'anciens réglages, **clip en lecture**, fermée par Échap, absente au démarrage suivant.

## Vérification

- Sous Linux : la décision et chaque ligne du tableau, les dossiers, la CSP, l'outil de release, la page et la ligne d'À propos (Vitest), le rendu comparé à la maquette, un clip lu dans Chromium.
- Sous Windows seulement : la lecture et l'avance dans un clip sous WebView2 avec la CSP de production, le démarrage caché puis ouvert, le focus réel, la version installée. Ce qui n'aura pas été essayé sera dit à la livraison.
