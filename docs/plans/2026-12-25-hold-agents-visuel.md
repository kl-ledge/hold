# Plan : panneau Agents plus visuel

> **Pour un agent :** ce plan découpe le travail en PR qui passent chacune la CI seules. Lis d'abord la spec, puis la maquette retenue, puis la section de ta PR.

**But :** voir d'un coup d'œil, dans Hold, quel agent fait quoi, où, et ce qui attend une réponse. Le logo du harnais remplace son nom, et le panneau se range par urgence.

**Architecture :**
- Le Rust publie des champs séparés au lieu d'une phrase déjà écrite :
  - pour chaque opération : l'action, le départ, l'arrivée, l'heure de fin ;
  - pour chaque agent : le harnais reconnu et le numéro de session.
- Le front dessine les logos, les pastilles d'état et les trois groupes.
- Les logos sont des tracés SVG embarqués dans Hold. Rien n'est lu ailleurs, et rien n'est écrit dans le registre.

**Spec :** [`docs/specs/2026-12-25-hold-agents-visuel-design.md`](../specs/2026-12-25-hold-agents-visuel-design.md). **Maquette, qui fait foi :** [`docs/mockups/agents-visuel/index.html`](../mockups/agents-visuel/index.html), version « Retenue : par urgence » (A). La version « Écartée : par agent » ne compte pas, et la version « Aujourd'hui » non plus (son gabarit dit encore « 1 question »).

**Ordre :** fin du lot 6, barre latérale, ce panneau, puis le code du lot 8. Voir « Parallèle possible » pour avancer en même temps que la barre latérale.

## Contraintes du travail

- Un worktree par PR, dans `~/Workspace/hold-worktrees/<siège>-<sujet>`, sur une branche partie de `main`. Jamais dans `~/Workspace/hold`.
- Ne jamais modifier `vendor/rustyfiles`. Ne jamais compiler dans `/tmp` : `CARGO_TARGET_DIR` va sous `~/.cache/hold-<siège>-<sujet>`.
- Aucune validation d'écran de plus : un écart visible avec la maquette remonte à pilot-lead, qui le fait trancher par coord.
- « demande » remplace « question » dans tout texte affiché ou lu à voix haute. Les identifiants du code (`QuestionView`, `questionsText`…) peuvent garder leur nom.
- Le panneau part avec la release qui suit sa fin, sans installation préalable chez le propriétaire.

## Les portes

Les mêmes que pour la barre latérale : `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `pnpm -r typecheck`, `pnpm -r test`, `pnpm lint`, `prettier --check .`. Une PR back qui touche les types TS passe `tsc` sur sa branche **et** sur sa fusion avec `main` et avec la PR front ouverte.

## Les PR

| PR | Branche | Qui | Contenu | Dépend de |
|---|---|---|---|---|
| 1 | `docs/agents-visuel` | design-ux | Spec, maquette, ce plan | — |
| 2 | `feat/agents-fields` | dev-rust | Champs séparés de l'opération et de l'agent ; mots d'état ; « demande » dans le libellé Rust ; types TS et gardes | 1 |
| 3 | `feat/agents-logos` | dev-front | Les logos et leur pastille ; l'indicateur de la barre de titre | 2 |
| 4 | `feat/agents-panel-visual` | dev-front | Le panneau par urgence ; la fenêtre de suppression avec le logo ; la fenêtre étroite ; les captures | 3 |
| 5 | — | review-qa | Build de validation + fiche de recette `docs/recette/agents-visuel.md` | 4 |

**Parallèle possible :**
- La PR 2 peut avancer chez dev-rust pendant que dev-front fait la PR 4 de la barre latérale (la vue).
- Les deux touchent `snapshot.rs`, `snapshot.ts` et `snapshotGuards.ts`, mais à des endroits différents. La seconde fusionnée fait un rebase simple.
- Les PR 3 et 4 partent après la PR 4 de la barre latérale. Elles touchent `TitleBar.tsx`, `App.tsx` et le bloc `@media (width < 800px)` de `hold.css`, qu'elle modifie aussi.

## Laissé à l'équipe : ce que je tranche

Chaque point a ma recommandation. Ceux marqués **écart** sont visibles et diffèrent de la maquette : pilot-lead les fait trancher par coord avant la PR 4.

1. **La fenêtre de suppression définitive (écart).** La maquette la résume : elle n'a ni « Plus tard », ni la phrase de `fate()`, ni « <agent> le demande », ni « Tout montrer ». La spec dit qu'on ne retire rien **(R)**. **Je recommande de tout garder** et d'ajouter le logo avec sa pastille « demande ». Ce sont des protections, et le propriétaire a validé un résumé, pas un retrait.
2. **« Détails » des erreurs (écart).** La maquette les dessine ouverts ; la spec les veut repliés par défaut **(R)**. **Je recommande repliés**, avec le bouton « Détails », comme aujourd'hui. Ouverts, plusieurs erreurs repoussent ce qui attend une réponse.
3. **La fenêtre étroite, sous 800 px (écart : la maquette ne la dessine pas).** **Je recommande :**
   - l'indicateur garde les logos et le nombre, sans les mots, comme `.hold-agents-brief` aujourd'hui ;
   - le panneau garde sa largeur de 440 px, dans la limite de `calc(100% - 32px)` ;
   - les lignes coupent les noms de dossier par « … », le chemin entier restant en infobulle.

   Capture à 720 px dans la PR 4, à relire par coord.
4. **L'indicateur.** La maquette montre quatre cas que la spec ne décrit pas : « 1 demande » en corail, « 62 % » avec une mini-barre de 40 × 4, « 2 en cours », les logos seuls au repos. **Je recommande de suivre la maquette**, qui est validée.
5. **Un agent déconnecté.** Son logo est grisé dans l'en-tête, comme dans la maquette, sans point vert. **Je recommande de suivre la maquette.**
6. **Reconnaître le harnais.** Le Rust garde le nom brut annoncé par le client MCP (`client_info().name`, `hold-mcp/src/tools.rs:691`). Il publie à côté :
   - `harness` : `claude`, `codex`, `cursor`, `omp` ou `null` ;
   - `nth` : le numéro de session, 2 et plus ;
   - `display` : « Claude Code », « Codex », « Cursor », « OMP », ou le nom brut si le harnais est inconnu.

   La reconnaissance se fait par des mots du nom, sans tenir compte de la casse : `claude`, `codex`, `cursor`, `omp`. **Je recommande cette règle simple.** Un nom inconnu donne des initiales, comme le veut la spec. Les noms réels de chaque client sont à relever sous Windows (PR 5) et à ajouter au test s'ils surprennent.
7. **Les mots d'état.** La maquette en change trois :
   - « des erreurs » au lieu de « erreurs » ;
   - « attend son tour » ;
   - pas de mot pour « fini », l'heure relative suffit.

   **Je recommande de suivre la maquette.** Ces mots sont écrits en Rust, dans `state/agent_panel.rs:270-274`.
8. **Le logo d'OMP.** Il n'est pas dans `providers.ts` de Ledge, qui n'a qu'anthropic, openai et cursor. **Je recommande le glyphe π de la maquette**, dessiné pour Hold, sans licence tierce. Les trois autres tracés viennent de `@lobehub/icons-static-svg` 1.102.0 (MIT), recopiés comme dans Ledge, avec leur mention dans `THIRD-PARTY-NOTICES.txt`. Pas de dépendance npm de plus.
9. **L'heure de fin.** Le Rust la publie en millisecondes depuis 1970 (`endedAt`). Le front écrit « il y a 2 min » et se redessine chaque minute tant que le panneau est ouvert. **Je recommande le calcul côté front**, sinon le Rust devrait republier l'état chaque minute pour rien.
10. **Les nombres dans l'action** (« Copier 12 fichiers, 2 non copiés »). Le Rust compose l'action avec ces nombres, comme il compose le titre aujourd'hui. **Je recommande de les laisser au Rust**, qui les connaît.
11. **L'en-tête sans nombre, et le texte du panneau vide.** L'en-tête suit la maquette : les nombres sont dans les titres de groupe. Le panneau vide dit « Ce que Claude Code fera dans vos fichiers s'affichera ici. » avec le nom de l'agent s'il n'y en a qu'un, sinon « Ce que vos agents feront… ». **Je recommande cette règle**, puisque la maquette ne montre que le cas d'un agent.
12. **« Répondre » en corail plein, « Montrer dans Hold » en infobulle.** Je suis la maquette. Sur une ligne en cours, « Montrer » et « Arrêter » restent des boutons texte ; seules les lignes terminées passent en icônes.

## La reconnaissance des agents (détail)

- Aujourd'hui, `agent_joined` (`state/agents.rs:244-256`) numérote les répétitions dans le nom lui-même (« claude-code 2 »).
- La PR 2 sépare le nom brut et le numéro (`Agent { client, nth }`), sans changer qui est le même agent.
- `AgentView` publie `name` (inchangé, pour la compatibilité pendant la PR 2), `client`, `harness`, `nth` et `display`.

# PR 2 : les champs séparés (`feat/agents-fields`), back

**Fichiers :**
- `crates/hold-core/src/state/agents.rs` (`Agent`, `Kept`, `End` : heure de fin) ;
- `crates/hold-core/src/state/agent_panel.rs` (`AgentOpView`, `AgentView`, mots d'état) ;
- `crates/hold-core/src/ops/agent_words.rs` (action, départ, arrivée ; `label()` : « demande ») ;
- `crates/hold-core/src/state/agent_panel_tests.rs` ;
- `crates/hold-core/tests/fixtures/agents.json` et `tests/snapshot_fixture.rs` ;
- `apps/hold/src/lib/snapshot.ts` et `snapshotGuards.ts` ;
- les tests front qui lisent le libellé : `AgentsIndicator.test.tsx`, `AgentsPanel.test.tsx`.

**Tâches :**
- [ ] `AgentOpView` gagne :
  - `action` : par exemple « Déplacer 12 fichiers » ou « Copier 12 fichiers, 2 non copiés » ;
  - `from` et `to` : des chemins, ou `null` ;
  - `endedAt` : en millisecondes, ou `null`.

  `title` reste, pour que le front actuel marche jusqu'à la PR 4 ; il sera retiré dans une PR suivante.
- [ ] `End` prend l'heure (`SystemTime`) au moment où l'opération se termine.
- [ ] `AgentView` gagne `client`, `harness`, `nth` et `display` (décision 6). Test : « claude-code », « Claude Code », « codex-mcp-client », « cursor-vscode », un nom inconnu, puis une deuxième session.
- [ ] Les mots d'état de la décision 7.
- [ ] `label()` dit « demande » : « Agents : 1 demande, 2 opérations en cours » **(R)**. Le fixture et les tests front qui le lisent sont mis à jour dans la même PR.
- [ ] Types TS et gardes : les nouveaux champs sont acceptés, sans casser l'ancien rendu.

**Tests (Linux) :** `cargo test -p hold-core`, `snapshot_fixture`, `pnpm -r test`, `tsc` sur la branche et sur sa fusion avec `main`.

**Windows :** rien de propre à Windows dans cette PR.

# PR 3 : les logos et l'indicateur (`feat/agents-logos`), front

**Fichiers :**
- `apps/hold/src/views/agentLogos.tsx` (nouveau : tracés, initiales, `AgentLogo` avec la pastille d'état et le numéro) ;
- `views/agentGlyphs.tsx` (les dessins des pastilles de la maquette) ;
- `views/AgentsIndicator.tsx` et son test ;
- `styles/hold.css` (section agents) ;
- `THIRD-PARTY-NOTICES.txt`.

**Maquette :** `chip` et `logo` de la version A.

**Tâches :**
- [ ] `AgentLogo` :
  - 36 px dans le panneau, 28 px dans l'en-tête, 20 px dans l'indicateur ;
  - une pastille de 17 px, avec un dessin par état, jamais la couleur seule ;
  - le numéro en haut à gauche, et les initiales pour un agent inconnu ;
  - le nom en infobulle et pour les lecteurs d'écran.
- [ ] L'indicateur : les logos empilés à la place du robot, et ses quatre cas (décision 4). Sous 800 px, sans les mots (décision 3).
- [ ] « demande » dans les mots de l'indicateur et dans sa zone lue à voix haute (`questionsText`, « attend votre réponse »).

**Tests (Linux) :**
- chaque cas de l'indicateur ;
- les initiales ;
- le numéro de session ;
- le nom accessible ;
- aucun « question » dans les textes : un test parcourt le rendu.

**Windows :** les logos nets à 100, 125 et 150 %.

# PR 4 : le panneau par urgence (`feat/agents-panel-visual`), front

**Fichiers :**
- `views/AgentsPanel.tsx` et son test ;
- `views/AgentApproval.tsx` et son test ;
- `styles/hold.css` ;
- `tools/render/states.cjs` (états du panneau) ;
- les captures dans `docs/recette/captures/agents-visuel/`.

**Maquette :** `head`, `byState`, `op` et `dlg` de la version A.

**Tâches :**
- [ ] Trois groupes, dans l'ordre « À vous de répondre », « En cours », « Terminé », avec leur nombre. Un groupe vide ne s'affiche pas. « En cours » comprend ce qui attend son tour.
- [ ] La ligne :
  - le logo et sa pastille ;
  - l'action en gras ;
  - le départ et l'arrivée, avec l'icône de dossier et la flèche, le nom seul et le chemin entier en infobulle ;
  - le chemin entier pour une suppression définitive ;
  - la barre neutre et le pied « encore 0:41 · 184 Mo/s » ;
  - l'heure relative pour ce qui est terminé ;
  - « Montrer dans Hold » et « Annuler » en icônes sur les lignes terminées.
- [ ] Le corail ne sert qu'à ce qui attend une réponse. « Répondre » est en corail plein.
- [ ] L'en-tête : les agents venus, le point vert pour ceux qui sont connectés, un logo grisé pour un agent déconnecté.
- [ ] La fenêtre de suppression porte le logo ; tout le reste demeure (décision 1).
- [ ] « Détails » est replié par défaut (décision 2).
- [ ] Le texte du panneau vide (décision 11).
- [ ] Ne change pas : les touches, le départ du curseur sur la première demande, `useSteady`, les 100 dernières opérations.
- [ ] Captures en sombre et en clair, à 1180 et 720 px, avec chacun des états. Le rendu habituel est `tools/render`.

**Tests (Linux) :**
- l'ordre des groupes, et un groupe vide absent ;
- les infobulles des chemins, et le chemin entier d'une suppression ;
- le clavier, comme aujourd'hui ;
- le lecteur d'écran : les noms accessibles des icônes ;
- la fenêtre de suppression : « Plus tard », « Refuser » qui a le focus, l'armement après 500 ms.

**Windows :** l'ensemble est essayé à la PR 5.

# PR 5 : build de validation + fiche de recette

- Fiche `docs/recette/agents-visuel.md`, selon « Fini quand » de la spec, sur le Hold installé avec un vrai Claude Code :
  - une copie ;
  - une suppression définitive refusée, puis autorisée ;
  - une annulation.
- Relever les noms que les clients annoncent vraiment (Claude Code, Codex, Cursor), pour confirmer la décision 6.
- Vérifier les captures en sombre et en clair, à 1180 et 720 px.

## Clore le travail

- Les PR 2 à 4 sont fusionnées, la fiche de recette est remplie, et les écarts tranchés par coord sont notés dans la spec.
- Une PR de suivi retire `AgentOpView.title` quand plus rien ne le lit.

## Risques

| Risque | Effet | Parade |
|---|---|---|
| Un client annonce un nom inattendu | Initiales au lieu du logo | Règle par mots-clés ; noms relevés à la PR 5 |
| Conflits avec la barre latérale dans `snapshot.*`, `TitleBar.tsx`, `App.tsx`, `hold.css` | Rebase pénible | Ordre de « Parallèle possible » ; PR 3 et 4 après la vue de la barre latérale |
| Un « question » oublié | Texte non conforme | Test qui parcourt le rendu |
| Une protection de la fenêtre de suppression perdue en suivant la maquette | Suppression trop facile | Décision 1 ; tests de « Plus tard », du focus et de l'armement |
