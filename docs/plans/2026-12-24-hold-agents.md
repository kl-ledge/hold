# Hold pour les agents : plan de développement

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**But :** les agents (clients MCP, sous Windows ou dans WSL) manipulent les fichiers par Hold, en fond ; la personne regarde, répond et annule quand elle veut.

**Architecture :** `hold-mcp.exe` (MCP sur stdio) parle par un canal nommé à Hold. Un service de `hold-engine` sert les lectures hors du verrou et passe les opérations à `Core`, où elles prennent la file existante avec un agent pour demandeur. La vue lit un `AgentsView` dans l'instantané.

**Technique :** Rust 2024, Tauri 2, `rmcp` 3 et `tokio` (dans `hold-mcp` seulement), `serde_json`, React/TypeScript.

**Spec :** [`../specs/2026-12-24-hold-agents-design.md`](../specs/2026-12-24-hold-agents-design.md)

## Contraintes générales

- Code, commentaires, noms et descriptions d'outils en anglais ; textes à l'écran et docs en français, mots de la spec. Conventional Commits, sujet sous 72 caractères.
- Rien qui touche le disque ou le réseau sur le fil de la fenêtre, sur `hold-intents` ou sous le verrou de l'état. Tout l'`unsafe` dans `hold-win`.
- Une demande d'agent ne change ni volet, ni onglet, ni curseur, ni marque, ni presse-papiers, ni Ctrl Z, ni Ctrl Y, ni focus. Seul `show` change l'écran.
- Un agent ne remplace jamais un fichier et ne supprime jamais définitivement sans réponse de la personne.
- PR 1 = tâches 1 à 5, `feat/agents-read`. PR 2 = tâches 6 à 10, `feat/agents-ops`. PR 3 = tâches 11 à 13, `feat/agents-background`. Les tâches 1 à 4 se font tout de suite sur `main` : elles ne touchent pas aux réglages. La tâche 5 et l'ouverture de la PR 1 attendent la fusion de la PR #35 (réglages du lot 6) ; chaque suivante part de `main` après la fusion de la précédente.
- « VL » : `cargo fmt --all -- --check`, puis `cargo clippy` (`--all-targets -- -D warnings`) et `cargo test` sur `-p hold-core -p hold-engine -p hold-archive -p hold-mcp`.
- « VW » : `CARGO_TARGET_DIR=target/xwin cargo xwin clippy --target x86_64-pc-windows-msvc --workspace --all-targets -- -D warnings` ; les tests Windows tournent dans `ci-windows.yml`.
- « VV » : `pnpm -r exec tsc --noEmit`, `pnpm exec eslint .`, `pnpm format:check`, `pnpm -r test`.

## Points à surveiller

1. Un agent travaille dans le dossier affiché, curseur sur une autre ligne : le curseur ne bouge pas (tâche 6).
2. Une question d'agent arrive pendant que la personne remplit une fenêtre de copie : la fenêtre reste, son texte aussi (tâche 7).
3. Le client MCP est tué en plein appel : la session se ferme, rien ne reste en attente pour toujours (tâches 3 et 7).
4. `C:\projets` et `C:\projets\a.txt` dans la même demande, ou une source égale à la destination : refus clair, rien n'est commencé (tâche 8).
5. Un élément que la corbeille refuse seulement au moment d'agir : il échoue, il n'est jamais supprimé définitivement (tâche 9).

## Fichiers

| Fichier | Rôle |
|---|---|
| `crates/hold-core/src/agents/{mod,protocol}.rs` | Messages du canal, données pures |
| `crates/hold-core/src/state/agents.rs` | Sessions, opérations, questions, annulation, vue |
| `crates/hold-engine/src/agents/{mod,session,read,ops}.rs` | Service : connexions, lectures, vérifications avant opération |
| `crates/hold-win/src/pipe.rs` | Canal nommé, serveur et client |
| `crates/hold-mcp/src/{main,lib,link,paths,tools}.rs` | L'exécutable MCP |
| `apps/hold/src/views/AgentsPanel.tsx`, `AgentsIndicator.tsx`, `AgentApproval.tsx` | Panneau, indicateur, accord |

---

# PR 1, lire et montrer

### Task 1: les messages du canal

**Fichiers :** créer `crates/hold-core/src/agents/mod.rs`, `protocol.rs` (tests dedans) ; modifier `lib.rs`.

**Interfaces, produit :** (types `Serialize + Deserialize`, `camelCase`, énumérations étiquetées par `kind`)

```rust
pub const PROTOCOL: u32 = 1;
pub const MAX_FRAME: usize = 8 * 1024 * 1024;   // one JSON line, `\n` included
pub struct Hello { pub protocol: u32, pub client: String }
pub enum Welcome { Ready { protocol: u32 }, Refused { protocol: u32, message: String } }
pub struct Frame<T> { pub id: u64, pub body: T }          // replies carry the request's id, any order
pub enum Request {
    Status, ListFolder { path: String, offset: u32, limit: u32, sort: SortSpec },
    SearchNames { text: String, under: Option<String>, hidden: bool, max: u32 },
    SearchFiles { rule: Advanced, max: u32, timeout_s: u32 },
    Show { path: String },
}
pub enum Reply { Status(StatusReply), Folder(FolderReply), Names(NamesReply), Files(FilesReply), Done, Failed { message: String } }
pub struct Item { pub path: String, pub name: String, pub is_dir: bool, pub size: Option<u64>, pub modified_ms: Option<i64> }
pub struct FolderReply { pub items: Vec<Item>, pub total: u32 }
pub struct NamesReply { pub items: Vec<Item>, pub truncated: bool, pub not_indexed: Vec<String> }
pub struct FilesReply { pub items: Vec<Item>, pub truncated: bool, pub timed_out: bool, pub unread: bool }
pub struct StatusReply { pub drives: Vec<DriveInfo>, pub panes: Vec<PaneInfo> }
pub struct DriveInfo { pub root: String, pub free: Option<u64>, pub total: Option<u64>, pub indexed: bool }
pub struct PaneInfo { pub folder: String, pub active: bool, pub marked: Vec<String> }
pub fn write_frame<T: Serialize>(w: &mut impl Write, f: &T) -> io::Result<()>;
pub fn read_frame<T: DeserializeOwned>(r: &mut impl BufRead) -> io::Result<Option<T>>;   // None at the end
```

Les chemins du canal sont toujours des chemins Windows. Taille et date sont `None` pour un résultat de l'index.

- [ ] Tests : `each_message_survives_the_wire` (aller-retour de chaque variante) ; `a_name_with_a_newline_and_quotes_stays_one_line` ; `a_frame_too_long_is_refused` (`MAX_FRAME + 1` donne `InvalidData`, sans tout lire en mémoire) ; `the_end_is_none`, `a_cut_frame_is_an_error`.
- [ ] `cargo test -p hold-core agents` : échec attendu. Coder. VL (sans `hold-mcp`). Commit : `feat(core): messages between Hold and its agents`.

### Task 2: le canal nommé

**Fichiers :** créer `crates/hold-win/src/pipe.rs` ; modifier `lib.rs`, `Cargo.toml` (`Win32_System_Pipes`).

**Interfaces, produit :**

```rust
pub fn pipe_name(identifier: &str) -> String;   // \\.\pipe\<identifier>-agents-<SID of the user>
pub struct PipeServer; pub struct PipeStream;   // PipeStream: Read + Write + Send
impl PipeServer { pub fn bind(name: &str) -> io::Result<Self>; pub fn accept(&self) -> io::Result<PipeStream>; pub fn close(&self); }
impl PipeStream { pub fn connect(name: &str, limit: Duration) -> io::Result<Self>; pub fn try_clone(&self) -> io::Result<Self>; pub fn shutdown(&self); }
```

`FILE_FLAG_FIRST_PIPE_INSTANCE` à la première instance, `PIPE_REJECT_REMOTE_CLIENTS`, liste d'accès réservée au SID de la personne, E/S superposées : lire et écrire en même temps ne se bloquent pas, `close` et `shutdown` débloquent `accept` et `read`. Le client ouvre avec `SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION`.

- [ ] Tests Windows : `two_clients_talk_at_once` ; `a_read_waits_while_a_write_goes` ; `close_ends_accept` ; `shutdown_ends_a_read` ; `a_second_server_is_refused` ; `the_pipe_is_the_user_s_alone` (la liste d'accès relue ne contient que ce SID) ; `no_server_is_not_found` (`NotFound`, avant `limit`).
- [ ] Coder. VW, puis lancer les `.exe` de test depuis WSL (`cargo xwin test --no-run`, voir `AGENTS.md`). Commit : `feat(win): a named pipe kept to the user`.

### Task 3: le service et ses lectures

**Fichiers :** créer `crates/hold-engine/src/agents/{mod,session,read}.rs`, `agents/tests.rs`, `crates/hold-core/src/state/agents.rs`, `agents_tests.rs` ; modifier `hub.rs`, `crates/hold-engine/Cargo.toml` (`serde_json`), `state/mod.rs`.

**Interfaces :**
- Consomme : tâche 1 ; `DirSource`, `FindIndex`, `Finder`, `FindSink`, `Outside::is_dir`, `Core::open_request`.
- Produit :

```rust
// hold-core
pub struct AgentId(pub u64);
impl Core {
    pub fn agent_joined(&mut self, client: &str) -> AgentId;   // « claude-code », then « claude-code 2 »
    pub fn agent_left(&mut self, agent: AgentId) -> Effects;
    pub fn agent_status(&self) -> StatusReply;                 // marked entries only, never the cursor's
}
// hold-engine
pub trait Wire: Send + 'static { fn split(self: Box<Self>) -> io::Result<(Box<dyn BufRead + Send>, Box<dyn Write + Send>)>; }
pub struct AgentSources { pub dirs: Arc<dyn DirSource>, pub index: Arc<dyn FindIndex>, pub find: Arc<dyn FindSource>, pub front: Arc<dyn Fn() + Send + Sync> }
pub struct Agents;
impl Agents { pub fn new(hub: Arc<Hub>, sources: AgentSources) -> Arc<Self>; pub fn serve(self: &Arc<Self>, wire: Box<dyn Wire>); pub fn count(&self) -> usize; }
```

Décisions :
- L'application gère un `Arc<Hub>` ; un fil par session lit, chaque demande tourne sur un fil à elle, huit au plus par session (la neuvième attend).
- Les lectures n'utilisent ni `Lister`, ni `SearchService`, ni le `Finder` de la personne : le service a son propre `Finder`, avec un `TabId` à lui par recherche (compteur depuis `u64::MAX / 2`), et appelle `FindIndex::find` directement. L'index sert déjà plusieurs demandes à la fois.
- Bornes : `limit` 1 à 1 000 ; `max` 1 à 1 000 ; `timeout_s` 1 à 60. Au-delà du temps, `Finder::stop`, et ce qui est trouvé est rendu avec `timed_out`.
- `dirs` est le même `ArchiveDirs` que celui du hub : un chemin d'archive se liste comme un dossier.
- `not_indexed` nomme les lecteurs fixes dont l'index n'est pas prêt.
- `Show` : `is_dir` hors verrou, puis `open_request` (`Folder` ou `Select`), puis `front`.
- La session se ferme à la fin du flux ou à la première trame illisible ; ses recherches s'arrêtent alors.

- [ ] Tests de l'état : `two_clients_of_one_name_are_numbered` ; `status_gives_the_marked_entries_only` ; `status_gives_each_pane_s_folder`.
- [ ] Tests du service (canal en mémoire, sources factices) : `another_protocol_is_refused_and_said` ; `a_folder_comes_by_pages` (250 entrées, `offset` 200, `limit` 100 : 50 entrées, `total` 250) ; `an_archive_is_listed` ; `a_folder_gone_says_why` ; `a_name_search_leaves_ctrl_f_alone` (la recherche de la personne répond aussi) ; `a_file_search_stops_at_its_time` ; `reading_changes_nothing_on_screen` (instantané identique avant et après, hors agents) ; `show_opens_the_folder_and_comes_to_the_front` ; `a_client_killed_midway_ends_its_session` (`count()` revient à 0).
- [ ] Vérifier l'échec, coder, VL. Commit : `feat(engine): serve the agents' reads beside the window`.

### Task 4: `hold-mcp.exe`

**Fichiers :** créer `crates/hold-mcp/Cargo.toml`, `src/{main,lib,link,paths,tools}.rs`, `tests/stdio.rs` ; modifier `Cargo.toml` (membre, `rmcp = { version = "3", default-features = false, features = ["base64", "macros", "server", "transport-io"] }`, `tokio` 1), `ci.yml`, `tools/check.sh` (ajouter `-p hold-mcp`), `THIRD-PARTY-NOTICES.txt` par `node tools/licences/notices.mjs`.

**Interfaces, produit :**

```rust
pub enum Caller { Windows, Wsl { distro: Option<String> } }
/// `cwd`: `\\wsl.localhost\Ubuntu\home\gch` or `\\wsl$\…` says WSL and its distribution.
pub fn caller(distro_arg: Option<&str>, cwd: &str) -> Caller;
pub fn to_windows(path: &str, caller: &Caller) -> Result<String, String>;
pub fn to_caller(path: &str, caller: &Caller) -> String;
pub trait Link: Send + Sync { fn call(&self, request: Request) -> Result<Reply, String>; }   // connects at the first call, again after a cut
```

Options : `--distro <nom>` ; `--dev` pour le Hold de développement. Les blocages du canal passent par `spawn_blocking`. Rien d'autre que MCP sur stdout ; les messages vont sur stderr. Le nom du client vient de `clientInfo.name` de l'initialisation (vérifier le champ dans la documentation de `rmcp` 3), `agent` s'il est vide.

- [ ] Tests de `paths`, avec `Wsl { distro: Some("Ubuntu") }` sauf mention :

| Entrée | `to_windows` |
|---|---|
| `/mnt/c/Users/moi` ; `/mnt/c` | `C:\Users\moi` ; `C:\` |
| `/home/gch/a b.txt` | `\\wsl.localhost\Ubuntu\home\gch\a b.txt` |
| `/home/gch`, distribution inconnue | erreur qui nomme `--distro` |
| `/mnt/data/x` | `\\wsl.localhost\Ubuntu\mnt\data\x` |
| `C:\a` ; `\\nas\p\x` | inchangés |
| `a.txt` ; `./a` ; `C:a` ; vide | erreur « path must be absolute » |
| `/home/x`, appelant `Windows` | erreur « path must be absolute » |

- [ ] Tests : `paths_come_back_as_the_caller_writes_them` (l'inverse des lignes valides ; `\\nas\p\x` reste tel quel ; une autre distribution que la sienne reste en `\\wsl.localhost\…`) ; `the_folder_says_the_distribution` ; `the_option_wins`.
- [ ] Coder `paths`, puis les outils `status`, `list_folder`, `search_names`, `search_files`, `show`. Une erreur de Hold est un résultat MCP `isError` avec son message, pas une erreur de protocole. La description de `show` : « Only when the person asks to see it: this brings Hold's window to the front. »
- [ ] Test `tests/stdio.rs` : le binaire, lancé avec un `Link` factice (option cachée `--fake`, compilée sous `debug_assertions`), répond à `initialize`, `tools/list` (cinq outils) et `tools/call list_folder`.
- [ ] VL, VW. Commit : `feat: hold-mcp, the bridge agents call`.

### Task 5: brancher dans l'application

**Fichiers :** créer `apps/hold/src-tauri/src/agents.rs` ; modifier `app.rs`, `instance.rs` (la mise au premier plan devient `window::to_front`), `window.rs`, `crates/hold-win/src/window.rs`, `crates/hold-core/src/settings/schema.rs` et ses tests.

**Interfaces, produit :** `hold_win::window::{is_front(hwnd: isize) -> bool, flash(hwnd: isize)}` ; `crate::window::to_front(app: &AppHandle)` : restaure, `set_focus`, et `flash` si `is_front` est faux ensuite ; `Settings.agents: bool`, `true` par défaut ; `crate::agents::start(app, hub, sources)`, `crate::agents::stop(app)`.

- [ ] Test des réglages : `agents_are_on_unless_said` (`{}` donne `true`, `{"agents": false}` donne `false`, aller-retour gardé).
- [ ] Coder. Le canal ouvre après la création de la fenêtre, sur un fil à lui ; désactivé, il n'ouvre pas. À la fermeture, `agents::stop` passe avant `stop_ops`. `hold-mcp` sans canal alors que Hold tourne répond : « Hold does not accept agents: "agents" is false in its settings.json, or this Hold is too old. »
- [ ] VL, VW, VV. À la main, sous `tauri dev` : depuis Claude Code dans WSL, lister `/mnt/c/Users`, chercher un nom, montrer un fichier.
- [ ] `CHANGELOG.md`, `AGENTS.md` (crate et commandes). Commit : `feat: agents read through Hold and show files in it`. PR 1.

---

# PR 2, agir

### Task 6: les opérations d'un agent dans l'état

**Fichiers :** modifier `state/ops.rs`, `state/agents.rs`, leurs tests, `crates/hold-engine/src/ops.rs`.

**Interfaces, produit :**

```rust
pub enum Asker { Person(TabId), Agent(AgentId) }          // takes the place of Op.tab and Held.tab
pub enum AgentOpState { Approval, Waiting, Running, Asking, Done, Cancelled, Failed }
pub struct AgentOp { pub id: OpId, pub agent: AgentId, pub title: String, pub state: AgentOpState, pub percent: u8, pub undoable: bool, pub undone: bool, pub errors: Vec<Failure>, pub results: Vec<PathBuf>, pub place: Option<PathBuf> }
impl Core {
    pub fn agent_start(&mut self, agent: AgentId, work: Work, undoable: bool) -> (OpId, Effects);
    pub fn agent_op(&self, id: OpId) -> Option<AgentOp>;
    pub fn agent_cancel(&mut self, by: Option<AgentId>, id: OpId) -> Result<Effects, String>;   // None: the person
    pub fn agent_undo(&mut self, by: Option<AgentId>, id: OpId) -> Result<(OpId, Effects), String>;
}
pub struct OpJob { pub id: OpId, pub work: Work, pub short: bool, pub quiet: bool }            // quiet: an agent's
```

Décisions :
- `agent_start` n'appelle pas `History::new_op` et la fin d'une opération d'agent n'appelle ni `History::push`, ni `follow_done`, ni `op_alerts`, ni `edit`. `forget_touched_sizes` et `results_follow` restent : ils tiennent les listes justes.
- L'état garde les 100 dernières opérations d'agents, chacune avec son `Record` ; `agent_undo` part de `inverse`. Annuler deux fois, ou une opération non annulable, est refusé.
- `ops_view` et la fenêtre des copies ne montrent que les opérations de la personne ; la question « Des copies sont en cours » compte les deux.
- Archive avec mot de passe : l'opération échoue, « Archive protégée par un mot de passe », sans fenêtre.

- [ ] Tests : `an_agent_s_copy_takes_the_same_queue` (même disque : elle attend celle de la personne) ; `the_copies_window_stays_closed` ; `the_cursor_and_the_marks_stay` (renommer dans le dossier affiché) ; `ctrl_z_skips_the_agents_work` ; `ctrl_y_survives_an_agent_s_operation` ; `an_agent_undoes_its_own_only` ; `the_person_undoes_any` ; `undone_once` ; `the_hundred_and_first_forgets_the_oldest` ; `a_locked_archive_fails_without_a_window` ; `quitting_asks_for_agents_work_too`.
- [ ] Échec, code, VL : tous les tests d'opérations existants passent, assertions inchangées. Commit : `feat(core): operations asked by an agent`.

### Task 7: accords et questions en attente

**Fichiers :** modifier `ops/queue.rs`, `state/ops.rs`, `state/agents.rs`, leurs tests.

**Interfaces, produit :**

```rust
impl Queue { pub fn ask(&mut self, id: OpId); pub fn answered(&mut self, id: OpId); }   // ask: lanes given back; answered: waits for them again, at its place
impl Core {
    pub fn agent_ask_delete(&mut self, agent: AgentId, sources: Vec<Source>) -> OpId;      // nothing starts
    pub fn agent_question_open(&mut self, id: OpId);                                       // « Répondre »
    pub fn agent_question_close(&mut self);                                                // Escape: it waits again
    pub fn agent_approve(&mut self, id: OpId, allow: bool) -> Effects;                     // starts under the same OpId
}
```

Décisions :
- Une question d'agent n'est « montrée » (`ops_view().question`, `has_question`, `waits_for_an_answer`) qu'une fois ouverte, et seulement si aucune fenêtre de la personne n'est ouverte ; sinon l'ouverture attend sa fermeture.
- `answer_conflict` et `answer_room` visent la question montrée, plus `questions.front()`.
- La réponse à une opération de la file est gardée dans l'état et envoyée (`fx.op_answers`) quand la file la relance ; le fil de l'opération attend déjà, le moteur ne change pas. Une opération hors file reçoit sa réponse tout de suite. Les opérations de la personne gardent leurs disques, comme aujourd'hui.
- « Pas assez de place » reposée après la réponse est une nouvelle question en attente.
- `agent_left` : accords retirés (`Cancelled`), opérations arrêtées sur une question annulées, le reste continue.

- [ ] Tests de la file : `asking_frees_the_disk` ; `answered_waits_for_its_disk_again`.
- [ ] Tests de l'état : `nothing_is_deleted_before_the_answer` (aucun `OpJob`) ; `refusing_deletes_nothing` ; `allowing_starts_under_the_same_number` ; `an_agent_s_conflict_does_not_open` ; `it_opens_after_the_person_s_window` (texte de la fenêtre intact) ; `closing_keeps_it_waiting` ; `the_person_s_copy_runs_meanwhile` ; `an_answer_waits_for_the_disk` ; `an_agent_gone_takes_its_questions` ; `an_agent_gone_leaves_its_running_copy`.
- [ ] Échec, code, VL. Commit : `feat(core): agents' questions wait without a window`.

### Task 8: les demandes d'opération

**Fichiers :** créer `crates/hold-engine/src/agents/ops.rs`, `crates/hold-core/src/ops/check.rs` ; modifier `protocol.rs` (**`PROTOCOL` = 2**), `state/ops.rs` (`dialog_submit` appelle `check`), `hold-mcp/src/tools.rs`.

**Interfaces, produit :**

```rust
pub enum OnClash { Ask, Skip, KeepBoth }        // no Replace, on purpose
// Request gains:
Copy { sources: Vec<String>, folder: String, on_conflict: OnClash }, Move { … same … },
Rename { path: String, name: String }, CreateFolder { path: String },
Compress { sources: Vec<String>, archive: String }, Extract { archives: Vec<String>, folder: String, on_conflict: OnClash },
Recycle { paths: Vec<String> }, DeletePermanently { paths: Vec<String> },
Operation { id: OpId, wait_s: u32 }, Cancel { id: OpId }, Undo { id: OpId }, ShowOperation { id: OpId }   // the `show` tool takes a path or an operation
// Reply gains:
Started { id: OpId, undoable: bool }, Operation(OperationReply)
pub struct OperationReply { pub id: OpId, pub state: AgentOpState, pub percent: u8, pub undoable: bool, pub errors: Vec<Failure>, pub results: Vec<String> }
// hold-core/src/ops/check.rs, shared with the windows
pub fn sources_ok(sources: &[Source]) -> Result<(), String>;
pub fn transfer(sources: Vec<Source>, dest: PathBuf, mode: Mode, on_conflict: OnConflict) -> Result<Work, String>;
```

Décisions :
- Avant `agent_start`, sur le fil de la demande : chaque source existe (sinon refus qui la nomme), la destination est un dossier (`crate::archives::refused` pour les archives), les noms passent `names::check`, et `bin_refused` dit si l'opération s'annulera.
- `undoable` : toujours pour `rename`, `move` et `recycle` ; jamais pour `delete_permanently` ; pour `copy`, `compress`, `extract` et `create_folder`, si la corbeille prend la destination.
- `Recycle` avec un seul élément refusé par la corbeille : rien ne commence, le message nomme les éléments refusés et `delete_permanently`.
- `copy` depuis une archive donne `Work::Extract` ; toutes les sources sont alors de la même archive et du même dossier. `move`, `rename`, `recycle` dans une archive : « lecture seule ».
- `ShowOperation` montre le premier résultat de l'opération, ou son dossier (`AgentOp.place`) s'il n'y en a pas ou plus.
- `wait_s` 0 à 60 : le service relit `agent_op` toutes les 100 ms et répond dès que l'état est `Approval`, `Asking` ou fini.

- [ ] Tests de `check` : une source dans une autre, deux fois la même, source égale à la destination, dossier copié dans lui-même : chacun refusé, avec la phrase que la fenêtre donne quand elle en a une.
- [ ] Tests du service : `a_source_gone_starts_nothing` ; `recycling_on_a_share_is_refused_whole` ; `a_copy_to_a_share_says_it_cannot_be_undone` ; `one_file_comes_out_of_an_archive` ; `an_archive_name_taken_gives_a_free_one` ; `delete_waits_for_the_person` ; `waiting_ends_on_a_question` ; `another_agent_s_operation_is_unknown`.
- [ ] Test de `hold-mcp` : `tools/list` donne les seize noms de la spec ; aucun schéma ne contient `replace`.
- [ ] Coder. VL. Commit : `feat: agents copy, move, rename, pack and recycle`.

### Task 9: aucune fenêtre de Windows pour un agent

**Fichiers :** modifier `crates/hold-win/src/ops/fileops.rs` et les appelants, `crates/hold-engine/src/windows/ops.rs`, `ops.rs` (`OpCtl::quiet() -> bool`).

- [ ] Suivre chaque appel au moteur du shell (`new_op`) atteint par `WinOps::run`. Avec `quiet` : ni élévation, ni confirmation, ni fenêtre d'erreur ou de progression. Un refus d'accès donne `Failure` « Accès refusé ». La suppression définitive n'emploie que `fastdelete`. À la corbeille, ce que `recycle_sparing` met de côté échoue au lieu d'être demandé : jamais de suppression définitive à sa place.
- [ ] Tests Windows, sur des fichiers temporaires dont la liste d'accès refuse la suppression : `a_quiet_rename_refused_says_so`, `a_quiet_copy_into_a_refused_folder_says_so`, `a_quiet_delete_never_calls_the_shell`, `what_the_bin_spares_stays` ; les opérations de la personne gardent leurs drapeaux (tests existants inchangés).
- [ ] VW, tests Windows lancés. Commit : `feat(win): operations that never open a window`.

### Task 10: le panneau Agents

**Fichiers :** créer `docs/mockups/agents/`, les trois vues et leurs tests ; modifier `snapshot.rs`, `snapshot.json`, `lib/{snapshot,snapshotGuards,ipc}.ts`, `TitleBar.tsx`, `ConflictDialog.tsx`, `commands/agents.rs` (nouveau), `main.rs`, `build.rs`, `capabilities/main.json`, `tools/smoke/`.

- [ ] **D'abord la maquette**, sombre et claire : indicateur (repos, travail, question), panneau de la spec, demande de suppression (agent, nombre, éléments, « Refuser » par défaut, « Supprimer définitivement »), conflit ouvert depuis le panneau avec « Plus tard ». **Arrêt : le propriétaire la valide avant la suite.**

**Interfaces, produit :**

```rust
pub struct AgentsView { pub agents: Vec<AgentView>, pub asking: u32, pub running: u32, pub label: String, pub approval: Option<ApprovalView> }
pub struct AgentView { pub name: String, pub connected: bool, pub ops: Vec<AgentOpView> }      // the latest first
pub struct AgentOpView { pub id: OpId, pub title: String, pub state: AgentOpState, pub status: String, pub detail: String, pub can_undo: bool, pub can_show: bool }
pub struct ApprovalView { pub op: OpId, pub agent: String, pub title: String, pub items: Vec<String>, pub more: u32 }   // 100 paths at most
```

Commandes : `agent_answer(id)`, `agent_later()`, `agent_approve(id, allow)`, `agent_show(id)`, `agent_undo(id)`, `agent_stop(id)`. `Snapshot.agents` est `None` tant qu'aucun agent n'est venu : pas d'indicateur.

- [ ] Tests des vues : `no agent, no indicator` ; `a question shows on the indicator` ; `the buttons of each state` (Répondre ; Montrer et Arrêter ; Montrer et Annuler ; pas d'Annuler si `canUndo` est faux) ; `Enter refuses, Escape waits` ; `the delete button needs a click or Tab` ; `the panel opens and closes by keyboard`.
- [ ] Coder. Le bouton de la barre des tâches clignote une fois par question, si Hold n'est pas devant (`flash`), depuis `publish.rs` quand `asking` augmente.
- [ ] Smoke : un client de `tools/smoke/` parle à `hold-mcp.exe` ; copie en fond, conflit laissé en attente, suppression refusée puis acceptée, annulation, images du panneau.
- [ ] VL, VW, VV, `tools/render`. `docs/features.md`, `CHANGELOG.md`, fiche `docs/recette/2026-12-24-agents.md`. Commit : `feat: the agents' panel, their questions and their undo`. PR 2.

---

# PR 3, Hold fermé et installation

### Task 11: `hold.exe --background`

**Fichiers :** modifier `open_request.rs`, `state/outside.rs`, `instance.rs`, `app.rs`, `window.rs`, `crates/hold-win/src/window.rs`, `hold-mcp/src/link.rs` ; créer `crates/hold-engine/src/agents/idle.rs`.

**Interfaces, produit :** `OpenRequest::Background` ; `hold_win::window::show_minimized(hwnd: isize)` (`SW_SHOWMINNOACTIVE`) ; `window::create_main(app, place, shown: bool)` ; `IdleExit::new(limit: Duration)`, `IdleExit::check(&mut self, now: Instant, busy: bool) -> bool` ; `IDLE_EXIT = 300 s`.

- [ ] Tests : `background_is_read` (`--background` avec un dossier donne le dossier) ; `background_on_an_open_hold_does_nothing` ; `idle_counts_from_the_last_agent` ; `busy_starts_it_again`.
- [ ] Coder. `busy` : un agent connecté, une opération non finie ou une question. Le décompte part aussi du démarrage. Dès que la fenêtre a été montrée une fois, `IdleExit` ne sert plus. Une question avec la fenêtre jamais montrée appelle `show_minimized`. La fermeture au repos suit le chemin de fermeture existant.
- [ ] `link.rs` : canal absent, lancer `hold.exe --background` (à côté de `hold-mcp.exe`), puis réessayer 20 s ; un Hold qui se ferme (`instance::wait_for_exit`) est attendu, 75 s. Tests avec un lanceur factice : `starts_hold_once` (deux appels ensemble), `gives_up_and_says_so`.
- [ ] VL, VW ; `ci-windows` : fenêtre invisible et focus gardé après un démarrage en fond. Commit : `feat: Hold starts without its window for an agent`.

### Task 12: installer et mettre à jour

**Fichiers :** créer `apps/hold/src-tauri/tauri.bundle.conf.json`, `apps/hold/src-tauri/installer/hooks.nsh` ; modifier `build-windows.yml`, `release.yml`, `tools/licences/notices.mjs`, `tools/smoke/smoke.ps1`.

- [ ] `tauri.bundle.conf.json` ajoute `target/release/hold-mcp.exe` aux `resources`, sous `hold-mcp.exe` : il arrive à côté de `hold.exe`, comme `LICENSE`. À part de `tauri.conf.json`, pour que `cargo clippy` ne demande pas un binaire pas encore construit. Les deux workflows construisent `hold-mcp` en release, puis passent `--config` avec ce fichier ; `release.yml` garde aussi le sien.
- [ ] `hooks.nsh` (`bundle.windows.nsis.installerHooks`) : `NSIS_HOOK_PREINSTALL` et `NSIS_HOOK_PREUNINSTALL` arrêtent les `hold-mcp.exe` de la personne (`taskkill /F /IM hold-mcp.exe /FI "USERNAME eq …"`). Il ne garde aucune donnée, et cela couvre aussi un installateur lancé à la main.
- [ ] Smoke : `hold-mcp.exe` est installé ; réinstaller avec un `hold-mcp.exe` ouvert réussit et le remplace ; la désinstallation l'enlève.
- [ ] Construire par une branche `build/agents`. Commit : `feat: ship hold-mcp with Hold`.

### Task 13: documentation et recette

**Fichiers :** créer `docs/agents.md` ; modifier `README.md`, `AGENTS.md`, `CHANGELOG.md`, `docs/features.md`, la feuille de route, la fiche de recette.

- [ ] `docs/agents.md` : les seize outils, ce qui demande un accord, les limites dans WSL et sur le réseau, le réglage `agents`, et l'installation, essayée telle quelle :

```
# Windows
claude mcp add hold -- "%LOCALAPPDATA%\Hold\hold-mcp.exe"
# WSL
claude mcp add hold -- /mnt/c/Users/<nom>/AppData/Local/Hold/hold-mcp.exe --distro "$WSL_DISTRO_NAME"
```

- [ ] Fiche de recette : Hold fermé, depuis Claude Code dans WSL, « range mes factures » ; regarder en route ; refuser une suppression ; annuler un déplacement ; Ctrl Z n'y touche pas ; deux agents ensemble ; fermer Claude Code et voir Hold s'arrêter après 5 minutes ; mettre à jour avec un agent connecté.
- [ ] VL, VW, VV. Commit : `docs: Hold for agents`. PR 3.
