//! The quick view, the viewer and the editor through the hub (lot 4), with a fake reader.

use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use hold_core::keymap::Action;
use hold_core::snapshot::{ListingState, Snapshot};
use hold_core::state::{Content, Core, PreviewJob, ViewToken};

use super::{Rig, rig};
use crate::icons::Target;
use crate::preview::{Loaded, PreviewSource};

/// Every entry is a text: its name.
pub(in crate::hub) struct Reader;

impl PreviewSource for Reader {
    fn load(&self, job: &PreviewJob, _cancelled: &(dyn Fn() -> bool + Sync)) -> Loaded {
        Loaded {
            facts: vec![["Lu".into(), "oui".into()]],
            text: Some(job.entry.name.clone()),
            bytes: Some(("image/png", Arc::from(&b"PNG"[..]))),
            ..Loaded::new(Content::Text { note: None })
        }
    }

    fn page(&self, _doc: &Loaded, _page: u32, _width: u32) -> Option<Vec<u8>> {
        None
    }
}

impl Rig {
    fn act(&self, action: Action) {
        self.hub.intent(move |core| core.act(action, 10, 1));
    }

    fn text(&self, token: ViewToken) -> Option<String> {
        self.hub.previews().unwrap().text(token)
    }

    /// Waits until the quick view shows `name`'s text, and gives its token.
    fn quick_view_of(&self, name: &str) -> ViewToken {
        let s = self.until(|s| {
            s.preview
                .as_ref()
                .is_some_and(|p| p.name == name && matches!(p.content, Content::Text { .. }))
        });
        s.preview.unwrap().token
    }
}

#[test]
fn the_quick_view_shows_what_was_read_and_frees_it() {
    let r = rig(None);
    let s = r.ready();
    let tab = s.panes[0].tab.id;
    r.act(Action::QuickView);
    r.hub.intent(move |core: &mut Core| {
        let generation = core.snapshot().panes[0].tab.generation;
        core.cursor_to(tab, generation, 2)
    });
    let a = r.quick_view_of("a.txt");
    assert_eq!(r.text(a).as_deref(), Some("a.txt"));
    let shown = r.hub.snapshot().preview.unwrap();
    assert!(shown.facts.contains(&["Lu".into(), "oui".into()]));
    r.act(Action::Down);
    let b = r.quick_view_of("b.txt");
    assert_eq!(r.text(a), None, "the token of what was shown before");
    assert_eq!(r.text(b).as_deref(), Some("b.txt"));
    // an image goes to whoever asks with the token
    let (tx, rx) = mpsc::channel();
    let send = Box::new(move |p| tx.send(p).unwrap());
    r.hub.previews().unwrap().image(b, send);
    let picture = rx.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
    assert_eq!(&picture.bytes[..], b"PNG");
    r.act(Action::QuickView);
    r.until(|s| s.preview.is_none());
    assert_eq!(r.text(b), None, "closed: nothing is kept");
}

#[test]
fn a_program_s_preview_finds_its_icon() {
    let r = rig(None);
    let tab = r.ready().panes[0].tab.id;
    r.act(Action::QuickView);
    r.hub
        .intent(move |core| core.navigate(tab, r"D:\programmes"));
    let on = |s: &Snapshot| s.preview.as_ref().is_some_and(|p| p.name == "setup.exe");
    // (listed first: until then there is no row to go down to)
    r.until(|s| {
        s.panes[0].tab.path == r"D:\programmes" && s.panes[0].tab.listing == ListingState::Ready
    });
    r.act(Action::Down);
    let icon = r.until(on).preview.unwrap().icon;
    assert!(icon.starts_with("f:"), "{icon}");
    r.icons.get(&icon, 1.0, Box::new(|_| {}));
    let file = Target::File(Path::new(r"D:\programmes").join("setup.exe"));
    assert_eq!(r.brush.jobs.lock().unwrap().last().unwrap().target, file);
}

#[test]
fn f4_edits_on_a_worker_and_a_failure_is_told() {
    let r = rig(None);
    let s = r.ready();
    let (tab, generation) = (s.panes[0].tab.id, s.panes[0].tab.generation);
    r.hub.intent(move |core| core.cursor_to(tab, generation, 3));
    r.act(Action::Edit);
    let s = r.until(|s| s.panes[0].tab.alert.is_some());
    let alert = s.panes[0].tab.alert.as_ref().unwrap().text();
    assert_eq!(
        alert,
        "Impossible de lancer « Bloc-notes » : Le fichier spécifié est introuvable."
    );
    let edited = r.app.edited.lock().unwrap().clone();
    let file = PathBuf::from(r"D:\x\b.txt");
    assert_eq!(edited, [(None, file, Some("hold-edit".into()))]);
}
