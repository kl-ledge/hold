# Bastions : plan de réalisation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**But :** ouvrir une connexion SFTP à travers un bastion SSH choisi dans une liste, avec une conception reprise plus tard par FTP et S3.

**Architecture :** `hold-core` garde la liste des bastions et décide seul de la route d'une connexion : directe, par un bastion (`Hop`), ou refusée. `hold-remote` reçoit cette route toute faite, ouvre le bastion et rend un flux vers `hôte:port` ; SFTP parle dans ce flux comme dans une connexion TCP. Les questions du bastion passent par la fenêtre `RemoteQuestionDialog` qui existe.

**Outils :** Rust, `russh` 0.67 (`channel_open_direct_tcpip`, `Channel::into_stream`), React, Vitest.

**Spec :** [`docs/specs/2026-12-29-hold-bastions-design.md`](../specs/2026-12-29-hold-bastions-design.md). Maquette : [`docs/mockups/sources-distantes/bastions/index.html`](../mockups/sources-distantes/bastions/index.html).

## Global Constraints

- Lire `AGENTS.md` d'abord. Code et commentaires en anglais, textes montrés en français, sujets de commit conventionnels, en anglais, sous 72 caractères.
- Dépôt public : aucun nom réel. Hôtes `*.exemple.fr` ou `*.exemple.lan`, adresses `192.0.2.x`, `198.51.100.x`, `203.0.113.x`. Relire le diff avant chaque commit.
- Jamais de connexion directe quand un bastion est choisi, disparu, refusé ou injoignable.
- Le nom du serveur final est résolu par le bastion, jamais par le PC.
- 15 s (`CONNECT_SECONDS`) pour le bastion, puis 15 s pour le serveur.
- Aucun secret dans `settings.json`, l'instantané, un journal ou un `Debug`. Le secret du bastion ne va qu'au bastion, celui du serveur qu'au serveur.
- Aucune dépendance nouvelle. Aucun `unsafe` hors de `hold-win`.
- Rien qui touche le réseau sur le fil de la fenêtre.
- Les textes sont ceux de la spec et de la maquette, au mot près.

## Review Focus

1. Adresse IPv6 (`alice@[2001:db8::1]:2222`) : lue, réécrite et passée à `ssh.exe` sans confondre le port. Tâches 1 et 6.
2. Bastion qui répond, mais serveur muet derrière : le délai du serveur tombe et le message nomme le serveur, pas le bastion. Tâche 4.
3. Bastion modifié ou supprimé pendant qu'une question est ouverte : la réponse continue avec la route figée au départ, sans passer en direct. Tâche 5.
4. « Annuler » pendant l'étape du bastion : la connexion s'arrête et une réponse tardive est ignorée. Tâche 5.
5. Bastion qui n'accepte que des méthodes que Hold ne connaît pas (code à usage unique) : refus clair au nom du bastion, sans redemander un mot de passe en boucle. Tâche 4.

## Fichiers

| Fichier | Rôle |
|---|---|
| `crates/hold-core/src/remote/bastion.rs` (nouveau) | `Bastion`, `BastionId`, `Bastions` : lecture, écriture, règles, refus |
| `crates/hold-core/src/remote/ssh_config.rs` (déplacé de `hold-remote/src/sftp/config.rs`) | Lecture de `~/.ssh/config`, avec `ProxyJump` |
| `crates/hold-core/src/remote/route.rs` (nouveau) | `Hop`, `route()` : par où passe une connexion |
| `crates/hold-core/src/state/bastions.rs` (nouveau) | Formulaires, suppression, vues, test d'un bastion |
| `crates/hold-remote/src/ssh.rs` (nouveau, extrait de `sftp.rs`) | Session SSH sur un flux : empreinte et authentification |
| `crates/hold-remote/src/bastion.rs` (nouveau) | Ouvre un `Hop`, rend un flux vers `hôte:port` |
| `apps/hold/src-tauri/src/commands/bastions.rs` (nouveau) | Commandes minces |
| `apps/hold/src/settings/bastions.tsx` (nouveau) | Section, formulaire, fenêtre d'ajout, champ « Passer par » |

Les fichiers existants touchés sont nommés dans chaque tâche. `connections.tsx` a déjà 2 265 lignes : il n'y entre que les points d'accroche.

Vérification de fin de tâche, appelée **« la porte »**. Lancer les deux groupes en parallèle :

```bash
cargo test -p hold-core -p hold-engine -p hold-remote && cargo clippy -p hold-core -p hold-engine -p hold-remote --all-targets -- -D warnings
pnpm -r exec tsc --noEmit && pnpm exec eslint . && pnpm format:check && pnpm -r test
```

Dès qu'un fichier de `apps/hold/src-tauri` ou une signature qu'il utilise change, ajouter `tools/check-msvc.sh`.

---

### Task 1 : Les bastions et leur liste

**Files:** Create `crates/hold-core/src/remote/bastion.rs`. Modify `remote/mod.rs`, `remote/connection.rs`, `remote/book.rs`, `remote/secret.rs`, `settings/schema.rs:229`, `state/settings.rs:1510`, et l'endroit où `Book::write` est appelé.

**Interfaces — Produces :**

```rust
pub struct BastionId(u32);            // Display/parse « b1 », comme ConnectionId::Saved
pub struct Bastion { pub id: BastionId, pub name: String, pub host: String, pub port: u16,
    pub user: String, pub auth: SftpAuth, pub key: String, pub remember: bool,
    pub extra: Map<String, Value> }
impl Bastion {
    pub fn read(value: &Value) -> Option<Self>;
    pub fn write(&self) -> Value;
    pub fn address(&self) -> String;  // « alice@bastion.exemple.fr », « :2222 » si ≠ 22, IPv6 entre crochets
    pub fn parse_address(text: &str) -> Result<(String, String, u16), FieldError>; // user, host, port
}
pub struct Bastions { .. }
impl Bastions {
    pub fn read(settings: &Settings) -> Self;
    pub fn write(&self, settings: &mut Settings);
    pub fn all(&self) -> &[Bastion];
    pub fn find(&self, id: &str) -> Option<&Bastion>;
    pub fn create(&mut self, draft: Bastion) -> Result<BastionId, BookError>;
    pub fn apply(&mut self, id: BastionId, draft: Bastion) -> Result<(), BookError>;
    pub fn delete(&mut self, id: BastionId) -> Option<Bastion>;
}
// Connection gagne :
pub bastion: Option<String>,          // le texte écrit, même illisible : jamais confondu avec « aucun »
// Core gagne `bastions: Bastions` ; SecretSlot gagne :
pub fn bastion_target(self, id: BastionId) -> String;   // « Hold/b1/password »
```

`Settings` gagne `bastions`, `next_bastion_id` (`Value`, comme les connexions) et `bastions_folded: bool`. « bastion » entre dans `KNOWN`. `session_differs` compare aussi `bastion`.

- [ ] **Step 1 : tests qui échouent**, dans `bastion.rs` et `book_tests.rs` :
  - `the_spec_example_reads_and_writes_back` : le JSON de la spec, relu puis réécrit, est identique ; un champ inconnu reste.
  - `an_entry_not_understood_is_kept` : une entrée sans `id` est réécrite telle quelle ; `nextBastionId` dépasse tous les identifiants écrits, et un identifiant supprimé n'est jamais redonné.
  - `addresses` : `alice@bastion.exemple.fr` → port 22 ; `alice@198.51.100.7:2222` ; `alice@[2001:db8::1]:2222` → hôte `2001:db8::1` ; `[2001:db8::1]` ; `bastion` sans utilisateur. Chacune revient identique par `address()`. Refusées : vide (« Indiquez son adresse. »), `a@h:0` et `a@h:70000` (`PORT`), `-oProxyCommand=x`, `-l@h`, un hôte ou un utilisateur contenant un espace, un guillemet ou un caractère de contrôle.
  - `names` : vide → « Donnez-lui un nom. » ; « BASTION PROD » quand « Bastion prod » existe → « Un bastion porte déjà ce nom. ».
  - `a_connection_keeps_its_bastion` : `"bastion": "b1"` et `"bastion": "zz9"` sont relus et réécrits, pour les quatre types ; absent, la clé n'est pas écrite ; `duplicate` le garde.
- [ ] **Step 2 :** `cargo test -p hold-core bastion` → échec de compilation, types absents.
- [ ] **Step 3 :** écrire les interfaces, sur le modèle de `Book`. Un `settings.json` modifié à la main se relit (`changed!(bastions)`).
- [ ] **Step 4 :** la porte → tout passe, y compris `snapshot_fixture`.
- [ ] **Step 5 :** commit `feat(remote): bastions in the settings`.

### Task 2 : La route d'une connexion

**Files:** Move `crates/hold-remote/src/sftp/config.rs` → `crates/hold-core/src/remote/ssh_config.rs`. Create `crates/hold-core/src/remote/route.rs`. Modify `remote/session.rs`, `remote/book.rs:538-570`, `state/mod.rs:800` (`Env`), `hold-remote/src/sftp.rs` (import), et la construction de `Env` dans `apps/hold/src-tauri`.

**Interfaces — Consumes :** tâche 1. **Produces :**

```rust
pub enum Jump { Direct, One { user: Option<String>, host: String, port: Option<u16> }, Many }
// HostConfig gagne : pub proxy_jump: Option<Jump>   (None : pas de ligne)
pub struct Hop { pub id: Option<BastionId>, pub name: String, pub host: String, pub port: u16,
    pub user: String, pub auth: SftpAuth, pub key: String, pub remember: bool }
impl Hop { pub fn server(&self) -> String;              // « ssh://alice@bastion.exemple.fr:22 »
           pub fn secret_slot(&self) -> Option<SecretSlot>; }
impl From<&Bastion> for Hop
pub fn route(c: &Connection, bastions: &Bastions, ssh_config: &str) -> Result<Option<Hop>, Refusal>;
pub fn jump_of(host: &str, ssh_config: &str) -> Result<Option<Hop>, Refusal>;
impl Connection { pub fn server_by(&self, hop: Option<&Hop>) -> String; }
// Refusal gagne :
AtBastion { name: String, address: String, server: String, refusal: Box<Refusal> },
BastionForbids { name: String, to: String }, BastionCannotReach { name: String, to: String },
ManyBastions, BastionGone,
// Env gagne : pub ssh_config: Arc<dyn Fn() -> String + Send + Sync>   (plain() : vide)
```

- `book::recall` et `book::remember` reçoivent l'étiquette du serveur (`&str`) au lieu de l'appeler eux-mêmes. `server_by(None)` est exactement `server()` ; avec un bastion, `full_server()` suivi de ` via ` et de `hop.server()`, avant la coupe à `SERVER_MAX`.
- Un `Hop` venu de `ProxyJump` : `id: None`, `name` = l'hôte écrit, `auth: Agent`, `remember: false`.

- [ ] **Step 1 : tests qui échouent.**
  - `ssh_config.rs`, `proxy_jump_forms` : `rebond.exemple.fr`, `alice@rebond.exemple.fr:2222`, `ssh://alice@[2001:db8::1]:2222`, `none` → `Direct`, `a,b` → `Many` ; la première ligne qui s'applique l'emporte ; pas de ligne → `None`.
  - `route.rs` : sans rien → `Ok(None)` ; `bastion: "b1"` → ce bastion, même si le fichier donne un `ProxyJump` ; `"b9"` et `"zz9"` → `Err(BastionGone)` ; `ProxyJump` seul → un `Hop` sans `id` ; `Many` → `Err(ManyBastions)` ; un bastion, de la liste ou du fichier, dont l'hôte a lui-même un `ProxyJump` → `Err(ManyBastions)` ; une connexion FTP avec `bastion` → `Ok(None)`, comme sans `bastion`.
  - `server_by` : sans bastion, égal à `server()` pour les quatre types ; deux bastions donnent deux étiquettes ; une étiquette longue reste sous `SERVER_MAX` et distincte.
  - `session.rs`, `bastion_refusals_say_who` : chaque ligne du tableau « Les refus » de la spec, au mot près, par `refusal_alert`, plus « Le bastion de srv-interne n'existe plus : choisissez-en un autre dans la connexion. »
- [ ] **Step 2 :** `cargo test -p hold-core route` → échec.
- [ ] **Step 3 :** écrire. Hold lit `~/.ssh/config` à chaque route, sans le garder ; absent ou illisible : texte vide.
- [ ] **Step 4 :** la porte et `tools/check-msvc.sh`.
- [ ] **Step 5 :** commit `feat(remote): the route of a connection`.

### Task 3 : Une session SSH sur n'importe quel flux

Réorganisation seule : aucun comportement ne change.

**Files:** Create `crates/hold-remote/src/ssh.rs`. Modify `crates/hold-remote/src/sftp.rs`, `lib.rs`. Create `crates/hold-remote/tests/common/sshd.rs` et `tests/ssh.rs`.

**Interfaces — Produces :**

```rust
pub(crate) struct Endpoint { pub host: String, pub port: u16, pub user: String, pub key: Option<PathBuf>,
    pub keys: Vec<PathBuf>, pub secret: Option<Secret>, pub known_hosts: Option<PathBuf> } // ex-Params
impl Endpoint { pub(crate) fn of(host: &str, port: u16, user: &str, auth: SftpAuth, key: &str,
    secret: Option<&Secret>) -> Self; }                  // lit ~/.ssh/config, comme Params::of
pub(crate) async fn dial<S: FnMut(&str)>(at: &Endpoint, step: &mut S) -> Result<(TcpStream, SocketAddr), Refusal>;
pub(crate) async fn sign_on<R, S>(at: &Endpoint, stream: R, shown: String, trust: Option<&str>, step: &mut S)
    -> Result<client::Handle<Checker>, Refusal>;         // empreinte puis authentification
```

`shown` est la ligne « Hôte » de la question : `hôte:port (adresse)` en direct, `hôte:port` à travers un bastion.

Le faux serveur (`russh::server`, déjà dans la crate) écoute sur `127.0.0.1:0`, compte ses connexions, note les secrets reçus et se règle ainsi : clé d'hôte, mot de passe ou clé acceptés, méthodes annoncées, et pour `direct-tcpip` une table `nom:port → adresse locale`, un refus (`AdministrativelyProhibited`), un échec (`ConnectFailed`) ou le silence. Il sert un sous-système SFTP suffisant pour `realpath(".")` et une liste vide.

- [ ] **Step 1 : tests** dans `tests/ssh.rs`, à travers `Sftp::connect`, sur le code actuel : `connects_directly`, `an_unknown_key_is_asked_then_trusted`, `a_changed_key_is_refused`, `a_wrong_password_is_refused`. Un dossier personnel de test par processus, sans `SSH_AUTH_SOCK`, comme `atmoz.rs`.
- [ ] **Step 2 :** `cargo test -p hold-remote --test ssh` → **passe déjà** : ces tests gardent la réorganisation.
- [ ] **Step 3 :** extraire `ssh.rs`. `sftp.rs` garde le sous-système, les canaux et `Link`.
- [ ] **Step 4 :** la porte → les mêmes tests passent, inchangés.
- [ ] **Step 5 :** commit `refactor(remote): an SSH session over any stream`.

### Task 4 : Passer par le bastion

**Files:** Create `crates/hold-remote/src/bastion.rs`, `crates/hold-remote/tests/bastion.rs`. Modify `sftp.rs`, `sftp/session.rs`, `ftp.rs`, `companion/mod.rs`, `crates/hold-engine/src/remote.rs:373-490`, et les doubles de tests qui implémentent `RemoteSource`.

**Interfaces — Consumes :** `Hop` (tâche 2), `Endpoint`, `dial`, `sign_on` (tâche 3). **Produces :**

```rust
// hold-engine : tout ce qu'il faut pour ouvrir, au lieu de trois arguments
pub struct Access<'a> { pub connection: &'a Connection, pub secret: Option<&'a Secret>,
    pub trust: Option<&'a str>, pub hop: Option<HopAccess<'a>> }
pub struct HopAccess<'a> { pub hop: &'a Hop, pub secret: Option<&'a Secret>, pub trust: Option<&'a str> }
trait RemoteSource {
    fn connect(&self, access: &Access<'_>, on_step: &mut dyn FnMut(&str)) -> Result<Arc<dyn Session>, Refusal>;
    fn reach(&self, hop: &HopAccess<'_>, on_step: &mut dyn FnMut(&str)) -> Result<(), Refusal>; // « Tester » un bastion
}
// hold-remote
pub(crate) struct Gate { .. }   // la session du bastion, tenue tant que la connexion vit
impl Gate {
    pub(crate) async fn open<S: FnMut(&str)>(hop: &HopAccess<'_>, step: &mut S) -> Result<Self, Refusal>;
    pub(crate) async fn stream_to(&self, host: &str, port: u16) -> Result<ChannelStream<client::Msg>, Refusal>;
}
```

- `Gate` ne connaît pas SFTP. `RemoteDirs::open` et `trial` prennent un `Access`. `reach` a une réponse par défaut (refus), et `KindSources::reach` va à la source SFTP.
- Tout refus de `Gate::open` est enveloppé dans `AtBastion`. `stream_to` : `AdministrativelyProhibited` → `BastionForbids`, tout autre échec d'ouverture → `BastionCannotReach`.
- `Link` garde le `Gate` ; `Params` garde le `Hop` et son secret pour les reprises.
- FTP et S3 qui reçoivent un `hop` refusent (`Refused`, « pas de bastion pour ce type ») : jamais une connexion directe.
- Étapes : « Connexion au bastion {name} », puis « Connexion à {connexion} par {name} ».

- [ ] **Step 1 : tests qui échouent**, dans `tests/bastion.rs`, avec deux faux serveurs :
  - `opens_through_the_bastion` : le serveur final s'appelle `interne.exemple.lan`, connu de la seule table du bastion ; la session s'ouvre et liste.
  - `never_connects_directly` : l'adresse finale est joignable en direct ; bastion arrêté, puis refusant le mot de passe, puis interdisant le passage. À chaque fois une erreur, et **zéro** connexion comptée sur le serveur final.
  - `says_who_refused` : `AtBastion(Unreachable | NameNotFound | Refused)`, `BastionForbids`, `BastionCannotReach`.
  - `each_key_is_checked_under_its_own_host` : inconnue au bastion → `AtBastion(UnknownHost)` ; confiance donnée → `UnknownHost` du serveur, sans adresse IP ; `known_hosts` contient ensuite les deux lignes. Changée au bastion → `AtBastion(KeyChanged)`.
  - `each_secret_goes_to_its_own_server` : deux mots de passe différents ; chaque serveur n'a reçu que le sien.
  - `a_silent_server_behind_is_the_servers_fault` : passage accepté puis silence → `Unreachable` nu, pas `AtBastion`. Délais injectés à 200 ms pour les tests ; ils restent de `CONNECT_SECONDS` par étape en service.
  - `a_bastion_with_only_unknown_ways_is_refused` : seulement `keyboard-interactive` → `AtBastion(Refused)`, pas `NeedsSecret`.
  - `comes_back_through_the_bastion` : bastion coupé puis relancé → la session revient, aucune connexion directe, aucun secret redemandé.
  - `closing_closes_both` : la session fermée, le bastion voit sa connexion se terminer.
  - `reach_stops_at_the_bastion` : `Ok`, sans aucune demande `direct-tcpip`.
- [ ] **Step 2 :** `cargo test -p hold-remote --test bastion` → échec.
- [ ] **Step 3 :** écrire, délai de 15 s par étape au lieu d'un seul pour tout.
- [ ] **Step 4 :** la porte. Ajouter à `tools/remote-test` un bastion OpenSSH devant le serveur actuel et un test `#[ignore]` dans `atmoz.rs` qui l'emprunte ; le lancer comme l'en-tête du fichier l'indique.
- [ ] **Step 5 :** commit `feat(remote): SFTP through a bastion`.

### Task 5 : Les sessions et les questions

**Files:** Modify `crates/hold-core/src/state/sessions.rs`, `state/trial.rs`, `state/connections.rs`, `crates/hold-engine/src/hub.rs:2104-2310`. Tests : `state/session_tests.rs`, `state/connection_tests.rs`.

**Interfaces — Consumes :** `route`, `server_by`, `Access`. **Produces :**

```rust
pub struct HopJob { pub hop: Hop, pub secret: Option<Secret>, pub trust: Option<String> }
// ConnectJob et TrialJob gagnent : pub hop: Option<HopJob>
```

`Live` fige la route à l'ouverture (`hop: Option<Hop>`) et garde le secret du bastion (`hop_secret: Option<(Secret, bool)>`). Chaque `Ask` de secret ou d'empreinte porte `who: Party { Server, Bastion }`. L'instantané et les commandes `remote_submit`, `remote_trust`, `remote_cancel` ne changent pas de forme : le cœur sait à qui va la réponse.

- [ ] **Step 1 : tests qui échouent.**
  - `the_bastion_asks_first` : `AtBastion(NeedsSecret)` → titre « Se connecter au bastion Bastion prod » ; réponse → nouveau `ConnectJob` dont `hop.secret` est rempli et `secret` vide ; `NeedsSecret` du serveur ensuite → « Se connecter à srv-interne », et le `ConnectJob` suivant porte **les deux** secrets.
  - `a_bastions_key` : `AtBastion(UnknownHost)` → « Première connexion au bastion Bastion prod » ; confiance → `hop.trust` rempli, `trust` vide. `KeyChanged` demande la seconde confirmation actuelle.
  - `keeps_the_bastions_secret` : case cochée → retenu en `Hold/b1/password` sous `hop.server()`, dès que le bastion l'a accepté, même si le serveur refuse ensuite. Un `ProxyJump` n'a pas de case et ne retient rien.
  - `a_secret_kept_behind_another_bastion_is_not_sent` : mot de passe retenu par b1, connexion passée à b2 → `secret: None`, et l'ancien est effacé par `forget_unkept`. Mot de passe retenu sans bastion avant cette version → toujours trouvé.
  - `no_route_no_connection` : bastion disparu ou `ManyBastions` → aucun `ConnectJob`, l'alerte de la spec, l'onglet revient où il était.
  - `the_route_is_frozen` : bastion modifié puis supprimé pendant la question → la réponse part vers l'ancien `Hop` ; `old_settings` devient vrai quand la route enregistrée change.
  - `cancel_at_the_bastion` : annulé pendant l'étape du bastion, puis réponse tardive → rien ne s'ouvre.
  - `test_goes_through` : `TrialJob.hop` rempli ; succès « Connexion réussie par Bastion prod, en 0,2 s. », avec la mise en forme de durée de `tried_ok` ; une empreinte inconnue, du bastion ou du serveur, renvoie à l'ouverture dans le volet sans rien demander.
  - « Réessayer » est proposé aussi pour `AtBastion(Unreachable | NameNotFound)` et `BastionCannotReach`.
- [ ] **Step 2 :** `cargo test -p hold-core session` → échec.
- [ ] **Step 3 :** écrire ; le moteur construit `Access` depuis le travail reçu.
- [ ] **Step 4 :** la porte.
- [ ] **Step 5 :** commit `feat(remote): ask for the bastion, then the server`.

### Task 6 : Le terminal

**Files:** Modify `crates/hold-core/src/terminal.rs:183-235`, `state/intents.rs:2014`.

**Interfaces — Produces :** `Ssh` gagne `pub bastion: Option<Hop>`, rempli seulement par un bastion choisi dans Hold. Un `ProxyJump` reste à `ssh.exe`.

- [ ] **Step 1 : tests qui échouent**, à côté de ceux de `ssh_command` :
  - Agent ou mot de passe : `-J alice@bastion.exemple.fr`, avec `:2222` si le port n'est pas 22, `alice@[2001:db8::1]:2222` en IPv6.
  - Clé : `-o`, `ProxyCommand=ssh.exe -i "C:\Users\moi\.ssh\id bastion" -l alice -W [%h]:%p -- bastion.exemple.fr`, en un seul argument, avec `-p 2222` après l'utilisateur si le port n'est pas 22 ; un `%` du chemin est doublé.
  - `Wt` : chaque `;` est écrit `\;`, y compris dans la clé. Sans bastion, la commande est identique à aujourd'hui.
  - Bastion disparu ou `ManyBastions` : aucun terminal, l'alerte de la spec.
- [ ] **Step 2 :** `cargo test -p hold-core terminal` → échec.
- [ ] **Step 3 :** écrire.
- [ ] **Step 4 :** la porte.
- [ ] **Step 5 :** commit `feat(terminal): ssh goes through the bastion`.

### Task 7 : Gérer et tester un bastion, côté état

**Files:** Create `crates/hold-core/src/state/bastions.rs`, `state/bastion_tests.rs`, `apps/hold/src-tauri/src/commands/bastions.rs`. Modify `state/connections.rs`, `state/settings.rs:119`, `hub.rs`, `main.rs`, `build.rs:36`, `capabilities/main.json` et la capacité de la fenêtre des paramètres, `tests/snapshot_fixture.rs`.

**Interfaces — Produces :**

```rust
pub struct BastionView { pub id: BastionId, pub name: String, pub address: String, pub used_by: Vec<ConnectionId> }
pub struct BastionTrialView { pub trial: TrialView, pub question: Option<RemoteQuestion> }
// ConnectionsView gagne : bastions, bastions_folded, bastion_trial ; ConnectionView gagne : via: Option<String>
pub struct RouteView { pub jump: Option<String>, pub gone: bool, pub many: bool }
impl Core {
    pub fn connection_route(&self, draft: &Connection) -> RouteView;
    pub fn bastion_form(&self, id: BastionId) -> Option<Value>;      // + `keeps`, comme connection_form, + `hostKey`
    pub fn bastion_create(&mut self, draft: Bastion, typed: Option<Secret>) -> (BastionAnswer, Effects);
    pub fn bastion_apply(&mut self, id: BastionId, draft: Bastion, typed: Option<Secret>) -> (BastionAnswer, Effects);
    pub fn bastion_delete_question(&self, id: BastionId) -> Option<BastionDelete>; // Used { names } | Confirm { text }
    pub fn bastion_delete(&mut self, id: BastionId) -> Effects;      // sans effet s'il est utilisé
    pub fn bastion_test(&mut self, draft: Bastion, typed: Option<Secret>, saved: bool) -> Effects;
    pub fn bastion_test_answer(&mut self, attempt: u64, secret: Option<Secret>) -> Effects; // None : confiance
    pub fn bastion_test_clear(&mut self);
    pub fn on_bastion_test(&mut self, attempt: u64, result: Result<(), Refusal>) -> Effects;
}
// SettingChange::BastionsFolded(bool), traité comme SidebarSectionFolded : pas de dernier changement
```

`BastionAnswer { id, line, refusals, gone }`, sur `FormAnswer`. Chaque méthode publique a sa commande du même nom, plus `connection_route`.

- [ ] **Step 1 : tests qui échouent.**
  - `the_test_asks_the_key_then_the_passphrase` : `UnknownHost` → question « Première connexion au bastion Bastion client », bouton « Faire confiance et continuer » ; réponse → nouveau travail avec `trust` ; `NeedsSecret` → question de la phrase de passe ; succès → « Bastion joint, connexion acceptée. ».
  - `a_changed_key_is_only_said` : ligne en refus, aucune question.
  - `a_secret_typed_in_the_test_is_kept_only_on_save` : après le test, le magasin est vide ; « Ajouter » avec « Retenir » → retenu ; adresse changée entre les deux → rien de retenu ; « Annuler » → rien.
  - `clear_or_a_newer_test_drops_a_late_answer`.
  - `used_is_not_deleted` : `Used` avec les noms, et `bastion_delete` ne change rien. Libre : supprimé, `Hold/b1/*` effacés, une session ouverte à travers lui continue.
  - `applying_another_address_forgets_the_secret`, pour l'hôte, l'utilisateur, le port, la clé ou l'authentification changés.
  - `connection_route` : `ProxyJump` trouvé, bastion disparu, plusieurs.
  - Le repli est écrit dans `settings.json`, relu, et ne devient pas le dernier changement.
- [ ] **Step 2 :** `cargo test -p hold-core bastion` → échec.
- [ ] **Step 3 :** écrire l'état, le moteur (`reach` sur son propre fil, comme `try_connection`) et les commandes. Régénérer la fixture de l'instantané par le moyen qu'indique son en-tête.
- [ ] **Step 4 :** la porte et `tools/check-msvc.sh`.
- [ ] **Step 5 :** commit `feat(settings): manage and test bastions`.

### Task 8 : L'écran

**Files:** Create `apps/hold/src/settings/bastions.tsx`, `bastions.test.tsx`. Modify `settings/connections.tsx`, `views/RemoteQuestionDialog.tsx`, `lib/ipc.ts`, `lib/snapshot.ts`, `lib/snapshotGuards.ts`, `settings/facts.ts`, `settings/footer.ts`, `styles/settings.css`.

**Interfaces — Consumes :** commandes et vues de la tâche 7. **Produces :**

```tsx
<BastionsSection bastions folded selected onSelect onAdd onFold />
<BastionForm draft isNew … />              // le même dans la fenêtre d'ajout et à droite
<AddBastionDialog onAdded={(id) => …} onClose />
<ViaField value route bastions onPick onAdd onManage />
```

`RemoteQuestionDialog` reçoit `onSubmit`, `onTrust`, `onCancel`, avec les envois actuels par défaut : la fenêtre des volets ne change pas.

- [ ] **Step 1 : tests qui échouent**, dans `bastions.test.tsx` :
  - Le menu a les entrées et l'ordre de la spec ; flèches, Entrée, Échap ; le choix envoie `bastion: "b1"`, « Aucun bastion » retire la clé.
  - « Selon ~/.ssh/config » et sa phrase quand `route.jump` est là ; « Bastion introuvable » en refus quand `route.gone`. Une réponse de route arrivée après un autre changement d'adresse est ignorée.
  - Ajouter depuis le champ : l'adresse et le nom déjà tapés dans la connexion restent, le nouveau bastion est choisi, « Annuler » de la connexion ne le retire pas. Un refus reste sous son champ, la fenêtre ouverte.
  - La question du test s'ouvre par-dessus la fenêtre d'ajout ; Échap ferme la question seule et envoie `bastion_test_clear` ; le secret tapé quitte l'état React dès l'envoi.
  - Le titre replie et déplie (clic, Entrée, Espace, `aria-expanded`) ; replié : nombre et « Ajouter… » ; « Gérer les bastions… » déplie et ouvre le bastion choisi.
  - Formulaire de bastion modifié puis quitté : la question actuelle. Liens « Utilisé par ». Suppression refusée avec les noms.
  - Aucun champ « Passer par » pour SMB, FTP et S3. « SFTP · par Bastion prod » dans la liste.
  - Section vide : « Aucun bastion ».
- [ ] **Step 2 :** `pnpm --filter @hold/app test -- bastions` → échec.
- [ ] **Step 3 :** écrire, avec les classes `hold-conn-*` et `hold-modal-*` actuelles.
- [ ] **Step 4 :** la porte. Ajouter à `tools/render/states.cjs` les états de la maquette, rendre en sombre, en clair, à 1280, 760 et 680 px, et **regarder les images** à côté de la maquette.
- [ ] **Step 5 :** commit `feat(settings): choose a bastion for a connection`.

### Task 9 : Documentation et recette

**Files:** Modify `docs/adr/0008-remote-sources.md`, `docs/features.md`, `CHANGELOG.md`, `docs/mockups/README.md`, `docs/specs/2026-12-23-hold-sources-distantes-design.md` (renvoi vers la nouvelle spec). Create `docs/recette/2026-12-29-bastions.md`.

- [ ] **Step 1 :** ADR 0008 : liste à part, une session de bastion par connexion, nom résolu par le bastion, secret lié au bastion, exception à la décision 167, et la suite pour FTP et S3.
- [ ] **Step 2 :** recette pour le propriétaire : ajouter un bastion depuis une connexion ; le tester avec une empreinte inconnue puis une clé à phrase de passe ; ouvrir, copier dans les deux sens, couper le réseau puis revenir ; Ctrl Alt T avec l'agent, puis avec une clé ; un hôte à `ProxyJump` ; replier, relancer Hold ; supprimer un bastion utilisé ; vérifier qu'une ancienne connexion directe garde son mot de passe.
- [ ] **Step 3 :** porte complète : `HOLD_SKIP_WINDOWS=1 tools/check.sh` et `tools/check-msvc.sh`. Dire dans la PR ce qui n'a pas tourné sous Windows.
- [ ] **Step 4 :** relire tout le diff de la branche pour les noms réels, puis commit `docs: bastions`.
