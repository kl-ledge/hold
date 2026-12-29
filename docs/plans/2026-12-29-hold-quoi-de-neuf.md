# Quoi de neuf : plan de réalisation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**But :** après une mise à jour, Hold montre une fois ses nouveautés, un clip court par nouveauté, et on peut les revoir depuis Paramètres › À propos.

**Architecture :** `hold-core` embarque les textes (`notes.json`), décide seul de ce qui s'ouvre et le met dans l'instantané. La vue React lit les clips que Vite embarque dans l'application. Un outil filme les clips dans les vues construites, et `release-version` refuse une version à nouveautés sans clips.

**Outils :** Rust, React, Vite (`import.meta.glob`), Vitest, Playwright et `ffmpeg` (tournage seulement).

**Spec :** [`docs/specs/2026-12-29-hold-quoi-de-neuf-design.md`](../specs/2026-12-29-hold-quoi-de-neuf-design.md). Maquette : [`docs/mockups/quoi-de-neuf/index.html`](../mockups/quoi-de-neuf/index.html).

## Global Constraints

- Lire `AGENTS.md` d'abord. Code et commentaires en anglais, textes montrés en français au vouvoiement, sujets de commit conventionnels, en anglais, sous 72 caractères.
- Textes, tailles et couleurs : ceux de la maquette, au mot près.
- Dépôt public : aucun nom réel, ni dans un clip, ni dans une image, ni dans un message de commit.
- `SETTINGS_VERSION` reste à 3.
- Aucun `fetch()`, aucun accès au réseau, aucune dépendance nouvelle.
- Clips : WebM VP9, 864 × 540, 30 images par seconde, sans son, 45 s et 3 Mo (3 × 1024 × 1024 octets) au plus. Trois dossiers de version au plus.
- Dossier du lot : `apps/hold/whats-new/0.13.0/`, à renommer si le propriétaire choisit un autre numéro. Le lot ne change pas la version du dépôt.
- Le code repris de Berth et de Ledge garde la notice MIT de `tools/version/release-version.mjs`, avec le dépôt et le commit d'origine.
- Une seule suite lourde à la fois sur la machine : prévenir Plat avant. `cargo` passe par `~/.cache/hold-dev/cargo-slot`, avec `CARGO_BUILD_JOBS=3`.
- Avant chaque commit : les portes de `AGENTS.md` que la tâche touche, `pnpm format:check` sur tout le dépôt compris. `tools/check.sh` en entier à la tâche 8.
- Commits locaux. Ni push, ni pull request, ni merge, ni release sans l'accord explicite de l'utilisateur.

## Avec les autres sessions

- **Otto** (refonte de Paramètres, en maquette) : ce lot passe avant, Otto se rebasera. La ligne d'À propos n'emploie que `label`, `controls` et `hint`, sans mise en page propre.
- **Plat** (vue à plat) : modifie aussi `state/`, `snapshot_fixture.rs` et `tools/render/states.cjs`. Celle des deux branches qui arrive en second se rebase. Le code nouveau vit dans ses propres fichiers pour réduire les conflits.
- Le clip du bastion montre l'écran que la refonte changera : il se tourne en dernier, et se refait avec la refonte si elle passe avant la release.

## Review Focus

1. Un Hold resté caché des jours, puis ouvert par la personne : la page s'ouvre à ce moment-là, une fois. Tâche 2.
2. Une question de copie ou d'agent arrive pendant la lecture : elle passe devant, reçoit le clavier, et le clip se met en pause. Tâche 4.
3. ← → Espace Échap pendant que la page est ouverte : les volets ne bougent pas, et Espace sur « Suivante » n'agit qu'une fois. Tâches 2 et 4.
4. Une version de développement ou une préversion (`0.13.0-beta.1`) : pas de notes d'une version plus haute, pas de panique. Tâche 1.
5. Un clip qui manque ou ne se décode pas : le message prend sa place, sans enchaînement en boucle. Tâche 4.

## Fichiers

| Fichier | Rôle |
|---|---|
| `crates/hold-core/build.rs` (nouveau) | Rassemble les `notes.json` dans `OUT_DIR/whats_new.json` |
| `crates/hold-core/src/whats_new.rs` (nouveau) | Versions, notes embarquées, décision |
| `crates/hold-core/src/state/whats_new.rs`, `whats_new_tests.rs` (nouveaux) | L'état ouvert, sa fermeture, la vue de l'instantané |
| `apps/hold/whats-new/<x.y.z>/` (nouveau) | `notes.json`, clips, images, scénarios |
| `apps/hold/src/views/WhatsNew.tsx`, `lib/whatsNewClips.ts`, `styles/whats-new.css` (nouveaux) | La page, les adresses des clips, le style |
| `apps/hold/src/settings/about.tsx` | Une ligne de plus |
| `tools/whats-new/{check,record}.mjs` (nouveaux) | Vérifier un dossier, filmer un clip |

---

### Task 1: The decision, in hold-core

**Files:** Create `crates/hold-core/src/whats_new.rs`, `crates/hold-core/build.rs`, `apps/hold/whats-new/0.13.0/notes.json`. Modify `crates/hold-core/src/lib.rs`, `crates/hold-core/Cargo.toml` (`serde_json` en `build-dependencies`, version de l'espace de travail).

**Interfaces — Produces:**

```rust
pub struct Version { /* major, minor, patch, pre */ }           // Ord: a prerelease is below its final
impl Version { pub fn parse(text: &str) -> Option<Version> }
pub struct Feature { pub id: String, pub seconds: u32, pub title: String, pub text: String }
pub struct Notes { pub version: String, pub features: Vec<Feature> }   // both Serialize, Deserialize, Clone, PartialEq, camelCase
pub enum Origin { Kept, FirstRun, SetAside, NotKept }
pub struct AtStart { pub show: Vec<Notes>, pub from: Option<String>, pub seen: Option<String> }
pub fn embedded() -> &'static [Notes];                           // newest first
pub fn at_start(all: &[Notes], installed: &str, last_seen: Option<&str>, origin: Origin) -> AtStart;
pub fn latest(all: &[Notes], installed: &str) -> Option<Notes>;
```

`seen` est la valeur à garder tout de suite ; `None`, ne rien changer. `from` n'est rempli que si `show` a plusieurs versions.

- [ ] **Step 1: Write the failing tests** dans `whats_new.rs`. `all` porte les notes 0.13.0, 0.12.0, 0.11.0 :

| Test | installed, last_seen, origin | show ; from ; seen |
|---|---|---|
| `an_update_shows_what_came_since` | 0.13.0, 0.12.0, Kept | [0.13.0] ; None ; None |
| `skipped_versions_come_newest_first` | 0.13.0, 0.11.0, Kept | [0.13.0, 0.12.0] ; Some(0.11.0) ; None |
| `an_update_without_notes_is_marked_seen` | 0.13.1, 0.13.0, Kept | [] ; None ; Some(0.13.1) |
| `settings_from_before_show_the_newest_only` | 0.13.1, None, Kept | [0.13.0] ; None ; None |
| `an_unreadable_version_counts_as_none` | 0.13.0, "demain", Kept | [0.13.0] ; None ; None |
| `a_first_run_shows_nothing` | 0.13.0, None, FirstRun | [] ; None ; Some(0.13.0) |
| `settings_set_aside_show_nothing` | 0.13.0, None, SetAside | [] ; None ; Some(0.13.0) |
| `settings_not_kept_show_nothing` | 0.13.0, None, NotKept | [] ; None ; None |
| `the_same_version_shows_nothing` | 0.13.0, 0.13.0, Kept | [] ; None ; None |
| `an_older_hold_never_lowers_it` | 0.12.0, 0.13.0, Kept | [] ; None ; None |
| `a_prerelease_does_not_show_its_final` | 0.13.0-beta.1, 0.12.0, Kept | [] ; None ; Some(0.13.0-beta.1) |
| `the_final_after_its_prerelease_shows` | 0.13.0, 0.13.0-beta.1, Kept | [0.13.0] ; None ; None |

Et `latest(all, "0.12.5")` rend 0.12.0, `latest(all, "0.10.0")` rend `None` ; `embedded()` est trié, de la plus récente à la plus ancienne, sans version illisible.

- [ ] **Step 2:** `cargo test -p hold-core whats_new` : échec de compilation.
- [ ] **Step 3: Implement.** Reprendre `Version` de `crates/berth-core/src/whats_new.rs` (Berth). `build.rs` lit `../../apps/hold/whats-new/*/notes.json`, échoue en nommant le fichier si l'un est illisible, écrit un seul tableau JSON, et déclare `rerun-if-changed` sur le dossier ; `embedded()` le lit une fois par `include_str!` et `LazyLock`. `notes.json` 0.13.0 : les deux nouveautés de la maquette, `comparer` puis `bastion`, avec leurs textes et `seconds` provisoires 13 et 20.
- [ ] **Step 4:** même commande : tout passe.
- [ ] **Step 5:** `git commit -m "feat(core): decide which release notes to show at start"`

### Task 2: The state, the settings and the snapshot

**Files:** Create `crates/hold-core/src/state/whats_new.rs`, `whats_new_tests.rs`. Modify `settings/schema.rs`, `state/mod.rs`, `state/intents.rs`, `snapshot.rs`, `tests/snapshot_fixture.rs` et ses fixtures, `apps/hold/src/lib/snapshot.ts`, `snapshotGuards.ts`.

**Interfaces — Consumes:** tâche 1. **Produces:**

```rust
// Settings, absent when None; anything but a string reads as None
pub last_seen_version: Option<String>,                            // "lastSeenVersion"
impl Core {
    pub fn whats_new_from(&mut self, all: &[Notes], installed: &str, origin: Origin); // before start()
    pub fn whats_new_close(&mut self, keep: bool) -> Effects;     // keep: « Ne plus afficher » checked
}
pub struct WhatsNewView { pub open: Option<WhatsNewOpen>, pub latest: Option<Notes> }   // Snapshot::whats_new
pub struct WhatsNewOpen { pub from: Option<String>, pub notes: Vec<Notes> }
```

- [ ] **Step 1: Write the failing tests** (`whats_new_tests.rs`), avec un `Core` dont les réglages ont `last_seen_version` 0.12.0 et l'installée 0.13.0 :
  - `nothing_opens_before_the_window` : après `whats_new_from`, sans `start()`, `snapshot().whats_new.open` est `None` et `settings().last_seen_version` vaut encore 0.12.0.
  - `the_start_opens_it_once` : après `start()`, `open` porte 0.13.0 ; un second `start()` après la fermeture ne le rouvre pas.
  - `a_first_run_is_marked_even_hidden` : `FirstRun` sans `start()`, `settings().last_seen_version` vaut 0.13.0.
  - `closing_keeps_the_version` : `whats_new_close(true)`, `open` est `None` et la valeur gardée est 0.13.0.
  - `closing_unchecked_shows_it_again` : `whats_new_close(false)`, `open` est `None` et la valeur reste 0.12.0.
  - `closing_twice_changes_nothing` : second appel sans effet.
  - `no_key_reaches_the_panes` : page ouverte, `act(Action::OtherPane, 10, 1)` laisse `active_pane` inchangé.
  - Dans `schema.rs` : champ absent, `null` ou `12` se lisent `None` ; `version` écrite reste 3 ; `None` n'écrit pas de champ.
- [ ] **Step 2:** `cargo test -p hold-core` : ces tests échouent.
- [ ] **Step 3: Implement.** La décision est prise dans `whats_new_from` (qui garde `seen` aussitôt pour `FirstRun` et `SetAside`) ; `show`, et `seen` pour `Kept`, n'entrent en vigueur qu'au premier `start()`. `Core::act` s'arrête tant que `open` est rempli, avec les autres fenêtres. Les fixtures se régénèrent par `HOLD_BLESS`, et le diff se relit.
- [ ] **Step 4:** `cargo test -p hold-core -p hold-engine` (les tests du hub passent par les intentions), `pnpm -r exec tsc --noEmit`, `pnpm -r test` : tout passe.
- [ ] **Step 5:** `git commit -m "feat(core): keep the last version whose news were seen"`

### Task 3: The app: start, command, content policy

**Files:** Modify `apps/hold/src-tauri/src/app.rs`, `main.rs`, `build.rs`, `tauri.conf.json`, `capabilities/main.json`, `apps/hold/src/lib/ipc.ts`. Create `apps/hold/src-tauri/src/commands/whats_new.rs`, `apps/hold/src/lib/csp.test.ts`.

**Interfaces — Consumes:** tâche 2. **Produces:** commande `whats_new_close(keep: bool)`, `intents.whatsNewClose(keep: boolean): Promise<void>`, champ `Loaded::origin: Origin`.

- [ ] **Step 1: Write the failing test** `csp.test.ts` : dans `tauri.conf.json`, `media-src` de `csp` et de `devCsp` contient `'self'`, `http://hold-view.localhost` et `hold-view:`, et `connect-src` est inchangé.
- [ ] **Step 2:** `pnpm --filter @hold/app exec vitest run src/lib/csp.test.ts` : échec sur `'self'`.
- [ ] **Step 3: Implement.** `load_settings` rend `FirstRun` (fichier absent), `Kept` (lu), `SetAside` (`Recovered`), `NotKept` (tout le reste). `setup` appelle `whats_new_from(whats_new::embedded(), env!("CARGO_PKG_VERSION"), origin)` juste après `Core::new`, avant tout `start()`, `--background` compris. La commande n'est permise qu'à la fenêtre principale. Étendre les tests de `load_settings` de `app.rs` aux quatre origines.
- [ ] **Step 4:** le test passe ; `tools/check-msvc.sh` passe. Les tests de `app.rs` ne s'exécutent que sous Windows (`tools/win/hold-build cargo test -p hold`) : sinon, le dire.
- [ ] **Step 5:** `git commit -m "feat(app): open the news at an ordinary start only"`

### Task 4: The page

**Files:** Create `apps/hold/src/views/WhatsNew.tsx`, `WhatsNew.test.tsx`, `apps/hold/src/lib/whatsNewClips.ts`, `apps/hold/src/styles/whats-new.css`. Modify `apps/hold/src/App.tsx`, `App.test.tsx`, le point d'entrée des styles.

**Interfaces — Consumes:** `WhatsNewOpen`, `Notes`, `intents.whatsNewClose`. **Produces:**

```ts
export function clipOf(version: string, id: string): { video?: string; poster?: string }
export function WhatsNew(props: { notes: Notes[]; from?: string; again?: boolean; behind: boolean; onClose: (keep: boolean) => void }): JSX.Element
```

`again` : rouverte depuis À propos, sans la case. `behind` : une autre question est devant.

- [ ] **Step 1: Write the failing tests** (`HTMLMediaElement.play` et `pause` remplacés) :
  - titre « Quoi de neuf dans Hold 0.13.0 » et « 2 nouveautés · 0:33 » ; à deux versions, « Quoi de neuf dans Hold » et « Vous passez de la 0.11.0 à la 0.13.0 · … » ; à une nouveauté, « Une nouveauté · 0:11 », sans liste, avec « Fermer ».
  - `ended` passe au clip suivant, et marque ✓ celui qu'on quitte ; sur le dernier, il ne se passe rien.
  - « Précédente » absente sur le premier, « Terminer » sur le dernier, « Passer » ailleurs ; chacun des trois derniers appelle `onClose(true)`, et `onClose(false)` case décochée.
  - ← → changent de clip, Espace lit ou met en pause, Échap ferme ; Espace avec le focus sur « Suivante » n'avance que d'un clip et ne met pas en pause.
  - `prefers-reduced-motion` : `play` n'est pas appelé, « Lire » est là.
  - `error` de la vidéo, ou clip absent de `clipOf` : « La vidéo ne se lit pas » et « Le texte ci-dessous dit l’essentiel. », sans passage au suivant.
  - `behind` à vrai : `pause` appelé, aucune touche traitée, `inert` sur la page.
  - `again` : pas de case.
  - Dans `App.test.tsx` : absente si `whatsNew.open` est `null` ; `behind` quand `dialog`, `ops.question`, une question distante ou l'accord d'un agent est là ; à la fermeture, le focus revient au volet.
- [ ] **Step 2:** `pnpm --filter @hold/app exec vitest run src/views/WhatsNew.test.tsx` : échec.
- [ ] **Step 3: Implement.** `whatsNewClips.ts` : `import.meta.glob("../../whats-new/*/*.{webm,webp}", { eager: true, query: "?url", import: "default" })`. Reprendre le balisage et les règles CSS de la maquette (`.news…`) sous le préfixe `hold-news-`. Fond : `hold-modal-backdrop`. Le focus tourne dans la page. Aucun attribut `style` en HTML ; l'avancement passe par la prop `style` de React.
- [ ] **Step 4:** `pnpm -r exec tsc --noEmit`, `pnpm exec eslint .`, `pnpm -r test` : tout passe.
- [ ] **Step 5:** `git commit -m "feat(app): show each release's news as short clips"`

### Task 5: The line in À propos

**Files:** Modify `apps/hold/src/settings/about.tsx`, `about.test.tsx`, `sections.tsx`, `SettingsWindow.tsx`, `SettingsApp.tsx`.

**Interfaces — Consumes:** `Snapshot.whatsNew.latest`, `WhatsNew`. **Produces:** `SectionContext.news: { latest: Notes | null; open: () => void }`.

- [ ] **Step 1: Write the failing tests** : la ligne « Quoi de neuf » suit « Mises à jour », avec le bouton « Revoir », « Hold 0.13.0 » et les titres joints par « · » ; `latest` à `null`, pas de ligne ; la recherche « nouveautés » la trouve ; « Revoir » ouvre la page avec `again` ; Échap la ferme sans fermer Paramètres et rend le focus à « Revoir » ; `whatsNewClose` n'est jamais appelé.
- [ ] **Step 2:** `pnpm --filter @hold/app exec vitest run src/settings/about.test.tsx` : échec.
- [ ] **Step 3: Implement.** Une ligne `{ id: "news", label: "Quoi de neuf", words: "nouveautés version vidéo", live: true, hint, controls }`, bouton `hold-set-button`, sans CSS de mise en page. L'ouverture est un état local de `SettingsWindow`.
- [ ] **Step 4:** `pnpm -r test` : tout passe.
- [ ] **Step 5:** `git commit -m "feat(settings): reopen the news from the about page"`

### Task 6: The clips and the tool that films them

**Files:** Create `tools/whats-new/record.mjs`, `check.mjs`, `check.test.mjs`, `apps/hold/whats-new/0.13.0/{comparer,bastion}.{story.mjs,webm,webp}`. Modify `tools/render/window.cjs` (exporter le serveur et le faux pont), `tools/render/states.cjs`, `package.json`, `tools/check.sh`, `.github/workflows/ci.yml`, `.gitattributes`.

**Interfaces — Produces:** `checkFolder(dir): string[]` et `checkAll(root): string[]` (problèmes, vide si tout va bien) ; `pnpm whats-new:record <x.y.z> <id>` ; un scénario exporte `default async ({ page, shot, pointer }) => void` et `state`, le nom d'un état de `states.cjs`.

- [ ] **Step 1: Write the failing tests** `check.test.mjs`, dans des dossiers temporaires, un problème nommé par cas : `version` différente du dossier ; aucune nouveauté ; `id` en double ou hors `[a-z0-9-]+` ; titre ou texte vide ; `seconds` hors 1 à 45 ; `.webm` ou `.webp` absent ; `.webm` de plus de 3 Mo ; quatre dossiers ; fichier sans nouveauté. Et `checkAll` du dépôt rend `[]`.
- [ ] **Step 2:** `node --test "tools/whats-new/*.test.mjs"` : échec.
- [ ] **Step 3: Implement** `check.mjs`, ajouté à `check.sh` et `ci.yml` à côté de `tools/version/*.test.mjs`. Porter `apps/site/capture/zz-rec.ts` et `docs/whats-up/frame.ts` de Ledge dans `record.mjs`, sortie VP9 (`-c:v libvpx-vp9 -b:v 0 -crf 34 -pix_fmt yuv420p -an`), légendes en Geist, image `.webp` de la première vue ; l'outil écrit `seconds` dans `notes.json`. `*.webm` et `*.webp` binaires.
- [ ] **Step 4: Film** `comparer`, puis `bastion`, dans les vues construites (`pnpm --filter @hold/app build`), avec les étapes et les légendes de la maquette. Regarder chaque clip en entier : légendes lisibles, pointeur dans le cadre, aucun nom réel.
- [ ] **Step 5:** le test passe ; rendre la page ouverte par `tools/render/window.cjs` en sombre et en clair, et la comparer à la maquette ; dans Chromium, un clip se lit jusqu'au bout.
- [ ] **Step 6:** `git commit -m "feat: film the first two news clips"`

### Task 7: The release asks for the news

**Files:** Modify `tools/version/release-version.mjs`, `version.test.mjs`, `AGENTS.md`, `CONTRIBUTING.md`.

**Interfaces — Consumes:** `checkFolder`.

- [ ] **Step 1: Write the failing tests** : version finale, un `feat:` (ou `feat(x):`, `feat!:`) depuis la dernière finale, pas de dossier : code 1, `release-version: 0.13.0 has new features but no apps/hold/whats-new/0.13.0.`, aucun fichier écrit ; avec le dossier valide : 0 ; dossier invalide : 1 et le problème nommé ; avec `--no-notes` : 0 ; corrections seules : 0 ; préversion : 0 ; `--no-notes` sans version : 2 et l'usage.
- [ ] **Step 2:** `node --test "tools/version/*.test.mjs"` : échec.
- [ ] **Step 3: Implement.** Usage : `pnpm release-version <x.y.z> [--no-notes] | --check`. Le contrôle vient après la lecture des sujets et avant toute écriture. `AGENTS.md` et `CONTRIBUTING.md` : une fonctionnalité visible apporte son clip dans sa pull request, dans le dossier de la prochaine version ; comment le filmer ; pas de clip pour une correction ; données inventées ; trois dossiers au plus.
- [ ] **Step 4:** même commande : tout passe ; `pnpm release-version --check` rend 0.
- [ ] **Step 5:** `git commit -m "feat(release): refuse a release whose features have no clip"`

### Task 8: The installed app, and the whole gate

**Files:** Modify `tools/smoke/smoke.ps1`, `docs/features.md`, la spec (état).

- [ ] **Step 1:** ajouter `lastSeenVersion = '999.0.0'` aux réglages que `smoke.ps1` écrit, pour que la page ne prenne pas le clavier des autres étapes. Vérifier les autres départs du script : un premier lancement n'a pas de réglages et n'ouvre rien.
- [ ] **Step 2:** ajouter l'étape `the news open once and their clip plays` : réglages sans `lastSeenVersion`, démarrage ; la page est là ; `video.currentTime` avance entre deux lectures et `video.error` est nul ; Échap ; `settings.json` porte la version installée ; au second démarrage, pas de page. Si aucun dossier de notes n'est inférieur ou égal à la version construite, l'étape le dit et ne vérifie que l'absence de la page.
- [ ] **Step 3:** analyser le script sous `pwsh` 7 et PowerShell 5.1.
- [ ] **Step 4:** prévenir Plat, puis `tools/check.sh` en entier. Noter ce qui n'a pas pu être lancé.
- [ ] **Step 5:** `git commit -m "test(smoke): check the news on the installed app"`
- [ ] **Step 6:** revue de toute la branche par une session neuve, corrections, puis compte rendu à l'utilisateur.

## Ce que ce plan ne prouve pas sous Linux

La lecture et l'avance dans un clip sous WebView2 avec la CSP de production, le démarrage caché puis ouvert, le focus réel et la version installée. L'étape de `smoke.ps1` en prouve une partie, mais ne tourne que dans la CI, après un push que l'utilisateur doit autoriser. Le reste s'essaie sur un Hold de développement sous Windows, ou est annoncé comme non vérifié.
