# Agents : `compare_folders` et `find_duplicates` — plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** deux outils MCP de lecture, dont la recherche continue au-delà d'un appel.

**Spec:** `docs/specs/2026-12-29-hold-agents-comparer-doublons-design.md`

## Global Constraints

- Code et descriptions en anglais, messages de Hold en français, aucun vrai nom ; commits sans portée.
- `PROTOCOL` = 3. `wait_s` 30, 60 au plus ; 2 recherches en cours ; 5 minutes sans suivi ; 8 finies gardées ; 10 000 différences gardées ; 200 par réponse ; 50 groupes, 200 au plus ; 20 copies nommées.
- Chaque tâche : `cargo test` et `cargo clippy --all-targets -- -D warnings` de `hold-core`, `hold-engine`, `hold-mcp`. À la fin : `tools/check-msvc.sh`.

## Review Focus

1. `a` et `A` à gauche, `a` seul à droite : `A` est dit absent, jamais identique (tâche 1).
2. Un fichier en ligne seulement, `contents: true` : jamais ouvert, et dit (tâche 2).
3. Un disque qui ne répond plus : l'appel rend la main à `wait_s`, et `stop` libère la place (tâche 2).
4. Un agent qui part ou n'appelle plus : la recherche s'arrête (tâche 2).
5. Une réponse prise pendant que la recherche court ne passe pas pour complète (tâche 3).

### Task 1: Les noms se rencontrent un à un

**Files:** `crates/hold-core/src/compare.rs`, `compare_tests.rs`.
**Produces:** `fn meet(left: &[&str], right: &[&str]) -> Vec<Option<usize>>`, privé : le nom exact d'abord, puis sans la casse parmi ceux qui restent. `level` et `content_pairs` s'en servent ; un contrôle de contenu est gardé sous le nom exact de gauche.

- [ ] Tests : `twins_by_case_meet_one_to_one` (gauche `Makefile`, `makefile` ; droite `makefile` : une ligne « seulement à gauche » pour `Makefile`, une identique) ; `twins_by_case_have_their_own_contents` ; `Photo.JPG` va encore avec `photo.jpg`.
- [ ] Rouge, code, vert, tous les tests de Maj F2 verts. Commit `fix: comparing folders tells twins by case apart`.

### Task 2: Hold cherche pour un agent

**Files:** `hold-core/src/agents/protocol.rs` ; `hold-engine/src/compare.rs` (`run_local`) ; nouveaux `hold-engine/src/agents/{lookups,compares,doubles}.rs` ; `agents/{mod,read,ops,session}.rs` ; `apps/hold/src-tauri/src/app.rs` et ses tests (`dups: Arc::new(WinDups)`).
**Produces:** `Request::{Compare, Duplicates, Lookup { id, kind, offset, max, wait_s }, StopLookup { id }}` ; `Reply::{Compared(ComparedReply), Duplicates(DuplicatesReply)}` ; `run_local(dirs, job, cancel, skip: &dyn Fn(&Path) -> bool, sink)`.

- [ ] Tests : la comparaison et ses comptes ; la suite par `offset` ; une recherche longue rend la main, se suit, s'arrête, libère sa place ; une troisième est refusée ; elle finit avec sa session ; sans suivi elle expire ; un numéro inconnu ou d'un autre outil est refusé ; le même dossier, un fichier, la racine WSL refusés ; les doublons, un fichier en ligne jamais ouvert, un protégé marqué.
- [ ] Rouge, code, vert. Commit `feat: agents compare folders and search duplicates`.

### Task 3: Les deux outils, et la doc

**Files:** nouveaux `hold-mcp/src/tools/{compare,duplicates}.rs` ; `tools.rs`, ses tests, `tests/stdio.rs` ; `docs/agents.md` (vingt et un outils), `AGENTS.md`, `CHANGELOG.md` (avec `rename_many` et `folder_sizes`).

- [ ] Tests : les demandes dans les chemins de Hold ; les différences par cas, en chemins relatifs de l'agent ; « running » avec `search` et ce qu'il faut faire ; `search` avec un dossier refusé ; ce qui manque est dit.
- [ ] Rouge, code, vert, `tools/check-msvc.sh`. Commit `feat: compare_folders and find_duplicates, two tools for agents`.
