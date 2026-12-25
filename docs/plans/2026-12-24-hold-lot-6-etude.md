# Hold, lot 6 : étude technique (Paramètres, raccourcis, import de Total Commander)

> **2026-12-25 : l'import de Total Commander (`wincmd.ini`) est retiré du lot à la demande du propriétaire.** C'est un retrait, pas un report : tout ce qui suit sur cet import reste pour mémoire et ne se construit pas.

Étude sans code de production, pour la spec de `design-ux` et le plan du lot 6. Lue sur `origin/main` (v0.5.0, `7229ac5`). **Relue à `f8fe40d` (v0.7.0)** : le schéma est en version 3, `letters` vaut `quickFilter` par défaut, `Action` a 119 variantes, `docs/shortcuts.md` compte 130 actions, et les renvois `fichier:ligne` pointent la 0.7.0 ; le reste décrit la 0.5.0. Les chemins sont relatifs au dépôt ; « lu » veut dire vérifié dans le code ou la source, « déduit » un raisonnement non exécuté.

Périmètre (roadmap, `docs/plans/2026-12-21-hold-roadmap.md`) : la fenêtre Paramètres et ses rubriques ; les raccourcis modifiables (schémas Hold et Explorateur, import et export) ; l'import de `wincmd.ini` (raccourcis, favoris et sous-menus, onglets, colonnes, couleurs).

## En bref

1. **Hold réécrit déjà `settings.json` à chaque lancement**, et cette réécriture perd les clés qu'il ne connaît pas, l'ordre et la mise en forme. Seuls `keymap` et `favorites` sont gardés tels qu'écrits. Avant que Paramètres n'écrive quoi que ce soit, l'enregistrement doit partir du document lu, pas de la structure typée.
2. **Le clavier s'applique déjà à chaud côté vues** : le `keymap` effectif est dans l'instantané et les vues s'y fient. Il manque des intentions qui changent les réglages dans `Core` ; aucune n'existe aujourd'hui (le `keymap` n'est construit que dans `Core::new`).
3. **Il n'y a ni schéma, ni catalogue d'actions dans le code.** Les libellés et catégories des actions ne vivent que dans `docs/shortcuts.md` et dans la table de test `DONE` ; l'écran Raccourcis en a besoin depuis Rust.
4. **`wincmd.ini` est ANSI ou UTF-16 LE, jamais UTF-8** (aide de Total Commander), avec des sections redirigeables vers d'autres fichiers. Raccourcis, favoris et onglets s'importent ; **colonnes et couleurs n'ont pas d'équivalent dans Hold** (aucun réglage de colonnes ni de couleurs n'existe) : à trancher.
5. Découpage proposé : six PR de code empilées sur la PR de spec, le contrat entre back et front posé dans les PR back (2, 4, 6) avant leurs vues (3, 5, 7).

## Sources

Code : `crates/hold-core/src/settings/{schema,store,migrate}.rs`, `crates/hold-core/src/keymap.rs`, `crates/hold-core/src/favorites.rs`, `crates/hold-core/src/state/mod.rs`, `crates/hold-core/src/snapshot.rs`, `crates/hold-engine/src/hub.rs`, `apps/hold/src-tauri/src/app.rs`, `apps/hold/src/lib/keyboard.ts`.

Total Commander, vérifiable :

- **[CHM]** l'aide officielle `TOTALCMD.CHM` (anglais) de Total Commander 11.58.1 x64, extraite de l'installeur officiel lié par https://www.ghisler.com/download.htm (`https://totalcommander.ch/115801/tcmd115801x64.exe`). Pages citées : `inisettings.htm`, `inisettings1.htm`, `inisettings2.htm`, `inisettings3.htm`, `dlg_dirmenu.htm`, `foldertabs.htm`, `commandlineparameters.htm`, `dlg_choosecommand.htm`, `updatessupport.htm`.
- **[INC]** `TOTALCMD.INC` et **[KEYBOARD]** `KEYBOARD.TXT`, livrés par le même installeur (dossier du programme) : la liste des commandes `cm_…=numéro;description` (594 en 11.58.1) et les touches par défaut. **[HISTORY]** `HISTORY.TXT`, idem.
- **[WIKI-PATHS]** https://www.ghisler.ch/wiki/index.php/Finding_the_paths_of_Total_Commander_files
- **[WIKI-CMD]** https://www.ghisler.ch/wiki/index.php/Internal_Commands_of_Total_Commander
- **[FORUM-USERCMD]** https://www.ghisler.ch/board/viewtopic.php?p=344777 (FAQ `usercmd.ini`)

---

## 1. `settings.json` aujourd'hui, et ce qu'il faut pour l'écrire

### Ce qui existe (lu)

- **Emplacement** : `%APPDATA%\Hold\settings.json`, `%APPDATA%\Hold-dev` pour une version de développement (`apps/hold/src-tauri/src/app.rs:39-47`, `:144`). Sans `APPDATA` (Linux), aucun chemin : Hold tourne sur les valeurs par défaut sans rien écrire.
- **Le type** : `Settings` (`settings/schema.rs:132-185`), `#[serde(rename_all = "camelCase", default)]`, sans `deny_unknown_fields` ni `flatten`. Version du schéma 3 (2 à la 0.5.0) (`schema.rs:19`), migrations dans `migrate.rs`. Champs : `version`, `showHidden`, `session` (volets, onglets, tri, vue, verrou), `window`, `keymap` (`serde_json::Value` brut), `letters`, `functionBar`, `editor`, `commandHistory`, `favorites` (`Value` brut), `searchHistory`, `indexDrives`, `advancedNames`. Les quatre réglages « doux » (`letters`, `functionBar`, `editor`, `commandHistory`) retombent sur leur défaut avec une note s'ils sont mal typés (`schema.rs:235-255`) ; `clamped()` borne le reste (`:293-325`).
- **Lecture** : une seule fois, `store::load` (`store.rs:50-75`) appelé par `load_settings` (`app.rs:96-128`) avant la fenêtre.
  - Fichier absent : valeurs par défaut, le fichier sera écrit.
  - JSON invalide, version illisible ou champ strict mal typé (`"showHidden": "oui"`) : le fichier est renommé `settings.json.bad-<secondes>` (`store.rs:77-91`), Hold repart des défauts **et écrit un fichier neuf**. L'utilisateur ne l'apprend que par le journal.
  - Version plus récente : fichier laissé intact, Hold ne l'écrit jamais pendant cette session (`app.rs:117-122`).
  - Les notes du `keymap` et des favoris ne vont qu'au journal (`app.rs:146-153`).
- **Écriture** : `settings::save` (`store.rs:99-102`), `serde_json::to_vec_pretty` puis `write_atomic` (`:111-123`) : fichier `.tmp`, `sync_all`, renommage. **L'écriture est donc déjà atomique.** Le fil `hold-settings` (`hub.rs:1783-1873`) reçoit après **chaque intention** la valeur de `core.settings()` (`hub.rs:577-601`), n'écrit que la dernière en attente et seulement si elle diffère de la dernière écrite ; `flush` au départ (`hub.rs:729`). Rien ne touche le disque sur le fil de la fenêtre ni sous le verrou.
- **Réécriture à chaque lancement** (déduit du code, non exécuté) : `offered` et `written` partent de `None` (`hub.rs:1826-1827`) et la première intention part au démarrage (`app.rs:220-224`) : le fichier est réécrit à chaque lancement, même inchangé.
- **Ce que cette réécriture perd aujourd'hui** : les clés de premier niveau inconnues (pas de `flatten`) ; l'ordre des clés (ordre de la structure en haut, alphabétique dans `keymap` et `favorites`, puisque `serde_json` est sans `preserve_order`, `Cargo.toml:35`) ; l'indentation ; une valeur douce mal tapée (remplacée par son défaut) ; les onglets et historiques écartés par `clamped()`. Les **commentaires** ne sont pas possibles : le fichier est du JSON strict, un commentaire le rend invalide et l'envoie en `.bad-`.
- **Ce qui survit** : `keymap` et `favorites`, gardés en `Value` brut (`state/mod.rs:546-547`, `:563`, `:704`) ; leurs entrées illisibles restent écrites (tests `migrate.rs:97-105`, `favorites.rs:362`).
- **Aucun observateur** sur `settings.json` : un fichier changé pendant que Hold tourne est ignoré, puis écrasé à la sauvegarde suivante (déduit). `docs/shortcuts.md:235` dit d'ailleurs de le modifier « Hold fermé ».

### Ce qui manque pour écrire depuis Paramètres

1. **Écrire par-dessus le document lu, pas depuis la structure.** Garder au chargement le document JSON tel qu'il est (`serde_json::Value`, avec la fonctionnalité `preserve_order` de `serde_json`), et à l'enregistrement n'y remplacer que les clés que Hold possède, en laissant tout le reste à sa place : clés inconnues à tous les niveaux, ordre. L'alternative, un `#[serde(flatten)] extra: Map` sur `Settings`, ne garde que le premier niveau et casse `PartialEq`/`default` des sous-structures : je la déconseille. La mise en forme reste celle de `to_vec_pretty` (deux espaces) : un fichier indenté autrement est réindenté une fois. Pas de commentaires : rester en JSON strict (la spec dit `settings.json`) ; le JSONC demanderait un analyseur à part et une réécriture qui les garde, pour un gain faible.
2. **Ne pas réécrire un fichier inchangé** : amorcer `written` avec la valeur chargée. Le fichier n'est alors touché que quand un réglage change vraiment.
3. **Un fichier modifié à la main pendant que Hold tourne.** Proposition : observer `settings.json` (la caisse `notify` est déjà là) ; à un changement qui ne vient pas de Hold (contenu différent du dernier écrit), relire, appliquer par une intention (`keymap`, `letters`, `functionBar`, `editor`, `showHidden`, favoris), et prendre ce document comme nouvelle base. La session (onglets, fenêtre) n'est pas relue : celle de la fenêtre en cours prime. Un fichier devenu invalide n'est pas renommé tant que Hold tourne : il est ignoré, une note le dit, et la prochaine sauvegarde attend qu'il redevienne lisible ou que l'utilisateur change un réglage dans Paramètres (à trancher, point 3).
4. **Dire les notes à l'écran.** Les notes de `effective()`, des favoris et le renommage en `.bad-` doivent passer dans l'instantané (une liste `settings.notes`) pour que Paramètres les montre ; aujourd'hui elles ne vont qu'au journal.
5. **Des intentions pour changer un réglage.** `keymap_overrides`, `letters`, `function_bar`, `editor` n'ont aucun modificateur dans `Core`. Il faut une intention `settings_apply(patch)` (et des variantes ciblées pour le clavier, section 2) qui modifie `Core`, recalcule ce qui en dépend (`self.keymap = keymap::effective(..)`), et laisse le fil `hold-settings` enregistrer comme aujourd'hui.

### Appliquer à chaud (lu, puis déduit)

Les intentions passent par `hub.intent(|core| …)` sur le fil `hold-intents` (`hub.rs:420-425`) ; l'instantané part au rythme des images (`publish.rs`, évènement `hold://snapshot`). `Snapshot.keymap` porte la table effective (`snapshot.rs:42`, `:369`) ; la barre des touches de fonction en est tirée (`:381-391`) ; les vues comparent chaque touche à cette table (`apps/hold/src/App.tsx:74`, `lib/keyboard.ts:123`). **Une intention qui recalcule `self.keymap` s'applique donc à la prochaine image, sans redémarrer ni changer le clavier des vues.** Même chose pour `letters`, `functionBar` et `showHidden`.

Quand enregistrer : la maquette `docs/mockups/canvas/Raccourcis.dc.html` a **Annuler** et **Appliquer**. Proposition : un brouillon tenu par `Core` pendant que Paramètres est ouvert (la règle « un seul processus possède l'état » vaut aussi pour la fenêtre Paramètres, qui n'est qu'une vue de plus), appliqué et enregistré d'un coup par Appliquer ; Annuler le jette. La fenêtre Paramètres est une seconde fenêtre Tauri du même processus, qui reçoit le même instantané (ou un instantané `settings` à part, au choix du front).

---

## 2. Raccourcis : schémas, surcharges, conflits

### Le modèle actuel (lu)

- `Action` (`keymap.rs:50-314`) : 119 variantes (117 à la 0.5.0 ; la 0.7.0 ajoute `CommandLine` et `SearchScope`), dont `TabGo(u8)` et `QuickJump(char)` ; JSON en camelCase (`"sortReverse"`, `{"tabGo": 3}`).
- `KeyContext` (`:318-337`) : `List`, `Line`, `Both`, `CopyDialog`, `Preview`, `Viewer`, `Search`. Deux contextes se chevauchent s'ils sont égaux ou si l'un est `Both` et l'autre `List` ou `Line` (`:341-344`). **Le contexte d'une action est fixé dans le code** (`Action::contexts()`, `:349-390`), pas par la touche.
- Une liaison = une combinaison (pas de séquence). Écriture : modificateurs `Ctrl+Alt+Shift+` puis une touche (`parse_keys`, `:620-670`, format décrit dans `docs/shortcuts.md:250`). Affichage en français seulement (`shown()`, `:807-842`).
- Une seule table, `default_keymap()` (`:428-572`), celle de Total Commander.
- Surcharges (`effective()`, `:681-753`) : `[{ "action": …, "keys": [...] }]` dans `settings.keymap`. Une entrée remplace toutes les touches par défaut de son action ; `"keys": []` la laisse sans touche ; une touche prise par une surcharge est retirée de l'action qui l'avait par défaut là où les deux agissent ; une touche déjà prise par une entrée précédente, invalide ou en double est sautée avec une note.
- **Non appliqués aujourd'hui** : le maximum de deux combinaisons par action, et le refus des touches réservées par Windows (ADR 0004, `:19`).
- Plusieurs touches **ne passent pas par la table** et ne seront pas modifiables sans travail en plus : le badge du saut rapide (`keyboard.ts:394-400`), Entrée et les flèches de la ligne de commande et ses touches d'édition (`:146`, `:164`, `:189-209`, `:478`), le défilement de l'aperçu (`:363-391`), Tab et Ctrl C dans la visionneuse (`:341-347`), Échap et Entrée des fenêtres (`views/modalKeys.ts`, `RenameField.tsx`, `CopiesWindow.tsx`), les menus (Historique, Lecteurs, Favoris, onglets, masque, Alt F7 et ses Alt+lettre). Proposition : ces touches restent fixes et l'écran ne les montre pas comme modifiables.
- La table `Action` côté vues (`lib/snapshot.ts`) et `matchKey` (`keyboard.ts:123-127`, avec `matches`, `:87-108`) sont des copies à la main du Rust : chaque action nouvelle les touche.

### Ce que le test `keymap_matches_shortcuts_md` impose (lu)

`shortcuts_md()` (`keymap.rs:1069-1085`) lit chaque ligne de tableau de `docs/shortcuts.md` qui a au moins cinq cellules, prend le libellé (`cells[1]`) et les deux colonnes de touches (`cells[2..4]`), dans une `BTreeMap` par libellé : **une ligne plus loin avec le même libellé écrase la précédente**. Le test (`:1159-1227`) vérifie que les touches par défaut de chaque action de la liste `DONE` (libellé → action, `:881-1025`) sont exactement celles du document, et que chaque action de `default_keymap()` y a une ligne. `shortcuts_md_counts_its_actions` (`:1088-1108`) exige « 130 actions au total. » et 130 libellés.

Conséquences :

- Rendre les touches modifiables ne casse rien : le test ne regarde que `default_keymap()`.
- **Un schéma Explorateur doit avoir sa table documentée.** Proposition : une troisième colonne « Explorateur » dans les tableaux existants de `docs/shortcuts.md` (vide = comme Hold, `—` = sans touche), lue par le même analyseur (`cells[4]` quand elle existe), et un second test `explorer_keymap_matches_shortcuts_md`. **Pas un tableau à part avec les mêmes libellés** : il écraserait les lignes de Hold dans la `BTreeMap` et le test comparerait Hold aux touches de l'Explorateur.
- La liste `DONE` du test est le seul endroit où un libellé français est relié à une action. **L'écran Raccourcis a besoin de ce catalogue** (catégorie, libellé, ordre). Proposition : le sortir du test dans `hold-core` (`keymap/catalog.rs` : `Action::label()`, `Action::category()`, l'ordre des 11 catégories), le test continuant à le comparer à `docs/shortcuts.md`, et l'envoyer aux vues avec l'instantané de Paramètres. Ainsi pas de troisième copie à la main côté TypeScript.
- Les nombres ne concordent pas : la spec générale dit 106 actions (`docs/specs/2026-12-21-hold-design.md:112`), `docs/features.md:128` en dit 117, `docs/shortcuts.md:231` (vérifié par le test) 130. La spec du lot 6 doit dire 130, ou le nombre de lignes modifiables si les touches fixes en sont retirées.

### Modèle proposé

- **Schéma** : `KeyScheme { Hold, Explorer }`, réglage `"keyScheme": "hold" | "explorer"` (défaut `hold`, donc pas de nouvelle version du fichier). `default_keymap(scheme)` donne la table de base ; les surcharges `keymap` s'appliquent par-dessus, avec les règles d'aujourd'hui. Changer de schéma garde les surcharges (à confirmer, point 2) ; « Tout rétablir » vide `keymap`.
- **Import de Total Commander** : ce n'est pas un troisième schéma mais des surcharges calculées depuis `[Shortcuts]` par-dessus le schéma Hold (dont les défauts sont déjà ceux de Total Commander). L'ADR 0004 parle d'un schéma « import » et la maquette montre trois schémas « Berth, Total Commander, Explorateur » alors que la spec en nomme deux : à trancher (point 1).
- **Surcharge** : inchangée, `{ "action", "keys" }`. Deux combinaisons au plus par action, appliqué par `Core` (une troisième est refusée avec une note) et par l'écran.
- **Conflit** : deux liaisons de la même combinaison dans des contextes qui se chevauchent. L'écran le demande à `Core` au moment de la saisie : une intention `keymap_try(action, slot, keys)` rend soit « libre », soit l'action qui la tient, et les choix de la maquette : garder l'ancienne, échanger (l'autre action prend l'ancienne combinaison de celle-ci), ou annuler. La maquette propose aussi « n'agir que dans un contexte (volet, aperçu, ligne de commande) » : **le contexte est fixé par l'action**, pas par la touche ; l'offrir demande un champ `context` dans la surcharge et dans `effective()`. Je propose de ne pas l'offrir au lot 6 (point 6).
- **Touches réservées** : une liste dans `hold-core` refusée à la saisie : toute combinaison avec la touche Windows, Ctrl Alt Suppr, Alt Tab, Ctrl Échap, Alt Échap, Ctrl Maj Échap, Impr écran. Alt F4 reste à Quitter et n'est pas proposée à une autre action (ADR 0004).
- **Export et import** : un fichier JSON, `hold-raccourcis.json` par défaut :

  ```json
  { "format": "hold-keymap", "version": 1, "scheme": "hold",
    "keymap": [ { "action": "tabNew", "keys": ["Ctrl+N"] } ] }
  ```

  Les entrées sont celles de `settings.json`, donc les mêmes règles et les mêmes notes. L'import remplace `keyScheme` et `keymap` après lecture ; ses notes s'affichent. La lecture et l'écriture du fichier passent par un fil de travail (jamais celui de la fenêtre) ; la boîte Ouvrir/Enregistrer est celle de Windows (`tauri-plugin-dialog` ou `hold-win`, à choisir dans le plan).
- **Lettres seules** : un utilisateur de l'Explorateur attend que les lettres tapées sautent au nom. Le choix du schéma Explorateur pourrait proposer `letters: quickJump` (point 2).

---

## 3. `wincmd.ini` et les fichiers de Total Commander

### Où le trouver

Ordre de recherche de Total Commander [WIKI-PATHS] :

1. la variable d'environnement `COMMANDER_INI` (Total Commander la pose pour les programmes qu'il lance [CHM `env_vars.htm`] : Hold lancé à part ne la verra en général pas) ;
2. un `wincmd.ini` dans le dossier du programme qui contient `UseIniInProgramDir` (masque de bits : 1 = utilisé si ni registre ni paramètre, 4 = prime sur le registre) [CHM `inisettings2.htm`] ;
3. `HKCU\Software\Ghisler\Total Commander\IniFileName`, puis la même valeur sous `HKLM` (chemin relatif au dossier du programme possible, variables d'environnement à développer) ;
4. par défaut `%APPDATA%\GHISLER\wincmd.ini`.

Le paramètre `/i=fichier.ini` remplace tout cela pour une instance [CHM `commandlineparameters.htm`] : Hold ne peut pas le connaître. Le dossier du programme se lit dans `InstallDir` (« same as in the registry », [CHM `inisettings1.htm`]) ; **non vérifié** : la clé exacte, probablement `HKCU\Software\Ghisler\Total Commander\InstallDir` puis `HKLM`, et sous `Wow6432Node` pour un Total Commander 32 bits.

La spec (« dossier de Total Commander, puis `%APPDATA%\GHISLER` ») est donc incomplète : le registre passe avant `%APPDATA%`. Proposition : suivre l'ordre ci-dessus, dire le chemin trouvé (la maquette le montre), et offrir « Choisir un autre fichier… » quand rien n'est trouvé ou que ce n'est pas le bon.

**Sections redirigées** : `[Configuration] AlternateUserIni=` déplace les sections modifiables par l'utilisateur vers un autre fichier, et toute section peut porter `RedirectSection=` (1 = vers `AlternateUserIni`, ou un nom de fichier) ; ces redirections ne valent que dans le fichier principal ; `[Shortcuts]` et `[ShortcutsWin]` restent toujours dans le fichier principal [CHM `inisettings.htm`]. L'import doit les suivre, sinon il manque `[DirMenu]` ou les onglets.

**Autres fichiers** :

- `wincmd.key` est **la clé de licence** [CHM `inisettings1.htm`, `KeyPath=` ; `updatessupport.htm`] : Hold ne le lit jamais.
- `usercmd.ini` est toujours dans le dossier de `wincmd.ini` [FORUM-USERCMD] ; il définit les commandes `em_…` (`[em_Nom]`, `cmd=`, `param=`). Il ne sert qu'à nommer ces commandes dans le rapport d'import : elles ne s'importent pas.
- `wcx_ftp.ini` (connexions FTP, mots de passe) : pas lu au lot 6.

### Encodage

« Windows functions do NOT support UTF-8-encoded INI files. […] Please save INI files either as ANSI (plain text) or as UTF-16 LE (little endian). » [CHM `inisettings.htm`]. Les fichiers UTF-16 sont lus depuis Total Commander 7.50 [HISTORY]. Total Commander écrit `[Configuration] SetEncoding=äö.do.not.remove` pour empêcher le Bloc-notes de le réenregistrer en UTF-8 [CHM `inisettings2.htm`]. Dans un fichier ANSI, une valeur qui contient de l'Unicode est écrite en UTF-8 précédée d'une marque `EF BB BF` [HISTORY, entrées 03.11.15, 04.03.20, 10.04.20 : **le format par valeur n'est pas décrit explicitement**, à confirmer sur un vrai fichier].

Lecture proposée :

1. marque `FF FE` en tête : UTF-16 LE ;
2. marque `EF BB BF` en tête, ou fichier entièrement UTF-8 valide sans octet ≥ 0x80 hors UTF-8 : UTF-8 (cas du Bloc-notes) ;
3. sinon ANSI dans la page de code du système (`GetACP`, dans `hold-win`), et toute valeur qui commence par `EF BB BF` décodée en UTF-8.

Fins de ligne CRLF attendues (non vérifié, LF accepté aussi). Le décodage ANSI demande `encoding_rs` (nouvelle dépendance, à passer par `cargo deny`) ou `MultiByteToWideChar` dans `hold-win`. L'analyseur INI est à écrire (une centaine de lignes) : sections et clés insensibles à la casse, `;` en début de ligne pour un commentaire, première occurrence d'une clé retenue comme `GetPrivateProfileString`. Il vit dans `hold-core` (pur, testé sous Linux) ; la recherche du fichier, le registre et la lecture du disque vivent dans `hold-win` et un fil de `hold-engine`.

### Section par section

| Section | Format (source) | Chez Hold |
|---|---|---|
| `[Shortcuts]` | `CAS+F2=cm_renameonly` : `C` Ctrl, `A` Alt, `S` Maj ; `CAS+F2_params=` paramètres [CHM `inisettings3.htm`]. Valeur : `cm_…`, `em_…` ou numéro de commande [WIKI-CMD]. Touches F jusqu'à F24 [HISTORY]. | **S'importe** en surcharges du schéma Hold, par la table ci-dessous. Un numéro est ramené à son `cm_` par [INC]. `em_…`, une commande sans équivalent ou une entrée avec `_params` non vide : ignorée et dite. **Non vérifié** : les noms des touches (`INS`, `DEL`, `PGUP`, `NUM0`…, relevés dans le binaire, pas dans l'aide), à confirmer sur un vrai `wincmd.ini` ; une touche illisible est ignorée et dite. |
| `[ShortcutsWin]` | Comme `[Shortcuts]`, avec la touche Windows [CHM `inisettings3.htm`]. | **Ignorée** : Hold réserve la touche Windows. |
| `[DirMenu]` | `menuN=` titre, `cmdN=` commande (`cd C:\Dossier`, ou un `cm_…`), `pathN=` chemin pour l'autre volet, `keyN=` touche ; `-` seul = séparateur ; « Submenus are shown with a dash in front of the name. The end of the submenu is shown with two dashes. » ; un caractère (`?` par défaut) cache une entrée [CHM `dlg_dirmenu.htm`, `inisettings3.htm`]. | **S'importe** dans l'arbre des favoris : `cd chemin` → favori `{name, path}` ; `-Nom` → groupe jusqu'au `--` ; `&` du titre retiré ; `\:` final retiré ; `%VAR%` développées. Ignorés et dits : séparateurs (Hold n'en a pas), `cm_…` et autres commandes, `pathN` (cible dans l'autre volet), `keyN`, chemins FTP ou de greffons. Les entrées cachées : importées (à confirmer). Les favoris importés s'ajoutent dans un groupe « Total Commander » plutôt que de remplacer ceux de Hold (point 8). |
| `[LeftTabs]`, `[RightTabs]` ; `[Left]`, `[Right]` | `N_path=`, `N_options=` (champs séparés par `\|` : vue, tri, sens, verrouillage…), `N_caption=` ; « The active tab configuration is not stored here, but in the sections [left] and [right] » : `path=`, `ShowAllDetails`, `sortorder` (0 nom, 1 extension, 2 taille, 3 date, 4 sans tri), `negative Sortorder` ; `activetab=` [CHM `inisettings3.htm`]. | **S'importe** dans la session : un onglet par chemin, l'onglet actif à sa place, le tri et la vue de `[Left]`/`[Right]` pour l'onglet actif. **Non vérifié** : la position du verrou dans `N_options` ; sans certitude, les onglets arrivent déverrouillés. `N_caption` ignoré (Hold n'a pas de titre d'onglet). Un chemin FTP, de greffon ou introuvable est ignoré et dit. Deux volets si Total Commander en avait deux (question ouverte 1 de la spec). |
| Fichiers `.tab` | Sections `[activetabs]`, `[inactivetabs]`, chargés par `opentabs` [CHM `foldertabs.htm`]. | **Pas au lot 6** : ce sont des jeux d'onglets enregistrés, pas les onglets ouverts ; Hold n'a pas de jeux d'onglets (« sessions », lot 8). |
| `[Colors]`, `[ColorsDark]` | `BackColor`, `BackColor2`, `ForeColor`, `MarkColor`, `CursorColor`, `CursorText`, `ColorFilterN=` masque et `ColorFilterNColor=`… ; valeur « red+256*green+65536*blue », `-1` = par défaut [CHM `inisettings3.htm`]. `[ColorsDark]` pour le mode sombre (9.50 et après) [HISTORY]. | **Aucun équivalent** : Hold suit le thème de Berth ou de Windows et n'a pas de réglage de couleurs. Importer demande d'abord d'en créer un (couleurs du curseur, des marques, couleurs par masque) : à trancher (point 5). |
| `[CustomFields]` | `Titles=`, `HeadersN=`, `ContentsN=` (`[=tc.size]`, champs de greffons), `WidthsN=` ; vues dans `[ViewModes]` [CHM `inisettings3.htm`]. Pas de section `[ColumnsView]`. | **Aucun équivalent** : les colonnes de Hold sont fixes. Au mieux, si Hold reçoit un réglage des colonnes visibles et de leur largeur, les champs `tc.name`, `tc.ext`, `tc.size`, `tc.writedate`, `tc.attributes` s'y ramènent ; les champs de greffons jamais. À trancher (point 5). |
| `[Configuration]` | `ShowHiddenSystem`, `SortDirsByName`, `DarkMode`… [CHM `inisettings1.htm`, `inisettings2.htm`] | `ShowHiddenSystem=1` → `showHidden`. Le reste ignoré sans le dire un par un. |
| `[user]`, barres de boutons (`.bar`), `[Associations]`, `[Packer]`, greffons (`wcx`, `wfx`, `wdx`, `wlx`), `usercmd.ini`, `[Alias]`, renommage multiple, Lister | — | **Ignorés**, nommés une fois dans le rapport (« non repris : boutons, menu Démarrer, greffons, associations, commandes utilisateur »). |

### Correspondance `cm_` → `Action`

Noms et numéros lus dans [INC] ; touches par défaut de [KEYBOARD].

| `cm_` | `Action` | | `cm_` | `Action` |
|---|---|---|---|---|
| `cm_List` (F3) | `view` | | `cm_SrcByName` (Ctrl F3) | `sortName` |
| `cm_Edit` (F4) | `edit` | | `cm_SrcByExt` (Ctrl F4) | `sortExt` |
| `cm_Copy` (F5) | `copyToOther` | | `cm_SrcByDateTime` (Ctrl F5) | `sortDate` |
| `cm_RenMov` (F6) | `moveToOther` | | `cm_SrcBySize` (Ctrl F6) | `sortSize` |
| `cm_MkDir` (F7) | `newFolder` | | `cm_SrcUnsorted` | `sortNone` |
| `cm_Delete` (F8) | `delete` | | `cm_SrcNegOrder` | `sortReverse` |
| `cm_RenameOnly` (Maj F6) | `renameInPlace` | | `cm_SrcLong` | `viewDetails` |
| `cm_CopySamePanel` | `duplicate` | | `cm_SrcThumbs` | `viewIcons` |
| `cm_EditNewFile` | `newFile` | | `cm_SwitchHidSys` | `toggleHidden` |
| `cm_PackFiles` (Alt F5) | `compress` | | `cm_Exchange` (Ctrl U) | `swapPanes` |
| `cm_UnpackFiles` (Alt F9) | `unpack` | | `cm_TransferLeft` / `cm_TransferRight` | `openLeft` / `openRight` |
| `cm_TestArchive` | `checkArchive` | | `cm_LeftOpenDrives` / `cm_RightOpenDrives` | `drivesLeft` / `drivesRight` |
| `cm_SrcQuickView` (Ctrl Q) | `quickView` | | `cm_EditPath` | `editPath` |
| `cm_SearchFor` (Alt F7) | `advancedSearch` | | `cm_RereadSource` (Ctrl R) | `refresh` |
| `cm_DirectoryHotlist` (Ctrl D) | `favorites` | | `cm_GoToParent` | `parent` |
| `cm_DirectoryHistory` | `history` | | `cm_GoToRoot` | `driveRoot` |
| `cm_GoToPreviousDir` / `cm_GoToNextDir` | `back` / `forward` | | `cm_OpenNewTab` (Ctrl T) | `tabNew` |
| `cm_OpenDirInNewTab` | `tabOpenUnderCursor` | | `cm_CloseCurrentTab` (Ctrl W) | `tabClose` |
| `cm_CloseAllTabs` (Ctrl Maj W) | `tabCloseOthers` | | `cm_SwitchToNextTab` / `cm_SwitchToPreviousTab` | `tabNext` / `tabPrev` |
| `cm_SrcActivateTab1` … `9` | `tabGo(1…9)` | | `cm_ToggleLockCurrentTab` | `tabLock` |
| `cm_SelectAll` | `markAll` | | `cm_ClearAll` | `unmarkAll` |
| `cm_SpreadSelection` (Num+) | `markMask` | | `cm_ShrinkSelection` (Num-) | `unmarkMask` |
| `cm_ExchangeSelection` | `invertMarks` | | `cm_SelectCurrentExtension` | `markSameExt` |
| `cm_RestoreSelection` | `restoreMarks` | | `cm_CountDirContent` (Alt Maj Entrée) | `folderSizes` |
| `cm_CopyToClipboard` / `cm_CutToClipboard` / `cm_PasteFromClipboard` | `clipCopy` / `clipCut` / `clipPaste` | | `cm_CopyNamesToClip` / `cm_CopyFullNamesToClip` | `copyNames` / `copyPath` |
| `cm_Properties` (Alt Entrée) | `properties` | | `cm_ContextMenu` | `contextMenu` |
| `cm_AddFileNameToCmdline` | `insertName` | | `cm_AddPathToCmdline` | `insertPanePath` |
| `cm_ShowCmdLineHistory` | `commandHistory` | | `cm_QuickFilter` | `quickFilter` |
| `cm_Exit` | `quit` | | | |

Aussi dans [INC] : `cm_AddPathAndFileNameToCmdline` (3022) → `insertPath` ; `cm_SrcActivateTab1` à `9` portent les numéros 5001 à 5009, `cm_RightOpenDrives` 231, `cm_TransferRight` 2025. `cm_CloseAllTabs` (3008) est « Close all », sur `Ctrl Maj W` « Close all open tabs » [KEYBOARD] : le même geste que `tabCloseOthers`, un volet gardant toujours un onglet (déduit). Toute autre commande (`cm_MultiRenameFiles`, `cm_CompareDirs`, `cm_FocusLeft`…, 594 en tout) n'a pas d'équivalent et est dite. Les actions propres à Hold (`searchEverywhere`, `undo`, `twoPanes`…) ne viennent pas de l'import.

**Une touche de Total Commander liée à une commande sans équivalent** : chez Total Commander, cette touche ne fait plus son action par défaut. Deux lectures possibles : la laisser à l'action de Hold qui l'a, ou la libérer (`keys: []` pour cette action si c'était sa seule touche). Proposition : la laisser et le dire (point 9).

### Comment le dire

L'import se fait en deux temps, sans rien écrire dans les fichiers de Total Commander (spec générale, `docs/specs/2026-12-21-hold-design.md:113`) :

1. **Lecture** (fil de travail) : Hold rend un rapport par rubrique cochable : « 23 raccourcis, dont 4 non repris », « 41 favoris en 6 groupes », « 7 onglets à gauche, 3 à droite », et la liste de ce qui n'est pas repris avec sa raison (« `Ctrl Maj M` : `cm_MultiRenameFiles`, pas encore dans Hold », « `em_notepad` : commande utilisateur », « couleurs : Hold n'a pas de réglage de couleurs »).
2. **Application** des rubriques choisies : une seule intention, qui garde l'état d'avant pour « Annuler l'import » (maquette) jusqu'à la fermeture de Paramètres. Une fois Paramètres fermé, Tout rétablir reste possible pour les raccourcis.

---

## 4. Découpage en PR empilées

Dans l'esprit des lots 4 et 5 : une PR de spec, puis des PR de code empilées, le code neuf dans des fichiers neufs (`hold-core/src/settings/document.rs`, `hold-core/src/keymap/{scheme,catalog}.rs`, `hold-core/src/tcimport/`, `hold-engine/src/tcimport.rs`, `hold-win/src/tcimport.rs`, `apps/hold/src/views/settings/`), et dans les fichiers partagés seulement des ajouts courts (un champ `settings` dans `Snapshot`, des variantes d'`Intent`, une ligne `mod`). Chaque PR back pose le contrat que la PR front suivante consomme ; `dev-front` le reçoit décrit avant d'en dépendre.

| PR | Branche | Qui | Contenu | Contrat posé |
|---|---|---|---|---|
| 1 | `docs/lot-6` | design-ux, lead | Spec du lot 6, maquettes des rubriques, ce plan. | — |
| 2 | `feat/lot-6-store` | back | Le document gardé : écriture par-dessus le document lu (`preserve_order`), pas de réécriture d'un fichier inchangé, observateur et relecture, notes dans l'instantané, intention `settings_apply` et modificateurs de `Core` pour `showHidden`, `letters`, `functionBar`, `editor`. Tests : clés inconnues et ordre gardés, fichier inchangé non réécrit, modification extérieure relue, fichier devenu invalide non écrasé. | `Snapshot.settings` (valeurs, notes), `Intent::SettingsApply`, commande `settings_apply`. |
| 3 | `feat/lot-6-window` | front (+ back mince) | La fenêtre Paramètres (seconde fenêtre Tauri, Ctrl , et l'engrenage), ses rubriques, les réglages qui existent déjà (Général, Affichage, Ligne de commande : lettres, barre des touches, éditeur), Annuler et Appliquer. | Action `settings` (Ctrl ,) dans le `keymap` et `docs/shortcuts.md`. |
| 4 | `feat/lot-6-keys` | back | Schémas (`keyScheme`, table Explorateur, colonne de `docs/shortcuts.md` et son test), catalogue des actions sorti de `DONE`, deux combinaisons au plus, touches réservées, `keymap_try` (conflits, échange), export et import du fichier `hold-keymap`. | `Snapshot.settings.keys` (catalogue, schéma, table, conflits), intentions `keymap_try`, `keymap_set`, `keymap_reset`, `keymap_scheme`, `keymap_export`, `keymap_import`. |
| 5 | `feat/lot-6-keys-screen` | front | Paramètres › Raccourcis clavier (`Raccourcis.dc.html`) : liste par catégorie, saisie, conflits sur place, schémas, importer, exporter, tout rétablir. | — |
| 6 | `feat/lot-6-tc-import` | back | Recherche de `wincmd.ini` (variable, dossier du programme, registre, `%APPDATA%`), redirections, encodages, analyseur INI, correspondance `cm_` → `Action`, favoris, onglets, rapport ; tests sur des fichiers d'exemple ANSI, UTF-16 et redirigés. | Intentions `tc_scan(path?)` → rapport, `tc_apply(rubriques)`, `tc_undo`. |
| 7 | `feat/lot-6-tc-screen` | front | Le bandeau « Total Commander trouvé », le rapport, le choix des rubriques, Annuler l'import. | — |

Les PR 2 à 3 et 4 à 5 peuvent avancer en parallèle (back et front) une fois chaque contrat écrit ; la 6 ne dépend que de la 4 (surcharges) et de la 2 (enregistrement). Si colonnes et couleurs entrent au lot 6 (point 5), chacune ajoute une paire back et front, avant la 6.

---

## Risques

1. **Perte des réglages à la main** (déjà vraie aujourd'hui) : tant que la PR 2 n'est pas passée, toute écriture depuis Paramètres l'aggrave. La PR 2 vient en premier.
2. **`preserve_order` est une fonctionnalité globale de `serde_json`** : elle change `Map` dans tout l'espace de travail (Tauri compris). L'égalité ne dépend pas de l'ordre, mais un test qui compare un JSON sérialisé à une chaîne peut casser. À lancer tôt dans la PR 2.
3. **Noms des touches de `[Shortcuts]` non documentés** : la table vient du binaire. Il faut de vrais `wincmd.ini` (celui de jde s'il a Total Commander) pour les tests de la PR 6.
4. **Encodage par valeur** (UTF-8 avec marque dans un fichier ANSI) déduit de l'historique, non décrit : même besoin de fichiers réels.
5. **Clé de registre `InstallDir`** non vérifiée (ruches, Total Commander 32 bits sous `Wow6432Node`).
6. **Copies à la main côté vues** (`Action`, `KeyContext`, `matchKey`) : chaque action et chaque contexte nouveaux les touchent ; le catalogue envoyé par Rust évite d'en ajouter une troisième.
7. **Touches fixes dans les vues** : l'utilisateur peut trouver « incomplet » un écran qui ne les montre pas. La spec doit dire lesquelles restent fixes.
8. **Maquettes manquantes** : seule « Raccourcis clavier » existe (`docs/mockups/canvas/Raccourcis.dc.html`) ; les huit autres rubriques et le rapport d'import n'en ont pas. La PR 3 ne peut pas commencer sans elles (règle maquette d'abord).
9. **Fichier `.bad-`** : un réglage mal écrit à la main renvoie aujourd'hui tout le fichier aux défauts. Avec Paramètres, le dire à l'écran (PR 2) devient nécessaire.

## Points à faire trancher par jde

1. **Schémas** : deux (Hold, Explorateur, la spec) ou trois (« Berth, Total Commander, Explorateur », la maquette) ? Et l'import de Total Commander : un schéma (ADR 0004) ou des surcharges sur le schéma Hold (proposé) ?
2. **Table Explorateur** : qui l'écrit (proposé : design-ux dans la spec, puis la colonne de `docs/shortcuts.md`) ; changer de schéma garde-t-il les surcharges ; le schéma Explorateur envoie-t-il les lettres au saut rapide ?
3. **Fichier modifié à la main pendant que Hold tourne** : relu et appliqué (proposé), ou la règle actuelle « Hold fermé » maintenue ?
4. **Appliquer** : par le bouton Appliquer de la maquette (proposé), ou à chaque changement ?
5. **Colonnes et couleurs** de Total Commander : Hold n'en a pas de réglage. Les créer au lot 6 (deux PR de plus), ou les laisser hors de l'import du lot 6 en le disant ?
6. **« N'agir que dans un contexte »** (maquette, conflits) : à retirer au lot 6 (proposé), ou un champ `context` dans les surcharges ?
7. **Touches fixes** des vues (Échap, Entrée des fenêtres, menus, ligne de commande) : non modifiables et non montrées (proposé) ?
8. **Favoris importés** : ajoutés dans un groupe « Total Commander » (proposé) ou à la place de ceux de Hold ?
9. **Touche de Total Commander sans équivalent** : laissée à l'action de Hold (proposé) ou libérée ?
10. **Deux volets** après un import (question ouverte 1 de la spec) : proposé, comme Total Commander les avait.
11. **Nombre d'actions** : 130 (`docs/shortcuts.md`), à reporter dans la spec et `docs/features.md`.
