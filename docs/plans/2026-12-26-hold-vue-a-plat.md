# Hold, vue à plat (Ctrl B) : plan de développement

> **Pour un agent :** ce plan se lit avec la spec et la maquette. La maquette fait foi pour les textes, les mesures et les comportements. Ce plan dit comment la réaliser et dans quel ordre, et il tranche ce que la spec laisse à l'équipe. Les règles d'`AGENTS.md` valent partout.

**But :** `Ctrl B` met le volet actif à plat. On y voit tous les fichiers du dossier et de ses sous-dossiers en une liste, avec une colonne Chemin, et on y travaille comme dans un dossier. F5 et F6 peuvent garder les sous-dossiers.

**Spec :** [`2026-12-26-hold-vue-a-plat-design.md`](../specs/2026-12-26-hold-vue-a-plat-design.md) · **Maquette :** [`docs/mockups/vue-a-plat/index.html`](../mockups/vue-a-plat/index.html).

**Hors du lot 8.** Ce travail a ses propres décisions, numérotées depuis 1 dans la spec. Une décision prise en codant s'ajoute à sa suite (8, 9…), jamais au bloc du lot 8. Les développeurs commencent après la v0.9.7 (pilot-lead).

## Contraintes du travail

- **Pas de nouvelle validation de l'écran.** Tout écart visible avec la maquette remonte à pilot-lead.
- **Une seule source de vérité.** La vue à plat réutilise ce qui existe déjà :
  - l'état d'un onglet de résultats (`state/results.rs`, `Tab::results`) pour la liste, la colonne Dossier, la ligne d'état et le report des changements faits par Hold ;
  - le parcours de la recherche avancée (Alt F7, `hold-engine/src/finder`) pour la lecture, avec ses garde-fous : jonctions et liens non suivis, fichiers OneDrive en ligne seulement non lus, dossiers illisibles comptés, basse priorité, arrêt (décision 10 de la spec, qui remplace la mesure du disque prévue ici).

  Écarté : un troisième parcours ou une troisième liste.
- **Rien sur le fil de la fenêtre.** La lecture se fait dans le moteur ; l'instantané ne porte que les lignes et les compteurs.

## Les portes

Les mêmes qu'au lot 8 :
- `tools/check.sh` en entier avant chaque commit ;
- `cargo test -p hold-core` **et** `-p hold-engine` dès que `hold-core` change ;
- `pnpm --filter @hold/app test <fichier>`, puis `format:check` sur tout le dépôt ;
- le rendu des états (`tools/render`) pour la PR front.

## Les PR

| PR | Branche | Qui | Contenu | Dépend de |
|---|---|---|---|---|
| 1 | `docs/vue-a-plat` | design-ux | La maquette, la spec, ce plan, le README des maquettes | — |
| 2 | `feat/flat-view-core` | back | L'état « à plat » d'un onglet ; `Action::FlatView` faite par `Core::act`, sa touche `Ctrl B` encore réservée (`is_coded`, `NOT_YET`, décision 9 de la spec) ; entrer, sortir, le curseur au retour ; les refus (archive, source distante, résultats, F7, Maj F4) ; « Aller au dossier du fichier » ; `Ctrl ←` `Ctrl →` ; l'invite de la ligne de commande | 1 |
| 3 | `feat/flat-view-walk` | back | La lecture dans le moteur, sur le parcours de la recherche avancée (décision 10) : lignes au fil de l'eau, `Échap`, compteurs, dossiers illisibles et leur raison, `Ctrl H` ; le report des changements faits par Hold | 2 |
| 4 | `feat/flat-view-copy` | back | « Garder les sous-dossiers » pour F5 et F6 : destination relative par fichier, dossiers créés par la file, conflits habituels, `Ctrl Z` | 2 |
| 5 | `feat/flat-view-view` | front | La pastille « À plat », le masque, la ligne grise et sa barre, la colonne Chemin raccourcie par le milieu, le compte dépliable, l'état vide, la case de la fenêtre de copie, l'accès ; démasque `Ctrl B` (retire `FlatView` de `is_coded` et de `NOT_YET`), une fois la ligne de `Ctrl M` livrée (décision 9) | 2, 3 (4 pour la case) |

**En parallèle :** après la PR 2, les PR 3 et 4 avancent en même temps. La PR 5 peut commencer sur les lignes de l'instantané de la PR 2 avec de fausses données.

## Ce que je tranche pour l'équipe

Pilot-lead confirme chaque point ou le fait trancher.

1. **L'état.** Un `Tab::flat: Option<Box<Flat>>` à côté de `Tab::results`. Il partage la forme des lignes de résultats : nom, extension, taille, date et chemin relatif. Il garde le dossier de départ et l'élément à retrouver au retour. Un onglet à plat n'est jamais gardé dans la session.
2. **Le parcours.** C'est celui de la recherche avancée (Alt F7), dans un mode « vue à plat » sans plafond de lignes : ses lots (200 lignes ou 100 ms) arrivent par `on_found` comme ceux d'une recherche, et l'arrêt passe par son jeton. Les compteurs (fichiers, dossiers, illisibles avec leur raison) viennent avec sa progression et sa fin. Écarté : un mode « fichiers » de la mesure du disque, qui n'émet aucune ligne et n'admet qu'une mesure à la fois (décision 10 de la spec, pilot-lead 2026-12-26 13:17Z).
3. **Le tri.** Il se fait dans le cœur, sur toute la liste, avec la clé du volet ; à égalité, l'ordre suit le chemin. L'ajout d'un lot garde le curseur sur son fichier.
4. **La copie qui garde les sous-dossiers.** Elle se traduit par une destination par fichier dans `Work::Copy` / `Work::Move`, et non par plusieurs opérations. La file crée les dossiers manquants, et `Ctrl Z` défait une seule opération.
5. **Le report des changements.** F6, F8 et F2 faits dans la vue à plat la mettent à jour par le même chemin que les résultats de recherche (« un fichier supprimé ou déplacé sort de la liste ; renommé, il se met à jour »).
6. **`docs/shortcuts.md`.** La ligne « Vue à plat, sous-dossiers compris » existe déjà. La PR 2 la garde et code l'action, sa touche encore réservée ; la PR 5 la démasque (décision 9 de la spec). « Aller au dossier du fichier » est une action de menu sans touche : elle n'entre pas dans la table des raccourcis.

## Tests

- **Sous Linux (CI) :**
  - entrer, sortir et le curseur au retour ;
  - les refus ;
  - le tri sur chaque colonne ;
  - une jonction qui boucle, sur de faux arbres ;
  - un dossier illisible ;
  - `Ctrl H` ;
  - la destination de chaque fichier, case cochée et décochée, avec deux fichiers de même nom ;
  - les textes au singulier et au pluriel.
- **Front :** le rendu des états des 7 scènes de la maquette, en sombre et en clair, et la colonne Chemin raccourcie par le milieu dans un volet étroit.
- **Sous Windows :**
  - un vrai dossier de plus de 100 000 fichiers, avec `Échap` au milieu ;
  - un dossier OneDrive en ligne seulement, dont rien ne doit être téléchargé ;
  - un partage réseau lent ;
  - un dossier `accès refusé`.
