//! The catalogue of the actions Paramètres › Raccourcis clavier lists: one line per line of
//! `docs/shortcuts.md`, with its label, its category and its place (the test
//! `keymap_matches_shortcuts_md` holds them to the document). The views get it with the
//! snapshot while the Settings window is open: no copy by hand on the TypeScript side.

use serde::{Deserialize, Serialize};

use super::Action;

/// A category of `docs/shortcuts.md`, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KeyCategory {
    /// Navigation.
    Navigation,
    /// Onglets.
    Tabs,
    /// Sélection.
    Selection,
    /// Fichiers.
    Files,
    /// Archives.
    Archives,
    /// Affichage.
    Display,
    /// Recherche.
    Search,
    /// Ligne de commande.
    CommandLine,
    /// Copies.
    Copies,
    /// Aperçu.
    Preview,
    /// Fenêtre et outils.
    WindowTools,
}

impl KeyCategory {
    /// The categories, in the document's order.
    pub const ALL: [KeyCategory; 11] = [
        Self::Navigation,
        Self::Tabs,
        Self::Selection,
        Self::Files,
        Self::Archives,
        Self::Display,
        Self::Search,
        Self::CommandLine,
        Self::Copies,
        Self::Preview,
        Self::WindowTools,
    ];

    /// Its title, as `docs/shortcuts.md` writes it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Navigation => "Navigation",
            Self::Tabs => "Onglets",
            Self::Selection => "Sélection",
            Self::Files => "Fichiers",
            Self::Archives => "Archives",
            Self::Display => "Affichage",
            Self::Search => "Recherche",
            Self::CommandLine => "Ligne de commande",
            Self::Copies => "Copies",
            Self::Preview => "Aperçu",
            Self::WindowTools => "Fenêtre et outils",
        }
    }
}

/// A line whose keys change as a block, by their modifier (`Alt 1…9`, `Ctrl Alt lettre`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Parametric {
    /// « Aller à l'onglet 1 à 9 »: a modifier and a digit 1 to 9.
    TabGo,
    /// « Saut rapide par nom »: a modifier and a letter.
    QuickJump,
}

/// A line of the catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatalogLine {
    /// The label, as `docs/shortcuts.md` writes it.
    pub label: &'static str,
    /// Its category.
    pub category: KeyCategory,
    /// Its action; for a parametric line, the first of the block (`TabGo(1)`,
    /// `QuickJump('A')`).
    pub action: Action,
    /// A line of two keys, one action each (« Page précédente / suivante »): the action of
    /// the second key, « Autre combinaison ».
    pub second: Option<Action>,
}

impl CatalogLine {
    /// Whether Hold does the line's action yet (decision 15).
    pub fn not_yet(&self) -> bool {
        !self.action.is_coded()
    }

    /// Whether its keys change as a block.
    pub fn parametric(&self) -> Option<Parametric> {
        match self.action {
            Action::TabGo(_) => Some(Parametric::TabGo),
            Action::QuickJump(_) => Some(Parametric::QuickJump),
            _ => None,
        }
    }

    /// Whether `action` is one of the line's (any tab or letter of a block).
    pub fn has(&self, action: Action) -> bool {
        self.second == Some(action)
            || match (self.action, action) {
                (Action::TabGo(_), Action::TabGo(_)) => true,
                (Action::QuickJump(_), Action::QuickJump(_)) => true,
                (a, b) => a == b,
            }
    }
}

const fn line(
    label: &'static str,
    category: KeyCategory,
    action: Action,
    second: Option<Action>,
) -> CatalogLine {
    CatalogLine {
        label,
        category,
        action,
        second,
    }
}

/// The lines of `docs/shortcuts.md`, in its order.
pub static CATALOG: &[CatalogLine] = &[
    line(
        "Ouvrir le fichier ou entrer dans le dossier",
        KeyCategory::Navigation,
        Action::Open,
        None,
    ),
    line(
        "Dossier parent",
        KeyCategory::Navigation,
        Action::Parent,
        None,
    ),
    line(
        "Précédent dans l’historique",
        KeyCategory::Navigation,
        Action::Back,
        None,
    ),
    line(
        "Suivant dans l’historique",
        KeyCategory::Navigation,
        Action::Forward,
        None,
    ),
    line(
        "Racine du lecteur",
        KeyCategory::Navigation,
        Action::DriveRoot,
        None,
    ),
    line(
        "Passer à l’autre volet",
        KeyCategory::Navigation,
        Action::OtherPane,
        None,
    ),
    line(
        "Choisir le lecteur, volet gauche",
        KeyCategory::Navigation,
        Action::DrivesLeft,
        None,
    ),
    line(
        "Choisir le lecteur, volet droit",
        KeyCategory::Navigation,
        Action::DrivesRight,
        None,
    ),
    line(
        "Se déconnecter de la source du volet",
        KeyCategory::Navigation,
        Action::Disconnect,
        None,
    ),
    line(
        "Aller à la barre d’adresse",
        KeyCategory::Navigation,
        Action::EditPath,
        None,
    ),
    line(
        "Historique des dossiers",
        KeyCategory::Navigation,
        Action::History,
        None,
    ),
    line(
        "Dossiers favoris",
        KeyCategory::Navigation,
        Action::Favorites,
        None,
    ),
    line(
        "Ouvrir le dossier sous le curseur dans le volet gauche",
        KeyCategory::Navigation,
        Action::OpenLeft,
        None,
    ),
    line(
        "Ouvrir le dossier sous le curseur dans le volet droit",
        KeyCategory::Navigation,
        Action::OpenRight,
        None,
    ),
    line(
        "Échanger les volets",
        KeyCategory::Navigation,
        Action::SwapPanes,
        None,
    ),
    line(
        "Première entrée",
        KeyCategory::Navigation,
        Action::First,
        None,
    ),
    line(
        "Dernière entrée",
        KeyCategory::Navigation,
        Action::Last,
        None,
    ),
    line(
        "Page précédente / suivante",
        KeyCategory::Navigation,
        Action::PageUp,
        Some(Action::PageDown),
    ),
    line(
        "Entrée au-dessus / en dessous",
        KeyCategory::Navigation,
        Action::Up,
        Some(Action::Down),
    ),
    line(
        "Entrée à gauche / à droite (vue Icônes)",
        KeyCategory::Navigation,
        Action::Left,
        Some(Action::Right),
    ),
    line(
        "Saut rapide par nom",
        KeyCategory::Navigation,
        Action::QuickJump('A'),
        None,
    ),
    line("Nouvel onglet", KeyCategory::Tabs, Action::TabNew, None),
    line(
        "Ouvrir le dossier sous le curseur dans un onglet",
        KeyCategory::Tabs,
        Action::TabOpenUnderCursor,
        None,
    ),
    line("Fermer l’onglet", KeyCategory::Tabs, Action::TabClose, None),
    line(
        "Fermer les autres onglets",
        KeyCategory::Tabs,
        Action::TabCloseOthers,
        None,
    ),
    line(
        "Rouvrir l’onglet fermé",
        KeyCategory::Tabs,
        Action::TabReopen,
        None,
    ),
    line("Onglet suivant", KeyCategory::Tabs, Action::TabNext, None),
    line("Onglet précédent", KeyCategory::Tabs, Action::TabPrev, None),
    line(
        "Aller à l’onglet 1 à 9",
        KeyCategory::Tabs,
        Action::TabGo(1),
        None,
    ),
    line(
        "Verrouiller l’onglet",
        KeyCategory::Tabs,
        Action::TabLock,
        None,
    ),
    line(
        "Marquer le fichier sous le curseur",
        KeyCategory::Selection,
        Action::Mark,
        Some(Action::MarkNoSize),
    ),
    line(
        "Étendre la sélection",
        KeyCategory::Selection,
        Action::MarkUp,
        Some(Action::MarkDown),
    ),
    line(
        "Tout sélectionner",
        KeyCategory::Selection,
        Action::MarkAll,
        None,
    ),
    line(
        "Tout désélectionner",
        KeyCategory::Selection,
        Action::UnmarkAll,
        None,
    ),
    line(
        "Sélectionner par masque",
        KeyCategory::Selection,
        Action::MarkMask,
        None,
    ),
    line(
        "Désélectionner par masque",
        KeyCategory::Selection,
        Action::UnmarkMask,
        None,
    ),
    line(
        "Inverser la sélection",
        KeyCategory::Selection,
        Action::InvertMarks,
        None,
    ),
    line(
        "Sélectionner la même extension",
        KeyCategory::Selection,
        Action::MarkSameExt,
        None,
    ),
    line(
        "Restaurer la sélection précédente",
        KeyCategory::Selection,
        Action::RestoreMarks,
        None,
    ),
    line("Aperçu rapide", KeyCategory::Files, Action::QuickView, None),
    line(
        "Utilisation du disque",
        KeyCategory::Files,
        Action::DiskUsage,
        None,
    ),
    line(
        "Chercher les doublons",
        KeyCategory::Files,
        Action::FindDuplicates,
        None,
    ),
    line("Voir", KeyCategory::Files, Action::View, None),
    line("Modifier", KeyCategory::Files, Action::Edit, None),
    line(
        "Nouveau fichier texte",
        KeyCategory::Files,
        Action::NewFile,
        None,
    ),
    line(
        "Copier vers l’autre volet",
        KeyCategory::Files,
        Action::CopyToOther,
        None,
    ),
    line(
        "Dupliquer sur place",
        KeyCategory::Files,
        Action::Duplicate,
        None,
    ),
    line(
        "Déplacer vers l’autre volet",
        KeyCategory::Files,
        Action::MoveToOther,
        None,
    ),
    line(
        "Renommer sur place",
        KeyCategory::Files,
        Action::RenameInPlace,
        None,
    ),
    line(
        "Renommage multiple",
        KeyCategory::Files,
        Action::MultiRename,
        None,
    ),
    line(
        "Nouveau dossier",
        KeyCategory::Files,
        Action::NewFolder,
        None,
    ),
    line(
        "Supprimer (corbeille)",
        KeyCategory::Files,
        Action::Delete,
        None,
    ),
    line(
        "Supprimer définitivement",
        KeyCategory::Files,
        Action::DeletePermanent,
        None,
    ),
    line(
        "Copier dans le presse-papiers",
        KeyCategory::Files,
        Action::ClipCopy,
        None,
    ),
    line("Couper", KeyCategory::Files, Action::ClipCut, None),
    line("Coller", KeyCategory::Files, Action::ClipPaste, None),
    line(
        "Copier le chemin complet",
        KeyCategory::Files,
        Action::CopyPath,
        None,
    ),
    line(
        "Copier les noms seuls",
        KeyCategory::Files,
        Action::CopyNames,
        None,
    ),
    line(
        "Créer un lien",
        KeyCategory::Files,
        Action::CreateLink,
        None,
    ),
    line("Annuler", KeyCategory::Files, Action::Undo, None),
    line("Rétablir", KeyCategory::Files, Action::Redo, None),
    line(
        "Menu contextuel",
        KeyCategory::Files,
        Action::ContextMenu,
        None,
    ),
    line("Propriétés", KeyCategory::Files, Action::Properties, None),
    line(
        "Calculer la taille des dossiers",
        KeyCategory::Files,
        Action::FolderSizes,
        None,
    ),
    line("Étiquette", KeyCategory::Files, Action::Tag, None),
    line(
        "Comparer deux fichiers par contenu",
        KeyCategory::Files,
        Action::CompareFiles,
        None,
    ),
    line(
        "Compresser la sélection",
        KeyCategory::Archives,
        Action::Compress,
        None,
    ),
    line("Extraire", KeyCategory::Archives, Action::Unpack, None),
    line(
        "Tester l’archive",
        KeyCategory::Archives,
        Action::CheckArchive,
        None,
    ),
    line(
        "Entrer dans l’archive ou le dossier",
        KeyCategory::Archives,
        Action::EnterArchive,
        None,
    ),
    line(
        "Vue détails",
        KeyCategory::Display,
        Action::ViewDetails,
        None,
    ),
    line("Vue icônes", KeyCategory::Display, Action::ViewIcons, None),
    line(
        "Un volet / deux volets",
        KeyCategory::Display,
        Action::TwoPanes,
        None,
    ),
    line("Arborescence", KeyCategory::Display, Action::TreeView, None),
    line(
        "Trier par nom",
        KeyCategory::Display,
        Action::SortName,
        None,
    ),
    line(
        "Trier par extension",
        KeyCategory::Display,
        Action::SortExt,
        None,
    ),
    line(
        "Trier par date",
        KeyCategory::Display,
        Action::SortDate,
        None,
    ),
    line(
        "Trier par taille",
        KeyCategory::Display,
        Action::SortSize,
        None,
    ),
    line("Sans tri", KeyCategory::Display, Action::SortNone, None),
    line(
        "Inverser l’ordre du tri",
        KeyCategory::Display,
        Action::SortReverse,
        None,
    ),
    line("Regrouper par", KeyCategory::Display, Action::GroupBy, None),
    line(
        "Afficher les fichiers cachés",
        KeyCategory::Display,
        Action::ToggleHidden,
        None,
    ),
    line(
        "Vue à plat, sous-dossiers compris",
        KeyCategory::Display,
        Action::FlatView,
        None,
    ),
    line("Actualiser", KeyCategory::Display, Action::Refresh, None),
    line(
        "Agrandir l’interface",
        KeyCategory::Display,
        Action::UiScaleUp,
        None,
    ),
    line(
        "Réduire l’interface",
        KeyCategory::Display,
        Action::UiScaleDown,
        None,
    ),
    line(
        "Interface à 100 %",
        KeyCategory::Display,
        Action::UiScaleReset,
        None,
    ),
    line(
        "Plein écran",
        KeyCategory::Display,
        Action::FullScreen,
        None,
    ),
    line(
        "Rechercher dans le dossier ou partout",
        KeyCategory::Search,
        Action::SearchEverywhere,
        None,
    ),
    line(
        "Recherche avancée",
        KeyCategory::Search,
        Action::AdvancedSearch,
        None,
    ),
    line(
        "Rechercher dans le contenu",
        KeyCategory::Search,
        Action::AdvancedSearchContent,
        None,
    ),
    line(
        "Filtrer le volet",
        KeyCategory::Search,
        Action::QuickFilter,
        None,
    ),
    line(
        "Résultat précédent",
        KeyCategory::Search,
        Action::SearchUp,
        None,
    ),
    line(
        "Résultat suivant",
        KeyCategory::Search,
        Action::SearchDown,
        None,
    ),
    line(
        "Page de résultats précédente",
        KeyCategory::Search,
        Action::SearchPageUp,
        None,
    ),
    line(
        "Page de résultats suivante",
        KeyCategory::Search,
        Action::SearchPageDown,
        None,
    ),
    line(
        "Ouvrir le dossier du résultat",
        KeyCategory::Search,
        Action::SearchOpen,
        None,
    ),
    line(
        "Ouvrir le dossier du résultat dans l’autre volet",
        KeyCategory::Search,
        Action::SearchOpenOther,
        None,
    ),
    line(
        "Vider le champ, puis rendre le clavier au volet",
        KeyCategory::Search,
        Action::SearchClose,
        None,
    ),
    line(
        "Passer du dossier à partout, et retour",
        KeyCategory::Search,
        Action::SearchScope,
        None,
    ),
    line(
        "Rendre le clavier au volet",
        KeyCategory::Search,
        Action::SearchLeave,
        None,
    ),
    line(
        "Retirer une recherche de l’historique",
        KeyCategory::Search,
        Action::SearchForget,
        None,
    ),
    line(
        "Mettre tous les résultats dans un onglet",
        KeyCategory::Search,
        Action::SearchAllToPane,
        None,
    ),
    line(
        "Arrêter la recherche",
        KeyCategory::Search,
        Action::SearchStop,
        None,
    ),
    line(
        "Aller à la ligne de commande",
        KeyCategory::CommandLine,
        Action::CommandLine,
        None,
    ),
    line(
        "Insérer le nom sous le curseur",
        KeyCategory::CommandLine,
        Action::InsertName,
        None,
    ),
    line(
        "Insérer le chemin complet",
        KeyCategory::CommandLine,
        Action::InsertPath,
        None,
    ),
    line(
        "Insérer le chemin du volet",
        KeyCategory::CommandLine,
        Action::InsertPanePath,
        None,
    ),
    line(
        "Historique des commandes",
        KeyCategory::CommandLine,
        Action::CommandHistory,
        None,
    ),
    line(
        "Compléter (dans la ligne de commande)",
        KeyCategory::CommandLine,
        Action::Complete,
        None,
    ),
    line(
        "Vider la ligne",
        KeyCategory::CommandLine,
        Action::ClearLine,
        None,
    ),
    line(
        "Ouvrir un terminal ici",
        KeyCategory::CommandLine,
        Action::OpenTerminal,
        None,
    ),
    line(
        "Mettre en file d’attente (fenêtre de copie)",
        KeyCategory::Copies,
        Action::Queue,
        None,
    ),
    line(
        "Afficher la file d’attente",
        KeyCategory::Copies,
        Action::ShowQueue,
        None,
    ),
    line(
        "Afficher le panneau des agents",
        KeyCategory::Copies,
        Action::ShowAgents,
        None,
    ),
    line(
        "Mettre en pause ou reprendre",
        KeyCategory::Copies,
        Action::PauseAll,
        None,
    ),
    line(
        "Annuler la copie en cours",
        KeyCategory::Copies,
        Action::CancelCurrent,
        None,
    ),
    line(
        "Donner le clavier à l’aperçu rapide, le rendre à la liste",
        KeyCategory::Preview,
        Action::FocusPreview,
        None,
    ),
    line(
        "Fermer la visionneuse",
        KeyCategory::Preview,
        Action::ViewerClose,
        None,
    ),
    line(
        "Fichier précédent",
        KeyCategory::Preview,
        Action::ViewerPrevious,
        None,
    ),
    line(
        "Fichier suivant",
        KeyCategory::Preview,
        Action::ViewerNext,
        None,
    ),
    line(
        "Ouvrir le fichier montré",
        KeyCategory::Preview,
        Action::ViewerOpen,
        None,
    ),
    line(
        "Zoom avant / arrière",
        KeyCategory::Preview,
        Action::ZoomIn,
        Some(Action::ZoomOut),
    ),
    line(
        "Taille réelle",
        KeyCategory::Preview,
        Action::ZoomReset,
        None,
    ),
    line(
        "Page du contenu précédente",
        KeyCategory::Preview,
        Action::ScrollPageUp,
        None,
    ),
    line(
        "Page du contenu suivante",
        KeyCategory::Preview,
        Action::ScrollPageDown,
        None,
    ),
    line(
        "Début du contenu",
        KeyCategory::Preview,
        Action::ScrollTop,
        None,
    ),
    line(
        "Fin du contenu",
        KeyCategory::Preview,
        Action::ScrollBottom,
        None,
    ),
    line(
        "Lire une vidéo ou un son, la mettre en pause",
        KeyCategory::Preview,
        Action::MediaPlay,
        None,
    ),
    line(
        "Reculer de 5 secondes",
        KeyCategory::Preview,
        Action::MediaBack,
        None,
    ),
    line(
        "Avancer de 5 secondes",
        KeyCategory::Preview,
        Action::MediaForward,
        None,
    ),
    line(
        "Couper le son, le rendre",
        KeyCategory::Preview,
        Action::MediaMute,
        None,
    ),
    line(
        "Palette de commandes",
        KeyCategory::WindowTools,
        Action::CommandPalette,
        None,
    ),
    line(
        "Paramètres",
        KeyCategory::WindowTools,
        Action::Settings,
        None,
    ),
    line(
        "Afficher ou masquer la barre latérale",
        KeyCategory::WindowTools,
        Action::ToggleSidebar,
        None,
    ),
    line(
        "Nouvelle fenêtre",
        KeyCategory::WindowTools,
        Action::NewWindow,
        None,
    ),
    line(
        "Comparer les dossiers",
        KeyCategory::WindowTools,
        Action::CompareFolders,
        None,
    ),
    line(
        "Synchroniser les dossiers",
        KeyCategory::WindowTools,
        Action::SyncFolders,
        None,
    ),
    line(
        "Menu principal",
        KeyCategory::WindowTools,
        Action::MainMenu,
        None,
    ),
    line("Aide", KeyCategory::WindowTools, Action::Help, None),
    line("Quitter", KeyCategory::WindowTools, Action::Quit, None),
];

impl CatalogLine {
    /// The line `action` is on (any tab of `Alt 1…9`, any letter of the quick jump).
    pub fn of(action: Action) -> Option<&'static CatalogLine> {
        CATALOG.iter().find(|l| l.has(action))
    }
}

impl Action {
    /// The label of the action's line in Paramètres › Raccourcis clavier.
    pub fn label(self) -> &'static str {
        CatalogLine::of(self).map_or("", |l| l.label)
    }
}
