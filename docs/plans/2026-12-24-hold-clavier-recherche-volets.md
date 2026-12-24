# Lettres, Ctrl F dans le dossier, Ctrl W : plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**But :** les lettres filtrent le volet, `Ctrl /` va à la ligne de commande, `Ctrl W` ferme un volet, `Ctrl F` cherche d'abord dans le dossier.

**Architecture :** l'état reste dans `hold-core`, les vues envoient des intentions. La recherche dans un dossier passe par le `Finder` d'Alt F7 (index, sinon parcours), avec un `TabId` réservé et un `FindSink` à elle.

**Technique :** Rust, Tauri, React/TypeScript, vitest.

**Spec :** `docs/specs/2026-12-24-hold-clavier-recherche-volets-design.md`

## Contraintes

- Code et commentaires en anglais ; textes à l'écran et docs en français. Conventional Commits, sujet sous 72 caractères.
- Rien qui touche le disque sur le fil de la fenêtre ni sous le verrou de l'état.
- Une touche par défaut qui change : `docs/shortcuts.md` dans le même commit (le test `keymap_matches_shortcuts_md` compare ; le total « 128 actions » suit).
- PR A = tâches 1 et 2 (`feat/letters-filter-close-pane`) ; PR B = tâches 3 à 5 (`feat/search-in-folder`), sur A.
- Vérification de chaque tâche : `cargo test -p hold-core -p hold-engine -p hold-archive`, `cargo clippy` des mêmes, `pnpm -r exec tsc --noEmit`, `pnpm exec eslint .`, `pnpm format:check`, `pnpm -r test`. Pour l'application : `CARGO_TARGET_DIR=target/xwin cargo xwin clippy --target x86_64-pc-windows-msvc --workspace`.

## Points à surveiller

1. Lettres tapées vite sur un onglet filtré : aucune perdue ni doublée (tâche 1).
2. `/` d'AZERTY (`Maj :`) et du pavé numérique avec Ctrl (tâche 1).
3. Volet gauche fermé alors que le droit a plusieurs onglets, puis `Ctrl F11` (tâche 2).
4. Réponse tardive d'un parcours après une lettre, `Tab` ou `Échap` (tâches 3 et 4).
5. Partage lent ou coupé : la frappe reste fluide, « Aucun nom… » n'apparaît pas avant la fin (tâches 3 et 4).

---

# PR A

### Tâche 1 : les lettres filtrent, Ctrl / va à la ligne de commande

**Fichiers :** `crates/hold-core/src/settings/{schema,migrate,store}.rs`, `crates/hold-core/src/keymap.rs`, `crates/hold-core/src/state/intents.rs`, `crates/hold-core/tests/fixtures/snapshot.json`, `apps/hold/src/lib/{snapshot,snapshotGuards,keyboard}.ts`, `apps/hold/src/App.tsx`, leurs tests, `docs/shortcuts.md`, `docs/features.md`, `docs/adr/0004-keyboard-total-commander.md`

**Interfaces :**
- `Letters::QuickFilter` (`#[default]`), `SETTINGS_VERSION = 3`, `v2_to_v3(serde_json::Value) -> serde_json::Value`
- `Action::CommandLine` (`commandLine`), contexte `Both`, touche `Ctrl+/`, libellé « Aller à la ligne de commande » ; sans effet dans l'état, comme `QuickFilter`
- `CommandLineKeys.quickFilter: (letter: string) => void`

- [ ] Tests Rust : `letters_default_to_the_quick_filter` ; `v2_command_line_letters_become_the_quick_filter` ; `v2_quick_jump_letters_stay` ; `v3_command_line_letters_stay` ; `ctrl_slash_goes_to_the_command_line` (`/` avec Ctrl ; avec Ctrl et Maj ; code `NumpadDivide` avec Ctrl ; `NumpadDivide` seul reste `RestoreMarks`).
- [ ] Tests TypeScript, `keyboard.test.ts` : les mêmes frappes de `Ctrl /` ; avec `letters: "quickFilter"`, `a` appelle `quickFilter("a")` et ni `type` ni `quickJump` ; badge ouvert, `Ctrl /` appelle `jump("close")` puis l'action.
- [ ] Tests TypeScript, `App.test.tsx` : `r`, `a` envoient `quick_filter` `"r"` puis `"ra"` ; onglet filtré sur `ra`, badge fermé, `p` envoie `"rap"` ; deux lettres sans nouvel instantané entre elles donnent `"rapp"` ; `Ctrl /` met le focus dans `.hold-cmdline input` sans envoyer `quick_filter` `""` ; `ArrowRight` envoie toujours `right`. Les tests existants de la frappe dans la ligne prennent `letters: "commandLine"`.
- [ ] Les lancer : échec attendu.
- [ ] Coder. `typeJump` prend le mode d'ouverture ; en mode filtre, le texte part de `tab.filter ?? ""`. Mettre à jour les commentaires de tête de `keyboard.ts` et de `schema.rs`.
- [ ] Docs : ligne `Ctrl /` dans « Ligne de commande », règle des lettres, liste des actions, `letters`, `"version": 3` dans les exemples, note datée dans l'ADR 0004.
- [ ] Vérifier. Commit : `feat: letters filter the pane, Ctrl / goes to the command line`.

### Tâche 2 : Ctrl W ferme le volet

**Fichiers :** `crates/hold-core/src/state/intents.rs` (`close`), `state/{tab_tests,pane_tests}.rs`, `apps/hold/src/views/{TabBar,TabMenu}.tsx` et l'appelant de `TabBar`, leurs tests, `docs/shortcuts.md`, `docs/features.md`

**Interfaces :** `fn close_pane(&mut self, p: usize, fx: &mut Effects)` : pour `p == 0`, échange les volets, puis `hide_right`. `TabBar` reçoit `split: boolean` ; `TabMenu.only` vaut « seul onglet et un seul volet affiché ».

- [ ] Tests Rust : `ctrl_w_on_the_last_tab_closes_the_right_pane` ; `ctrl_w_on_the_last_tab_closes_the_left_pane` (il reste les onglets de droite, `active_pane` 0) ; `a_closed_pane_comes_back_with_its_tab_on_the_right` ; `closing_a_pane_gives_up_its_listing` ; `ctrl_w_spares_a_locked_last_tab_with_two_panes` ; `closing_the_other_pane_s_last_tab_by_mouse_keeps_the_keyboard` (`tab_close`) ; `ctrl_w_keeps_the_last_tab_under_the_quick_view`. `ctrl_w_spares_the_last_tab_and_locked_ones` passe sans changement.
- [ ] Tests TypeScript : seul onglet et `split`, la croix est là et « Fermer l'onglet » actif ; sans `split`, ni l'un ni l'autre.
- [ ] Échec attendu, coder, docs, vérifier. Commit : `feat: closing a pane's last tab closes the pane`.

# PR B

### Tâche 3 : la portée dans l'état

**Fichiers :** `crates/hold-core/src/state/{search,mod,results}.rs`, `state/search_tests.rs`, `src/search/messages.rs`, `src/keymap.rs`, `tests/fixtures/snapshot.json`, `docs/shortcuts.md`

**Interfaces produites :**

```rust
pub enum SearchScope { Folder(PathBuf), Everywhere }   // SearchJob.scope
pub struct ScopeView { pub everywhere: bool, pub label: String, pub path: Option<String> } // SearchView.scope
pub fn search_scope(&mut self) -> Effects;             // Action::SearchScope, Tab, context Search
pub fn on_search_done(&mut self, token: u64);          // the folder's search ended
// Effects.search_stop: bool ; search_close and search_leave return Effects
```

`SearchLeave` garde son action, sans touche par défaut. Pour `Folder`, `on_search` reçoit à chaque lot la liste cumulée ; « Aucun nom… » attend `on_search_done`.

- [ ] Tests : `ctrl_f_opens_on_the_active_folder` (même après « Partout ») ; `ctrl_f_while_open_keeps_the_scope` ; `tab_switches_the_scope_and_searches_again` (texte gardé, nouveau jeton) ; `an_answer_of_the_other_scope_is_dropped` ; `nothing_found_waits_for_the_end_in_a_folder` ; `the_folder_of_an_archive_and_of_results_is_alt_f7_s` ; `the_index_state_shows_everywhere_only` ; `escape_and_leaving_stop_the_search` ; `alt_f7_keeps_the_scope` ; `shift_enter_in_a_folder_starts_a_results_tab` ; textes exacts de la spec.
- [ ] Échec attendu, puis coder. Le dossier vient de `Tab::kept_path()`, comme `advanced_open` ; il est fixé à l'ouverture du champ. `Maj Entrée` dans un dossier passe par `advanced_start` avec `Places::Folders(vec![dir])` et `hidden = show_hidden`.
- [ ] Vérifier. Commit : `feat(core): Ctrl F has a scope, the folder first`.

### Tâche 4 : la recherche dans le dossier

**Fichiers :** `crates/hold-engine/src/hub.rs`, `crates/hold-engine/src/hub/tests/search.rs`, `apps/hold/src-tauri/src/commands/search.rs`

**Interfaces :** `const FIELD_TAB: TabId = TabId(u64::MAX)` ; `struct FieldFind` implémente `FindSink` : accumule les `Hit` (rang par `hold_core::search::rank`, `is_system`), appelle `on_search(token, all)` à chaque lot et `on_search_done(token)` à la fin.

`searching` : `Folder(dir)` lance `finder.start(FIELD_TAB, token, …)` avec `Advanced::named(texte, Places::Folders(vec![dir]))` et `hidden` ; `Everywhere` arrête `FIELD_TAB` puis passe par le service. `search_stop` arrête `FIELD_TAB`. La recherche dans le dossier n'attend pas le démarrage de l'index.

- [ ] Tests : `a_folder_search_uses_the_index_when_it_covers_it` (aucune lecture) ; `a_folder_not_indexed_is_walked` ; `walked_hits_are_ranked` ; `a_new_letter_stops_the_walk_before` ; `leaving_the_field_stops_the_walk` ; `everywhere_stops_the_folder_s_walk` ; `a_hung_folder_does_not_hold_the_next_search` ; `a_field_search_leaves_a_tab_s_alt_f7_running`.
- [ ] Échec attendu, coder, vérifier. Commit : `feat(engine): search the open folder from Ctrl F`.

### Tâche 5 : le champ

**Fichiers :** `apps/hold/src/views/{SearchField,SearchResults}.tsx`, `apps/hold/src/lib/{snapshot,snapshotGuards,keyboard}.ts`, `apps/hold/src/styles/hold.css`, leurs tests, `tools/render/{fixtures,states}.cjs`, `docs/specs/2026-12-23-hold-lot-5-design.md`, `docs/recette/2026-12-23-lot-5.md`, `docs/shortcuts.md`, `docs/features.md`

- [ ] Tests : la pastille montre `Projets` ou `Partout`, son info-bulle le chemin ; un clic envoie `act("searchScope")` et garde le focus dans le champ ; `Tab` envoie la même action et le champ garde le focus ; `Maj Tab` ne sort pas du champ ; textes d'attente des deux portées ; champ fermé, pas de pastille.
- [ ] Échec attendu, coder. La pastille reprend les jetons de couleur existants et se coupe par le milieu à 140 px.
- [ ] Spec du lot 5 : corriger « Le champ », « Les résultats » et les raccourcis, avec un renvoi. Recette : Ctrl F dans un dossier indexé, un partage réseau, `node_modules`, une archive ; `Tab` dans les deux sens.
- [ ] `pnpm --filter @hold/app build`, puis les captures `tools/render` des deux portées, regardées en clair et en sombre.
- [ ] Vérifier. Commit : `feat: Ctrl F searches the open folder, Tab everywhere`.
