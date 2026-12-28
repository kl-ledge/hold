//! The kinds Hold carries in a program of their own (the owner's choice, 2026-12-27): S3 runs in
//! hold-s3.exe, which the installer always puts beside hold.exe. One missing is a fault (a file
//! removed or quarantined), said as a silent one ([`CHOSEN_AT_INSTALL`]); the scene where S3 stays
//! listed but cannot be chosen nor opened (maquette `sources-distantes/composant-s3`, validated by
//! the owner on 2026-12-27 at 11:23Z) waits for an installer's box. Present but silent, it is said
//! after a try only.

use serde::{Deserialize, Serialize};

use super::RemoteKind;

/// The S3 card at the choice of the kind, without the component.
pub const S3_CARD: &str =
    "Relancez l'installeur de Hold et cochez « Connexions S3 » pour l'ajouter.";

/// Under the address of an S3 connection without the component, and on the alert line when one
/// is opened.
pub const S3_MISSING: &str = "Le composant S3 de Hold n'est pas installé : relancez l'installeur de Hold et cochez « Connexions S3 ».";

/// « Tester » without the component: it fits the form's bottom line.
pub const S3_MISSING_SHORT: &str = "Le composant S3 de Hold n'est pas installé.";

/// The component is there but did not start or answer: after « Tester » and on the alert line
/// after an opening, never before a try (design-ux, 2026-12-27 11:30Z).
pub const S3_SILENT: &str =
    "Le composant S3 de Hold ne répond pas : réinstallez Hold pour le réparer.";

/// Whether the installer lets one leave the component out (« Connexions S3 »). Not in v0.9.12:
/// hold-s3.exe is always installed, so one missing is a fault, a file removed or quarantined,
/// never a choice: it is said as a silent one, the card stays offered, and [`S3_CARD`] and
/// [`S3_MISSING`] wait for the installer's box and its own validated scene (design-ux,
/// 2026-12-28, qitem-20261228112304-e293890b). The two causes stay apart for the journal.
pub const CHOSEN_AT_INSTALL: bool = false;

/// Whether the program of a kind is installed: Windows looks beside hold.exe; the tests say.
pub trait Components: Send + Sync {
    /// Whether `kind` can run here: always for a kind hold.exe carries itself.
    fn installed(&self, kind: RemoteKind) -> bool;
}

/// Every kind installed: Linux and the tests that do not say otherwise.
#[derive(Debug, Default, Clone, Copy)]
pub struct AllInstalled;

impl Components for AllInstalled {
    fn installed(&self, _kind: RemoteKind) -> bool {
        true
    }
}

/// How the S3 component is, for the view.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ComponentState {
    /// Installed, and not known to fail.
    #[default]
    Present,
    /// Not installed: the card is greyed, the form says so, nothing opens.
    Missing,
    /// Installed, but the last try to start it failed: said after a try only.
    Mute,
}

/// The S3 component in the snapshot (`connections.s3`), its texts composed here.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentView {
    /// How it is.
    pub state: ComponentState,
    /// The greyed card's sentence, in place of its example address: `Missing` only.
    pub card: Option<String>,
    /// In coral under the address of an S3 connection: `Missing` only.
    pub line: Option<String>,
    /// What « Tester » says: `Missing` and `Mute`.
    pub short: Option<String>,
}

impl ComponentView {
    /// The view of a component `installed` or not, `silent` at its last try.
    pub fn of(installed: bool, silent: bool) -> Self {
        let text = |s: &str| Some(s.to_string());
        match (installed || !CHOSEN_AT_INSTALL, silent || !installed) {
            (false, _) => Self {
                state: ComponentState::Missing,
                card: text(S3_CARD),
                line: text(S3_MISSING),
                short: text(S3_MISSING_SHORT),
            },
            (true, true) => Self {
                state: ComponentState::Mute,
                card: None,
                line: None,
                short: text(S3_SILENT),
            },
            (true, false) => Self {
                state: ComponentState::Present,
                card: None,
                line: None,
                short: None,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_component_is_said_as_a_silent_one_a_silent_one_only_after_a_try() {
        // (v0.9.12: no box in the installer, a missing file is a fault)
        assert_eq!(
            ComponentView::of(false, false),
            ComponentView::of(true, true)
        );
        let mute = ComponentView::of(true, true);
        assert_eq!(mute.state, ComponentState::Mute);
        assert_eq!((mute.card, mute.line), (None, None));
        assert_eq!(mute.short.as_deref(), Some(S3_SILENT));
        assert_eq!(
            serde_json::to_value(ComponentView::of(true, false)).unwrap(),
            serde_json::json!({ "state": "present", "card": null, "line": null, "short": null })
        );
    }
}
