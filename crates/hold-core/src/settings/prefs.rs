//! The settings the Settings window adds (lot 6): Général, Volets et onglets, Ligne de
//! commande. Each has a default, and a value this Hold cannot read takes it, with a note,
//! as `letters` does: a file of 0.5.0 reads as it is, and the version stays 2.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::sort::{SortDir, SortKey, SortSpec};
use crate::state::View;

/// The Theme setting (`theme`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThemeChoice {
    /// Berth's theme and accent, followed as they change; Windows' when Berth is not
    /// installed (« Comme Berth »).
    #[default]
    Berth,
    /// Windows' app theme (« Comme Windows »).
    System,
    /// Always light (« Clair »).
    Light,
    /// Always dark (« Sombre »).
    Dark,
}

/// One of Hold's five accents, Berth's (`accent`); `null` in the file is Berth's under « Comme
/// Berth », else coral.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Accent {
    /// Corail, Hold's own.
    Coral,
    /// Ambre.
    Amber,
    /// Sauge.
    Sage,
    /// Bleu.
    Blue,
    /// Lavande.
    Lavender,
}

/// What a launch opens (`startup.tabs`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StartupTabs {
    /// The tabs of last time (« Rouvrir les onglets de la dernière fois »).
    #[default]
    Restore,
    /// One tab on the personal folder (« Un onglet sur le dossier personnel »).
    Home,
}

/// How many panes a launch shows (`startup.panes`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StartupPanes {
    /// One (« Un volet »).
    One,
    /// Two (« Deux volets »).
    Two,
    /// As last time (« Comme la dernière fois »).
    #[default]
    Last,
}

/// `startup`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Startup {
    /// `startup.tabs`.
    #[serde(deserialize_with = "or_default")]
    pub tabs: StartupTabs,
    /// `startup.panes`.
    #[serde(deserialize_with = "or_default")]
    pub panes: StartupPanes,
}

/// « Taille de l'interface » (`display.uiScale`): the whole of both windows, title bar
/// included, in percent, on top of Windows' own scale. One of [`UiScale::STEPS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct UiScale(u16);

impl UiScale {
    /// The steps the setting offers, and `Ctrl =` and `Ctrl -` go through.
    pub const STEPS: [u16; 5] = [100, 125, 150, 175, 200];

    /// The scale at `percent`, when it is a step.
    pub fn new(percent: u16) -> Option<Self> {
        Self::STEPS.contains(&percent).then_some(Self(percent))
    }

    /// In percent.
    pub fn percent(self) -> u16 {
        self.0
    }

    /// The next step up (`Ctrl =`); the same at 200 %.
    #[must_use]
    pub fn up(self) -> Self {
        Self::STEPS
            .into_iter()
            .find(|&s| s > self.0)
            .map_or(self, Self)
    }

    /// The next step down (`Ctrl -`); the same at 100 %.
    #[must_use]
    pub fn down(self) -> Self {
        Self::STEPS
            .into_iter()
            .rev()
            .find(|&s| s < self.0)
            .map_or(self, Self)
    }
}

impl Default for UiScale {
    fn default() -> Self {
        Self(100)
    }
}

impl<'de> Deserialize<'de> for UiScale {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let percent = u16::deserialize(d)?;
        Self::new(percent).ok_or_else(|| {
            serde::de::Error::custom(format!("{percent} is not a step of the interface's size"))
        })
    }
}

/// « Taille du texte », the setting `display.uiScale` replaced (`display.textSize`): read
/// from a file written before, as its scale, and no longer written.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
enum TextSize {
    Small,
    Normal,
    Large,
}

impl TextSize {
    /// The owner's choice (2026-12-24): Petite and Normale 100 %, Grande 125 %.
    fn scale(self) -> UiScale {
        match self {
            Self::Small | Self::Normal => UiScale(100),
            Self::Large => UiScale(125),
        }
    }
}

/// `display`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "DisplayRead")]
pub struct Display {
    /// `display.uiScale`.
    pub ui_scale: UiScale,
    /// `display.columns`: the Details view's columns shown, in their order, with the width
    /// pulled in the pane. Always [`columns_kept`].
    pub columns: Vec<Column>,
    /// `display.colorRules`: Couleurs des fichiers. Always [`color_rules_kept`].
    pub color_rules: ColorRules,
}

impl Default for Display {
    fn default() -> Self {
        Self {
            ui_scale: UiScale::default(),
            columns: default_columns(),
            color_rules: ColorRules::default(),
        }
    }
}

/// `display` as a file holds it: `uiScale`, or `textSize` from before it; `columns`;
/// `colorRules`.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct DisplayRead {
    ui_scale: Option<Value>,
    text_size: Option<Value>,
    columns: Option<Value>,
    color_rules: Option<Value>,
}

impl From<DisplayRead> for Display {
    fn from(read: DisplayRead) -> Self {
        // (`uiScale` written wins, even not understood; `textSize` only stands in for it
        // when it is not written)
        let ui_scale = match (read.ui_scale, read.text_size) {
            (Some(v), _) => UiScale::deserialize(v).unwrap_or_default(),
            (None, Some(v)) => {
                TextSize::deserialize(v).map_or_else(|_| UiScale::default(), TextSize::scale)
            }
            (None, None) => UiScale::default(),
        };
        let columns = read
            .columns
            .as_ref()
            .map_or_else(default_columns, columns_read);
        let color_rules = read
            .color_rules
            .as_ref()
            .map_or_else(ColorRules::default, color_rules_read);
        Self {
            ui_scale,
            columns,
            color_rules,
        }
    }
}

/// Couleurs des fichiers (`display.colorRules`): the rules, the first that applies to an
/// entry giving its name a colour, while `enabled`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColorRules {
    /// The switch; off, no name has a colour.
    pub enabled: bool,
    /// In their order: the first that applies wins.
    pub rules: Vec<ColorRule>,
}

/// A rule of Couleurs des fichiers: by masks or by attribute, never both.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColorRule {
    /// Its name, as typed (« Archives »); may be empty.
    #[serde(default)]
    pub name: String,
    /// The masks, split by spaces (`*.exe *.msi`), as [`crate::mask::Mask`] reads them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub masks: Option<String>,
    /// The attribute the entries have.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribute: Option<ColorAttribute>,
    /// `#` and six hex digits (`#C9A24A`), as written.
    pub color: String,
}

/// The attribute of a rule of Couleurs des fichiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ColorAttribute {
    /// Caché.
    Hidden,
    /// Système.
    System,
    /// Lecture seule.
    Readonly,
    /// Compressé.
    Compressed,
    /// Chiffré.
    Encrypted,
}

impl ColorAttribute {
    /// Its bit among an entry's Windows attributes.
    pub fn bit(self) -> u32 {
        use crate::entry::attrs;
        match self {
            Self::Hidden => attrs::HIDDEN,
            Self::System => attrs::SYSTEM,
            Self::Readonly => attrs::READONLY,
            Self::Compressed => attrs::COMPRESSED,
            Self::Encrypted => attrs::ENCRYPTED,
        }
    }
}

/// `rules` as Hold keeps them: a rule by masks (not blank) or by attribute, not both, with a
/// colour `#` and six hex digits; the others are left out. Blank masks count as none.
pub fn color_rules_kept(mut rules: ColorRules) -> ColorRules {
    rules.rules.retain_mut(|r| rule_kept(r).is_ok());
    rules
}

/// Whether Hold keeps the rule `r` (its blank masks made none), or why not (English, for the
/// notes).
fn rule_kept(r: &mut ColorRule) -> Result<(), String> {
    if r.masks.as_deref().is_some_and(|m| m.trim().is_empty()) {
        r.masks = None;
    }
    let hex = r
        .color
        .strip_prefix('#')
        .is_some_and(|h| h.len() == 6 && h.chars().all(|c| c.is_ascii_hexdigit()));
    match (r.masks.is_some(), r.attribute.is_some()) {
        (true, true) => Err("masks and an attribute: one of them only".into()),
        (false, false) => Err("neither masks nor an attribute".into()),
        _ if !hex => Err(format!("colour {:?} is not #RRGGBB", r.color)),
        _ => Ok(()),
    }
}

/// The notes on the rules of `display.colorRules` Hold leaves out, one a rule, counted
/// from 1.
fn color_rules_notes(document: &Value) -> Vec<String> {
    let rules = document
        .pointer("/display/colorRules/rules")
        .and_then(Value::as_array);
    (rules.into_iter().flatten().enumerate())
        .filter_map(|(i, v)| {
            let why = match ColorRule::deserialize(v) {
                Ok(mut r) => rule_kept(&mut r).err()?,
                Err(_) => "not understood".to_string(),
            };
            Some(format!(
                "display.colorRules: rule {} ignored ({why})",
                i + 1
            ))
        })
        .collect()
}

/// `display.colorRules` as written: a rule Hold cannot read is left out; a value that is not
/// an object, the default.
fn color_rules_read(v: &Value) -> ColorRules {
    let Some(o) = v.as_object() else {
        return ColorRules::default();
    };
    let rules = (o
        .get("rules")
        .and_then(Value::as_array)
        .into_iter()
        .flatten())
    .filter_map(|r| ColorRule::deserialize(r).ok())
    .collect();
    color_rules_kept(ColorRules {
        enabled: o.get("enabled").and_then(Value::as_bool).unwrap_or(false),
        rules,
    })
}

/// A column of the Details view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ColumnId {
    /// Nom: always shown.
    Name,
    /// Ext.: unchecked, the extension stays in the name, as in the Explorer.
    Ext,
    /// Taille.
    Size,
    /// Modifié.
    Modified,
    /// Attr.: `L` read-only, `C` hidden, `S` system, `A` archive.
    Attributes,
    /// Git (lot 8): each row's state in a repository, hidden at first; its words come with the
    /// pages of rows (`RowsPage::git`).
    Git,
}

/// A column shown (`display.columns`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Column {
    /// Which.
    pub id: ColumnId,
    /// Its width in pixels, pulled in the pane ([`COLUMN_WIDTHS`]); `None`: the view's own.
    #[serde(default)]
    pub width: Option<u32>,
}

/// The widths a column may be pulled to, in pixels.
pub const COLUMN_WIDTHS: std::ops::RangeInclusive<u32> = 24..=2000;

/// Hold's columns: Nom, Ext., Taille, Modifié, at the view's widths.
pub fn default_columns() -> Vec<Column> {
    [
        ColumnId::Name,
        ColumnId::Ext,
        ColumnId::Size,
        ColumnId::Modified,
    ]
    .into_iter()
    .map(|id| Column { id, width: None })
    .collect()
}

/// `list` as Hold keeps it: Nom always there (first when it was missing), each column once,
/// widths out of [`COLUMN_WIDTHS`] brought into them.
pub fn columns_kept(list: Vec<Column>) -> Vec<Column> {
    let mut out: Vec<Column> = Vec::new();
    for mut c in list {
        if out.iter().any(|o| o.id == c.id) {
            continue;
        }
        c.width = c
            .width
            .map(|w| w.clamp(*COLUMN_WIDTHS.start(), *COLUMN_WIDTHS.end()));
        out.push(c);
    }
    if !out.iter().any(|c| c.id == ColumnId::Name) {
        out.insert(
            0,
            Column {
                id: ColumnId::Name,
                width: None,
            },
        );
    }
    out
}

/// `display.columns` as written: an entry Hold cannot read is left out; a list that is not
/// one, the default.
fn columns_read(v: &Value) -> Vec<Column> {
    let Some(list) = v.as_array() else {
        return default_columns();
    };
    let read: Vec<Column> = list
        .iter()
        .filter_map(|c| Column::deserialize(c).ok())
        .collect();
    columns_kept(read)
}

/// The column a new tab sorts by (`panes.newTabSort.by`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NewTabSortBy {
    /// Nom.
    #[default]
    Name,
    /// Ext.
    Ext,
    /// Date.
    Modified,
    /// Taille.
    Size,
}

/// How a new tab sorts (`panes.newTabSort`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NewTabSort {
    /// The column.
    #[serde(deserialize_with = "or_default")]
    pub by: NewTabSortBy,
    /// Decreasing.
    #[serde(deserialize_with = "or_default")]
    pub desc: bool,
}

impl NewTabSort {
    /// As a tab's sort.
    pub fn spec(self) -> SortSpec {
        SortSpec {
            key: match self.by {
                NewTabSortBy::Name => SortKey::Name,
                NewTabSortBy::Ext => SortKey::Ext,
                NewTabSortBy::Modified => SortKey::Modified,
                NewTabSortBy::Size => SortKey::Size,
            },
            dir: if self.desc {
                SortDir::Desc
            } else {
                SortDir::Asc
            },
        }
    }
}

/// Where Ctrl T opens its tab (`panes.newTabPath`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NewTabPath {
    /// On the same folder: a copy of the active tab (« Sur le même dossier »).
    #[default]
    Same,
    /// On the personal folder (« Sur le dossier personnel »).
    Home,
}

/// Where a new tab goes (`panes.newTabAt`), for every tab Hold opens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NewTabAt {
    /// Right of the active tab (« Après l'onglet actif »).
    #[default]
    AfterActive,
    /// After the last one (« À la fin »).
    End,
}

/// `panes`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Panes {
    /// The view of a new tab that is not a copy (`panes.newTabView`).
    #[serde(deserialize_with = "or_default")]
    pub new_tab_view: View,
    /// The sort of a new tab that is not a copy (`panes.newTabSort`).
    #[serde(deserialize_with = "or_default")]
    pub new_tab_sort: NewTabSort,
    /// `panes.newTabPath`.
    #[serde(deserialize_with = "or_default")]
    pub new_tab_path: NewTabPath,
    /// `panes.newTabAt`.
    #[serde(deserialize_with = "or_default")]
    pub new_tab_at: NewTabAt,
}

/// The side the sidebar is on (`sidebar.side`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SidebarSide {
    /// « À gauche ».
    #[default]
    Left,
    /// « À droite ».
    Right,
}

/// How a drive's room shows in the sidebar (`sidebar.driveSpace`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DriveSpace {
    /// A gauge.
    #[default]
    Gauge,
    /// The free room, written.
    Number,
    /// Nothing.
    None,
}

/// A section of the sidebar Hold knows (`sidebar.sections[].id`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SectionId {
    /// « Favoris ».
    Favorites,
    /// « Dossiers » (Windows' own: Bureau, Documents…).
    Folders,
    /// « Lecteurs ».
    Drives,
    /// « Récents ».
    Recents,
    /// « Connexions » (sources distantes): offered only when Hold can save a connection.
    Connections,
}

impl SectionId {
    /// The known sections, in their default order.
    pub const ALL: [Self; 5] = [
        Self::Favorites,
        Self::Folders,
        Self::Drives,
        Self::Recents,
        Self::Connections,
    ];

    /// Whether a file without the section gets it: all but Connexions, which a Hold without a
    /// remote kind does not write (spec of the sidebar: nothing shows it before).
    pub fn added_when_missing(self) -> bool {
        self != Self::Connections
    }

    /// Whether the section shows by default: all but Récents and Connexions.
    pub fn shown_by_default(self) -> bool {
        !matches!(self, Self::Recents | Self::Connections)
    }

    /// The section as it is by default.
    pub fn default_entry(self) -> SidebarSection {
        SidebarSection {
            id: self,
            shown: self.shown_by_default(),
            folded: false,
        }
    }
}

/// A known section: shown or not, folded or not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SidebarSection {
    /// Which.
    pub id: SectionId,
    /// Its box checked in Paramètres.
    pub shown: bool,
    /// Its title folded in the bar; Hold remembers it.
    pub folded: bool,
}

/// An entry of `sidebar.sections`: a known section, or one Hold does not know (written by a
/// newer Hold, `connections` say, or unreadable), kept as written and at its place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum SectionEntry {
    /// A section Hold knows.
    Known(SidebarSection),
    /// What Hold does not read, written back as it was.
    Kept(Value),
}

impl SectionEntry {
    /// The known section, if it is one.
    pub fn known(&self) -> Option<SidebarSection> {
        match self {
            Self::Known(s) => Some(*s),
            Self::Kept(_) => None,
        }
    }
}

/// The default `sidebar.sections`: the known ones in their order, Récents unchecked; Connexions
/// is not written until it is offered and changed ([`SectionId::added_when_missing`]).
pub fn default_sections() -> Vec<SectionEntry> {
    SectionId::ALL
        .iter()
        .filter(|id| id.added_when_missing())
        .map(|id| SectionEntry::Known(id.default_entry()))
        .collect()
}

/// `sidebar.sections` as written: each entry whose `id` Hold knows, the first time, is read
/// (a `shown` or `folded` not understood takes the section's default); any other entry is
/// kept as it is, at its place; a known section missing is added at its default place.
/// A value that is not a list gives the default.
fn sections_read(v: &Value) -> Vec<SectionEntry> {
    let Some(list) = v.as_array() else {
        return default_sections();
    };
    let mut out: Vec<SectionEntry> = Vec::new();
    for entry in list {
        let id = entry
            .get("id")
            .and_then(|id| SectionId::deserialize(id).ok())
            .filter(|id| !out.iter().any(|e| e.known().is_some_and(|k| k.id == *id)));
        out.push(match id {
            Some(id) => SectionEntry::Known(SidebarSection {
                id,
                shown: entry
                    .get("shown")
                    .and_then(Value::as_bool)
                    .unwrap_or(id.shown_by_default()),
                folded: entry
                    .get("folded")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            }),
            None => SectionEntry::Kept(entry.clone()),
        });
    }
    for (n, id) in SectionId::ALL.iter().enumerate() {
        if !id.added_when_missing() || out.iter().any(|e| e.known().is_some_and(|k| k.id == *id)) {
            continue;
        }
        // after the known section that comes before it by default, else first
        let at = SectionId::ALL[..n]
            .iter()
            .rev()
            .find_map(|before| {
                out.iter()
                    .position(|e| e.known().is_some_and(|k| k.id == *before))
            })
            .map_or(0, |p| p + 1);
        out.insert(at, SectionEntry::Known(id.default_entry()));
    }
    out
}

fn sections_or_default<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<SectionEntry>, D::Error> {
    Ok(sections_read(&Value::deserialize(d)?))
}

/// Windows' folders the sidebar shows (`sidebar.folders`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SidebarFolders {
    /// Bureau.
    #[serde(deserialize_with = "true_or_default")]
    pub desktop: bool,
    /// Documents.
    #[serde(deserialize_with = "true_or_default")]
    pub documents: bool,
    /// Téléchargements.
    #[serde(deserialize_with = "true_or_default")]
    pub downloads: bool,
    /// Images.
    #[serde(deserialize_with = "or_default")]
    pub pictures: bool,
    /// Musique.
    #[serde(deserialize_with = "or_default")]
    pub music: bool,
    /// Vidéos.
    #[serde(deserialize_with = "or_default")]
    pub videos: bool,
}

impl Default for SidebarFolders {
    fn default() -> Self {
        Self {
            desktop: true,
            documents: true,
            downloads: true,
            pictures: false,
            music: false,
            videos: false,
        }
    }
}

/// One of Windows' folders of `sidebar.folders`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FolderId {
    /// Bureau.
    Desktop,
    /// Documents.
    Documents,
    /// Téléchargements.
    Downloads,
    /// Images.
    Pictures,
    /// Musique.
    Music,
    /// Vidéos.
    Videos,
}

impl FolderId {
    /// The folders, in the spec's order.
    pub const ALL: [Self; 6] = [
        Self::Desktop,
        Self::Documents,
        Self::Downloads,
        Self::Pictures,
        Self::Music,
        Self::Videos,
    ];

    /// Its name in the sidebar: the spec's, in French, not Windows' display name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Desktop => "Bureau",
            Self::Documents => "Documents",
            Self::Downloads => "Téléchargements",
            Self::Pictures => "Images",
            Self::Music => "Musique",
            Self::Videos => "Vidéos",
        }
    }

    /// As `settings.json` writes it (`desktop`): the sidebar's row lit says `folder:<key>`.
    pub fn key(self) -> &'static str {
        match self {
            Self::Desktop => "desktop",
            Self::Documents => "documents",
            Self::Downloads => "downloads",
            Self::Pictures => "pictures",
            Self::Music => "music",
            Self::Videos => "videos",
        }
    }
}

impl SidebarFolders {
    /// The box of `id`.
    pub fn shown(&self, id: FolderId) -> bool {
        match id {
            FolderId::Desktop => self.desktop,
            FolderId::Documents => self.documents,
            FolderId::Downloads => self.downloads,
            FolderId::Pictures => self.pictures,
            FolderId::Music => self.music,
            FolderId::Videos => self.videos,
        }
    }

    /// The box of `id`, to change.
    pub fn shown_mut(&mut self, id: FolderId) -> &mut bool {
        match id {
            FolderId::Desktop => &mut self.desktop,
            FolderId::Documents => &mut self.documents,
            FolderId::Downloads => &mut self.downloads,
            FolderId::Pictures => &mut self.pictures,
            FolderId::Music => &mut self.music,
            FolderId::Videos => &mut self.videos,
        }
    }
}

/// The sidebar's widths, in pixels at 100 %.
pub const SIDEBAR_WIDTHS: std::ops::RangeInclusive<u16> = 160..=360;
/// Its width by default.
pub const SIDEBAR_WIDTH: u16 = 220;
/// How many recent folders it can show (`sidebar.recents`).
pub const SIDEBAR_RECENTS: [u8; 3] = [5, 10, 15];

fn width_or_default<'de, D: Deserializer<'de>>(d: D) -> Result<u16, D::Error> {
    Ok(Value::deserialize(d)?.as_u64().map_or(SIDEBAR_WIDTH, |w| {
        u16::try_from(w)
            .unwrap_or(u16::MAX)
            .clamp(*SIDEBAR_WIDTHS.start(), *SIDEBAR_WIDTHS.end())
    }))
}

fn recents_or_default<'de, D: Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
    Ok(Value::deserialize(d)?
        .as_u64()
        .and_then(|n| u8::try_from(n).ok())
        .filter(|n| SIDEBAR_RECENTS.contains(n))
        .unwrap_or(SIDEBAR_RECENTS[0]))
}

/// `sidebar`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Sidebar {
    /// Shown (Ctrl Maj B, the title bar's button).
    #[serde(deserialize_with = "true_or_default")]
    pub visible: bool,
    /// `side`.
    #[serde(deserialize_with = "or_default")]
    pub side: SidebarSide,
    /// Its width, in [`SIDEBAR_WIDTHS`].
    #[serde(deserialize_with = "width_or_default")]
    pub width: u16,
    /// The sections, in their order.
    #[serde(deserialize_with = "sections_or_default")]
    pub sections: Vec<SectionEntry>,
    /// `folders`.
    #[serde(deserialize_with = "or_default")]
    pub folders: SidebarFolders,
    /// `driveSpace`.
    #[serde(deserialize_with = "or_default")]
    pub drive_space: DriveSpace,
    /// How many recent folders show, one of [`SIDEBAR_RECENTS`].
    #[serde(deserialize_with = "recents_or_default")]
    pub recents: u8,
}

impl Default for Sidebar {
    fn default() -> Self {
        Self {
            visible: true,
            side: SidebarSide::default(),
            width: SIDEBAR_WIDTH,
            sections: default_sections(),
            folders: SidebarFolders::default(),
            drive_space: DriveSpace::default(),
            recents: SIDEBAR_RECENTS[0],
        }
    }
}

impl Sidebar {
    /// The known sections, in their order, each once.
    pub fn known_sections(&self) -> Vec<SidebarSection> {
        self.sections
            .iter()
            .filter_map(SectionEntry::known)
            .collect()
    }

    /// Puts `known` in the places of the known sections, in its order: an entry Hold does not
    /// know stays where it is. `known` holds each known section once, as
    /// [`known_sections`](Self::known_sections) gives them.
    pub fn set_known_sections(&mut self, known: &[SidebarSection]) {
        let mut next = known.iter();
        for entry in &mut self.sections {
            if let SectionEntry::Known(s) = entry
                && let Some(k) = next.next()
            {
                *s = *k;
            }
        }
    }

    /// The known section `id`, to change.
    pub fn section_mut(&mut self, id: SectionId) -> Option<&mut SidebarSection> {
        self.sections.iter_mut().find_map(|e| match e {
            SectionEntry::Known(s) if s.id == id => Some(s),
            _ => None,
        })
    }
}

/// The program that shows the terminal (`commandLine.terminal.host`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TerminalHost {
    /// Terminal Windows (`wt.exe`).
    #[default]
    Wt,
    /// The Windows console.
    Console,
}

/// The shell the terminal runs (`commandLine.terminal.shell`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Shell {
    /// PowerShell 7 (`pwsh.exe`).
    #[default]
    Pwsh,
    /// Windows PowerShell (`powershell.exe`).
    Powershell,
    /// Invite de commandes (`cmd.exe`).
    Cmd,
    /// A WSL distribution, named by `distro`.
    Wsl,
}

/// The terminal Ctrl Alt T opens (`commandLine.terminal`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Terminal {
    /// `host`.
    #[serde(deserialize_with = "or_default")]
    pub host: TerminalHost,
    /// `shell`.
    #[serde(deserialize_with = "or_default")]
    pub shell: Shell,
    /// The WSL distribution, with `shell: "wsl"`; none: WSL's default one, written `null`
    /// (left out, the merge would keep the one written before).
    #[serde(deserialize_with = "or_default")]
    pub distro: Option<String>,
}

/// `commandLine`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CommandLine {
    /// The command line shown under the panes (`commandLine.visible`).
    #[serde(deserialize_with = "true_or_default")]
    pub visible: bool,
    /// `commandLine.terminal`; `None` (`null`) until one is chosen: the default that is
    /// there then, Windows Terminal and PowerShell 7, else the console and Windows
    /// PowerShell, without any alert.
    #[serde(deserialize_with = "or_default")]
    pub terminal: Option<Terminal>,
}

impl Default for CommandLine {
    fn default() -> Self {
        Self {
            visible: true,
            terminal: None,
        }
    }
}

/// The lot 6 settings, written at the top level of `settings.json` beside the others.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Prefs {
    /// `theme`.
    #[serde(deserialize_with = "or_default")]
    pub theme: ThemeChoice,
    /// `accent`: `null` for Berth's under « Comme Berth », else coral.
    #[serde(deserialize_with = "or_default")]
    pub accent: Option<Accent>,
    /// `startup`.
    #[serde(deserialize_with = "or_default")]
    pub startup: Startup,
    /// `display`.
    #[serde(deserialize_with = "or_default")]
    pub display: Display,
    /// `panes`.
    #[serde(deserialize_with = "or_default")]
    pub panes: Panes,
    /// `sidebar`.
    #[serde(deserialize_with = "or_default")]
    pub sidebar: Sidebar,
    /// `commandLine`.
    #[serde(deserialize_with = "or_default")]
    pub command_line: CommandLine,
    /// `delete`.
    #[serde(deserialize_with = "or_default")]
    pub delete: Delete,
    /// `copies`: the speed limit and the check after the copy.
    #[serde(deserialize_with = "or_default")]
    pub copies: Copies,
    /// `indexExcluded`: a folder name (no `\`) is left out wherever it is, a path is that
    /// folder; the folder itself stays found. rustyfiles' list by default.
    #[serde(deserialize_with = "excluded_or_default", default = "default_excluded")]
    pub index_excluded: Vec<String>,
    /// `indexSkipped`: drives indexed by default that are not to be (unchecked in Recherche et
    /// index); the drives added beside the defaults are `indexDrives`.
    #[serde(deserialize_with = "or_default")]
    pub index_skipped: Vec<char>,
    /// `archives`.
    #[serde(deserialize_with = "or_default")]
    pub archives: Archives,
    /// `viewer`.
    #[serde(deserialize_with = "or_default")]
    pub viewer: Viewer,
    /// `keyScheme`: the base keys the user's changes (`keymap`) are laid over.
    #[serde(deserialize_with = "or_default")]
    pub key_scheme: crate::keymap::KeyScheme,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::default(),
            accent: None,
            startup: Startup::default(),
            display: Display::default(),
            panes: Panes::default(),
            sidebar: Sidebar::default(),
            command_line: CommandLine::default(),
            delete: Delete::default(),
            copies: Copies::default(),
            index_excluded: default_excluded(),
            index_skipped: Vec::new(),
            archives: Archives::default(),
            viewer: Viewer::default(),
            key_scheme: crate::keymap::KeyScheme::default(),
        }
    }
}

/// Where F8 and Suppr send what they delete (`delete.default`); Maj Suppr always deletes for
/// good.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DeleteTo {
    /// « Corbeille ».
    #[default]
    Recycle,
    /// « Définitivement ».
    Permanent,
}

/// The fastest a copy may write, in MB/s (`copies.speedLimit`): 1 to 10 000.
pub const SPEED_LIMITS: std::ops::RangeInclusive<u32> = 1..=10_000;

/// `copies`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Copies {
    /// `copies.speedLimit`: MB/s (of 1 048 576 bytes, as the cards count), `None` without
    /// limit. It holds for the copies and moves of Hold's engine, those under way included; a
    /// value out of [`SPEED_LIMITS`] reads as none.
    #[serde(deserialize_with = "speed_or_none")]
    pub speed_limit: Option<u32>,
    /// `copies.verify`: each file copied is read back from the disk and compared with its
    /// original; one that differs is an error of the operation, and a move keeps its original.
    #[serde(deserialize_with = "or_default")]
    pub verify: bool,
}

fn speed_or_none<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
    Ok(Value::deserialize(d)?
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| SPEED_LIMITS.contains(n)))
}

/// `delete`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Delete {
    /// `delete.default`.
    #[serde(deserialize_with = "or_default")]
    pub default: DeleteTo,
    /// `delete.confirmRecycle`: the Delete window asks before the bin. Off, F8 sends to the
    /// bin at once, unless the bin refuses an item (it would be deleted for good: asked).
    #[serde(deserialize_with = "true_or_default")]
    pub confirm_recycle: bool,
}

impl Default for Delete {
    fn default() -> Self {
        Self {
            default: DeleteTo::Recycle,
            confirm_recycle: true,
        }
    }
}

/// What Entrée does on an archive (`archives.enterOpens`); Ctrl PgSuiv always enters it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EnterOpens {
    /// « L'ouvre comme un dossier » (the formats Hold opens; lot 4).
    #[default]
    Folder,
    /// « L'ouvre avec son programme ».
    Program,
}

/// How hard Alt F5 compresses (`archives.level`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PackLevel {
    /// « Rapide ».
    Fast,
    /// « Normale ».
    #[default]
    Normal,
    /// « Forte ».
    Strong,
}

/// How long archive passwords are kept (`archives.rememberPasswords`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RememberPasswords {
    /// « Le temps de la session »: in memory until Hold closes, never on disk.
    #[default]
    Session,
    /// « Jamais retenus ».
    Never,
}

/// `archives`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Archives {
    /// `archives.enterOpens`.
    #[serde(deserialize_with = "or_default")]
    pub enter_opens: EnterOpens,
    /// `archives.format`: what Alt F5 proposes first.
    #[serde(deserialize_with = "or_default")]
    pub format: crate::ops::pack::PackFormat,
    /// `archives.level`.
    #[serde(deserialize_with = "or_default")]
    pub level: PackLevel,
    /// `archives.deleteAfter`: Alt F5 proposes to delete the files compressed.
    #[serde(deserialize_with = "or_default")]
    pub delete_after: bool,
    /// `archives.rememberPasswords`.
    #[serde(deserialize_with = "or_default")]
    pub remember_passwords: RememberPasswords,
}

/// The encoding F3 reads a text in (`viewer.encoding`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ViewerEncoding {
    /// « Détecter (UTF-8 sinon Windows-1252) »: a byte order mark first.
    #[default]
    Auto,
    /// UTF-8.
    Utf8,
    /// UTF-16, little-endian.
    Utf16Le,
    /// UTF-16, big-endian.
    Utf16Be,
    /// Windows-1252.
    Windows1252,
}

/// `viewer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Viewer {
    /// `viewer.wrap`: long lines go to the line in F3.
    #[serde(deserialize_with = "true_or_default")]
    pub wrap: bool,
    /// `viewer.lineNumbers`.
    #[serde(deserialize_with = "or_default")]
    pub line_numbers: bool,
    /// `viewer.encoding`.
    #[serde(deserialize_with = "or_default")]
    pub encoding: ViewerEncoding,
}

impl Default for Viewer {
    fn default() -> Self {
        Self {
            wrap: true,
            line_numbers: false,
            encoding: ViewerEncoding::Auto,
        }
    }
}

/// rustyfiles' list of the folders the index leaves out (`indexExcluded` by default): app
/// data, caches, version-control internals, which hold most of a drive's entries and are
/// rarely searched.
pub const DEFAULT_EXCLUDED: &[&str] = &[
    "AppData",
    "node_modules",
    ".git",
    "$Recycle.Bin",
    "System Volume Information",
    "__pycache__",
    ".cargo",
    ".rustup",
    ".gradle",
    ".nuget",
];

fn default_excluded() -> Vec<String> {
    DEFAULT_EXCLUDED.iter().map(|s| s.to_string()).collect()
}

/// `indexExcluded`: a list of texts, else rustyfiles' list.
fn excluded_or_default<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    Ok(Vec::<String>::deserialize(Value::deserialize(d)?).unwrap_or_else(|_| default_excluded()))
}

/// A value that does not read as `T` reads as its default.
fn or_default<'de, D: Deserializer<'de>, T: serde::de::DeserializeOwned + Default>(
    d: D,
) -> Result<T, D::Error> {
    Ok(T::deserialize(Value::deserialize(d)?).unwrap_or_default())
}

fn true_or_default<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(Value::deserialize(d)?.as_bool().unwrap_or(true))
}

/// Whether `v` reads as `T` as written.
fn reads<T: serde::de::DeserializeOwned>(v: &Value) -> bool {
    T::deserialize(v).is_ok()
}

/// Whether a value reads as a setting's type.
type Reads = fn(&Value) -> bool;

/// The lot 6 settings a document holds and Hold cannot use as written: their path in the
/// file, and whether a value reads. An object read leniently is looked into: a typo in one
/// of its keys is noted by that key.
const LENIENT: &[(&str, Reads)] = &[
    ("theme", reads::<ThemeChoice>),
    ("accent", reads::<Option<Accent>>),
    ("startup", Value::is_object),
    ("startup.tabs", reads::<StartupTabs>),
    ("startup.panes", reads::<StartupPanes>),
    ("display", Value::is_object),
    ("display.uiScale", reads::<UiScale>),
    ("display.textSize", reads::<TextSize>),
    ("display.columns", reads::<Vec<Column>>),
    // (each rule is looked into by `color_rules_notes`, as `color_rules_read` keeps them)
    ("display.colorRules", Value::is_object),
    ("display.colorRules.enabled", Value::is_boolean),
    ("display.colorRules.rules", Value::is_array),
    ("panes", Value::is_object),
    ("panes.newTabView", reads::<View>),
    ("panes.newTabSort", Value::is_object),
    ("panes.newTabSort.by", reads::<NewTabSortBy>),
    ("panes.newTabSort.desc", Value::is_boolean),
    ("panes.newTabPath", reads::<NewTabPath>),
    ("panes.newTabAt", reads::<NewTabAt>),
    ("sidebar", Value::is_object),
    ("sidebar.visible", Value::is_boolean),
    ("sidebar.side", reads::<SidebarSide>),
    ("sidebar.width", Value::is_u64),
    ("sidebar.sections", Value::is_array),
    ("sidebar.folders", Value::is_object),
    ("sidebar.folders.desktop", Value::is_boolean),
    ("sidebar.folders.documents", Value::is_boolean),
    ("sidebar.folders.downloads", Value::is_boolean),
    ("sidebar.folders.pictures", Value::is_boolean),
    ("sidebar.folders.music", Value::is_boolean),
    ("sidebar.folders.videos", Value::is_boolean),
    ("sidebar.driveSpace", reads::<DriveSpace>),
    ("sidebar.recents", |v| {
        v.as_u64()
            .and_then(|n| u8::try_from(n).ok())
            .is_some_and(|n| SIDEBAR_RECENTS.contains(&n))
    }),
    ("commandLine", Value::is_object),
    ("commandLine.visible", Value::is_boolean),
    ("commandLine.terminal", |v| v.is_null() || v.is_object()),
    ("commandLine.terminal.host", reads::<TerminalHost>),
    ("commandLine.terminal.shell", reads::<Shell>),
    ("commandLine.terminal.distro", |v| {
        v.is_null() || v.is_string()
    }),
    ("delete", Value::is_object),
    ("delete.default", reads::<DeleteTo>),
    ("delete.confirmRecycle", Value::is_boolean),
    ("copies", Value::is_object),
    ("copies.speedLimit", |v| {
        v.is_null()
            || v.as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .is_some_and(|n| SPEED_LIMITS.contains(&n))
    }),
    ("copies.verify", Value::is_boolean),
    ("indexExcluded", reads::<Vec<String>>),
    ("indexSkipped", reads::<Vec<char>>),
    ("archives", Value::is_object),
    ("archives.enterOpens", reads::<EnterOpens>),
    ("archives.format", reads::<crate::ops::pack::PackFormat>),
    ("archives.level", reads::<PackLevel>),
    ("archives.deleteAfter", Value::is_boolean),
    ("archives.rememberPasswords", reads::<RememberPasswords>),
    ("viewer", Value::is_object),
    ("viewer.wrap", Value::is_boolean),
    ("viewer.lineNumbers", Value::is_boolean),
    ("viewer.encoding", reads::<ViewerEncoding>),
    ("keyScheme", reads::<crate::keymap::KeyScheme>),
    ("settingsWindow", |v| {
        v.is_null() || reads::<super::WindowPlace>(v)
    }),
];

/// The notes on the lot 6 settings of `document`, one per value not understood.
pub(super) fn notes(document: &Value) -> Vec<String> {
    LENIENT
        .iter()
        .filter_map(|(path, reads)| {
            let v = path.split('.').try_fold(document, |v, key| v.get(key))?;
            (!reads(v)).then(|| format!("{path}: {v} not understood, default used"))
        })
        .chain(color_rules_notes(document))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Rose is gone (jde, PR 5's additions): one written before takes the default, with a
    /// note.
    #[test]
    fn a_rose_accent_written_before_takes_the_default_with_a_note() {
        let v = json!({ "accent": "rose" });
        let p: Prefs = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(p.accent, None);
        assert_eq!(notes(&v), ["accent: \"rose\" not understood, default used"]);
    }

    /// A rule of Couleurs des fichiers Hold leaves out of a file written by hand: a note says
    /// which, and why; the other rules are kept.
    #[test]
    fn a_colour_rule_left_out_says_which() {
        let v = json!({ "display": { "colorRules": { "enabled": true, "rules": [
            { "name": "ok", "masks": "*.zip", "color": "#C9A24A" },
            { "name": "both", "masks": "*.x", "attribute": "system", "color": "#000000" },
            { "name": "neither", "masks": "  ", "color": "#000000" },
            { "name": "red", "masks": "*.z", "color": "red" },
            { "name": "odd", "attribute": "archive", "color": "#000000" } ] } } });
        let p: Prefs = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(p.display.color_rules.rules.len(), 1);
        assert_eq!(
            notes(&v),
            [
                "display.colorRules: rule 2 ignored (masks and an attribute: one of them only)",
                "display.colorRules: rule 3 ignored (neither masks nor an attribute)",
                "display.colorRules: rule 4 ignored (colour \"red\" is not #RRGGBB)",
                "display.colorRules: rule 5 ignored (not understood)",
            ]
        );
        // every rule kept: no note; a value that is not an object: the default, said so
        let good = json!({ "display": { "colorRules": { "enabled": true, "rules": [
            { "name": "ok", "masks": "*.zip", "color": "#C9A24A" } ] } } });
        assert!(notes(&good).is_empty());
        let bad = json!({ "display": { "colorRules": 3 } });
        assert_eq!(
            notes(&bad),
            ["display.colorRules: 3 not understood, default used"]
        );
    }

    /// A lot 6 file has no `sidebar`: the bar shows, with every default, and nothing is noted.
    #[test]
    fn a_file_without_sidebar_shows_the_bar_by_default() {
        let v = json!({ "theme": "dark", "panes": { "newTabAt": "end" } });
        let p: Prefs = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(p.sidebar, Sidebar::default());
        assert!(p.sidebar.visible);
        assert_eq!(p.sidebar.side, SidebarSide::Left);
        assert_eq!(p.sidebar.width, 220);
        assert_eq!(p.sidebar.drive_space, DriveSpace::Gauge);
        assert_eq!(p.sidebar.recents, 5);
        let shown: Vec<_> = (p.sidebar.known_sections().iter())
            .map(|s| (s.id, s.shown, s.folded))
            .collect();
        assert_eq!(
            shown,
            [
                (SectionId::Favorites, true, false),
                (SectionId::Folders, true, false),
                (SectionId::Drives, true, false),
                (SectionId::Recents, false, false),
            ]
        );
        assert!(p.sidebar.folders.desktop && !p.sidebar.folders.music);
        assert!(notes(&v).is_empty());
        assert_eq!(
            serde_json::to_value(Sidebar::default()).unwrap(),
            json!({
                "visible": true, "side": "left", "width": 220,
                "sections": [
                    { "id": "favorites", "shown": true,  "folded": false },
                    { "id": "folders",   "shown": true,  "folded": false },
                    { "id": "drives",    "shown": true,  "folded": false },
                    { "id": "recents",   "shown": false, "folded": false }
                ],
                "folders": { "desktop": true, "documents": true, "downloads": true,
                             "pictures": false, "music": false, "videos": false },
                "driveSpace": "gauge", "recents": 5
            })
        );
    }

    /// An entry of `sections` Hold does not know (a newer Hold's `nuage`, one without
    /// `id`) stays as written and at its place when the file is saved again; a known
    /// section missing comes back at its default place; the first of two the same counts.
    #[test]
    fn unknown_sections_come_back_as_written() {
        let sections = json!([
            { "id": "drives", "shown": false, "folded": true },
            { "id": "nuage", "shown": true, "host": "nas" },
            { "shown": true },
            { "id": "favorites", "shown": true, "folded": false },
            { "id": "drives", "shown": true, "folded": false },
            { "id": "recents", "shown": true, "folded": false }
        ]);
        let doc = json!({ "version": 3, "sidebar": { "sections": sections } });
        let s: super::super::Settings = serde_json::from_value(doc.clone()).unwrap();
        let known: Vec<_> = (s.prefs.sidebar.known_sections().iter())
            .map(|s| (s.id, s.shown, s.folded))
            .collect();
        assert_eq!(
            known,
            [
                (SectionId::Drives, false, true),
                (SectionId::Favorites, true, false),
                (SectionId::Folders, true, false),
                (SectionId::Recents, true, false),
            ]
        );
        let written = super::super::document::merged(&doc, &s);
        assert_eq!(
            written["sidebar"]["sections"],
            json!([
                { "id": "drives", "shown": false, "folded": true },
                { "id": "nuage", "shown": true, "host": "nas" },
                { "shown": true },
                { "id": "favorites", "shown": true, "folded": false },
                { "id": "folders", "shown": true, "folded": false },
                { "id": "drives", "shown": true, "folded": false },
                { "id": "recents", "shown": true, "folded": false }
            ])
        );
        // read again, the same
        let again: super::super::Settings = serde_json::from_value(written).unwrap();
        assert_eq!(again.prefs.sidebar, s.prefs.sidebar);
    }

    /// A `connections` section an earlier Hold kept as unknown is read as Connexions, at its place.
    #[test]
    fn a_connections_section_already_written_is_taken_up() {
        let doc = json!({ "version": 3, "sidebar": { "sections": [
            { "id": "connections", "shown": true, "folded": true },
            { "id": "favorites", "shown": true, "folded": false }
        ] } });
        let s: super::super::Settings = serde_json::from_value(doc).unwrap();
        let first = s.prefs.sidebar.known_sections()[0];
        assert_eq!(
            (first.id, first.shown, first.folded),
            (SectionId::Connections, true, true)
        );
    }

    /// The width is brought into 160 to 360; a side, a drive room or a count of recents Hold
    /// does not know takes the default, and is noted.
    #[test]
    fn the_sidebar_reads_leniently() {
        let read = |sidebar: serde_json::Value| {
            let v = json!({ "sidebar": sidebar });
            let p: Prefs = serde_json::from_value(v.clone()).unwrap();
            (p.sidebar, notes(&v))
        };
        assert_eq!(read(json!({ "width": 50 })).0.width, 160);
        assert_eq!(read(json!({ "width": 9000 })).0.width, 360);
        assert_eq!(read(json!({ "width": 300 })).0.width, 300);
        let (s, n) = read(json!({ "side": "top" }));
        assert_eq!(s.side, SidebarSide::Left);
        assert_eq!(n, ["sidebar.side: \"top\" not understood, default used"]);
        let (s, n) = read(json!({ "side": "right", "driveSpace": "bar", "recents": 7 }));
        assert_eq!(s.side, SidebarSide::Right);
        assert_eq!(s.drive_space, DriveSpace::Gauge);
        assert_eq!(s.recents, 5);
        assert_eq!(n.len(), 2, "{n:?}");
        let (s, n) = read(json!(3));
        assert_eq!(s, Sidebar::default());
        assert_eq!(n, ["sidebar: 3 not understood, default used"]);
        let (s, _) = read(json!({ "visible": false, "sections": "x" }));
        assert!(!s.visible);
        assert_eq!(s.sections, default_sections());
    }

    #[test]
    fn every_setting_has_its_default() {
        let p: Prefs = serde_json::from_value(json!({})).unwrap();
        assert_eq!(p, Prefs::default());
        assert_eq!(p.theme, ThemeChoice::Berth);
        assert_eq!(p.accent, None);
        assert_eq!(p.startup.tabs, StartupTabs::Restore);
        assert_eq!(p.startup.panes, StartupPanes::Last);
        assert_eq!(p.display.ui_scale.percent(), 100);
        assert_eq!(p.panes.new_tab_view, View::Details);
        assert_eq!(p.panes.new_tab_sort.spec(), SortSpec::default());
        assert_eq!(p.panes.new_tab_path, NewTabPath::Same);
        assert_eq!(p.panes.new_tab_at, NewTabAt::AfterActive);
        assert!(p.command_line.visible);
        assert_eq!(p.command_line.terminal, None, "the default that is there");
        assert_eq!(p.delete.default, DeleteTo::Recycle);
        assert!(p.delete.confirm_recycle);
        assert_eq!(p.index_excluded.len(), DEFAULT_EXCLUDED.len());
        assert!(p.index_skipped.is_empty());
        assert_eq!(p.archives.enter_opens, EnterOpens::Folder);
        assert_eq!(p.archives.level, PackLevel::Normal);
        assert_eq!(p.archives.remember_passwords, RememberPasswords::Session);
        assert!(p.viewer.wrap && !p.viewer.line_numbers);
        assert_eq!(p.viewer.encoding, ViewerEncoding::Auto);
    }

    #[test]
    fn every_setting_reads_as_written() {
        let v = json!({
            "theme": "dark", "accent": "sage",
            "startup": { "tabs": "home", "panes": "two" },
            "display": { "uiScale": 150,
                         "columns": [ { "id": "name", "width": 300 }, { "id": "attributes", "width": null }, { "id": "size", "width": 96 } ],
                         "colorRules": { "enabled": true, "rules": [
                             { "name": "Archives", "masks": "*.zip *.7z", "color": "#C9A24A" },
                             { "name": "", "attribute": "compressed", "color": "#5b8def" } ] } },
            "panes": { "newTabView": "icons", "newTabSort": { "by": "size", "desc": true },
                       "newTabPath": "home", "newTabAt": "end" },
            "sidebar": { "visible": false, "side": "right", "width": 300,
                         "sections": [
                             { "id": "drives", "shown": true, "folded": true },
                             { "id": "favorites", "shown": false, "folded": false },
                             { "id": "folders", "shown": true, "folded": false },
                             { "id": "recents", "shown": true, "folded": false } ],
                         "folders": { "desktop": false, "documents": true, "downloads": true,
                                      "pictures": true, "music": false, "videos": false },
                         "driveSpace": "number", "recents": 15 },
            "commandLine": { "visible": false,
                             "terminal": { "host": "console", "shell": "wsl", "distro": "Ubuntu" } },
            "delete": { "default": "permanent", "confirmRecycle": false },
            "copies": { "speedLimit": 20, "verify": true },
            "indexExcluded": [ "node_modules", "D:\\Projets\\archives-2019" ],
            "indexSkipped": [ "D" ],
            "archives": { "enterOpens": "program", "format": "sevenZ", "level": "strong",
                          "deleteAfter": true, "rememberPasswords": "never" },
            "viewer": { "wrap": false, "lineNumbers": true, "encoding": "windows1252" },
            "keyScheme": "explorer"
        });
        let p: Prefs = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(p.delete.default, DeleteTo::Permanent);
        assert!(!p.delete.confirm_recycle);
        assert_eq!(p.index_excluded[1], r"D:\Projets\archives-2019");
        assert_eq!(p.index_skipped, vec!['D']);
        assert_eq!(p.archives.enter_opens, EnterOpens::Program);
        assert_eq!(p.archives.format, crate::ops::pack::PackFormat::SevenZ);
        assert_eq!(p.archives.level, PackLevel::Strong);
        assert!(p.archives.delete_after);
        assert_eq!(p.archives.remember_passwords, RememberPasswords::Never);
        assert!(!p.viewer.wrap && p.viewer.line_numbers);
        assert_eq!(p.viewer.encoding, ViewerEncoding::Windows1252);
        assert_eq!(p.key_scheme, crate::keymap::KeyScheme::Explorer);
        assert_eq!(p.theme, ThemeChoice::Dark);
        assert_eq!(p.accent, Some(Accent::Sage));
        assert_eq!(p.startup.panes, StartupPanes::Two);
        assert_eq!(p.display.ui_scale.percent(), 150);
        assert_eq!(
            p.panes.new_tab_sort.spec(),
            SortSpec {
                key: SortKey::Size,
                dir: SortDir::Desc
            }
        );
        assert_eq!(p.panes.new_tab_at, NewTabAt::End);
        assert!(!p.command_line.visible);
        assert_eq!(
            p.command_line.terminal.as_ref().unwrap().distro.as_deref(),
            Some("Ubuntu")
        );
        assert_eq!(serde_json::to_value(&p).unwrap(), v, "written back as read");
        assert!(notes(&v).is_empty());
    }

    #[test]
    fn a_value_not_understood_takes_its_default_with_a_note() {
        let v = json!({
            "theme": "sepia", "accent": "#ff0000",
            "startup": { "tabs": 3, "panes": "two" },
            "display": "big",
            "panes": { "newTabSort": { "by": "colour" } },
            "commandLine": { "visible": "yes", "terminal": { "shell": "fish" } }
        });
        let p: Prefs = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(p.theme, ThemeChoice::Berth);
        assert_eq!(p.accent, None);
        assert_eq!(p.startup.tabs, StartupTabs::Restore);
        assert_eq!(p.startup.panes, StartupPanes::Two, "its neighbour kept");
        assert_eq!(p.display.ui_scale, UiScale::default());
        assert_eq!(p.panes.new_tab_sort.by, NewTabSortBy::Name);
        assert!(p.command_line.visible);
        // (a terminal written, its shell not understood: that part takes its default)
        assert_eq!(p.command_line.terminal, Some(Terminal::default()));
        let notes = notes(&v);
        for path in [
            "theme",
            "accent",
            "startup.tabs",
            "display",
            "panes.newTabSort.by",
            "commandLine.visible",
            "commandLine.terminal.shell",
        ] {
            assert!(
                notes.iter().any(|n| n.starts_with(&format!("{path}:"))),
                "{path}: {notes:?}"
            );
        }
        assert_eq!(notes.len(), 7, "{notes:?}");
    }

    fn scale_read(display: Value) -> (u16, Vec<String>) {
        let v = json!({ "display": display });
        let p: Prefs = serde_json::from_value(v.clone()).unwrap();
        (p.display.ui_scale.percent(), notes(&v))
    }

    /// The owner's choice (2026-12-24): a `textSize` written before reads as its scale.
    #[test]
    fn a_text_size_written_before_reads_as_its_scale() {
        assert_eq!(scale_read(json!({ "textSize": "small" })), (100, vec![]));
        assert_eq!(scale_read(json!({ "textSize": "normal" })), (100, vec![]));
        assert_eq!(scale_read(json!({ "textSize": "large" })), (125, vec![]));
        let (scale, notes) = scale_read(json!({ "textSize": "huge" }));
        assert_eq!(scale, 100);
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].starts_with("display.textSize:"), "{notes:?}");
    }

    #[test]
    fn a_written_scale_wins_over_a_text_size() {
        let both = json!({ "uiScale": 175, "textSize": "large" });
        assert_eq!(scale_read(both), (175, vec![]));
        // (even not understood: what was written last is the scale)
        let (scale, notes) = scale_read(json!({ "uiScale": 110, "textSize": "large" }));
        assert_eq!(scale, 100);
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].starts_with("display.uiScale:"), "{notes:?}");
    }

    #[test]
    fn the_scale_reads_its_five_steps_only() {
        for step in UiScale::STEPS {
            assert_eq!(scale_read(json!({ "uiScale": step })), (step, vec![]));
        }
        for wrong in [
            json!(0),
            json!(90),
            json!(130),
            json!(250),
            json!("125"),
            json!(1.25),
        ] {
            let (scale, notes) = scale_read(json!({ "uiScale": wrong }));
            assert_eq!((scale, notes.len()), (100, 1), "{wrong}");
        }
    }

    #[test]
    fn the_scale_steps_up_and_down_within_its_bounds() {
        let at = |p| UiScale::new(p).unwrap();
        assert_eq!(at(100).up(), at(125));
        assert_eq!(at(175).up(), at(200));
        assert_eq!(at(200).up(), at(200));
        assert_eq!(at(125).down(), at(100));
        assert_eq!(at(100).down(), at(100));
        assert_eq!(UiScale::new(110), None);
    }

    #[test]
    fn the_scale_is_written_as_a_number_and_text_size_is_not() {
        let p: Prefs =
            serde_json::from_value(json!({ "display": { "textSize": "large" } })).unwrap();
        let display = serde_json::to_value(p).unwrap()["display"].clone();
        assert_eq!(display["uiScale"], json!(125));
        assert!(display.get("textSize").is_none(), "{display}");
    }
}
