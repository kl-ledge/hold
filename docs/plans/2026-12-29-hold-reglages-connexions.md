# Paramètres et connexions : plan de réalisation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**But :** ranger les réglages par familles et en blocs, montrer les connexions dans une liste à dossiers et sous-dossiers, chacune avec sa page, et régler le bastion dans un seul champ.

**Architecture :** Rust garde les dossiers sous forme de chemins (`Travail/Serveurs`) dans les clés actuelles, toujours rangés dans l'ordre d'affichage, et décide seul des noms, des déplacements et des fusions. Les vues dessinent l'instantané : `connections.tsx` ne garde que la navigation et le brouillon, la liste et la fiche passent dans leurs propres fichiers.

**Outils :** Rust, Tauri, React, Vitest, Testing Library. Aucune dépendance nouvelle.

**Spec :** [`docs/specs/2026-12-29-hold-reglages-connexions-design.md`](../specs/2026-12-29-hold-reglages-connexions-design.md). Maquette : [`docs/mockups/reglages-connexions/index.html`](../mockups/reglages-connexions/index.html).

**Livraison :** deux PR. La première, tâches 1 et 2 (réglages), sert seule. La seconde, tâches 3 à 12 (connexions). Se rebaser sur `origin/main` avant chacune : « Quoi de neuf » touche aussi `schema.rs`, `sections.tsx`, `SettingsWindow.tsx` et `about.tsx`, « Vue à plat » touche `states.cjs`.

## Global Constraints

- Lire `AGENTS.md` d'abord. Code et commentaires en anglais, textes montrés en français, sujets de commit conventionnels, en anglais, sous 72 caractères.
- Dépôt public : aucun nom réel. Hôtes `*.exemple.fr` ou `*.exemple.lan`, adresses `192.0.2.x`, `198.51.100.x`, `203.0.113.x`. Relire le diff avant chaque commit.
- Les textes sont ceux de la spec, au mot près ; ce qu'elle ne cite pas garde son texte actuel.
- `SETTINGS_VERSION` ne change pas. Les clés `group`, `connectionGroups` et `bastionsFolded` gardent leur nom.
- Aucune connexion ni aucun secret perdu, quel que soit le geste sur un dossier.
- Jamais de connexion directe quand un bastion est choisi, disparu, ou tapé sans être choisi.
- Les règles des tests actuels restent. Un test ne change que pour la disposition, le vocabulaire (« groupe » devient « dossier ») ou une règle que la spec nomme ; jamais supprimé sans que son remplaçant soit dit dans le commit.
- Aucune dépendance nouvelle. Fenêtre minimale : 720 × 420.

## Review Focus

1. Un `settings.json` d'aujourd'hui avec des groupes `Travail`, `travail / Prod` et `//` : rien n'est perdu, `Travail/Prod` est rangé sous `Travail`. Tâche 3.
2. Alt ↓ ou un dépôt pendant que le filtre cache des lignes : la connexion prend sa place par rapport aux lignes visées, pas à un numéro de la liste filtrée. Tâche 8.
3. Un dossier renommé ou supprimé ailleurs (fichier modifié à la main) pendant que son nom s'édite ou que son menu est ouvert : rien ne casse, l'édition se ferme. Tâche 8.
4. Une adresse de bastion IPv6 ou avec un port (`alice@[2001:db8::1]:2222`) tapée dans le champ : le bastion est créé avec un nom permis. Tâches 4 et 10.
5. Un texte de bastion tapé sans être choisi, puis « Appliquer » ou « Ouvrir dans le volet » cliqué aussitôt : rien ne part en direct, le champ montre le refus. Tâche 10.

## Fichiers

| Fichier | Rôle |
|---|---|
| `crates/hold-core/src/remote/folders.rs` (nouveau) | Chemins de dossiers : nettoyer, ajouter, renommer, déplacer, retirer. Aucune connaissance des connexions |
| `crates/hold-core/src/remote/folders_tests.rs` (nouveau) | Ses tests |
| `apps/hold/src/settings/navIcons.tsx` (nouveau) | L'icône de chaque rubrique |
| `apps/hold/src/lib/folders.ts` (nouveau) | Dessiner un chemin et découper la liste en blocs, pour Paramètres, la barre latérale et la fenêtre des lecteurs |
| `apps/hold/src/settings/connectionDraft.ts` (nouveau, extrait) | Brouillon : lire, composer, envoyer une adresse |
| `apps/hold/src/settings/connectionForm.tsx` (nouveau, extrait) | Les champs de chaque type |
| `apps/hold/src/settings/connectionList.tsx` (nouveau) | La liste, les blocs, le menu et le glisser-déposer |
| `apps/hold/src/settings/connections.tsx` | Page montrée, brouillon, enregistrer, quitter |
| `apps/hold/src/settings/combo.tsx` (nouveau) | Champ de texte avec une liste de propositions, pour « Dossier » et « Bastion » |
| `apps/hold/src/settings/via.tsx` | `useRoute`, et `BastionField` à la place de `ViaField` |
| `apps/hold/src/settings/bastions.tsx` | L'onglet et la page d'un bastion |

**« La porte »**, en fin de chaque tâche. Une seule suite lourde à la fois sur ce PC :

```bash
cargo fmt --all -- --check
cargo test -p hold-core -p hold-engine -p hold-remote && cargo clippy -p hold-core -p hold-engine -p hold-remote --all-targets -- -D warnings
pnpm -r exec tsc --noEmit && pnpm exec eslint . && pnpm format:check && pnpm -r test
```

Les lignes Rust seulement si du Rust a changé. Ajouter `tools/check-msvc.sh` dès qu'un fichier de `apps/hold/src-tauri` ou une signature qu'il utilise change.

**« Le rendu »** : `pnpm --filter @hold/app build`, puis `node tools/render/window.cjs <dossier hors du dépôt> dark <état>` et `light`. Comparer à la maquette à l'œil et corriger ce qui diffère.

---

## PR 1 : les réglages

### Task 1 : Les rubriques par familles

**Files:**
- Create: `apps/hold/src/settings/navIcons.tsx`
- Modify: `apps/hold/src/settings/sections.tsx:73-90,776-800`, `apps/hold/src/settings/SettingsWindow.tsx:415-448`, `apps/hold/src/styles/settings.css` (`.hold-set-nav`)
- Test: `apps/hold/src/settings/SettingsWindow.test.tsx:66-110`

**Interfaces:**
- Produces: `export type SectionFamily = "Apparence" | "Fichiers" | "Réseau" | "Clavier" | "Hold"` et `Section.family: SectionFamily | null` dans `sections.tsx` ; `export function NavIcon({ id }: { id: SectionId })` dans `navIcons.tsx`. `SECTIONS` est dans l'ordre de la spec, `SFTP_SECTIONS` ne change pas.

- [ ] **Step 1 : écrire les tests qui échouent.** Dans le test « the window opens on Général », attendre cet ordre des `[data-section]` : Général, Affichage, Barre latérale, Volets et onglets, Favoris, Copies, Recherche et index, Archives, Visionneuse, Connexions, Raccourcis clavier, Ligne de commande, À propos. Ajouter :

```tsx
test("the sections stand by family, Général first without one; ↓ skips the titles", () => {
  render(<SettingsWindow settings={settings} theme={theme} offered={["smb", "sftp"]} keptOld={[]} unsent={[]} />);
  const nav = screen.getByRole("navigation", { name: "Rubriques des paramètres" });
  expect([...nav.querySelectorAll(".hold-set-nav-family")].map((f) => f.textContent)).toEqual(["Apparence", "Fichiers", "Réseau", "Clavier", "Hold"]);
  const network = within(nav).getByRole("group", { name: "Réseau" });
  expect([...network.querySelectorAll(".hold-set-nav-name")].map((n) => n.textContent)).toEqual(["Connexions", "Modifications non renvoyées", "Anciens fichiers gardés"]);
  fireEvent.keyDown(nav.querySelector('[data-section="general"]')!, { key: "ArrowDown" });
  expect(document.activeElement?.getAttribute("data-section")).toBe("display");
});
```

- [ ] **Step 2 : les voir échouer.** `pnpm --filter @hold/app test SettingsWindow`. Attendu : l'ordre actuel, et aucun `.hold-set-nav-family`.
- [ ] **Step 3 : ajouter `family` à chaque rubrique, réordonner `SECTIONS`, dessiner la colonne.** Une famille est un `role="group"` avec `aria-labelledby` ; son titre n'est pas un bouton. Les tracés de `NavIcon` et les mesures viennent de la maquette : colonne 252 px, rubriques de 30 px, défilement vertical, la recherche fixe en haut. Une famille dont aucune rubrique n'est offerte n'a pas de titre. Compteurs, `data-unfound` et `data-section` restent.
- [ ] **Step 4 : les voir passer**, puis la porte.
- [ ] **Step 5 : commit** `feat: group the settings sections by family`

### Task 2 : Les réglages en blocs

**Files:**
- Modify: `apps/hold/src/settings/sections.tsx:46-63` et ses lignes, `apps/hold/src/settings/favorites.tsx`, `more.tsx` et `sidebar.tsx` (là où leurs lignes sont définies), `apps/hold/src/settings/SettingsWindow.tsx:770-790`, `apps/hold/src/styles/settings.css`, `tools/render/states.cjs`
- Test: `apps/hold/src/settings/SettingsWindow.test.tsx`

**Interfaces:**
- Consumes: les rubriques de la tâche 1.
- Produces: `Row.tall?: boolean` : libellé au-dessus, contenu sur toute la largeur du bloc. `Row.wide` garde son sens. Classes : `.hold-set-block` (titre et bloc), `.hold-set-card` (le bloc arrondi), `data-tall` sur `.hold-set-row`.

- [ ] **Step 1 : écrire les tests qui échouent.** Une table `[rubrique, [lignes hautes]]` : `display` → `columns`, `colorRules` ; `sidebar` → `sidebarSections` ; `favorites` → `favorites` ; `search` → `indexDrives`, `indexExcluded` ; `viewer` → `editor` (utiliser les `SectionId` réels) ; `general`, `panes`, `copies`, `archives`, `commandLine` → aucune. Pour chaque rubrique : `[...container.querySelectorAll('.hold-set-row[data-tall]')].map((r) => r.dataset.row)` égale la liste, et toute `.hold-set-row` est dans une `.hold-set-card`.
- [ ] **Step 2 : les voir échouer.**
- [ ] **Step 3 : poser `tall` et les blocs, écrire le CSS.** Mesures : page centrée de 820 px au plus, titres de groupe 14 px semi-gras en casse normale, aucun filet sous l'en-tête, bloc arrondi 12 px (`--at-card`, `--at-line`), ligne de 52 px au moins, marges 10 px et 16 px, commande et phrase alignées à droite. Raccourcis clavier, Modifications non renvoyées et Anciens fichiers gardés gardent toute la largeur, titre aligné à gauche.
- [ ] **Step 4 : reprendre les règles étroites.** Sous 1040 px : une colonne, sauf une ligne qui n'a qu'un interrupteur. Sous 840 px : colonne de 184 px, marges de 20 px. Sous 560 px de haut : la page entière défile dans `.hold-set-scroll`.
- [ ] **Step 5 : le rendu** de chaque rubrique, en sombre et en clair, à 1280, puis Général, Affichage et Barre latérale à 1000, 760 et 720 × 420. Rien ne déborde, aucun texte coupé sans `title`. Les états de `states.cjs` qui visent un sélecteur changé sont adaptés.
- [ ] **Step 6 : la porte**, mettre à jour la ligne des réglages de `docs/features.md`, puis commit `feat: lay the settings out in cards`

---

## PR 2 : les connexions

### Task 3 : Les dossiers dans Rust

**Files:**
- Create: `crates/hold-core/src/remote/folders.rs`, `crates/hold-core/src/remote/folders_tests.rs`
- Modify: `crates/hold-core/src/remote/book.rs:69-111,260-345,425-520`, `crates/hold-core/src/remote/mod.rs`
- Test: `crates/hold-core/src/remote/book_tests.rs:201-262`

**Interfaces:**
- Produces, dans `folders.rs` :

```rust
/// The folders of the connections, as paths (`Travail/Serveurs`): every parent is in the list,
/// a parent comes before its children, siblings in the order they were made.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Folders(Vec<String>);

impl Folders {
    pub fn all(&self) -> &[String];
    /// Adds `path` and its missing parents; its spelling as kept. `None`: no name in it.
    pub fn add(&mut self, path: &str) -> Option<String>;
    /// « Nouveau dossier » in `parent`, numbered when taken. An unknown parent: at the root.
    pub fn create(&mut self, parent: Option<&str>) -> String;
    pub fn rename(&mut self, path: &str, name: &str) -> Result<Moved, FieldError>;
    /// `None` when refused: unknown, into itself or a folder inside it, or already there.
    pub fn move_into(&mut self, path: &str, parent: Option<&str>) -> Option<Moved>;
    /// Its folders go up to its parent, merged with those of the same name there.
    pub fn remove(&mut self, path: &str) -> Moved;
}

/// Where each folder went. `None`: out of any folder.
pub struct Moved(Vec<(String, Option<String>)>);
impl Moved {
    pub fn of(&self, path: &str) -> Option<Option<&str>>;
}
```

- Produces, sur `Book` : `folder_create(&mut self, parent: Option<&str>) -> String`, `folder_rename(&mut self, path: &str, name: &str) -> Result<String, FieldError>` (le nouveau chemin), `folder_move(&mut self, path: &str, parent: Option<&str>) -> Option<String>`, `folder_remove(&mut self, path: &str)`. `groups() -> &[String]`, `displayed()` et `place()` gardent leur signature. `add_group`, `rename_group`, `remove_group`, `add_group_name` et `check_group` disparaissent.

- [ ] **Step 1 : écrire les tests qui échouent** dans `folders_tests.rs` :

```rust
fn folders(paths: &[&str]) -> Folders {
    let mut f = Folders::default();
    for p in paths { f.add(p); }
    f
}

#[test]
fn a_path_brings_its_parents_and_keeps_the_spelling_known() {
    let mut f = folders(&["Travail", " travail / Prod ", "Perso", "Travail//Dev/"]);
    assert_eq!(f.all(), ["Travail", "Travail/Prod", "Travail/Dev", "Perso"]);
    assert_eq!(f.add("TRAVAIL/prod"), Some("Travail/Prod".into()));
    assert_eq!(f.add(" // "), None);
    assert_eq!(folders(&["A/B/C"]).all(), ["A", "A/B", "A/B/C"]);
}

#[test]
fn a_new_folder_is_last_in_its_parent_and_numbered() {
    let mut f = folders(&["A", "A/x", "B"]);
    assert_eq!(f.create(Some("A")), "A/Nouveau dossier");
    assert_eq!(f.create(Some("A")), "A/Nouveau dossier (2)");
    assert_eq!(f.create(None), "Nouveau dossier");
    assert_eq!(f.create(Some("gone")), "Nouveau dossier (2)");
    assert_eq!(f.all()[..5], ["A", "A/x", "A/Nouveau dossier", "A/Nouveau dossier (2)", "B"]);
}

#[test]
fn renaming_carries_what_is_inside_and_refuses_with_the_spec_texts() {
    let mut f = folders(&["A", "A/x", "AB", "B"]);
    let moved = f.rename("A", "Clients").unwrap();
    assert_eq!(f.all(), ["Clients", "Clients/x", "AB", "B"]);
    assert_eq!(moved.of("A/x"), Some(Some("Clients/x")));
    assert_eq!(moved.of("AB"), None);
    let refused = |f: &mut Folders, n: &str| f.rename("Clients", n).unwrap_err().text;
    assert_eq!(refused(&mut f, " "), "Indiquez un nom.");
    assert_eq!(refused(&mut f, "a/b"), "Un nom de dossier ne peut pas contenir /.");
    assert_eq!(refused(&mut f, "b"), "Un dossier porte déjà ce nom.");
    assert!(f.rename("Clients", "CLIENTS").is_ok(), "its own name, another case");
}

#[test]
fn moving_numbers_a_name_taken_and_never_goes_inside_itself() {
    let mut f = folders(&["A", "A/x", "A/x/y", "B", "B/X"]);
    assert!(f.move_into("A", Some("A/x")).is_none());
    assert!(f.move_into("A", Some("A")).is_none());
    assert!(f.move_into("A/x", Some("A")).is_none(), "already there");
    let moved = f.move_into("A/x", Some("B")).unwrap();
    assert_eq!(moved.of("A/x/y"), Some(Some("B/x (2)/y")));
    assert_eq!(f.all(), ["A", "B", "B/X", "B/x (2)", "B/x (2)/y"]);
}

#[test]
fn removing_sends_what_is_inside_up_and_merges_namesakes() {
    let mut f = folders(&["A", "A/x", "A/x/y", "x", "x/z"]);
    let moved = f.remove("A");
    assert_eq!(f.all(), ["x", "x/y", "x/z"]);
    assert_eq!(moved.of("A"), Some(None));
    assert_eq!(moved.of("A/x/y"), Some(Some("x/y")));
}
```

- [ ] **Step 2 : dans `book_tests.rs`**, garder de `arranging_and_groups` ce qui touche `move_by`, `place` et `displayed`, et ajouter :

```rust
#[test]
fn folders_never_lose_a_connection() {
    let mut book = Book::default();
    let mut c = sftp("a", "h", "u");
    c.group = Some("travail/Prod".into());
    let a = book.create(c).unwrap();
    assert_eq!(book.groups(), ["travail", "travail/Prod"]);
    assert_eq!(book.folder_rename("travail", "Bureau").unwrap(), "Bureau");
    assert_eq!(book.find(a).unwrap().group.as_deref(), Some("Bureau/Prod"));
    book.folder_remove("Bureau/Prod");
    assert_eq!(book.find(a).unwrap().group.as_deref(), Some("Bureau"));
    book.folder_remove("Bureau");
    assert_eq!(book.find(a).unwrap().group, None);
    assert!(book.groups().is_empty());
}

#[test]
fn todays_groups_are_read_as_paths() {
    let settings = Settings {
        connection_groups: json!(["Travail", "travail / Prod", "//", "Vide"]),
        connections: json!([
            {"id": "c1", "kind": "sftp", "name": "a", "host": "h", "user": "u", "group": "TRAVAIL/prod"},
            {"id": "c2", "kind": "sftp", "name": "b", "host": "h", "user": "u", "group": " / "}
        ]),
        ..Settings::default()
    };
    let book = Book::read(&settings);
    assert_eq!(book.groups(), ["Travail", "Travail/Prod", "Vide"]);
    let group = |i: usize| book.connections()[i].group.as_deref();
    assert_eq!((group(0), group(1)), (Some("Travail/Prod"), None));
}
```

- [ ] **Step 3 : les voir échouer.** `cargo test -p hold-core remote::`. Attendu : `folders` et `folder_rename` inconnus.
- [ ] **Step 4 : écrire `folders.rs`, puis brancher `Book`.** Tout changement refait la liste en ajoutant les chemins un par un dans leur ordre : `add` place un chemin après le dernier descendant de son parent, ce qui garde l'ordre et fusionne. Une seule fonction de `Book` applique `Moved` aux connexions. `read`, `create`, `apply` et `place` écrivent toujours dans `group` le chemin rendu par `add`.
- [ ] **Step 5 : les voir passer**, puis la porte.
- [ ] **Step 6 : commit** `feat: keep connection folders as nested paths`

### Task 4 : Les commandes et l'instantané

**Files:**
- Modify: `crates/hold-core/src/state/connections.rs:572-605`, `crates/hold-core/src/state/bastions.rs:36-50,264-272,365`, `crates/hold-core/src/remote/bastion.rs`, `crates/hold-core/tests/fixtures/bastions.json`, `apps/hold/src-tauri/src/commands/remote.rs:213-257`, `apps/hold/src-tauri/src/commands/bastions.rs`, `apps/hold/src-tauri/src/main.rs:91-95`, `apps/hold/src/lib/ipc.ts:164-194`, `apps/hold/src/lib/snapshot.ts`, `apps/hold/src/lib/snapshotGuards.ts:280`, `apps/hold/src/settings/connections.tsx` (appels), les objets `BastionView` des tests
- Test: `crates/hold-core/src/state/connection_tests.rs:367-393`, les tests de `state/bastions.rs`, `apps/hold/src/lib/snapshot.test.ts`

**Interfaces:**
- Consumes: `Book::folder_*` de la tâche 3.
- Produces, Rust : `Core::connection_folder_create(Option<&str>) -> String`, `connection_folder_rename(&str, &str) -> Result<String, String>`, `connection_folder_move(&str, Option<&str>) -> Option<String>`, `connection_folder_remove(&str)`, `bastion_create_from(&mut self, address: &str) -> BastionAnswer`, et `BastionView.auth: SftpAuth` (sérialisé `"agent" | "key" | "password"`).
- Produces, `ipc.ts` :

```ts
connectionFolderCreate: (parent: string | null) => Promise<string>
connectionFolderRename: (path: string, name: string) => Promise<string> // rejects with the refusal
connectionFolderMove: (path: string, parent: string | null) => Promise<string | null>
connectionFolderRemove: (path: string) => Promise<void>
bastionCreateFrom: (address: string) => Promise<BastionAnswer | null>
```

  Les trois `connectionGroup*` disparaissent. `BastionView.auth: SshAuth`.

- [ ] **Step 1 : écrire les tests qui échouent.** Adapter `groups_and_order_follow_the_intents` aux quatre commandes. Pour les bastions :

```rust
#[test]
fn a_bastion_made_from_its_address_alone_gets_a_free_and_allowed_name() {
    let (mut core, _) = core_with(Settings::default());
    for (address, name) in [
        ("alice@192.0.2.8", "192.0.2.8"),
        ("bob@192.0.2.8", "192.0.2.8 (2)"),
        ("alice@[2001:db8::1]:2222", "2001-db8--1"),
    ] {
        let answer = core.bastion_create_from(address);
        assert!(answer.refusals.is_empty(), "{address}");
        let made = core.snapshot().connections.bastions.pop().unwrap();
        assert_eq!((made.name.as_str(), made.auth), (name, SftpAuth::Agent));
        assert_eq!(answer.id, Some(made.id));
    }
    let refused = core.bastion_create_from("alice@");
    assert!(refused.id.is_none() && !refused.refusals.is_empty());
}
```

- [ ] **Step 2 : les voir échouer.**
- [ ] **Step 3 : écrire les commandes.** `bastion_create_from` passe par `mended_name`, qui remplace `/ : @` et numérote, puis par `bastion_create`, avec l'agent SSH. Les commandes Tauri suivent `connection_group_add` : elles répondent une fois les réglages écrits. Refusées tant que `settings.json` ne se lit pas, comme les commandes actuelles. Dans `connections.tsx`, l'ancien écran appelle les nouvelles commandes, sans autre changement.
- [ ] **Step 4 : les voir passer**, la porte et `tools/check-msvc.sh`.
- [ ] **Step 5 : commit** `feat: add connection folder and quick bastion commands`

### Task 5 : La fenêtre des lecteurs et la barre latérale

**Files:**
- Create: `apps/hold/src/lib/folders.ts`, `apps/hold/src/lib/folders.test.ts`
- Modify: `apps/hold/src/views/DrivesMenu.tsx:315-325`, `apps/hold/src/views/Sidebar.tsx:339-358`
- Test: `apps/hold/src/views/DrivesMenu.test.tsx:293`, `apps/hold/src/views/Sidebar.test.tsx:460`

**Interfaces:**
- Produces, dans `folders.ts` :

```ts
export const folderName: (path: string) => string; // "Travail/Prod" → "Prod"
export const parentOf: (path: string) => string | null; // → "Travail"
export const shownPath: (path: string) => string; // → "Travail / Prod"
/** Whether `path` is `folder` or inside it. */
export const isWithin: (path: string, folder: string) => boolean;
export interface FolderBlock<C> { path: string | null; rows: C[] }
/** One block a folder: those that hold connections, and the empty ones without a subfolder. The root first, only with rows. */
export function blocksOf<C extends { group: string | null }>(list: readonly C[], folders: readonly string[]): FolderBlock<C>[];
```

- [ ] **Step 1 : écrire les tests qui échouent.** `folders.test.ts` :

```ts
const at = (id: string, group: string | null) => ({ id, group });
test("a folder of folders has no block, an empty one has", () => {
  const list = [at("1", null), at("2", "Travail/Prod"), at("3", "Perso")];
  const blocks = blocksOf(list, ["Travail", "Travail/Prod", "Travail/Vide", "Perso"]);
  expect(blocks.map((b) => [b.path, b.rows.map((r) => r.id)])).toEqual([
    [null, ["1"]], ["Travail/Prod", ["2"]], ["Travail/Vide", []], ["Perso", ["3"]],
  ]);
});
test("a name that only starts alike is not inside", () => {
  expect(isWithin("Travaux", "Travail")).toBe(false);
  expect(isWithin("Travail2/x", "Travail")).toBe(false);
  expect(isWithin("Travail/x", "Travail")).toBe(true);
});
```

  Fenêtre des lecteurs : une connexion de groupe `Travail/Serveurs` a pour titre « Travail / Serveurs ». Barre latérale : `depot` dans `Travail`, `api` dans `Travail/Prod`, `nas` dans `Perso/Maison` donnent les lignes `Travail`, `depot`, `Prod`, `api`, `Perso`, `Maison`, `nas` aux retraits 8, 26, 26, 44, 8, 26, 44 px ; `Travail` replié ne laisse que sa ligne, allumée quand `api` est ouverte.
- [ ] **Step 2 : les voir échouer**, puis **Step 3 : écrire `folders.ts` et les deux vues**. La barre garde le repli par chemin, pour la session.
- [ ] **Step 4 : les voir passer**, la porte, puis commit `feat: show nested connection folders outside the settings`

### Task 6 : Découper `connections.tsx`

**Files:**
- Create: `apps/hold/src/settings/connectionDraft.ts`, `apps/hold/src/settings/connectionForm.tsx`
- Modify: `apps/hold/src/settings/connections.tsx`, les imports de ses tests

**Interfaces:**
- Produces: `connectionDraft.ts` reçoit `Draft` et toutes les fonctions pures des lignes 91 à 495 (`smbName` à `sent`) ; `connectionForm.tsx` reçoit `ConnectionForm`, `S3Fields`, `SftpFields`, `FtpFields` et leurs textes. Noms et signatures inchangés.

- [ ] **Step 1 : déplacer, sans rien réécrire.**
- [ ] **Step 2 : la porte.** Attendu : les mêmes tests, au même nombre, tous verts.
- [ ] **Step 3 : commit** `refactor: split the connection form out of its section`

### Task 7 : La liste et la page

**Files:**
- Create: `apps/hold/src/settings/connectionList.tsx`
- Modify: `apps/hold/src/settings/connections.tsx`, `apps/hold/src/settings/SettingsWindow.tsx` (en-tête, Échap), `apps/hold/src/styles/settings.css`
- Test: `apps/hold/src/settings/connections.test.tsx`

**Interfaces:**
- Consumes: `blocksOf`, `shownPath` (tâche 5).
- Produces:

```ts
export type Page =
  | { at: "list"; tab: "connections" | "bastions" }
  | { at: "type"; folder: string | null }
  | { at: "connection"; id: string | null } // null: a new one
  | { at: "bastion"; id: string };
export function ConnectionList(props: {
  connections: ConnectionsView; filter: string; folded: ReadonlySet<string>; locked: boolean;
  focus: string | null; // the row the keyboard comes back to
  onFilter: (text: string) => void; onFold: (path: string) => void;
  onOpen: (id: string) => void; onNew: (folder: string | null) => void;
}): JSX.Element;
```

- [ ] **Step 1 : écrire les tests qui échouent**, un par règle :
  - la section s'ouvre sur la liste, sans formulaire ; un clic sur une ligne ouvre sa page, dont le titre est son nom ;
  - ↓ passe à la ligne suivante sans ouvrir, Entrée ouvre ;
  - « ‹ Connexions » revient avec le même filtre, les mêmes replis, et le clavier sur la ligne quittée ;
  - revenir depuis une page modifiée pose « Les changements de photos (nas) ne sont pas appliqués » ; « Rester » laisse la page et ses champs ;
  - « Annuler » revient à la liste sans question ni envoi, pour une connexion nouvelle ou enregistrée ;
  - Échap sur une page revient à la liste, avec la question si elle est modifiée ; sur la liste, il ferme la fenêtre ; un Échap qui ferme un menu, une liste ou une question ne fait que cela ;
  - le filtre `prod` trouve une connexion par son dossier et par son bastion, cache les blocs vides et montre ceux qui étaient repliés ;
  - « Bastion introuvable » est en refus sur la ligne ;
  - « Créer » reste sur la page, « Ouvrir dans le volet » s'y active ; une connexion retirée de l'instantané ramène à la liste ;
  - sans connexion, le choix du type s'ouvre ; « Annuler » montre la liste vide.

  Les tests actuels gardent leurs règles ; ceux qui lisaient le formulaire de la première connexion l'ouvrent d'abord.
- [ ] **Step 2 : les voir échouer.** `pnpm --filter @hold/app test connections`
- [ ] **Step 3 : remplacer `Chosen` par `Page`, écrire la liste.** Tout changement de page passe par le `leave` actuel, y compris F4, « Gérer les connexions… » et la fermeture. L'état du filtre et des replis vit dans `ConnectionsSection`, pour survivre à une page. Le titre de rubrique et sa phrase ne se dessinent plus pour Connexions ; `lead` reste, pour la recherche. Mesures : liste de 900 px au plus, page de 820 px.
- [ ] **Step 4 : les voir passer**, la porte, le rendu de la liste et d'une page aux quatre largeurs. Sous 840 px, le bastion puis le type quittent la ligne avant que le nom soit coupé ; l'adresse se coupe la première.
- [ ] **Step 5 : commit** `feat: list the connections full width with a page each`

### Task 8 : Les gestes sur les dossiers

**Files:**
- Modify: `apps/hold/src/settings/connectionList.tsx`, `apps/hold/src/settings/connections.tsx` (retirer `GroupField` et `GroupMenu`), `apps/hold/src/lib/folders.ts`, `apps/hold/src/styles/settings.css`
- Test: `apps/hold/src/settings/connectionList.test.tsx` (nouveau), `apps/hold/src/lib/folders.test.ts`

**Interfaces:**
- Consumes: les commandes `connectionFolder*` (tâche 4), `isWithin`.
- Produces: `dropIndex(list, folder, before): number` dans `folders.ts`, le rang dans le dossier entier d'une connexion lâchée devant `before` (`null` : à la fin) ; `canDrop(path, into): boolean`.

- [ ] **Step 1 : écrire les tests qui échouent**, un par règle :
  - un clic sur un parent du chemin, un clic sur « … » et un clic droit ouvrent un menu de cinq entrées, dans l'ordre de la spec ; il agit sur le dossier cliqué, pas sur celui du bloc ;
  - « Nouveau sous-dossier » appelle `connectionFolderCreate("Travail")`, puis le nom du dossier rendu est en édition, texte sélectionné, dès qu'il arrive dans l'instantané ;
  - Entrée envoie `connectionFolderRename("Travail/Prod", "Live")` ; un refus s'affiche sous le champ, qui reste ouvert ; Échap n'envoie rien ; quitter le champ garde le nom, ou rend l'ancien si Rust le refuse ;
  - « Déplacer vers… » remplace le menu par « À la racine » et les dossiers permis : ni lui, ni ceux qu'il contient, ni son parent actuel ;
  - « Supprimer le dossier » appelle `connectionFolderRemove`, sans question ;
  - glisser une connexion sur une ligne, un bloc, un parent, le vide donne `connectionPlace` avec le bon dossier et le bon rang ; un dossier donne `connectionFolderMove` ; une cible refusée n'a pas `data-over` et n'envoie rien ;
  - **filtre rempli** : dossier `[a, b, c]`, `b` caché, `d` lâchée sur `c` : rang 2, pas 1. Alt ↑ sur `c` ne fait rien tant que le filtre cache des lignes ;
  - **dossier disparu** de l'instantané pendant l'édition ou le menu : le champ ou le menu se ferme, sans erreur ;
  - `locked` : ni menu, ni bouton, ni glisser.
- [ ] **Step 2 : les voir échouer**, puis **Step 3 : écrire les gestes**. Le menu reprend `hold-menu`, ses flèches et son Échap, et reste dans la fenêtre.
- [ ] **Step 4 : les voir passer**, la porte, le rendu du menu, d'un nom en édition et d'un refus.
- [ ] **Step 5 : commit** `feat: arrange connections in nested folders`

### Task 9 : La fiche en deux blocs, et « Dossier »

**Files:**
- Create: `apps/hold/src/settings/combo.tsx`, `apps/hold/src/settings/combo.test.tsx`
- Modify: `apps/hold/src/settings/connectionForm.tsx`, `apps/hold/src/settings/formParts.tsx` (`FormRow`), `apps/hold/src/styles/settings.css`
- Test: `apps/hold/src/settings/connections.test.tsx`

**Interfaces:**
- Produces:

```ts
export interface ComboOption { value: string; text: string; detail?: string; mono?: boolean }
export function Combo(props: {
  label: string; text: string; options: readonly ComboOption[]; selected: string | null;
  placeholder?: string; disabled: boolean; refused?: boolean; clearLabel?: string;
  note?: string; // under the options
  onText: (text: string) => void; onPick: (value: string) => void;
  onClear?: () => void; onLeave?: () => void;
}): JSX.Element;
export function FormCard({ title, children }: { title: string; children: ReactNode }): JSX.Element; // formParts.tsx
```

- [ ] **Step 1 : écrire les tests qui échouent.** `Combo` : `role="combobox"`, `aria-expanded`, `aria-activedescendant` ; ↓ ouvre, ↑ ↓ choisissent, Entrée prend l'option active, Échap ferme sans quitter la page, un clic sur une option ne déclenche pas `onLeave` avant `onPick`. Fiche : pour chaque type, les libellés de chaque bloc dans l'ordre du tableau de la spec ; « Dossier » propose les dossiers en « Travail / Prod », envoie `group: "Travail/Prod"`, garde un texte libre, et envoie `null` une fois vidé.
- [ ] **Step 2 : les voir échouer**, puis **Step 3 : écrire**. « Nom » descend dans le bloc Serveur ; le titre de la page suit ce qu'on tape. Les composants `S3Fields`, `SftpFields` et `FtpFields` rendent leurs deux blocs eux-mêmes. Une valeur de dossier est toujours un chemin sans espaces autour de `/` ; Rust le nettoie de nouveau.
- [ ] **Step 4 : les voir passer**, la porte, le rendu des quatre types.
- [ ] **Step 5 : commit** `feat: lay the connection form out in two cards`

### Task 10 : Le champ « Bastion »

**Files:**
- Modify: `apps/hold/src/settings/via.tsx`, `apps/hold/src/settings/connectionForm.tsx`, `apps/hold/src/settings/connections.tsx`, `docs/specs/2026-12-29-hold-bastions-design.md` (un renvoi vers cette spec)
- Test: `apps/hold/src/settings/via.test.tsx` (nouveau), les tests « Passer par » de `bastions.test.tsx`

**Interfaces:**
- Consumes: `Combo` (tâche 9), `bastionCreateFrom` (tâche 4), `useRoute` inchangé.
- Produces:

```ts
export function BastionField(props: {
  value: string | null; route: Route | null; bastions: readonly BastionView[]; locked: boolean;
  /** The text typed that is no bastion chosen; `null` for none. The form sends nothing while there is one. */
  waiting: string | null;
  onWaiting: (text: string | null) => void;
  /** Set to what gives the field the keyboard, its refusal shown. */
  focusRef: MutableRefObject<(() => void) | null>;
  onPick: (id: string | null) => void;
}): JSX.Element;
/** What the text typed offers to make: `user@host`, or a host with a dot; `null` for none. */
export function bastionAddress(text: string): string | null;
```

- [ ] **Step 1 : écrire les tests qui échouent.** `bastionAddress` : `alice@192.0.2.8`, `bastion.exemple.fr`, `alice@[2001:db8::1]:2222` rendent leur texte ; `prod`, `alice@`, `a b@c` rendent `null`. Champ :
  - vide : placeholder « Aucun, connexion directe » et la phrase de la spec ; avec un `ProxyJump`, « Selon ~/.ssh/config », l'adresse et la phrase actuelle ;
  - ↓ ouvre sur le choix actuel ; Entrée sans rien taper ne change rien ; taper `exem` filtre par adresse ;
  - la croix « Retirer le bastion » appelle `onPick(null)` ;
  - une adresse inconnue propose « Créer le bastion alice@192.0.2.8 » ; Entrée appelle `bastionCreateFrom` une fois, même frappée deux fois, puis `onPick` avec l'id rendu ; un refus s'affiche sous le champ et rien n'est choisi ;
  - `alice@192.0.2.80` enregistré, taper `alice@192.0.2.8` : la ligne active est « Créer le bastion alice@192.0.2.8 » ; une adresse exacte rend active la sienne ;
  - quitter le champ : nom ou adresse exacts (casse ignorée) choisis ; champ vidé, `onPick(null)` ; `alice@192.0.2.8` inconnue et `prod` restent, chacun avec son refus de la spec ; Échap rend le choix d'avant ;
  - un de ces textes encore dans le champ, « Appliquer », « Créer », « Tester » et « Ouvrir dans le volet » n'envoient rien et rendent le clavier au champ ; « ‹ Connexions » pose la question « pas appliqués », et son « Appliquer » reste sur la page ;
  - une réponse de `bastionCreateFrom` arrivée après avoir changé de page n'est pas appliquée à l'autre connexion ;
  - `value` inconnu de la liste : « Bastion introuvable », en refus, la phrase actuelle ;
  - changer de bastion fait redemander le mot de passe retenu (`sftpMoved`, test actuel gardé).
- [ ] **Step 2 : les voir échouer**, puis **Step 3 : écrire `BastionField`, retirer `ViaField`**. Le texte en attente vit dans `ConnectionsSection`, avec le brouillon, et entre dans `dirty`.
- [ ] **Step 4 : les voir passer**, la porte, le rendu : vide, liste ouverte, création proposée, choisi, disparu, `ProxyJump`.
- [ ] **Step 5 : commit** `feat: pick or create the bastion in one field`

### Task 11 : L'onglet « Bastions »

**Files:**
- Modify: `apps/hold/src/settings/bastions.tsx:59-140,540-700`, `apps/hold/src/settings/connections.tsx`, `apps/hold/src/styles/settings.css`
- Test: `apps/hold/src/settings/bastions.test.tsx`

**Interfaces:**
- Consumes: `Page` (tâche 7), `BastionView.auth` (tâche 4), `FormCard` (tâche 9).
- Produces: `BastionList({ bastions, connections, locked, addRef, onOpen, onAdd, onConnection })` à la place de `BastionsSection`. `BastionPane` garde ses propriétés.

- [ ] **Step 1 : écrire les tests qui échouent** : deux onglets (`role="tab"`) avec leur nombre, ← → passent de l'un à l'autre ; chaque bloc montre nom, adresse, « Agent SSH », « Clé » ou « Mot de passe », et ses connexions ; un clic sur une connexion ouvre sa page, et « ‹ Bastions » ou « ‹ Connexions » ramène à l'onglet d'où l'on vient ; « Ajouter un bastion » ouvre la fenêtre actuelle, puis la page du bastion ajouté ; un bastion utilisé refuse d'être supprimé, comme aujourd'hui ; quitter une page modifiée pose la question, « Annuler » revient à l'onglet sans question ; aucun `settingsApply` de `bastionsFolded` n'est envoyé.
- [ ] **Step 2 : les voir échouer**, puis **Step 3 : écrire**. Rust garde `bastionsFolded` dans le schéma et le réécrit ; l'instantané garde son champ.
- [ ] **Step 4 : les voir passer**, la porte, le rendu avec 0, 2 et 6 bastions.
- [ ] **Step 5 : commit** `feat: give the bastions their own tab`

### Task 12 : Rendu, documents et recette

**Files:**
- Modify: `tools/render/states.cjs` (états `reglages-*` des connexions et des bastions), `docs/features.md:57-58`, `docs/shortcuts.md`, `docs/specs/2026-12-23-hold-sources-distantes-design.md` (un renvoi)
- Create: `docs/recette/2026-12-29-reglages-connexions.md`

- [ ] **Step 1 : adapter les états**, et ajouter : dossiers imbriqués avec un dossier vide, menu ouvert, filtre sans résultat, liste vide, chacun aux largeurs 1280, 1000, 760 et 720 × 420.
- [ ] **Step 2 : tout rendre**, en sombre et en clair ; regarder chaque image et corriger. Aucun nom réel dans les images.
- [ ] **Step 3 : écrire la recette**, sur le modèle de `docs/recette/2026-12-29-bastions.md`. Lignes : installer par-dessus avec de vraies connexions et un secret retenu, qui s'ouvrent sans le redemander ; créer, renommer, déplacer, supprimer des dossiers imbriqués ; glisser une connexion puis un dossier dans WebView2 ; créer un bastion depuis le champ et ouvrir la connexion ; Alt F1 et la barre latérale ; un écran à 150 %.
- [ ] **Step 4 : `HOLD_SKIP_WINDOWS=1 tools/check.sh`**, puis, avec un PC Windows, `tools/check.sh` entier. Dire dans la PR ce qui n'a pas tourné.
- [ ] **Step 5 : commit** `docs: cover the new settings and connections`
