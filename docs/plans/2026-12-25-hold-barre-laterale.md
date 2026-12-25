# Hold, barre latérale : plan de développement

> **Pour un agent :** ce plan se lit avec la spec et la maquette. La maquette fait foi pour les textes, les mesures et les comportements ; ce plan dit comment la réaliser, dans quel ordre, et tranche ce que la spec laisse à l'équipe. Les règles d'`AGENTS.md` valent partout.

**But :** la barre latérale revient, affichée par défaut, réglable sur place et dans Paramètres, à masquer. Elle montre les favoris, les dossiers de Windows, les lecteurs et les récents. La section Connexions viendra avec les sources distantes.

**Architecture :**
- L'état de la barre vit dans le processus Rust, comme le reste. Cela comprend ses réglages, les dossiers de Windows lus, les récents et la ligne éclairée.
- Le front la dessine à partir de l'instantané et envoie des actions et des `settings_apply`.
- Rien n'est lu sur disque ni sur le réseau depuis le fil de la fenêtre.
- Rien n'est écrit dans le registre ni dans le shell de Windows.

**Spec :** [`2026-12-25-hold-barre-laterale-design.md`](../specs/2026-12-25-hold-barre-laterale-design.md) · **Maquette :** [`docs/mockups/barre-laterale/index.html`](../mockups/barre-laterale/index.html).

**Ordre :** après la fin du lot 6, avant le code du lot 8 (coord, 2026-12-25).

## Contraintes du travail

- **Pas de nouvelle validation de l'écran.** Tout écart visible avec la maquette remonte à pilot-lead, qui le fait trancher par coord ou par Ida. Les points de ce plan marqués **(R)** ne montrent rien que la maquette ne montre pas, sauf mention contraire.
- **Aucune écriture dans le registre ni dans le shell.**
  - Les dossiers de Windows et les lecteurs se **lisent**.
  - Les récents sont tenus par Hold, dans son propre `settings.json`.
- **Une seule source de vérité.** Les favoris restent ceux de `favorites.rs` ; la barre lit les mêmes et modifie par les mêmes commandes. Les lecteurs restent ceux du `DrivesRefresher`. L'historique d'un onglet reste celui de `history.rs`, et les récents s'en nourrissent sans le remplacer.
- **Connexions n'apparaît nulle part dans ce travail** : ni section, ni ligne grisée, ni case dans Paramètres. Le travail prépare seulement l'arrivée de son identifiant (voir la décision 2).

## Les portes

Les mêmes qu'au lot 6 :
- `tools/check.sh` en entier avant chaque commit ;
- `cargo test -p <crate> <test>` pour un test ciblé ;
- `pnpm --filter @hold/app test <fichier>` ;
- `tools/win/hold-build` pour tout ce qui touche `hold-win`.
  - La vérification croisée sous Linux (`--target windows-msvc`) ne marche pas : il faut relire le code et le dire.

## Les PR

| PR | Branche | Qui | Contenu | Dépend de |
|---|---|---|---|---|
| 1 | `docs/barre-laterale` | design-ux | La spec, la maquette, ce plan, la roadmap, `features.md`, le README des maquettes : une PR de doc | — |
| 2 | `feat/sidebar-settings` | back (dev-rust) | Les réglages `sidebar`, la rubrique côté cœur, l'action `ToggleSidebar` (Ctrl Maj B), l'instantané de base | 1 |
| 3 | `feat/sidebar-sources` | back (dev-rust) | Les dossiers de Windows (lus hors du fil), les récents (tenus et gardés), la ligne éclairée | 2 |
| 4 | `feat/sidebar-view` | front (dev-front) | La barre dans la fenêtre : sections, ouvrir, menus, largeur, bouton, fenêtre étroite, vides, accès | 2, 3 |
| 5 | `feat/sidebar-settings-view` | front (dev-front) | Paramètres › Barre latérale | 2 (4 pour voir la fenêtre suivre) |
| 6 | — | dev-rust + dev-front, review-qa | **Build de validation + fiche de recette** | 2 à 5 |

**Parallèle possible :**
- après la PR 2, la 3 (back) et la 5 (front) avancent en même temps ;
- la 4 attend la 3 pour les dossiers et les récents. Elle peut commencer sur les sections Favoris et Lecteurs, déjà servies par l'instantané, et s'y brancher ensuite.

## Laissé à l'équipe : ce que je tranche

Pilot-lead confirme chaque recommandation, ou la fait trancher par coord quand elle n'est pas nette. Chaque décision porte sa recommandation.

1. **La forme dans `settings.json`.** Un objet `sidebar` dans `Prefs` (aplati comme les réglages du lot 6), sur le modèle de `Panes` (`prefs.rs:489-503`) : chaque champ porte `or_default`, et son chemin entre dans `LENIENT`.

   ```json
   "sidebar": {
     "visible": true,
     "side": "left",
     "width": 220,
     "sections": [
       { "id": "favorites", "shown": true,  "folded": false },
       { "id": "folders",   "shown": true,  "folded": false },
       { "id": "drives",    "shown": true,  "folded": false },
       { "id": "recents",   "shown": false, "folded": false }
     ],
     "folders": { "desktop": true, "documents": true, "downloads": true, "pictures": false, "music": false, "videos": false },
     "driveSpace": "gauge",
     "recents": 5
   },
   "recentFolders": []
   ```

   - `side` vaut `left` ou `right`, `driveSpace` vaut `gauge`, `number` ou `none`, et `recents` vaut 5, 10 ou 15. Une autre valeur prend le défaut et est signalée, comme les autres réglages.
   - `width` est ramenée entre 160 et 360.
   - Un `settings.json` qui n'a pas de `sidebar` lit le défaut, barre affichée. Il ne faut pas de migration, ni changer `SETTINGS_VERSION`.
   - **Recommandation : c'est cette forme.** La raison : une entrée par section porte à la fois l'ordre, la case cochée et l'état replié. Le replié est déjà décidé **(R)** dans la spec ; il est gardé ici, et non en mémoire, puisque « Hold s'en souvient ».
2. **Un identifiant de section inconnu.** `sections` se lit comme une liste d'entrées dont l'`id` est une **chaîne**, pas une énumération.
   - À la lecture, une entrée d'identifiant inconnu est ignorée pour l'affichage mais **gardée telle quelle et à sa place** à l'enregistrement. C'est le cas d'une entrée `connections` écrite par une version plus récente.
   - Une entrée illisible (pas d'`id`) est gardée de la même façon : la liste n'est pas remplacée par sa partie lue, contrairement à `display.columns` (`prefs.rs:403-414`).
   - Un identifiant connu qui manque est ajouté à sa place par défaut, décoché si c'est `recents`. Il en ira de même pour `connections` quand les sources distantes l'ajouteront à la liste des identifiants connus.
   - Deux entrées du même identifiant : la première compte.
   - **Recommandation : c'est cette règle.** Elle remplit « ignorer sans perte un identifiant inconnu » de la spec. Elle laisse aux sources distantes une seule chose à faire : déclarer `connections` connu, avec son défaut décoché et placé en dernier.
3. **Les récents.** Ils n'existent pas encore : l'historique de `history.rs` est par onglet, en mémoire, et rien n'est gardé.
   - **Ce qu'on garde :** `recentFolders`, une liste d'au plus **15** chemins, le plus récent d'abord, dédoublonnés avec `path::same`. Elle est à la racine de `settings.json`, comme `commandHistory`. On garde toujours 15 chemins, quel que soit le réglage 5, 10 ou 15, pour que monter le réglage montre aussitôt des dossiers.
   - **Ce qui y entre :** chaque fois qu'un onglet arrive dans un dossier, par `History::navigate`, en avant ou en arrière, par un favori ou par la barre.
     - Seuls entrent les vrais dossiers : locaux, réseau et WSL.
     - Pas l'intérieur d'une archive, pas les résultats d'une recherche ni une vue à plat. Pour un dossier distant, on verra avec les sources distantes.
   - **Écriture :**
     - par le magasin des réglages, hors du fil de la fenêtre, regroupée (au plus une écriture toutes les 2 s) ;
     - les récents ne passent pas par « Annuler » ni par le compteur « Rétablir cette rubrique » : ce sont des données et non un réglage ;
     - « Rétablir cette rubrique » ne les vide pas.
   - **Un récent dont le dossier a disparu** reste affiché. Un clic donne l'erreur habituelle d'un dossier introuvable. Hold ne vérifie pas l'existence des récents, ce qui éviterait un accès réseau.
   - **Section Récents vide** (premier lancement) : « Aucun dossier récent. », dans le style des autres vides **(R)**.
     - **C'est un écart visible** : la maquette ne montre pas ce cas, et sa section reste vide. Je le soumets à pilot-lead.
     - Recommandation : ce texte. Une section dont le titre n'a rien dessous laisse croire à une panne.
4. **L'instantané.** Une vue `sidebar` dans l'instantané, calculée dans Rust :
   - les réglages ci-dessus ;
   - `folders`, la liste `{ id, name, path }` des dossiers lus et cochés, dans l'ordre de la spec ;
   - `recents`, la liste `{ name, path }`, déjà coupée au réglage ;
   - `lit`, la clé de la ligne éclairée (`favorite:<chemin d'arbre>`, `folder:<id>`, `drive:<racine>`, `recent:<index>`), selon la règle de la spec : la première dont le dossier est celui du volet actif, dans l'ordre des sections affichées et dépliées ; sinon le lecteur.
     - **Recommandation :** une section repliée n'éclaire pas. On passe à la suivante, et le lecteur reste le dernier recours. C'est ce que fait la maquette (`light()` ne voit que les lignes dessinées).
   - Favoris et lecteurs restent dans leurs champs actuels (`FavoriteRow`, `DriveView`). La barre ne les recopie pas.
5. **Les groupes de favoris dépliés dans la barre** sont gardés en mémoire pour la session et non dans `settings.json`. Ils sont repliés au lancement.
   - Recommandation : c'est un détail de vue, et un fichier de réglages qui change à chaque dépli serait du bruit.
   - L'arbre des favoris est celui de `favorites.rs`. Ses groupes n'ont pas d'état replié propre.
6. **Le clavier.**
   - **Ctrl Maj B** devient l'action `ToggleSidebar` (« Afficher ou masquer la barre latérale »), catégorie Fenêtre. Elle est libre dans `scheme.rs`, `mod.rs` et `docs/shortcuts.md`. `Ctrl B` reste réservé à la vue à plat.
     - Schéma Explorateur : la même touche (l'Explorateur n'en a pas pour son volet de navigation).
     - `docs/shortcuts.md` passe de 131 à **132 actions**, et le test `shortcuts_md_counts_its_actions` aussi.
   - **Tab garde son rôle** de changer de volet, comme la spec le demande. Les lignes de la barre sont des boutons hors de l'ordre de Tab (`tabIndex=-1`), avec un nom pour les lecteurs d'écran, qui les atteignent par leur curseur virtuel.
     - Recommandation : rien de plus dans ce travail. Une touche pour entrer dans la barre au clavier est une demande nouvelle, à poser si elle vient.
   - Le bord se règle au clavier quand il a le focus, par un clic : ← et → de 10 px, Origine remet 220 **(R)**. C'est le comportement attendu d'un séparateur (`role="separator"` de la maquette).
7. **Où se lisent les dossiers de Windows.** Voir la section suivante.

## Les dossiers de Windows et les récents : où ils se lisent, sans rien écrire

**Dossiers de Windows** (Bureau, Documents, Téléchargements, Images, Musique, Vidéos) :
- **Source :** `SHGetKnownFolderPath`, avec `FOLDERID_Desktop`, `FOLDERID_Documents`, `FOLDERID_Downloads`, `FOLDERID_Pictures`, `FOLDERID_Music` et `FOLDERID_Videos`, flag `KF_FLAG_DEFAULT`.
  - Elle renvoie le vrai emplacement, y compris quand OneDrive ou une stratégie a déplacé le dossier : c'est le « OneDrive compris » de la spec.
  - Elle ne crée rien et n'écrit rien : on ne passe pas `KF_FLAG_CREATE`. La chaîne rendue se libère par `CoTaskMemFree`.
  - Précédent dans le code : `SHGetKnownFolderIDList` pour la corbeille, `hold-win/src/ops/fastrecycle.rs:977-987`.
- **Où :** une fonction `known_folders()` dans `hold-win`. Elle est appelée par le moteur hors du fil de la fenêtre, au lancement et au retour de la fenêtre au premier plan, avec les lecteurs (`DrivesRefresher`, `hold-engine/src/drives.rs`). Le résultat n'est poussé que s'il a changé.
- **Noms affichés :** les noms français de la spec (« Bureau », « Téléchargements »…), et non le nom d'affichage de Windows. La maquette fait foi, et Hold est en français.
- **Quand la source manque :**
  - si l'appel échoue pour un dossier (dossier non défini, profil itinérant cassé), **sa ligne n'est pas montrée** et sa case reste dans Paramètres ;
  - si tous échouent, la section montre le vide « Aucun dossier choisi. » seulement si aucune case n'est cochée. Sinon elle est vide et sans texte. C'est un cas rare, que je ne propose pas de dessiner.
  - Hold ne vérifie pas que le dossier existe : un dossier redirigé vers un partage muet figerait la lecture. Un clic sur un dossier absent donne l'erreur habituelle.
- **Hors Windows** (Linux, tests) : `known_folders()` renvoie des chemins de test, comme les lecteurs factices. Rien n'est lu dans `~/.config/user-dirs.dirs`.

**Récents :**
- **Source :** Hold lui-même, avec `recentFolders` dans `settings.json` (décision 3). Rien n'est lu dans les récents de Windows (`%APPDATA%\Microsoft\Windows\Recent`, Accès rapide) : ce ne sont pas les dossiers ouverts dans Hold, et les lire touche au shell.
- **Quand la source manque :**
  - si `recentFolders` est absent ou illisible, la liste est vide, la valeur est signalée comme les autres, et Hold réécrit une liste propre à la prochaine navigation ;
  - une entrée qui n'est pas une chaîne est ignorée.

**Lecteurs :** inchangés.
- Un lecteur réseau qui n'a pas répondu dans les 400 ms (`NETWORK_WAIT`, `hold-win/src/drives.rs:73`) est listé sans nom ni taille, sur le fil `hold-drives`.
- La barre n'ajoute aucun appel : elle lit `DriveView`.
- C'est ce qui remplit « Un lecteur réseau qui ne répond pas ne retarde ni la barre ni les volets ».

## Points à surveiller en revue

- Un `settings.json` d'avant s'ouvre sans perte, barre affichée. Une entrée `sections` inconnue revient à l'identique après un enregistrement.
- Aucun accès disque ni réseau depuis le fil de la fenêtre : `known_folders()` et l'écriture des récents passent par le moteur et le magasin.
- Aucun `KF_FLAG_CREATE`, aucun `Reg*`, aucun `SHChangeNotify`, aucun `IShellLink` écrit.
- Après un clic dans la barre, le clavier revient au volet actif (« À éviter »).
- La classe `--sidebar*` des tokens existe déjà (`styles/tokens.css:21-22,62-63`, `accent.css:6,12`) : vérifier tous ses usages avant de la changer. Paramètres pourrait la porter.
- `apps/hold/src/App.test.tsx:38` affirme « no sidebar » : le test change avec la PR 4, il n'est pas supprimé en douce.

# PR 1 : la spec, la maquette et ce plan (`docs/barre-laterale`) — doc

Les cinq fichiers d'Ida (8dee890) et ce plan, dans une seule PR de doc (décision de pilot-lead). Elle est mergée après le tag v0.9.0, comme les autres.

- [ ] La spec, la maquette, la roadmap, `features.md`, le README des maquettes (8dee890).
- [ ] Ce plan.
- [ ] Une note datée dans la spec, sous « Laissé à l'équipe », qui renvoie aux décisions de ce plan une fois confirmées.

# PR 2 : les réglages et la touche (`feat/sidebar-settings`) — back

**Fichiers :**
- `crates/hold-core/src/settings/prefs.rs` (struct `Sidebar`, `LENIENT`) ;
- `settings/schema.rs` (`recent_folders`) ;
- `state/settings.rs` (`SettingChange`, `SettingsSection::Sidebar`, `not_default`) ;
- `keymap/{mod.rs,scheme.rs,catalog.rs}` ;
- `snapshot.rs` ;
- `docs/shortcuts.md` ;
- `apps/hold/src/lib/{snapshot.ts,snapshotGuards.ts}` pour les types seulement.

- [ ] `Sidebar` dans `Prefs`, avec son défaut, `or_default` sur chaque champ, la largeur ramenée entre 160 et 360, `LENIENT` (décision 1).
- [ ] `sections` lue comme une liste d'entrées à `id` texte : les inconnues et les illisibles sont gardées à leur place ; les connues qui manquent sont ajoutées (décision 2).
- [ ] `SettingChange` : `SidebarVisible`, `SidebarSide`, `SidebarWidth`, `SidebarSectionShown(id)`, `SidebarSectionFolded(id)`, `SidebarMove(id, up|down)`, `SidebarFolder(id)`, `SidebarDriveSpace`, `SidebarRecents`.
  - `SidebarWidth` et `SidebarSectionFolded` ne comptent pas comme un « dernier changement » à annuler : un bord tiré ou un titre replié n'ouvre pas le pied de Paramètres **(R)**.
- [ ] `SettingsSection::Sidebar`, ses clés (`SECTION_KEYS` côté front, `not_default` côté cœur) et « Rétablir cette rubrique ».
  - Rétablir remet aussi la largeur, l'ordre, les cases et les replis, mais pas `recentFolders`.
- [ ] `Action::ToggleSidebar` avec Ctrl Maj B, dans les deux schémas, dans le catalogue (« Afficher ou masquer la barre latérale », Fenêtre) et dans `contexts()`.
  - `docs/shortcuts.md` passe à 132 actions, une ligne dans « Fenêtre et outils » ; le test du compte suit.
- [ ] L'instantané `sidebar`, avec les réglages seulement. `folders`, `recents` et `lit` arrivent vides ; la PR 3 les remplit.
- [ ] **Tests (Linux) :**
  - un `settings.json` du lot 6 sans `sidebar` donne la barre affichée et le défaut ;
  - un `sections` avec `{ "id": "connections" }` et une entrée sans `id` revient à l'identique après `merged` ;
  - une largeur 50 devient 160 ;
  - un `side: "top"` prend le défaut et est signalé ;
  - la touche bascule `visible` ;
  - « Rétablir cette rubrique » remet tout sauf les récents.
- [ ] **Windows :** rien de propre. `tools/check.sh` suffit.

# PR 3 : dossiers de Windows, récents, ligne éclairée (`feat/sidebar-sources`) — back

**Fichiers :**
- `crates/hold-win/src/known_folders.rs` (nouveau) ;
- `crates/hold-engine/src/drives.rs`, ou un voisin `places.rs` sur le même fil ;
- `crates/hold-core/src/recents.rs` (nouveau), `history.rs` (point d'entrée) ;
- `state/mod.rs` ;
- `snapshot.rs`.

- [ ] `known_folders()` avec `SHGetKnownFolderPath`, `KF_FLAG_DEFAULT` et `CoTaskMemFree`. Une erreur par dossier rend `None`, sans erreur globale. La version hors Windows rend des chemins de test.
- [ ] L'appel est fait par le moteur, sur le fil des lecteurs, au lancement et au retour au premier plan. Le résultat est poussé dans le cœur s'il a changé.
- [ ] `recents.rs` :
  - liste de 15 au plus, dédoublonnée par `path::same` ;
  - nourrie par chaque arrivée d'un onglet dans un vrai dossier (décision 3) ;
  - gardée dans `recentFolders` par le magasin, au plus une écriture toutes les 2 s.
- [ ] L'instantané : `folders` (cochés et lus, dans l'ordre de la spec), `recents` (coupés au réglage), `lit` (décision 4).
- [ ] **Tests (Linux) :**
  - dédoublonnage et ordre des récents, et la limite de 15 ;
  - l'intérieur d'une archive n'entre pas ;
  - un `recentFolders` illisible donne une liste vide, signalée ;
  - `lit` : un favori avant un dossier connu, une section repliée sautée, le lecteur en dernier recours.
- [ ] **Windows** (`tools/win/hold-build`, puis la build) :
  - les six dossiers sont lus sur un profil normal, puis sur un profil dont Documents est redirigé vers OneDrive ;
  - un dossier non défini n'a pas de ligne ;
  - aucun accès registre en écriture (Process Monitor, filtre `RegSetValue`/`RegCreateKey` sur `hold.exe`).

# PR 4 : la barre dans la fenêtre (`feat/sidebar-view`) — front

**Maquette :** les huit cas de `barre-laterale/index.html` sauf « Connexions » et « Les réglages », c'est-à-dire Par défaut, Masquée, Lecteurs seuls, À droite, Un volet, Fenêtre étroite ; sombre et clair.

**Fichiers :**
- `apps/hold/src/views/Sidebar.tsx` (nouveau) ;
- `App.tsx` (mise en page `.hold-main`, `act("toggleSidebar")`) ;
- `views/TitleBar.tsx` (bouton à gauche de « Deux volets ») ;
- `styles/hold.css` ;
- `App.test.tsx` ;
- `tools/render/states.cjs` et `window.cjs`.

- [ ] La place : toute la hauteur entre la barre de titre et les touches de fonction, à gauche ou à droite. La ligne de commande reste à la largeur des volets (`.hold-body` dans la maquette).
- [ ] La largeur : 220 px, de 160 à 360 en tirant le bord, envoyée par `settings_apply` au relâcher et non à chaque mouvement. Un double-clic remet 220 ; ← → et Origine quand le bord a le focus.
- [ ] Le bouton « Barre latérale » (icône et `aria-pressed` de la maquette), placé à gauche de « Deux volets », et Ctrl Maj B.
- [ ] Les sections dans l'ordre réglé, avec leur titre qui se replie, « ⋯ » au survol et « + » au survol pour Favoris.
  - Favoris : l'arbre, les groupes qui se déplient.
  - Dossiers.
  - Lecteurs : jauge et chiffres, chiffres, ou masqué.
  - Récents.
- [ ] Ouvrir :
  - clic : dans le volet actif, ou dans un nouvel onglet si le sien est verrouillé ;
  - Ctrl clic ou clic du milieu : dans un nouvel onglet ;
  - le clavier revient au volet après un clic.
- [ ] Les menus :
  - clic droit sur une ligne : Ouvrir, Ouvrir dans un nouvel onglet, Ouvrir dans l'autre volet (à deux volets), Ajouter aux favoris ou Retirer des favoris ;
  - « ⋯ » ou clic droit dans la barre : Monter, Descendre, les sections à cocher, Placer à droite ou à gauche, Masquer la barre latérale, Tous les réglages….
- [ ] Une seule ligne éclairée : la clé `lit` de l'instantané.
- [ ] La fenêtre étroite, sous 800 px CSS (le zoom de la taille de l'interface est compris, puisqu'il passe par la WebView) :
  - la barre s'efface sans changer le réglage ;
  - le bouton l'ouvre par-dessus ;
  - elle se referme après un choix, un clic dans un volet ou Échap.
- [ ] Les vides :
  - « Aucun favori. « + » ajoute le dossier du volet actif. » ;
  - « Aucun dossier choisi. » ;
  - « Aucune section choisie. Un clic droit ici en ajoute. » ;
  - « Aucun dossier récent. » (décision 3, si elle est confirmée).
- [ ] L'accès : un nom pour chaque ligne et pour le bord, et Tab inchangé (décision 6).
- [ ] `App.test.tsx:38` change : la barre est là par défaut, et absente quand `visible` est faux.
- [ ] **Rendus `tools/render`**, un objet `BARRE` dans `states.cjs`, importé par `window.cjs` :
  - `barre` (par défaut), `barreMasquee`, `barreLecteurs`, `barreDroite`, `barreUnVolet`, `barreEtroite` (ouverte par-dessus) ;
  - `barreVide` (aucun favori, Récents cochée et vide), `barreSansSection` ;
  - sombre et clair.
  - Captures dans `docs/recette/captures/barre-laterale/`, comparées à la maquette (`compare.cjs`).
- [ ] **Linux :** tests des vues, rendus. **Windows :** la build, le bord tiré, une taille d'interface à 150 %, la fenêtre sous 800 px.

# PR 5 : Paramètres › Barre latérale (`feat/sidebar-settings-view`) — front

**Maquette :** le cas « Les réglages », sombre et clair.

**Fichiers :**
- `apps/hold/src/settings/sections.tsx` (`SectionId "sidebar"`, après `panes`) ;
- `settings/sidebar.tsx` (nouveau, sur le modèle de la liste de `favorites`) ;
- `settings/facts.ts` (`SECTION_KEYS`, `SECTION_NAMES`) ;
- `settings/footer.ts` ;
- `tools/render/states.cjs`.

- [ ] La rubrique « Barre latérale », après « Volets et onglets », avec le chapô de la maquette.
- [ ] Afficher (interrupteur, sous-texte « Ctrl Maj B change pendant le travail ») et Côté.
- [ ] Sections : cocher, glisser une ligne, Alt ↑ et Alt ↓, avec le texte d'aide de la maquette.
- [ ] Puis les réglages des sections cochées seulement : Dossiers (six cases), Espace libre des lecteurs, Dossiers récents (5, 10, 15).
- [ ] Le pied de la rubrique :
  - « Les changements sont enregistrés aussitôt. » ;
  - le dernier changement avec Annuler ;
  - « Rétablir cette rubrique », comme les autres rubriques.
- [ ] La recherche de Paramètres trouve chaque réglage par son libellé (`rowMatches`).
- [ ] **Rendus :** `parametresBarre` et `parametresBarreClair`, dans `docs/recette/captures/barre-laterale/`.
- [ ] **Linux :** tests des vues (ordre, Alt ↑ ↓, lignes conditionnelles, recherche). **Windows :** la fenêtre derrière suit aussitôt un changement.

# PR 6 : build de validation + fiche de recette

- [ ] Une build Windows de la branche qui réunit les PR 2 à 5.
- [ ] La fiche de recette `docs/recette/barre-laterale.md`, une ligne par point de « Fini quand » :
  1. Tout ce que la maquette montre, sauf Connexions, marche dans la fenêtre : en sombre et en clair, à un et deux volets, sous 800 px, et à 150 % de taille d'interface.
  2. Un `settings.json` de la 0.9.x s'ouvre sans perte, barre affichée. Masquée puis réglée (côté, largeur, ordre, cases, replis, récents), elle revient à l'identique après un redémarrage.
  3. Un lecteur réseau qui ne répond pas (partage débranché, ou `net use Z: \\hôte-muet\x`) ne retarde ni la barre ni les volets. Mesurer le temps d'ouverture de la fenêtre avec et sans ce lecteur.
  4. Connexions : rien ne la montre. Une entrée `{ "id": "connections" }` ajoutée à la main dans `settings.json` survit à un enregistrement : c'est la préparation de l'arrivée des sources distantes.
  5. Aucune écriture dans le registre ni dans le shell (Process Monitor sur une session complète).
- [ ] Ce qui n'a pas été vérifié est dit dans la fiche.

## Clore le travail

- La spec reçoit une note datée sous « Laissé à l'équipe » qui renvoie aux décisions confirmées.
- `features.md` : la ligne de la barre latérale passe de « proto » à « fait », avec la version.
- **Le plan des sources distantes** reçoit une tâche : déclarer `connections` connu, avec la section, la ligne de Paramètres et « + » qui ouvre Paramètres › Connexions. C'est le dernier point de « Fini quand ».

## Risques

| Risque | Effet | Parade |
|---|---|---|
| `SHGetKnownFolderPath` sur un dossier redirigé vers un partage muet | La lecture attend | Hold n'accède pas au dossier : l'appel ne fait que lire le chemin. Il est fait sur le fil des lecteurs, jamais sur celui de la fenêtre |
| Écritures des récents à chaque navigation | Disque sollicité, `settings.json` souvent réécrit | Regroupées toutes les 2 s, par le magasin déjà atomique |
| La barre prend le clavier | Les touches des volets ne répondent plus | Le focus revient au volet après chaque clic, et un test de vue le vérifie |
| Liste `sections` réécrite et entrée inconnue perdue | Connexions perdue au retour à une version plus ancienne | Lecture en entrées à `id` texte, et test d'aller-retour (PR 2) |
| Les tokens `--sidebar*` sont partagés | Paramètres change sans qu'on le voie | Chercher tous les usages avant de changer une classe commune |
