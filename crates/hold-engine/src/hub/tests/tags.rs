//! The colour tags through the hub (lot 8): `tags.json` read before the first intent, written
//! back after a rename made by Hold, never written when nothing changed.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use hold_core::keymap::Action;
use hold_core::ops::{Done, Outcome, Work};
use hold_core::state::Effects;
use hold_core::tags::{self, TagColor, TagStore};

use super::rig_full;
use crate::hub::FRAME;

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

#[test]
fn tags_are_read_at_start_and_follow_a_rename_into_the_file() {
    let dir = std::env::temp_dir().join(format!("hold-hub-tags-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let file = dir.join("tags.json");
    let mut store = TagStore::default();
    store.toggle(&[p(r"D:\x\a.txt")], TagColor::Green);
    store.rename(TagColor::Green, "À relire");
    tags::save(&file, &store.to_json()).unwrap();
    let written = std::fs::metadata(&file).unwrap().modified().unwrap();
    // (the kept sizes' file only places `tags.json` beside it)
    let r = rig_full(None, FRAME, Some(dir.join("sizes.json")));
    r.ops.behave(|work, _| match work {
        Work::Rename { from, to } => Outcome {
            done: vec![Done::Renamed {
                from: from.clone(),
                to: to.clone(),
            }],
            ..Outcome::default()
        },
        _ => Outcome::default(),
    });
    r.ready();
    r.hub.flush();
    assert_eq!(
        std::fs::metadata(&file).unwrap().modified().unwrap(),
        written,
        "read, not written: nothing changed"
    );
    r.hub.intent_wait(|core| {
        let mut fx = Effects::default();
        for _ in 0..5 {
            let at = core.snapshot().panes[0].tab.cursor_name.clone();
            if at.as_deref() == Some("a.txt") {
                break;
            }
            fx.merge(core.act(Action::Down, 10, 1));
        }
        fx.merge(core.act(Action::RenameInPlace, 10, 1));
        let tab = core.snapshot().panes[0].tab.id;
        fx.merge(core.rename_commit(tab, "z.txt", false));
        fx
    });
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        r.hub.flush();
        let (back, note) = tags::load(&file);
        if note.is_none() && back.tags_of(&p(r"D:\x\z.txt")) == [TagColor::Green] {
            assert!(back.tags_of(&p(r"D:\x\a.txt")).is_empty());
            assert_eq!(back.name(TagColor::Green), "À relire", "the names kept");
            break;
        }
        assert!(Instant::now() < end, "the rename written in time");
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn orphans_counted_off_the_lock_then_removed() {
    let dir = std::env::temp_dir().join(format!("hold-hub-orphans-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let file = dir.join("tags.json");
    let mut store = TagStore::default();
    store.toggle(&[p(r"D:\x\a.txt"), p(r"D:\parti.txt")], TagColor::Red);
    tags::save(&file, &store.to_json()).unwrap();
    let r = rig_full(None, FRAME, Some(dir.join("sizes.json")));
    r.ready();
    r.hub.intent_wait(|_| Effects::default());
    let exists = |q: &std::path::Path| q != std::path::Path::new(r"D:\parti.txt");
    assert_eq!(r.hub.tag_orphans(exists), [p(r"D:\parti.txt")]);
    assert_eq!(r.hub.tag_names()[0], "Rouge");
    assert_eq!(r.hub.tag_forget_orphans(exists), 1);
    r.hub.flush();
    let (back, _) = tags::load(&file);
    assert_eq!(back.len(), 1, "a.txt kept");
    assert!(r.hub.tag_orphans(exists).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
