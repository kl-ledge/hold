# Quoi de neuf : présenter les nouveautés après une mise à jour

Date : 2026-12-29 · État : **à valider par le propriétaire.** Rien n'est codé.

Maquette : [`docs/mockups/quoi-de-neuf/index.html`](../mockups/quoi-de-neuf/index.html), cliquable, à ouvrir dans un navigateur. Modèle : la fenêtre « Quoi de neuf » de Berth (`docs/superpowers/specs/2026-12-18-whats-new-design.md` de `kl-ledge/berth`), livrée.

**(P)** marque ce que le propriétaire a demandé, **(E)** un choix proposé, à corriger s'il ne convient pas.

## Intention

Hold se met à jour et rien ne dit ce qui a changé : une nouveauté passe inaperçue. Au premier démarrage d'une version qui en apporte, Hold la présente une fois, en français. **(P)**

- On peut la revoir depuis Paramètres › À propos. **(P)**
- Une release porte ses notes, et ne peut pas les oublier. **(P)**
- Hors du lot : les corrections (elles restent dans `CHANGELOG.md`), l'historique complet des versions, tout accès au réseau.

Ce serait un échec si la carte s'ouvrait dans un Hold lancé par un agent, si elle revenait après avoir été fermée, ou si elle restait vide sur la version installée.

## Approches

| Approche | Pour | Contre |
|---|---|---|
| **A. Une carte dans la fenêtre de Hold (recommandée)** | Même forme que les autres dialogues ; rien à créer du côté de Windows ; un Hold caché ne peut pas la montrer | Couvre les volets jusqu'à ce qu'on la ferme |
| B. Une fenêtre à part, comme Berth | Les volets restent libres | Une entrée de plus dans la barre des tâches, une fenêtre qui peut se perdre derrière, une capability et un suivi de thème et de taille à tenir. Berth n'avait pas le choix : il n'a pas de fenêtre principale |

**Sans vidéo (E).** Berth joue une vidéo de 15 à 45 s par version à nouveautés. Hold publie bien plus souvent : du texte ne retarde pas une version. Une vidéo pourra s'ajouter plus tard.

## La carte

- Titre « Quoi de neuf dans Hold 0.12.0 » : la version **des notes**, qui peut être plus ancienne que la version installée. À plusieurs versions, le titre est « Quoi de neuf dans Hold », avec un intertitre par version, la plus récente en haut.
- Une nouveauté : un titre court, puis une à trois phrases, au vouvoiement comme le reste de Hold.
- Elle se ferme par ×, « Continuer » ou Échap ; un clic à côté ne la ferme pas. Le clavier revient au volet.
- 560 px de large, 640 de haut au plus ; la liste défile, le titre et le bouton restent. Elle tient dans la plus petite fenêtre (720 × 420).
- Au clavier : le focus arrive sur « Continuer », Tab reste dans la carte, la liste défile aux flèches.
- Tant qu'elle est ouverte, les touches de Hold n'agissent pas sur les volets.
- Si un autre dialogue est ouvert ou une question posée au démarrage, elle attend qu'il se ferme. Une question qui arrive ensuite passe devant elle.

## Quand elle s'ouvre

Hold garde `lastSeenVersion` dans `settings.json`. La décision est une fonction pure de `hold-core`, testée sous Linux.

| Situation | Ce que voit la personne | `lastSeenVersion` |
|---|---|---|
| Mise à jour | Les notes de toutes les versions après la dernière vue, jusqu'à la version installée | La version installée, à la fermeture |
| Mise à jour sans notes dans l'intervalle | Rien | La version installée, au démarrage |
| Réglages d'avant ce champ, ou valeur illisible | Les notes les plus récentes, jusqu'à la version installée : une seule version | La version installée, à la fermeture |
| **Première installation** (pas de `settings.json`) | Rien : tout est nouveau pour elle | La version installée, dès la première écriture des réglages |
| Réglages illisibles, mis de côté | Rien | La version installée |
| Réglages d'un Hold plus récent, ou fichier qu'on ne peut pas lire | Rien : Hold n'y écrit pas, la carte reviendrait à chaque démarrage | Inchangé |
| Même version, ou retour à une version plus ancienne | Rien | Ne descend jamais |
| **Hold lancé par un agent** (`--background`) | Rien, et rien n'est marqué vu | Inchangé (sauf première installation) |
| Ce Hold caché, quand la personne ouvre sa fenêtre | La carte, comme à un démarrage ordinaire | Comme ci-dessus |
| Hold quitté sans fermer la carte | Elle revient au démarrage suivant | Inchangé |

La fenêtre qu'une question d'agent met dans la barre des tâches compte comme cachée tant que la personne ne l'a pas ouverte. La décision se prend donc là où commence un Hold ordinaire : `Core::start`, que `window::begin` appelle aussi quand un Hold caché est ouvert.

**Pas de nouvelle version des réglages (E), à la différence de Berth.** Dans Hold, un champ ajouté avec une valeur par défaut n'en demande pas (`schema.rs`), et un ancien Hold refuse d'écrire un fichier de version supérieure : revenir en arrière ferait perdre l'enregistrement des réglages.

## Rouvrir depuis À propos

Une ligne « Quoi de neuf » sous « Mises à jour » : un bouton « Voir », la version des notes, et les titres des nouveautés en dessous. « Voir » ouvre la même carte dans Paramètres, sur les notes les plus récentes jusqu'à la version installée, avec « Fermer » au lieu de « Continuer ». Cela ne change pas `lastSeenVersion`. Sans notes, pas de ligne. Rien d'autre ne change dans À propos.

## Les notes

Un fichier par version, `crates/hold-core/whats-new/<x.y.z>.json` :

```json
{
  "version": "0.12.0",
  "features": [{ "title": "Comparer avec un serveur", "text": "« Comparer les dossiers » lit aussi…" }]
}
```

Le `build.rs` de `hold-core` les embarque dans le programme, et la vue les reçoit de Rust avec le reste de l'état. Elle ne lit donc aucun fichier : le `fetch()` que la CSP de production refusait dans Berth n'a pas d'équivalent ici, et la CSP ne change pas.

Un test lit tous les fichiers livrés : nom égal à `version`, version `x.y.z`, au moins une nouveauté, titres et textes non vides. La 0.12.0 reçoit ses notes avec ce lot, pour qu'il y en ait dès le départ.

## La release

- Une version finale qui a au moins un commit `feat:` depuis la précédente doit avoir son fichier. `pnpm release-version X.Y.Z` s'arrête sinon, avant d'écrire quoi que ce soit, et dit quel fichier créer. **(E)**
- `pnpm release-version X.Y.Z --no-notes` passe outre, pour un `feat:` que personne ne verra. Les corrections seules et les préversions n'ont rien à fournir.
- Le fichier entre dans la pull request de la release, relu avec `CHANGELOG.md`. `CONTRIBUTING.md` et `AGENTS.md` le disent. `release.yml` ne change pas.
- Le test de l'application installée (`tools/smoke/smoke.ps1`) écrit des réglages sans `lastSeenVersion` : la carte s'y ouvrirait et prendrait le clavier. Il reçoit ce champ, et une étape vérifie la carte : ouverte avec d'anciens réglages, fermée par Échap, absente au démarrage suivant.

## Vérification

- Sous Linux : la décision et chaque ligne du tableau, les fichiers de notes, l'outil de release, la carte et la ligne d'À propos (Vitest), le rendu comparé à la maquette.
- Sous Windows seulement : le démarrage caché puis ouvert, le focus réel, la version installée. Ce qui n'aura pas été essayé sera dit à la livraison.
