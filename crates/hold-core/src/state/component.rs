//! The S3 component in the state (maquette `sources-distantes/composant-s3`, validated by the
//! owner on 2026-12-27): whether hold-s3.exe is installed, read again each time the kinds' cards
//! show and before an S3 connection opens, and whether its last try failed. Without it, an S3
//! connection does not open: the tab stays where it was and the alert line says what to do,
//! nothing is started. Silent, it is said after a try only.

use super::Core;
use crate::remote::{ComponentView, Refusal, RemoteKind};

/// What the state knows of the S3 component.
#[derive(Debug, Default)]
pub(crate) struct Component {
    /// Installed, as last read; `None` before the first reading.
    installed: Option<bool>,
    /// Its last try failed: it did not start or answer.
    silent: bool,
}

impl Core {
    /// The kinds' cards show (the choice of a new connection's kind): whether hold-s3.exe is
    /// installed is read again, a local reading.
    pub fn connection_kinds_shown(&mut self) {
        self.component.installed = Some(self.env.components.installed(RemoteKind::S3));
    }

    /// The S3 component for the snapshot (`connections.s3`).
    pub(crate) fn component_view(&self) -> ComponentView {
        let installed = (self.component.installed)
            .unwrap_or_else(|| self.env.components.installed(RemoteKind::S3));
        ComponentView::of(installed, self.component.silent)
    }

    /// Whether a connection of `kind` may be tried: an S3 one only with its component, read
    /// again now.
    pub(super) fn component_ready(&mut self, kind: RemoteKind) -> bool {
        if kind != RemoteKind::S3 {
            return true;
        }
        let installed = self.env.components.installed(RemoteKind::S3);
        self.component.installed = Some(installed);
        installed
    }

    /// What a try of a connection of `kind` taught of its component: answered (`None`), or
    /// refused with `refusal`.
    pub(super) fn component_answered(&mut self, kind: RemoteKind, refusal: Option<&Refusal>) {
        if kind != RemoteKind::S3 {
            return;
        }
        match refusal {
            Some(Refusal::ComponentMissing) => self.component.installed = Some(false),
            Some(Refusal::ComponentSilent) => {
                self.component.installed = Some(true);
                self.component.silent = true;
            }
            // (another refusal is the service's: the component did answer)
            _ => {
                self.component.installed = Some(true);
                self.component.silent = false;
            }
        }
    }
}
