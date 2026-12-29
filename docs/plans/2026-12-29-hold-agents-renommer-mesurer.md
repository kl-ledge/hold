# Agents : `rename_many` et `folder_sizes` — plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** deux outils MCP de plus : renommer beaucoup d'éléments d'un dossier en une opération, et mesurer ce qui prend de la place.

**Architecture:** `hold-mcp` résout `match` et traduit les chemins ; Hold calcule et contrôle les noms (`hold_core::multi_rename`), puis lance un `Work::MultiRename`. La mesure appelle `hold_engine::disk_usage::measure` sur un fil à elle, avec un délai.

**Tech Stack:** Rust, rmcp, serde, schemars.

**Spec:** `docs/specs/2026-12-29-hold-agents-renommer-mesurer-design.md`

## Global Constraints

- Code, commentaires et descriptions d'outils en anglais ; messages de Hold en français.
- Aucun vrai nom de machine, de société ou de personne dans le dépôt (`AGENTS.md`, « Anonymize everything »).
- `PROTOCOL` = 3. 10 000 éléments par renommage ; 200 lignes par réponse ; `limit` 20 par défaut, 200 au plus ; `depth` 1 à 3 ; `timeout_s` 30 par défaut, 60 au plus.
- Commits conventionnels en anglais, sans portée entre parenthèses (commitlint les refuse), sujet de moins de 72 caractères.
- Aucun `unsafe` hors de `hold-win` ; rien sur le fil de la fenêtre.
- Vérification de chaque tâche : `cargo test -p hold-core -p hold-engine -p hold-mcp`, `cargo clippy -p hold-core -p hold-engine -p hold-mcp --all-targets -- -D warnings`, `cargo fmt --check`.

## Review Focus

1. WSL, `a` → `A` quand `A` existe : refusé, rien n'est écrasé (tâche 1).
2. Un disque qui ne répond plus pendant la mesure : réponse partielle dans le délai + 2 s (tâche 3).
3. La racine d'une distribution WSL : refusée, sans parcourir `/mnt/c` ni `/proc` (tâche 3).
4. Un même `from` donné deux fois, ou absent du dossier : refus qui le nomme, rien n'est lancé (tâche 2).
5. Un nom Linux que Windows ne porte pas tel quel (`a:b.txt`) dans `from` : traduit comme par `copy` ; dans `to` : refusé par Hold (tâche 4).

## Fichiers

| Fichier | Rôle |
|---|---|
| `crates/hold-core/src/multi_rename.rs` | `given`, et le contrôle commun aux deux façons |
| `crates/hold-core/src/agents/protocol.rs` | les deux demandes, leurs réponses, `PROTOCOL` |
| `crates/hold-engine/src/agents/renames.rs` (nouveau) | `RenameMany` |
| `crates/hold-engine/src/agents/sizes.rs` (nouveau) | `FolderSizes` |
| `crates/hold-engine/src/disk_usage.rs` | une dernière nouvelle quand la mesure est arrêtée |
| `crates/hold-mcp/src/tools/rename_many.rs`, `tools/sizes.rs` (nouveaux) | arguments et réponses des outils |
| `crates/hold-mcp/src/tools.rs` | les deux `#[tool]` |
| `docs/agents.md`, `AGENTS.md` | la doc |

---

### Task 1: Des noms donnés un par un, contrôlés comme ceux d'une règle

**Files:** Modify `crates/hold-core/src/multi_rename.rs` ; tests dans `crates/hold-core/src/multi_rename_tests.rs`.

**Interfaces:**
- Produces: `pub fn given(pairs: &[(String, String)], others: &[String]) -> Vec<Line>` ; `compute` inchangé de signature. Les deux finissent par `fn settle(lines: &mut [Line], others: &[String])`, privé, qui pose `Duplicate` et `Exists`.

- [ ] **Step 1: tests qui échouent**

```rust
fn refusals(pairs: &[(&str, &str)], others: &[&str]) -> Vec<Option<Refusal>> {
    let pairs: Vec<_> = pairs.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
    let others: Vec<_> = others.iter().map(|n| n.to_string()).collect();
    given(&pairs, &others).into_iter().map(|l| l.refusal).collect()
}

#[test]
fn names_given_are_checked_as_a_rule_s() {
    assert_eq!(refusals(&[("a", "b"), ("b", "a")], &["c"]), [None, None]);
    assert_eq!(refusals(&[("a", "C")], &["c"]), [Some(Refusal::Exists)]);
    assert_eq!(refusals(&[("a", "x"), ("b", "X")], &[]), [Some(Refusal::Duplicate), Some(Refusal::Duplicate)]);
    assert_eq!(refusals(&[("a", "b?"), ("c", "CON")], &[]), [Some(Refusal::Forbidden('?')), Some(Refusal::Reserved)]);
}

#[test]
fn a_twin_by_case_is_another_file() {
    // WSL: `a` and `A` are both there
    assert_eq!(refusals(&[("a", "A")], &["A"]), [Some(Refusal::Exists)]);
    assert_eq!(refusals(&[("a", "A")], &[]), [None]);
    assert_eq!(refusals(&[("a", "a")], &["A"]), [None]);
}
```

- [ ] **Step 2:** `cargo test -p hold-core multi_rename` : échec, `given` n'existe pas.
- [ ] **Step 3:** extraire `settle` de `compute` et écrire `given` (qui passe chaque `to` par `check`). Dans `settle`, `others` n'est plus filtré par les noms renommés : `Exists` vaut pour toute ligne qui change et dont le nouveau nom, sans la casse, est dans `others`.
- [ ] **Step 4:** mêmes tests, et tous ceux de Ctrl M : PASS.
- [ ] **Step 5:** commit `feat: names given one by one, checked as a rule's`.

### Task 2: Hold renomme en nombre pour un agent

**Files:** Modify `crates/hold-core/src/agents/protocol.rs`, `crates/hold-engine/src/agents/{mod,ops,read}.rs` ; Create `crates/hold-engine/src/agents/renames.rs` ; tests dans `agents/tests/acts.rs` et `agents/tests/on_disk.rs`.

**Interfaces:**
- Consumes: `multi_rename::{given, compute}`.
- Produces, dans `protocol.rs` (dérivations et `rename_all = "camelCase"` comme leurs voisins) :

```rust
pub const PROTOCOL: u32 = 3;
// Request
RenameMany { folder: String, names: NewNames, preview: bool },
pub enum NewNames {
    Given(Vec<Renaming>),
    Rule { names: Vec<String>, mask: RenameMask },
}
pub struct Renaming { pub from: String, pub to: String }
// Reply: to a preview; otherwise Reply::Started
NewNames(Vec<NewName>),
pub struct NewName { pub from: String, pub to: String, pub refusal: Option<String> }
```

- [ ] **Step 1: tests qui échouent.** Ajouter les deux formes et la réponse à `each_message_survives_the_wire`. Dans `acts.rs` (`D:\x` contient `a.txt`, `b.txt`, `sous`) :

```rust
fn rename_many(folder: &str, pairs: &[(&str, &str)], preview: bool) -> Request {
    let pairs = pairs.iter().map(|(a, b)| Renaming { from: a.to_string(), to: b.to_string() });
    Request::RenameMany { folder: folder.into(), names: NewNames::Given(pairs.collect()), preview }
}

#[test]
fn many_names_change_in_one_operation() {
    let r = rig();
    let mut agent = r.agent();
    let (work, _) = agent.done(&r, rename_many(r"D:\x", &[("a.txt", "b.txt"), ("B.TXT", "a.txt"), ("sous", "sous")], false));
    let names = [("a.txt", "b.txt"), ("b.txt", "a.txt")].map(|(a, b)| (a.to_string(), b.to_string()));
    assert_eq!(work, Work::MultiRename { dir: r"D:\x".into(), names: names.to_vec() });
}

#[test]
fn one_name_refused_and_nothing_is_renamed() {
    let r = rig();
    let mut agent = r.agent();
    for (pairs, why) in [
        (&[("a.txt", "SOUS"), ("b.txt", "c.txt")][..], "« a.txt » → « SOUS » : Ce nom existe déjà dans le dossier."),
        (&[("a.txt", "c?.txt")][..], "Windows refuse le caractère « ? » dans un nom."),
        (&[("absent.txt", "c.txt")][..], "absent.txt"),
        (&[("a.txt", "c.txt"), ("A.txt", "d.txt")][..], "deux fois"),
        (&[("a.txt", "a.txt")][..], "Aucun nom ne change."),
        (&[][..], "Aucun"),
    ] {
        let said = agent.refused(rename_many(r"D:\x", pairs, false));
        assert!(said.contains(why), "{said}");
    }
    let twin = agent.refused(rename_many(r"\\wsl.localhost\Ubuntu\h", &[("a", "A")], false));
    assert!(twin.contains("existe déjà"), "{twin}");
    agent.refused(rename_many(r"D:\x\docs.zip", &[("lisez.txt", "b.txt")], false));
    assert!(r.fake.works().is_empty());
}

#[test]
fn a_preview_renames_nothing() {
    let r = rig();
    let mask = RenameMask { name: "p-[C]".into(), digits: 2, ..RenameMask::default() };
    let names = NewNames::Rule { names: all(&["b.txt", "a.txt"]), mask };
    let reply = r.agent().ask(Request::RenameMany { folder: r"D:\x".into(), names, preview: true });
    let line = |from: &str, to: &str| NewName { from: from.into(), to: to.into(), refusal: None };
    assert_eq!(reply, Reply::NewNames(vec![line("b.txt", "p-01.txt"), line("a.txt", "p-02.txt")]));
    assert!(r.fake.works().is_empty());
}
```

Dans `on_disk.rs`, `renamed_in_number_then_undone` : trois vrais fichiers `a.txt`, `b.txt`, `c.txt` ; `a`↔`b` et `c.txt`→`d.txt` ; `made` a les trois nouveaux chemins ; les contenus sont échangés ; après `Request::Undo`, contenus et noms d'origine. Comme `copied_renamed_moved_then_undone`, il ne tourne que sous Windows.

- [ ] **Step 2:** `cargo test -p hold-core -p hold-engine agents` : échec, `RenameMany` n'existe pas.
- [ ] **Step 3: `pub(super) fn rename_many(asked: Asked, folder: &str, names: NewNames, preview: bool) -> Answer`** dans `renames.rs`, dans cet ordre :
  1. liste vide ou plus de `MOST` : refus, par les mots de `items` ;
  2. `asked.folder(folder)`, qui refuse déjà les archives et les serveurs, puis une lecture du dossier par `sources.dirs.list`, comme `rename` ;
  3. chaque nom donné est cherché avec sa casse, puis sans ; absent ou donné deux fois : refus qui le nomme. Le nom gardé est celui du disque ;
  4. `is_root(join(dossier, nom))` : refus par `a_root` ;
  5. `Rule` → `compute` avec `env.tz` et `path::file_name(dossier)` ; `Given` → `given` ;
  6. `preview` → toutes les lignes, `Refusal::text` pour la raison ; une expression invalide est un refus de la demande, dite une fois ;
  7. un refus → `Err`, les `NAMED` premiers sous la forme « ancien » → « nouveau » : raison, puis combien d'autres, puis « Rien n'est renommé. » ; aucun changement → « Aucun nom ne change. » ;
  8. sinon `asked.start(Work::MultiRename { dir, names }, true)`, avec les seuls noms qui changent.

  `Asked`, `is_root`, `a_root`, `NAMED` et `MOST` deviennent `pub(super)`.
- [ ] **Step 4:** mêmes tests : PASS, puis la vérification de la tâche.
- [ ] **Step 5:** commit `feat: many names change in one operation`.

### Task 3: Hold mesure un dossier pour un agent

**Files:** Modify `crates/hold-engine/src/disk_usage.rs`, `agents/{mod,read}.rs`, `crates/hold-core/src/agents/protocol.rs` ; Create `crates/hold-engine/src/agents/sizes.rs` ; tests dans `disk_usage/tests.rs` et `agents/tests.rs`.

**Interfaces:**
- Produces:

```rust
// Request
FolderSizes { path: String, depth: u32, max: u32, timeout_s: u32 },
// Reply
Sizes(SizesReply),
pub struct SizesReply {
    pub total: u64, pub files: u64, pub items: Vec<SizedItem>,
    pub items_total: u32,          // before `max`
    pub timed_out: bool, pub unreadable: u32, pub online_only: u32,
}
pub struct SizedItem { pub path: String, pub is_dir: bool, pub size: u64, pub files: u32, pub whole: bool }
```

- [ ] **Step 1: tests qui échouent.** Dans `disk_usage/tests.rs`, `a_measure_stopped_says_which_folders_are_whole` : `/m` avec les dossiers `a` puis `z`, `stopped` vrai à partir du moment où `/m/z` doit être listé ; la dernière nouvelle a `a.done == true` et `z.done == false`. Dans `agents/tests.rs` (ajouter `(r"d:\sans fin", true)` à `DISK`) :

```rust
fn sizes(path: &str, timeout_s: u32) -> Request {
    Request::FolderSizes { path: path.into(), depth: 1, max: 2, timeout_s }
}

#[test]
fn a_folder_is_measured_the_biggest_first() {
    let r = rig();
    let Reply::Sizes(s) = r.agent().ask(sizes(r"D:\x", 30)) else { panic!() };
    assert_eq!((s.total, s.files, s.items_total, s.online_only), (8, 3, 3, 1));
    let names: Vec<_> = s.items.iter().map(|i| (i.path.as_str(), i.size)).collect();
    assert_eq!(names, [(r"D:\x\nuage.txt", 5), (r"D:\x\b.txt", 2)]);
    assert!(!s.timed_out && s.items.iter().all(|i| i.whole));
}

#[test]
fn a_disk_that_no_longer_answers_does_not_hold_the_measure() {
    let r = rig();
    let Reply::Sizes(s) = r.agent().ask(sizes(r"D:\sans fin", 1)) else { panic!() };
    assert!(s.timed_out);
    assert_eq!(s.total, 3);
    let whole: Vec<_> = s.items.iter().map(|i| (i.path.as_str(), i.whole)).collect();
    assert_eq!(whole, [(r"D:\sans fin\trouvé.txt", true), (r"D:\sans fin\bloque", false)]);
}

#[test]
fn what_is_no_folder_to_measure_is_refused() {
    let r = rig();
    let mut agent = r.agent();
    for path in [r"D:\x\a.txt", r"D:\x\docs.zip", r"D:\absent", "x", r"\\wsl.localhost\Ubuntu\mnt"] {
        agent.refused(sizes(path, 30));
    }
}
```

  Et `sizes_go_down_to_the_depth_asked`, sur la fonction pure `listed` ci-dessous : un arbre de trois niveaux, `depth` 2 donne les éléments des niveaux 1 et 2 mêlés par taille, jamais le niveau 3, et les éléments d'un dossier non fini ont `whole == false`.
- [ ] **Step 2:** `cargo test -p hold-engine` : échec, `FolderSizes` n'existe pas.
- [ ] **Step 3:** dans `measure`, quand la marche est arrêtée, un dernier `progress` après la boucle.
- [ ] **Step 4: `sizes.rs`**
  - `pub(super) fn folder_sizes(session: &Session, env: &Env, path: &str, depth: u32, max: u32, timeout_s: u32) -> Answer` : `absolute`, puis refus de `is_wsl && is_root`, puis `ops.look` (pas un dossier : `messages::not_a_folder`). `depth` ramené entre 1 et 3, `max` entre 1 et `MOST`, `timeout_s` entre 1 et `LONGEST`.
  - `measure` tourne sur un fil `hold-agent-sizes`, abaissé par `lower_thread(spinning)`, et envoie ses nouvelles et son arbre par un canal. Le fil de la demande attend par tranches de 100 ms ; il demande l'arrêt au délai, ou dès que `session.is_over()` (réponse : `STOPPED`).
  - Sans arbre `STOPPING` après l'arrêt : la réponse vient de la dernière nouvelle, donc du premier niveau. Sans aucune nouvelle : « Ce dossier ne répond pas. »
  - Racine illisible (rien sous elle et `unreadable > 0`), ou lecteur parti (`gone`) : refus.
  - `fn listed(tree: &DiskTree, top: &[TopEntry], depth: u32) -> Vec<SizedItem>`, trié par taille puis par chemin ; `whole` est le `done` de l'élément de premier niveau dont il descend.
- [ ] **Step 5:** mêmes tests : PASS, puis la vérification de la tâche.
- [ ] **Step 6:** commit `feat: what takes room in a folder`.

### Task 4: L'outil `rename_many`

**Files:** Create `crates/hold-mcp/src/tools/rename_many.rs` ; Modify `crates/hold-mcp/src/tools.rs` ; tests `tools/tests.rs`, `tests/stdio.rs`.

**Interfaces:**
- Consumes: `Request::RenameMany`, `Reply::NewNames`, `pick::{check, choose}`, `Server::{whole_folder, start}`, `paths::{child, item_name}`.
- Produces: `RenameManyArgs { folder, renames: Vec<Pair{from, to}>, match, names, name, ext, find, replace, regex, case_sensitive, casing, start, step, digits, preview }`. `folder` seul est requis ; les défauts sont ceux de `RenameMask`.

- [ ] **Step 1: tests qui échouent**
  - `pairs_reach_hold_in_its_names` : depuis WSL, `{"folder": "/mnt/c/x", "renames": [{"from": "a.txt", "to": "b.txt"}]}` demande `RenameMany { folder: r"C:\x", names: Given([a.txt → b.txt]), preview: false }`, puis `Operation` ; la réponse a `state` « done » et les noms faits.
  - `a_rule_renames_the_files_that_match` : `match: ["*.jpg"], name: "v-[C]", digits: 3` sur une page `b.jpg`, `a.txt`, un `c.jpg` caché : `Rule { names: ["b.jpg"], mask }`, et `match` dit `taken: 1`, `hidden_left: 1`.
  - `pairs_and_a_rule_do_not_mix` : `renames` avec `match`, `renames` avec `find`, et ni l'un ni l'autre : erreur, et `asked` est vide.
  - `a_preview_gives_the_refusals_first` : 250 lignes dont une refusée, la dernière : `names[0]` est celle-ci avec `why`, 200 noms, `changed`, `refused: 1`, et une note qui dit que tout n'est pas donné et que rien n'est renommé.
  - `a_linux_name_is_translated_in_from` : `from: "a:b.txt"` part comme `child` l'écrit.
  - `rename_many` entre `rename` et `search_files` dans les deux listes d'outils ; `each_tool_asks_in_hold_s_paths` le couvre.
- [ ] **Step 2:** `cargo test -p hold-mcp` : échec, outil inconnu.
- [ ] **Step 3:** écrire l'outil. Annotations : celles de `rename`. Réponse d'une opération : `self.start` avec `Names::First(FEW)` et `told`. Les noms viennent du dernier élément de `child(folder, name)`, sans passer par `bare_name`, qui perd la casse. La description dit : un dossier, paires ou règle, tout ou rien, `preview`, une seule annulation.
- [ ] **Step 4:** `cargo test -p hold-mcp` : PASS, puis la vérification de la tâche.
- [ ] **Step 5:** commit `feat: rename_many, a tool for agents`.

### Task 5: L'outil `folder_sizes`, et la doc

**Files:** Create `crates/hold-mcp/src/tools/sizes.rs` ; Modify `crates/hold-mcp/src/tools.rs`, `docs/agents.md`, `AGENTS.md` ; tests `tools/tests.rs`, `tests/stdio.rs`.

**Interfaces:**
- Consumes: `Request::FolderSizes`, `Reply::Sizes`.
- Produces: `FolderSizesArgs { path, depth = 1, limit = 20, timeout_s = 30 }`.

- [ ] **Step 1: tests qui échouent**
  - `sizes_are_given_in_the_agent_s_paths` : `/mnt/c/x` demande `FolderSizes { path: r"C:\x", depth: 1, max: 20, timeout_s: 30 }` ; réponse `{"total_bytes", "files", "items": [{"path": "/mnt/c/x/gros", "type": "folder", "bytes", "files"}]}` ; `files` n'est donné que pour un dossier, `partial: true` que s'il n'est pas `whole`.
  - `a_measure_cut_short_says_so` : `timed_out`, `unreadable: 2`, `online_only: 1` et `items_total` > nombre donné ont chacun leur phrase ; à 60 s, elle ne conseille pas un délai plus long.
  - `folder_sizes` entre `extract` et `list_folder` dans les deux listes d'outils.
- [ ] **Step 2:** `cargo test -p hold-mcp` : échec, outil inconnu.
- [ ] **Step 3:** écrire l'outil, `read_only_hint = true`.
- [ ] **Step 4:** `docs/agents.md` : « Dix-neuf outils », deux lignes au tableau (« non » pour les deux), les limites (10 000 noms, 60 secondes, racine WSL). `AGENTS.md` : les deux outils dans le paragraphe des agents.
- [ ] **Step 5:** la vérification de la tâche, puis `tools/check-msvc.sh` : aucun avertissement.
- [ ] **Step 6:** commit `feat: folder_sizes, a tool for agents`.

### Avant la fusion

- [ ] CI Windows verte : c'est elle qui passe `renamed_in_number_then_undone`.
- [ ] Le propriétaire essaie avec un vrai Claude Code : un aperçu, un renommage par règle, son annulation, puis `folder_sizes` sur un gros dossier.
