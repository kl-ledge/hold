use super::*;

fn root(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hold-edition-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn sha(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn journal(copy: &str, received: &[u8]) -> Journal {
    Journal {
        connection: ConnectionId::Saved(1),
        remote: "/etc/nginx/nginx.conf".into(),
        copy: copy.into(),
        received: Identity::Hash(sha(received)),
        received_hash: sha(received),
        received_size: received.len() as u64,
        last: None,
        sends: 0,
        kept: Vec::new(),
    }
}

/// An edition received with `bytes` and its journal written, as F4 leaves it before the editor.
fn received(editions: &Editions, bytes: &[u8]) -> (Edition, Journal) {
    let edition = editions.begin("nginx.conf").expect("begun");
    fs::write(edition.copy(), bytes).expect("received");
    let j = journal("nginx.conf", bytes);
    j.write(edition.dir()).expect("noted");
    (edition, j)
}

#[test]
fn a_journal_reads_back_as_it_was_written() {
    let root = root("again");
    let editions = Editions::new(root.clone());
    let (edition, mut j) = received(&editions, b"a");
    j.last = Some(Send {
        state: SendState::Sending,
        hash: sha(b"b"),
        identity: Identity::Tag("\"e1\"".into()),
    });
    j.sends = 2;
    j.kept = vec!["/etc/nginx/.nginx.conf.hold-old-1".into()];
    j.write(edition.dir()).expect("noted");
    assert_eq!(Journal::read(edition.dir()), Some(j));
    // (written beside then put in place: nothing left beside)
    assert!(!edition.dir().join("edition.json.new").exists());
    drop(edition);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_copy_that_never_changed_goes_with_its_folder() {
    let root = root("unchanged");
    let editions = Editions::new(root.clone());
    let (edition, _) = received(&editions, b"server {}");
    let dir = edition.dir().to_path_buf();
    assert_eq!(edition.finish(), Finished::Removed);
    assert!(!dir.exists());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_copy_sent_back_as_it_is_goes_and_one_changed_since_stays() {
    let root = root("sent");
    let editions = Editions::new(root.clone());
    let (edition, mut j) = received(&editions, b"v1");
    fs::write(edition.copy(), b"v2").expect("saved");
    j.last = Some(Send {
        state: SendState::Sent,
        hash: sha(b"v2"),
        identity: Identity::Hash(sha(b"v2")),
    });
    j.sends = 1;
    j.write(edition.dir()).expect("noted");
    assert_eq!(edition.finish(), Finished::Removed);

    let (edition, mut j) = received(&editions, b"v1");
    j.last = Some(Send {
        state: SendState::Sent,
        hash: sha(b"v2"),
        identity: Identity::Unknown,
    });
    j.write(edition.dir()).expect("noted");
    // (saved again after the send: v3 never went)
    fs::write(edition.copy(), b"v3").expect("saved");
    let dir = edition.dir().to_path_buf();
    let Finished::Kept(kept) = edition.finish() else {
        panic!("a change not sent back must stay");
    };
    assert_eq!(kept.dir, dir);
    assert_eq!(kept.journal, Some(j));
    assert_eq!(fs::read(dir.join("nginx.conf")).expect("kept"), b"v3");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn what_is_kept_whatever_else_it_holds() {
    let root = root("kept");
    let editions = Editions::new(root.clone());
    // a send under way, or one that did not end
    for state in [SendState::ToSend, SendState::Sending] {
        let (edition, mut j) = received(&editions, b"v1");
        fs::write(edition.copy(), b"v2").expect("saved");
        j.last = Some(Send {
            state,
            hash: sha(b"v2"),
            identity: Identity::Unknown,
        });
        j.write(edition.dir()).expect("noted");
        assert!(matches!(edition.finish(), Finished::Kept(_)), "{state:?}");
    }
    // a file more beside the copy (an editor's backup)
    let (edition, _) = received(&editions, b"v1");
    fs::write(edition.dir().join("nginx.conf~"), b"v0").expect("backup");
    let Finished::Kept(kept) = edition.finish() else {
        panic!("a file more must keep the folder");
    };
    assert_eq!(
        kept.files.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(),
        ["nginx.conf", "nginx.conf~"]
    );
    // no copy any more (moved by the editor)
    let (edition, _) = received(&editions, b"v1");
    fs::remove_file(edition.copy()).expect("moved");
    assert!(matches!(edition.finish(), Finished::Kept(_)));
    // a journal cut short
    let (edition, _) = received(&editions, b"v1");
    let text = fs::read(edition.dir().join(JOURNAL)).expect("journal");
    fs::write(edition.dir().join(JOURNAL), &text[..text.len() / 2]).expect("cut");
    let Finished::Kept(kept) = edition.finish() else {
        panic!("a journal that does not read must keep the folder");
    };
    assert_eq!(kept.journal, None);
    // no journal: Hold stopped between the copy and its journal
    let edition = editions.begin("nginx.conf").expect("begun");
    fs::write(edition.copy(), b"v1").expect("received");
    let Finished::Kept(kept) = edition.finish() else {
        panic!("no journal must keep the folder");
    };
    assert_eq!(kept.journal, None);
    assert_eq!(kept.files.len(), 1);
    // nothing of it is removed
    assert_eq!(fs::read_dir(&root).expect("root").count(), 6);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_journal_cannot_name_a_copy_out_of_its_folder() {
    let root = root("escape");
    let editions = Editions::new(root.clone());
    let outside = root.join("outside.txt");
    let (edition, mut j) = received(&editions, b"v1");
    fs::write(&outside, b"v1").expect("outside");
    j.copy = "../outside.txt".into();
    j.write(edition.dir()).expect("noted");
    assert_eq!(Journal::read(edition.dir()), None);
    assert!(matches!(edition.finish(), Finished::Kept(_)));
    assert!(outside.exists());
    assert!(editions.begin("../x").is_err());
    assert!(editions.begin(JOURNAL).is_err());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn the_start_settles_what_no_hold_holds_and_leaves_another_holds_alone() {
    let root = root("start");
    let editions = Editions::new(root.clone());
    // what a Hold that ended left: one settled, one changed and not sent back
    let (left, _) = received(&editions, b"v1");
    let settled = left.dir().to_path_buf();
    let (changed, _) = received(&editions, b"v1");
    fs::write(changed.copy(), b"v2").expect("saved");
    let changed_dir = changed.dir().to_path_buf();
    // (the end of a Hold that crashed: its locks go with it, nothing else)
    drop(left);
    drop(changed);
    // and one of a Hold that still runs, changed too
    let (alive, _) = received(&editions, b"v1");
    fs::write(alive.copy(), b"v2").expect("saved");

    let kept = editions.sweep();
    assert!(!settled.exists());
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].dir, changed_dir);
    assert!(alive.dir().join("nginx.conf").exists());
    // once that Hold is gone too, its edition shows at the next start
    let alive_dir = alive.dir().to_path_buf();
    drop(alive);
    let kept = editions.sweep();
    assert_eq!(kept.len(), 2);
    assert!(kept.iter().any(|k| k.dir == alive_dir));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn two_holds_editing_at_once_never_share_a_folder() {
    let root = root("two");
    let editions = Editions::new(root.clone());
    let other = Editions::new(root.clone());
    let (a, _) = received(&editions, b"a");
    let (b, _) = received(&other, b"b");
    assert_ne!(a.dir(), b.dir());
    // (one holds its folder: the other's start leaves it alone)
    assert!(lock(a.dir()).expect("lock").is_none());
    assert_eq!(other.sweep(), Vec::new());
    assert_eq!(a.finish(), Finished::Removed);
    assert_eq!(b.finish(), Finished::Removed);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_crash_at_each_step_of_an_edition_loses_no_change() {
    // after the copy is received, before its journal
    // after the journal, before the editor saves
    // while the editor saves (a copy half written)
    // during a send back, and between the send and the journal's update
    let root = root("crash");
    let editions = Editions::new(root.clone());
    let steps: [(&str, &[u8], Option<SendState>); 4] = [
        ("received", b"v1", None),
        ("saving", b"v2-half", None),
        ("sending", b"v2", Some(SendState::Sending)),
        ("sent, not noted", b"v2", Some(SendState::ToSend)),
    ];
    let mut expected_kept = Vec::new();
    for (step, now, state) in steps {
        let (edition, mut j) = received(&editions, b"v1");
        fs::write(edition.copy(), now).expect("saved");
        if let Some(state) = state {
            j.last = Some(Send {
                state,
                hash: sha(now),
                identity: Identity::Unknown,
            });
            j.write(edition.dir()).expect("noted");
        }
        if now != b"v1" {
            expected_kept.push((edition.dir().to_path_buf(), step, now.to_vec()));
        }
        // (killed: only the lock goes)
        drop(edition);
    }
    let kept = editions.sweep();
    assert_eq!(kept.len(), expected_kept.len());
    for (dir, step, now) in expected_kept {
        assert!(kept.iter().any(|k| k.dir == dir), "{step}");
        assert_eq!(
            fs::read(dir.join("nginx.conf")).expect("kept"),
            now,
            "{step}"
        );
    }
    let _ = fs::remove_dir_all(&root);
}
