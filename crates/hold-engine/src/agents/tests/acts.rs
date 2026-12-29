//! The requests that act: what is refused before anything starts, what starts, and how it is
//! followed.

use super::*;
use hold_core::path;
use hold_core::state::AGENT_OPS;

const COPY: OnClash = OnClash::Ask;

fn all(paths: &[&str]) -> Vec<String> {
    paths.iter().map(|p| p.to_string()).collect()
}

fn copy(sources: &[&str], folder: &str) -> Request {
    Request::Copy {
        sources: all(sources),
        folder: folder.into(),
        on_conflict: COPY,
    }
}

fn move_to(sources: &[&str], folder: &str) -> Request {
    Request::Move {
        sources: all(sources),
        folder: folder.into(),
        on_conflict: COPY,
    }
}

fn rename(path: &str, name: &str) -> Request {
    Request::Rename {
        path: path.into(),
        name: name.into(),
    }
}

fn create(path: &str) -> Request {
    Request::CreateFolder { path: path.into() }
}

fn compress(sources: &[&str], archive: &str) -> Request {
    Request::Compress {
        sources: all(sources),
        archive: archive.into(),
    }
}

fn extract(archives: &[&str], folder: &str) -> Request {
    Request::Extract {
        archives: all(archives),
        folder: folder.into(),
        on_conflict: OnClash::KeepBoth,
    }
}

fn recycle(paths: &[&str]) -> Request {
    Request::Recycle { paths: all(paths) }
}

fn delete(paths: &[&str]) -> Request {
    Request::DeletePermanently { paths: all(paths) }
}

fn sources_of(work: &Work) -> &[Source] {
    match work {
        Work::Transfer { sources, .. }
        | Work::Recycle { sources }
        | Work::Compress { sources, .. } => sources,
        other => panic!("no sources: {other:?}"),
    }
}

fn file_at(dir: &str, name: &str) -> Source {
    Source::new(Path::new(dir), name, false)
}

impl Client {
    /// The operation `body` started, and whether it can be undone. Before a recycle starts, Hold
    /// reads all the bin of the drive holds, to be sure nothing goes for good: with a full bin and
    /// a busy machine, that takes longer than any other answer.
    #[track_caller]
    pub(super) fn started(&mut self, body: Request) -> (OpId, bool) {
        let patience = match body {
            Request::Recycle { .. } => BIN_READ,
            _ => LONG,
        };
        match self.ask_within(body, patience) {
            Reply::Started { id, undoable } => (id, undoable),
            other => panic!("not started: {other:?}"),
        }
    }

    /// Operation `id`, which Hold waits for `wait_s` seconds at most: the answer may come that
    /// late, and the client waits for it longer still.
    #[track_caller]
    pub(super) fn operation(&mut self, id: OpId, wait_s: u32) -> OperationReply {
        let patience = Duration::from_secs(wait_s.into()) + LONG;
        match self.ask_within(Request::Operation { id, wait_s }, patience) {
            Reply::Operation(op) => op,
            other => panic!("no operation: {other:?}"),
        }
    }

    /// `body` started and over, with what it was.
    #[track_caller]
    fn done(&mut self, r: &Rig, body: Request) -> (Work, OperationReply) {
        let (id, _) = self.started(body);
        let op = self.operation(id, 60);
        (r.fake.works().pop().expect("carried out"), op)
    }
}

impl Fake {
    pub(super) fn works(&self) -> Vec<Work> {
        self.works.lock().unwrap().clone()
    }

    fn behave(&self, f: impl Fn(&Work, &OpCtl) -> Outcome + Send + Sync + 'static) {
        *self.behave.lock().unwrap() = Some(Arc::new(f));
    }

    /// The operations go on until they are cancelled, or the gate opens.
    fn never_end(self: &Arc<Self>) {
        let me = Arc::downgrade(self);
        self.behave(move |_, ctl| {
            let closed = || me.upgrade().is_some_and(|f| !*f.gate.open.lock().unwrap());
            while !ctl.cancelled() && closed() {
                std::thread::sleep(Duration::from_millis(2));
            }
            Outcome {
                cancelled: ctl.cancelled(),
                ..Outcome::default()
            }
        });
    }

    /// Each operation asks about a name.
    fn ask_about_a_name(&self) {
        self.behave(|_, ctl| {
            let facts = Facts {
                size: 1,
                modified_ms: 0,
            };
            let answer = ctl.ask(vec![Conflict {
                source: r"D:\x\a.txt".into(),
                name: "a.txt".into(),
                folder: r"E:\y".into(),
                new: facts,
                existing: facts,
                there: hold_core::ops::Stamp {
                    dir: false,
                    size: 1,
                    modified_ms: 0,
                    id: Some(7),
                },
                mismatched: false,
                free_name: "a (2).txt".into(),
                limit: None,
            }]);
            Outcome {
                cancelled: answer.is_none(),
                ..Outcome::default()
            }
        });
    }
}

#[test]
fn each_request_becomes_its_work() {
    let r = rig();
    let mut agent = r.agent();
    let transfer = |mode, name| Work::Transfer {
        mode,
        sources: vec![file_at(r"D:\x", name)],
        dest: r"E:\y".into(),
        folder: true,
        on_conflict: OnConflict::Ask,
        answers: Vec::new(),
        asked: Vec::new(),
        flat: None,
    };
    let cases = [
        // (tidied on the way)
        (
            copy(&["d:/x/./sous/../a.txt"], "e:/y/"),
            transfer(Mode::Copy, "a.txt"),
        ),
        (
            move_to(&[r"D:\x\b.txt"], r"E:\y"),
            transfer(Mode::Move, "b.txt"),
        ),
        (
            copy(&[r"D:\x\a.txt"], r"D:\x"),
            Work::Duplicate {
                sources: vec![file_at(r"D:\x", "a.txt")],
                name: None,
            },
        ),
        (
            rename(r"D:\x\a.txt", "c.txt"),
            Work::Rename {
                from: r"D:\x\a.txt".into(),
                to: r"D:\x\c.txt".into(),
            },
        ),
        (
            create(r"D:\x\un\deux"),
            Work::NewFolder {
                path: r"D:\x\un\deux".into(),
            },
        ),
        (
            compress(&[r"D:\x\sous"], r"E:\y\sous.7z"),
            Work::Compress {
                sources: vec![Source::new(Path::new(r"D:\x"), "sous", true)],
                dest: r"E:\y\sous.7z".into(),
                format: hold_core::ops::PackFormat::SevenZ,
                level: Default::default(),
                delete_after: false,
            },
        ),
        (
            extract(&[r"D:\x\docs.zip"], r"E:\y"),
            Work::Unpack {
                archives: vec![r"D:\x\docs.zip".into()],
                dest: r"E:\y".into(),
                on_conflict: OnConflict::KeepBoth,
                answers: Vec::new(),
                asked: Vec::new(),
            },
        ),
        (
            recycle(&[r"D:\x\a.txt"]),
            Work::Recycle {
                sources: vec![file_at(r"D:\x", "a.txt")],
            },
        ),
    ];
    for (body, work) in cases {
        let (did, op) = agent.done(&r, body);
        assert_eq!(did, work);
        assert_eq!(op.state, AgentOpState::Done);
    }
}

#[test]
fn a_source_gone_starts_nothing() {
    let r = rig();
    let mut agent = r.agent();
    let (there, gone) = (r"D:\x\a.txt", r"D:\x\parti.txt");
    for body in [
        copy(&[there, gone], r"E:\y"),
        move_to(&[there, gone], r"E:\y"),
        rename(gone, "b"),
        compress(&[there, gone], r"E:\y\a.zip"),
        extract(&[r"D:\x\docs.zip", gone], r"E:\y"),
        recycle(&[there, gone]),
        delete(&[there, gone]),
    ] {
        let why = agent.refused(body);
        assert_eq!(why, r"« D:\x\parti.txt » n'existe pas.");
    }
    let why = agent.refused(copy(&[r"D:\x\interdit"], r"E:\y"));
    assert_eq!(why, r"« D:\x\interdit » : erreur 5");
    assert!(r.fake.works().is_empty());
}

#[test]
fn a_folder_that_is_none_starts_nothing() {
    let r = rig();
    let mut agent = r.agent();
    for (folder, word) in [
        (r"E:\neuf", "créez-le d'abord"),
        (r"D:\x\a.txt", "est un fichier"),
        (r"D:\x\docs.zip", "lecture seule"),
        (r"D:\x\docs.zip\2024", "lecture seule"),
        (r"\\nas", r"\\nas\partage"),
        ("y", "chemin complet"),
        ("<résultats 3>", "chemin complet"),
    ] {
        let archive = format!(r"{folder}\a.zip");
        for body in [
            copy(&[r"D:\x\b.txt"], folder),
            move_to(&[r"D:\x\b.txt"], folder),
            extract(&[r"E:\y\photos.zip"], folder),
            compress(&[r"D:\x\b.txt"], &archive),
        ] {
            // (`\\nas\a.zip` is the root of a share)
            let alone = matches!(body, Request::Compress { .. }) && folder == r"\\nas";
            let word = if alone { "racine" } else { word };
            let why = agent.refused(body);
            assert!(why.contains(word), "{folder}: {why}");
        }
    }
    assert!(r.fake.works().is_empty());
}

#[test]
fn a_root_is_never_acted_on() {
    let r = rig();
    let mut agent = r.agent();
    for root in [
        r"D:\",
        r"d:",
        r"D:\x\..",
        r"\\nas\part",
        r"\\nas",
        r"\\wsl.localhost\Ubuntu",
        r"\\wsl.localhost\Ubuntu\mnt\c",
        r"\\wsl.localhost\Ubuntu\mnt",
        r"\\wsl$\Ubuntu\mnt",
        r"\\wsl$\Ubuntu\home\..\Mnt",
        r"\\?\UNC\wsl$\Ubuntu\mnt\d",
    ] {
        for body in [
            copy(&[root], r"E:\y"),
            move_to(&[root], r"E:\y"),
            rename(root, "z"),
            create(root),
            compress(&[root], r"E:\y\a.zip"),
            recycle(&[root]),
            delete(&[root]),
        ] {
            let why = agent.refused(body);
            assert!(why.contains("est la racine"), "{root}: {why}");
        }
    }
    // by a drive that leads to it
    for root in [r"U:\mnt", r"U:\mnt\c"] {
        for body in [
            copy(&[root], r"E:\y"),
            move_to(&[root], r"E:\y"),
            rename(root, "z"),
            compress(&[root], r"E:\y\a.zip"),
            recycle(&[root]),
            delete(&[root]),
        ] {
            let why = agent.refused(body);
            assert!(why.contains("est la racine"), "{root}: {why}");
        }
    }
    assert!(r.fake.works().is_empty());
}

#[test]
fn a_name_windows_would_read_otherwise_is_refused() {
    let r = rig();
    let mut agent = r.agent();
    for bad in [
        r"D:\x\a.txt:flux",
        r"D:\x\a.txt.",
        r"D:\x\a.txt ",
        r"D:\x.\a.txt",
        r"D:\x\nul",
        r"D:\x\CON.txt",
        r"D:\x\*.txt",
        r"\\?\D:\x\a.txt.",
        r"\\nas\part:x\a",
    ] {
        for body in [
            copy(&[bad], r"E:\y"),
            rename(bad, "z"),
            create(bad),
            recycle(&[bad]),
            delete(&[bad]),
        ] {
            let why = agent.refused(body);
            assert!(why.contains("nom"), "{bad}: {why}");
        }
    }
    for relative in [
        "a.txt",
        r"..\a.txt",
        r"D:a.txt",
        r"\x\a.txt",
        r"\\.\D:\x",
        "",
    ] {
        let why = agent.refused(recycle(&[relative]));
        assert!(why.contains("chemin complet"), "{relative}: {why}");
    }
    for name in ["", "a/b", r"..\a", "nul", "a.", "a:b"] {
        agent.refused(rename(r"D:\x\a.txt", name));
    }
    assert!(r.fake.works().is_empty());
}

#[test]
fn too_many_items_or_none_are_refused_with_the_limit() {
    let r = rig();
    let mut agent = r.agent();
    let many = |n: usize| vec![r"D:\x\a.txt".to_string(); n];
    let copy = |sources| Request::Copy {
        sources,
        folder: r"E:\y".into(),
        on_conflict: COPY,
    };
    let delete = |paths| Request::DeletePermanently { paths };
    assert!(agent.refused(copy(many(10_001))).contains("10000 au plus"));
    assert!(agent.refused(delete(many(1001))).contains("1000 au plus"));
    // (at the limit, the next check answers)
    assert!(agent.refused(copy(many(10_000))).contains("deux fois"));
    assert!(agent.refused(delete(many(1000))).contains("deux fois"));
    for none in [
        copy(vec![]),
        delete(vec![]),
        recycle(&[]),
        extract(&[], r"E:\y"),
    ] {
        assert_eq!(agent.refused(none), "Aucun élément n'est donné.");
    }
}

#[test]
fn an_item_twice_or_in_another_refuses_the_whole() {
    let r = rig();
    let mut agent = r.agent();
    for (paths, word) in [
        ([r"D:\x\a.txt", r"d:\X\A.TXT"], "donné deux fois"),
        ([r"D:\x\sous\c.txt", r"D:\x\sous"], "donné aussi"),
    ] {
        for body in [
            copy(&paths, r"E:\y"),
            move_to(&paths, r"E:\y"),
            compress(&paths, r"E:\y\a.zip"),
            recycle(&paths),
            delete(&paths),
        ] {
            let why = agent.refused(body);
            assert!(why.contains(word), "{why}");
        }
    }
    // the folder into itself, and the items that are there already
    let why = agent.refused(move_to(&[r"D:\x\sous"], r"D:\x\sous"));
    assert_eq!(why, "Impossible de déplacer « sous » dans lui-même.");
    let why = agent.refused(move_to(&[r"D:\x\a.txt"], r"D:\x"));
    assert_eq!(why, "Ces éléments sont déjà dans ce dossier.");
    let why = agent.refused(copy(&[r"E:\y\neuf.txt", r"D:\x\a.txt"], r"D:\x"));
    assert_eq!(why, r"« D:\x\a.txt » est déjà dans ce dossier.");
    let why = agent.refused(Request::Copy {
        sources: all(&[r"D:\x\a.txt"]),
        folder: r"D:\x".into(),
        on_conflict: OnClash::Skip,
    });
    assert_eq!(why, "Ces éléments sont déjà dans ce dossier.");
    assert!(r.fake.works().is_empty());
}

/// Whatever the way to it: a junction, a `subst` drive, the other name of WSL's server.
#[test]
fn the_same_place_by_another_way_is_the_same() {
    let r = rig();
    let mut agent = r.agent();
    for x in [r"D:\vers", r"S:\"] {
        let why = agent.refused(move_to(&[r"D:\x\a.txt"], x));
        assert_eq!(why, "Ces éléments sont déjà dans ce dossier.", "{x}");
        let a = path::join(Path::new(x), "a.txt");
        let why = agent.refused(move_to(&[&a.to_string_lossy()], r"D:\x"));
        assert_eq!(why, "Ces éléments sont déjà dans ce dossier.", "{x}");
        let why = agent.refused(copy(&[r"D:\x\a.txt", r"E:\y\neuf.txt"], x));
        assert!(why.contains("est déjà dans ce dossier"), "{x}: {why}");
        // (a copy goes beside, as in the folder by its own name)
        let (work, _) = agent.done(&r, copy(&[r"D:\x\a.txt"], x));
        assert!(matches!(work, Work::Duplicate { .. }), "{x}: {work:?}");
    }
    let begun = r.fake.works().len();
    for x in [r"D:\vers", r"S:\"] {
        let at = |name: &str| {
            path::join(Path::new(x), name)
                .to_string_lossy()
                .into_owned()
        };
        let why = agent.refused(copy(&[r"D:\x\sous"], &at(r"sous\fond")));
        assert_eq!(why, "Impossible de copier « sous » dans lui-même.", "{x}");
        let why = agent.refused(recycle(&[r"D:\x\a.txt", &at("a.txt")]));
        assert!(why.contains("sont le même élément"), "{x}: {why}");
        let why = agent.refused(delete(&[&at(r"sous\c.txt"), r"D:\x\sous"]));
        assert!(why.contains("donné aussi"), "{x}: {why}");
    }
    let (one, other) = (r"\\wsl.localhost\Ubuntu\h", r"\\wsl$\Ubuntu\h");
    let why = agent.refused(move_to(&[&format!(r"{one}\a")], other));
    assert_eq!(why, "Ces éléments sont déjà dans ce dossier.");
    let why = agent.refused(recycle(&[&format!(r"{one}\a"), &format!(r"{other}\a")]));
    assert!(why.contains("sont le même élément"), "{why}");
    let short = r"D:\x\RAPPOR~1.TXT";
    let why = agent.refused(recycle(&[short, r"D:\x\rapport long.txt"]));
    assert!(why.contains("donné deux fois"), "{why}");
    assert_eq!(r.fake.works().len(), begun);
}

/// A clone has the numbers of its original: two drives of this PC are two places all the same.
#[test]
fn a_cloned_disk_is_another_place() {
    let r = rig();
    let mut agent = r.agent();
    for (from, to) in [
        (r"D:\x\a.txt", r"F:\x"),
        (r"F:\x\a.txt", r"D:\x"),
        (r"D:\x\sous", r"F:\x\sous\fond"),
    ] {
        for (body, how) in [
            (copy(&[from], to), Mode::Copy),
            (move_to(&[from], to), Mode::Move),
        ] {
            let (work, _) = agent.done(&r, body);
            let Work::Transfer { mode, dest, .. } = &work else {
                panic!("{from} to {to}: {work:?}");
            };
            assert_eq!((*mode, dest.as_path()), (how, Path::new(to)));
        }
    }
}

/// Over the network, one number may be one place or two PCs made from one image: a copy goes where
/// it was told, and what would lose a file if it were one place is refused as a doubt.
#[test]
fn one_number_over_the_network_is_a_doubt() {
    let r = rig();
    let mut agent = r.agent();
    let (here, there) = (r"D:\x", r"\\pc\d$\x");
    for (from, to) in [(here, there), (there, here)] {
        let a = format!(r"{from}\a.txt");
        for on_conflict in [OnClash::Ask, OnClash::Skip] {
            let (work, _) = agent.done(
                &r,
                Request::Copy {
                    sources: vec![a.clone()],
                    folder: to.into(),
                    on_conflict,
                },
            );
            assert!(
                matches!(&work, Work::Transfer { dest, .. } if dest == Path::new(to)),
                "{work:?}"
            );
        }
    }
    let begun = r.fake.works().len();
    for (from, to) in [(here, there), (there, here)] {
        // (one of them is enough)
        for sources in [vec!["a.txt"], vec!["b.txt", r"sous\c.txt"]] {
            let sources: Vec<String> = sources.iter().map(|n| format!(r"{from}\{n}")).collect();
            let sources: Vec<&str> = sources.iter().map(String::as_str).collect();
            let why = agent.refused(move_to(&sources, to));
            assert_eq!(
                why,
                format!(
                    "« {from} » et « {to} » semblent être le même dossier, par deux chemins : rien n'est commencé. Donnez les deux par le même chemin."
                )
            );
        }
    }
    for (from, to) in [
        (r"D:\x\sous", r"\\pc\d$\x\sous\fond"),
        (r"\\pc\d$\x\sous", r"D:\x\sous"),
    ] {
        for body in [move_to(&[from], to), copy(&[from], to)] {
            let why = agent.refused(body);
            assert_eq!(
                why,
                format!(
                    "« {to} » semble être « {from} », ou être dedans, par un autre chemin : rien n'est commencé. Donnez les deux par le même chemin."
                )
            );
        }
    }
    assert_eq!(r.fake.works().len(), begun);
}

/// An item goes under the name the disk has for it; a link is itself, not what it leads to.
#[test]
fn an_item_has_the_disk_s_name() {
    let r = rig();
    let mut agent = r.agent();
    let short = r"D:\x\RAPPOR~1.TXT";
    let long = file_at(r"D:\x", "Rapport long.txt");
    for body in [
        copy(&[short], r"E:\y"),
        move_to(&[short], r"E:\y"),
        recycle(&[short]),
        compress(&[short], r"E:\y\a.zip"),
    ] {
        let (work, _) = agent.done(&r, body);
        assert_eq!(sources_of(&work), std::slice::from_ref(&long), "{work:?}");
    }
    let (work, _) = agent.done(&r, rename(short, "z.txt"));
    assert!(matches!(work, Work::Rename { from, .. } if from == long.path));

    // the link D:\x\lien leads to D:\grand: both are two items, and it goes beside what it leads to
    let (work, _) = agent.done(&r, recycle(&[r"D:\x\lien", r"D:\grand"]));
    assert_eq!(sources_of(&work)[0].path, Path::new(r"D:\x\lien"));
    let (work, _) = agent.done(&r, move_to(&[r"D:\x\lien"], r"D:\grand"));
    assert!(matches!(work, Work::Transfer { .. }), "{work:?}");
}

#[test]
fn what_was_left_out_is_told() {
    let r = rig();
    r.fake.behave(|_, _| Outcome {
        links: 2,
        links_named: vec![r"sous\lien".into(), "rond".into()],
        skipped: 3,
        ..Outcome::default()
    });
    let mut agent = r.agent();
    let (_, op) = agent.done(&r, compress(&[r"D:\x\sous"], r"E:\y\a.zip"));
    assert_eq!(op.state, AgentOpState::Done);
    let left = op.left_out;
    assert_eq!((left.links, left.skipped), (2, 3));
    assert_eq!(left.links_named, [r"sous\lien", "rond"]);
}

#[test]
fn recycling_on_a_share_is_refused_whole() {
    let r = rig();
    let mut agent = r.agent();
    let refused = [r"D:\x\gros.bin", r"\\nas\part\y\f.txt"];
    let why = agent.refused(recycle(&[r"D:\x\a.txt", refused[0], refused[1]]));
    for word in refused.iter().chain(&["delete_permanently"]) {
        assert!(why.contains(word), "{why}");
    }
    assert!(!why.contains("a.txt"), "{why}");
    assert!(r.fake.works().is_empty());
}

#[test]
fn a_copy_to_a_share_says_it_cannot_be_undone() {
    let r = rig();
    let mut agent = r.agent();
    let share = r"\\nas\part\y";
    let mut undoable = |body| {
        let (id, undoable) = agent.started(body);
        agent.operation(id, 60);
        undoable
    };
    for (folder, bin) in [(share, false), (r"E:\y", true)] {
        assert_eq!(undoable(copy(&[r"D:\x\a.txt"], folder)), bin);
        assert_eq!(undoable(extract(&[r"D:\x\docs.zip"], folder)), bin);
        let at = |name: &str| format!(r"{folder}\{name}");
        assert_eq!(undoable(compress(&[r"D:\x\a.txt"], &at("a.zip"))), bin);
        assert_eq!(undoable(create(&at("neuf"))), bin);
        // (no bin is needed to undo these)
        assert!(undoable(move_to(&[r"D:\x\b.txt"], folder)));
    }
    assert!(undoable(rename(r"\\nas\part\y\f.txt", "g.txt")));
    assert!(undoable(recycle(&[r"D:\x\a.txt"])));
}

#[test]
fn one_file_comes_out_of_an_archive() {
    let r = rig();
    let mut agent = r.agent();
    // (its name as the archive has it)
    let from = r"D:\x\docs.zip\2024\FACTURE.pdf";
    let (work, _) = agent.done(&r, copy(&[from], r"E:\y"));
    let member = |path: &str, is_dir, size| Packed {
        path: path.into(),
        is_dir,
        size,
    };
    let out = |members, base: &str| Work::Extract {
        archive: r"D:\x\docs.zip".into(),
        members,
        base: base.into(),
        dest: r"E:\y".into(),
        folder: true,
        on_conflict: OnConflict::Ask,
        answers: Vec::new(),
        asked: Vec::new(),
    };
    assert_eq!(
        work,
        out(vec![member("2024/facture.pdf", false, 42)], "2024")
    );
    let both = [r"D:\x\docs.zip\2024", r"D:\x\docs.zip\lisez.txt"];
    let (work, _) = agent.done(&r, copy(&both, r"E:\y"));
    let members = vec![member("2024", true, 0), member("lisez.txt", false, 3)];
    assert_eq!(work, out(members, ""));
    // (the archive itself is a file like another)
    let (work, _) = agent.done(&r, copy(&[r"D:\x\docs.zip"], r"E:\y"));
    assert!(matches!(work, Work::Transfer { .. }));

    let begun = r.fake.works().len();
    for mixed in [
        [from, r"D:\x\docs.zip\lisez.txt"],
        [from, r"D:\x\a.txt"],
        [r"D:\x\a.txt", from],
    ] {
        let why = agent.refused(copy(&mixed, r"E:\y"));
        assert!(why.contains("est dans une archive"), "{why}");
    }
    let why = agent.refused(copy(&[r"D:\x\docs.zip\absent"], r"E:\y"));
    assert_eq!(why, r"« D:\x\docs.zip\absent » n'existe pas.");
    let why = agent.refused(copy(&[r"D:\x\secret.zip\a"], r"E:\y"));
    assert!(
        why.contains("Archive protégée par un mot de passe"),
        "{why}"
    );
    assert_eq!(r.fake.works().len(), begun);
}

#[test]
fn nothing_changes_in_an_archive() {
    let r = rig();
    let mut agent = r.agent();
    let inside = r"D:\x\docs.zip\lisez.txt";
    for body in [
        move_to(&[inside], r"E:\y"),
        rename(inside, "z.txt"),
        create(r"D:\x\docs.zip\neuf"),
        create(r"D:\x\docs.zip\2024\un\deux"),
        compress(&[inside], r"E:\y\a.zip"),
        recycle(&[inside]),
        delete(&[inside]),
    ] {
        let why = agent.refused(body);
        assert!(why.contains("lecture seule"), "{why}");
    }
    assert!(r.fake.works().is_empty());
}

#[test]
fn a_locked_archive_fails_without_asking() {
    let r = rig();
    r.fake.behave(|_, _| Outcome {
        locked: Some(false),
        archive: Some(r"D:\x\secret.zip".into()),
        ..Outcome::default()
    });
    let mut agent = r.agent();
    let (_, op) = agent.done(&r, extract(&[r"D:\x\secret.zip"], r"E:\y"));
    assert_eq!(op.state, AgentOpState::Failed);
    assert_eq!(op.errors[0].message, "Archive protégée par un mot de passe");
    assert!(r.hub().snapshot().dialog.is_none());
}

#[test]
fn a_name_taken_is_refused() {
    let r = rig();
    let mut agent = r.agent();
    for (body, why) in [
        (rename(r"D:\x\a.txt", "B.txt"), "« B.txt » existe déjà ici."),
        (rename(r"D:\x\a.txt", "a.txt"), "« a.txt » existe déjà ici."),
        (create(r"D:\x\sous"), r"« D:\x\sous » existe déjà."),
        (create(r"D:\x\a.txt"), r"« D:\x\a.txt » existe déjà."),
    ] {
        assert_eq!(agent.refused(body), why);
    }
    // a change of case alone is a new name, unless another file has it
    let (work, _) = agent.done(&r, rename(r"D:\x\a.txt", "A.txt"));
    let to = PathBuf::from(r"D:\x\A.txt");
    assert!(matches!(work, Work::Rename { to: t, .. } if t == to));
    let wsl = r"\\wsl.localhost\Ubuntu\h";
    let why = agent.refused(rename(&format!(r"{wsl}\a"), "A"));
    assert_eq!(why, "« A » existe déjà ici.");
    agent.done(&r, rename(&format!(r"{wsl}\b"), "B"));
    // under a file, or on a drive that is not there
    let why = agent.refused(create(r"D:\x\a.txt\neuf"));
    assert!(why.contains("est un fichier"), "{why}");
    assert_eq!(agent.refused(create(r"Q:\a\b")), r"« Q:\ » n'existe pas.");
}

#[test]
fn an_archive_name_taken_gives_a_free_one() {
    let r = rig();
    r.fake.behave(|work, _| {
        assert!(matches!(work, Work::Compress { .. }));
        Outcome {
            done: vec![Done::Created {
                path: r"E:\y\photos (2).zip".into(),
            }],
            ..Outcome::default()
        }
    });
    let mut agent = r.agent();
    let (_, op) = agent.done(&r, compress(&[r"D:\x\a.txt"], r"E:\y\photos.zip"));
    assert_eq!(op.results, [r"E:\y\photos (2).zip"]);
    assert!(op.undoable);
    for other in [r"E:\y\photos", r"E:\y\photos.rar", r"E:\y\photos.tar"] {
        let why = agent.refused(compress(&[r"D:\x\a.txt"], other));
        assert!(why.contains(".tar.zst"), "{why}");
    }
}

#[test]
fn delete_waits_for_the_person() {
    let r = rig();
    let mut agent = r.agent();
    let (id, undoable) = agent.started(delete(&[r"D:\x\a.txt", r"D:\x\sous"]));
    assert!(!undoable);
    let op = agent.operation(id, 0);
    assert_eq!((op.state, op.undoable), (AgentOpState::Approval, false));
    assert!(r.fake.works().is_empty(), "nothing before the answer");
    r.hub().intent_wait(move |core| {
        core.agent_question_open(id);
        core.agent_approve(id, true)
    });
    assert_eq!(agent.operation(id, 60).state, AgentOpState::Done);
    let [Work::Delete { sources, seen }] = &r.fake.works()[..] else {
        panic!("not deleted: {:?}", r.fake.works());
    };
    assert_eq!((sources.len(), seen.len()), (2, 2));
    assert!(sources[1].is_dir);

    let why = agent.refused(delete(&[r"D:\x\a.txt", r"D:\x\sans-numero"]));
    assert!(why.contains(r"« D:\x\sans-numero »"), "{why}");
    assert!(!why.contains("a.txt"), "{why}");

    let (id, _) = agent.started(delete(&[r"D:\x\b.txt"]));
    r.hub().intent_wait(move |core| {
        core.agent_question_open(id);
        core.agent_approve(id, false)
    });
    assert_eq!(agent.operation(id, 60).state, AgentOpState::Refused);
}

/// By its own name, a junction, a `subst` drive: nothing is put in it, and it stays where it is.
#[test]
fn what_waits_to_be_deleted_is_left_alone_whatever_the_way() {
    let r = rig();
    let (mut agent, mut other) = (r.agent(), r.agent());
    let (id, _) = agent.started(delete(&[r"D:\vers\sous"]));
    let made = |path: &str| Request::CreateFolder { path: path.into() };
    for x in [r"D:\x", r"D:\vers", r"S:"] {
        let sous = format!(r"{x}\sous");
        for body in [
            copy(&[r"E:\y\neuf.txt"], &sous),
            move_to(&[r"E:\y\neuf.txt"], &format!(r"{sous}\fond")),
            move_to(&[&sous], r"E:\y"),
            rename(&sous, "autre"),
            recycle(&[&format!(r"{sous}\c.txt")]),
            compress(&[r"E:\y\neuf.txt"], &format!(r"{sous}\a.zip")),
            extract(&[r"E:\y\photos.zip"], &sous),
            made(&format!(r"{sous}\neuf\encore")),
        ] {
            let why = other.refused(body.clone());
            assert!(
                why.contains("attend une suppression définitive"),
                "{body:?}: {why}"
            );
        }
    }
    assert!(r.fake.works().is_empty());
    // it is read, and what is beside it is free
    other.done(&r, copy(&[r"D:\x\sous"], r"E:\y"));
    other.done(&r, copy(&[r"E:\y\neuf.txt"], r"D:\x"));
    r.hub().intent_wait(move |core| {
        core.agent_question_open(id);
        core.agent_approve(id, false)
    });
    other.done(&r, copy(&[r"E:\y\neuf.txt"], r"D:\x\sous"));
}

#[test]
fn waiting_ends_on_a_question() {
    let r = rig();
    r.fake.ask_about_a_name();
    let mut agent = r.agent();
    let (id, _) = agent.started(copy(&[r"D:\x\a.txt"], r"E:\y"));
    let begun = Instant::now();
    assert_eq!(agent.operation(id, 60).state, AgentOpState::Asking);
    assert!(begun.elapsed() < LONG);
    // stopped, what it was asking goes
    assert_eq!(agent.ask(Request::Cancel { id }), Reply::Done);
    assert_eq!(agent.operation(id, 60).state, AgentOpState::Cancelled);
    assert_eq!(
        agent.refused(Request::Cancel { id }),
        "Cette opération est terminée."
    );
}

#[test]
fn a_wait_ends_at_its_time() {
    let r = rig();
    r.fake.never_end();
    let mut agent = r.agent();
    let (id, _) = agent.started(copy(&[r"D:\x\a.txt"], r"E:\y"));
    let begun = Instant::now();
    let op = agent.operation(id, 1);
    assert!(begun.elapsed() >= Duration::from_secs(1));
    assert!(matches!(
        op.state,
        AgentOpState::Waiting | AgentOpState::Running
    ));
}

/// More waits than places: the others are carried out all the same, and each wait is answered.
#[test]
fn waits_take_no_place_from_the_others() {
    let r = rig();
    r.fake.never_end();
    let mut agent = r.agent();
    let (id, _) = agent.started(copy(&[r"D:\x\a.txt"], r"E:\y"));
    let waits = session::RUNNING as u64 * 2;
    for n in 0..waits {
        agent.send(100 + n, Request::Operation { id, wait_s: 60 });
    }
    assert!(matches!(agent.ask(Request::Status), Reply::Status(_)));
    r.fake.gate.open();
    let mut answered: Vec<u64> = (0..waits)
        .map(|_| {
            let Frame { id, body } = agent.reply().expect("a reply");
            assert!(matches!(body, Reply::Operation(op) if op.state == AgentOpState::Done));
            id
        })
        .collect();
    answered.sort_unstable();
    assert_eq!(answered, (100..100 + waits).collect::<Vec<_>>());
}

/// One wait too many is answered with what is known.
#[test]
fn waits_are_counted() {
    let r = rig();
    r.fake.never_end();
    let mut agent = r.agent();
    let (id, _) = agent.started(copy(&[r"D:\x\a.txt"], r"E:\y"));
    for n in 0..=session::FOLLOWED as u64 {
        agent.send(100 + n, Request::Operation { id, wait_s: 60 });
    }
    let first = agent.reply().expect("a reply");
    assert!(matches!(first.body, Reply::Operation(op) if op.state != AgentOpState::Done));
}

#[test]
fn a_wait_ends_with_its_session() {
    let r = rig();
    r.fake.never_end();
    let mut agent = r.agent();
    let (id, _) = agent.started(copy(&[r"D:\x\a.txt"], r"E:\y"));
    agent.send(1, Request::Operation { id, wait_s: 60 });
    assert!(matches!(agent.ask(Request::Status), Reply::Status(_)));
    let left = Instant::now();
    drop(agent);
    r.gone();
    until("its threads' end", || Arc::strong_count(&r.agents) == 1);
    assert!(left.elapsed() < LONG);
}

#[test]
fn a_wait_ends_when_hold_quits() {
    let r = rig();
    r.fake.never_end();
    let mut agent = r.agent();
    let (id, _) = agent.started(copy(&[r"D:\x\a.txt"], r"E:\y"));
    agent.send(1, Request::Operation { id, wait_s: 60 });
    assert!(matches!(agent.ask(Request::Status), Reply::Status(_)));
    r.hub().intent_wait(|_| Effects {
        quit: true,
        ..Effects::default()
    });
    let Some(Frame { id: 1, body }) = agent.reply() else {
        panic!("no reply to the wait");
    };
    assert!(matches!(body, Reply::Failed { message } if message == "Hold se ferme."));
    // and nothing starts any more
    let why = agent.refused(copy(&[r"D:\x\a.txt"], r"E:\y"));
    assert_eq!(why, "Hold se ferme.");
}

#[test]
fn another_agent_s_operation_is_unknown() {
    let r = rig();
    let (mut one, mut other) = (r.agent(), r.agent());
    let (id, _) = one.started(copy(&[r"D:\x\a.txt"], r"E:\y"));
    for id in [id, OpId(999)] {
        for body in [
            Request::Operation { id, wait_s: 60 },
            Request::Cancel { id },
            Request::Undo { id },
            Request::ShowOperation { id },
        ] {
            assert_eq!(other.refused(body), "Opération inconnue.");
        }
    }
    assert_eq!(one.operation(id, 60).state, AgentOpState::Done);
}

#[test]
fn an_operation_is_undone_by_another() {
    let r = rig();
    r.fake.behave(|work, _| match work {
        Work::Rename { from, to } => Outcome {
            done: vec![Done::Renamed {
                from: from.clone(),
                to: to.clone(),
            }],
            ..Outcome::default()
        },
        Work::Steps(_) => Outcome {
            done: vec![Done::Renamed {
                from: r"D:\x\c.txt".into(),
                to: r"D:\x\a.txt".into(),
            }],
            ..Outcome::default()
        },
        _ => Outcome::default(),
    });
    let mut agent = r.agent();
    let (id, _) = agent.started(rename(r"D:\x\a.txt", "c.txt"));
    assert!(agent.operation(id, 60).undoable);
    let (undo, undoable) = agent.started(Request::Undo { id });
    assert!(!undoable && undo != id);
    assert_eq!(agent.operation(undo, 60).state, AgentOpState::Done);
    let op = agent.operation(id, 0);
    assert!(op.undone && !op.undoable && op.results.is_empty());
    let why = agent.refused(Request::Undo { id });
    assert_eq!(why, "Cette opération est déjà annulée.");
}

#[test]
fn a_long_result_is_cut_and_counted() {
    let r = rig();
    r.fake.behave(|_, _| Outcome {
        done: (0..1500)
            .map(|i| Done::Created {
                path: format!(r"E:\y\{i}").into(),
            })
            .collect(),
        failed: vec![
            Failure {
                name: "a".into(),
                message: "Accès refusé.".into(),
                check: None,
            };
            1200
        ],
        ..Outcome::default()
    });
    let mut agent = r.agent();
    let (_, op) = agent.done(&r, copy(&[r"D:\x\a.txt"], r"E:\y"));
    assert_eq!((op.results.len(), op.results_total), (1000, 1500));
    assert_eq!((op.errors.len(), op.errors_total), (1000, 1200));
    assert_eq!(op.state, AgentOpState::Failed);
}

#[test]
fn show_goes_to_what_an_operation_made() {
    let r = rig();
    let made = Arc::new(Mutex::new(r"D:\grand\f001"));
    let now = made.clone();
    r.fake.behave(move |_, _| Outcome {
        done: vec![Done::Created {
            path: PathBuf::from(*now.lock().unwrap()),
        }],
        ..Outcome::default()
    });
    let mut agent = r.agent();
    let mut shows = |made_now: &'static str, dest: &str| {
        *made.lock().unwrap() = made_now;
        let (id, _) = agent.started(copy(&[r"E:\y\neuf.txt"], dest));
        agent.operation(id, 60);
        assert_eq!(agent.ask(Request::ShowOperation { id }), Reply::Done);
        r.fronts.try_recv().expect("brought to the front").0
    };
    // its first result, selected in its folder
    assert_eq!(shows(r"D:\x\sous", r"D:\grand"), r"D:\x");
    // gone since: the folder it is about
    assert_eq!(shows(r"D:\x\parti", r"D:\grand"), r"D:\grand");
}

/// « Montrer » in the panel: the same, for the person, whose window is already there.
#[test]
fn the_person_s_montrer_goes_there_too() {
    let r = rig();
    let made = Arc::new(Mutex::new(r"D:\grand\f001"));
    let now = made.clone();
    r.fake.behave(move |_, _| Outcome {
        done: vec![Done::Created {
            path: PathBuf::from(*now.lock().unwrap()),
        }],
        ..Outcome::default()
    });
    let mut agent = r.agent();
    // (the disk is read on the thread that asks: the fake one allows it to those of requests alone)
    let hub = r.hub();
    let montrer = |id| {
        std::thread::scope(|s| {
            let thread = std::thread::Builder::new().name("hold-agent-ask".into());
            thread.spawn_scoped(s, || hub.agent_show(id)).unwrap();
        });
    };
    let mut shows = |made_now: &'static str, dest: &str| {
        *made.lock().unwrap() = made_now;
        let (id, _) = agent.started(copy(&[r"E:\y\neuf.txt"], dest));
        agent.operation(id, 60);
        montrer(id);
        r.hub().intent_wait(|_| Effects::default());
        let pane = &r.hub().snapshot().panes[0];
        (pane.tab.path.clone(), pane.tab.alert.clone())
    };
    assert_eq!(shows(r"D:\x\sous", r"D:\grand").0, r"D:\x");
    assert_eq!(shows(r"D:\x\parti", r"D:\grand").0, r"D:\grand");
    assert!(r.fronts.try_recv().is_err());
    montrer(OpId(999));
}

#[test]
fn acting_changes_nothing_of_the_person_s() {
    let r = rig();
    r.hub().intent_wait(|core| core.act(Action::MarkAll, 10, 1));
    let before = r.hub().snapshot();
    let mut agent = r.agent();
    agent.done(&r, copy(&[r"D:\x\a.txt"], r"E:\y"));
    agent.started(delete(&[r"D:\x\a.txt"]));
    drop(agent);
    r.gone();
    r.hub().intent_wait(|_| Effects::default());
    let after = r.hub().snapshot();
    assert_eq!(after.panes, before.panes);
    assert_eq!((after.dialog, after.ops), (before.dialog, before.ops));
    assert!(r.fronts.try_recv().is_err());
}

/// What the bin has no room for, or what nobody can measure, is refused whole too, before anything:
/// Windows would make room by deleting what the person put there.
#[test]
fn recycling_into_a_full_bin_is_refused_whole() {
    let r = rig();
    let mut agent = r.agent();
    let why = agent.refused(recycle(&[r"D:\grand", r"D:\x\a.txt", r"E:\y"]));
    for word in [
        r"D:\grand",
        r"E:\y",
        "plus assez de place",
        "rien n'y a été mis",
        "vider la corbeille",
        "delete_permanently",
    ] {
        assert!(why.contains(word), "{why}");
    }
    assert!(!why.contains("a.txt"), "{why}");
    let why = agent.refused(recycle(&[r"D:\x\sous", r"D:\x\a.txt"]));
    assert!(
        why.contains(r"D:\x\sous") && why.contains("vérifier"),
        "{why}"
    );
    assert!(!why.contains("a.txt"), "{why}");
    assert!(r.fake.works().is_empty());
    agent.started(recycle(&[r"D:\grand"]));
}

/// The sizes are read before the answer, which can be long: that ends with the client, whose
/// recycle is not started, and when Hold closes.
#[test]
fn measuring_for_the_bin_ends_with_the_client_or_hold() {
    let r = rig();
    let mut agent = r.agent();
    agent.send(1, recycle(&[r"D:\x\sous\fond"]));
    until("the measure", || r.fake.gate.waiting() == 1);
    drop(agent);
    let left = Instant::now();
    r.gone();
    until("its end", || r.fake.gate.waiting() == 0);
    assert!(left.elapsed() < Duration::from_secs(2));
    until("its threads' end", || Arc::strong_count(&r.agents) == 1);

    let mut agent = r.agent();
    agent.send(1, recycle(&[r"D:\x\sous\fond"]));
    until("the measure", || r.fake.gate.waiting() == 1);
    r.hub().intent_wait(|_| Effects {
        quit: true,
        ..Effects::default()
    });
    let Some(Frame { id: 1, body }) = agent.reply() else {
        panic!("no reply to the recycle");
    };
    assert!(matches!(body, Reply::Failed { message } if message == "Hold se ferme."));
    assert!(r.fake.works().is_empty());
}

/// The operation past the last one an agent may have unfinished is refused, whatever it is, and
/// starts nothing; another agent has its own, and one that ends gives its place back.
#[test]
fn unfinished_operations_are_counted() {
    let r = rig();
    r.fake.never_end();
    let mut agent = r.agent();
    let (first, _) = agent.started(copy(&[r"D:\x\a.txt"], r"E:\y"));
    agent.started(delete(&[r"D:\x\b.txt"]));
    for _ in 2..AGENT_OPS {
        agent.started(copy(&[r"D:\x\a.txt"], r"E:\y"));
    }
    for body in [
        copy(&[r"D:\x\a.txt"], r"E:\y"),
        recycle(&[r"D:\x\a.txt"]),
        delete(&[r"D:\x\b.txt"]),
    ] {
        let why = agent.refused(body);
        assert!(why.contains(&AGENT_OPS.to_string()), "{why}");
        assert!(why.contains("rien n'a été commencé"), "{why}");
    }
    r.agent().started(copy(&[r"D:\x\a.txt"], r"E:\y"));
    agent.ask(Request::Cancel { id: first });
    agent.operation(first, 60);
    agent.started(copy(&[r"D:\x\a.txt"], r"E:\y"));
    r.fake.gate.open();
}

/// A panic while an operation is looked at: at once, it is answered and its place is given back; in
/// a wait, that one is answered, and the next ones are watched.
#[test]
fn a_panic_in_a_wait_answers_and_the_session_goes_on() {
    let r = rig();
    r.fake.never_end();
    let mut agent = r.agent();
    let (id, _) = agent.started(copy(&[r"D:\x\a.txt"], r"E:\y"));
    let breaks = |on| r.agents.breaks.store(on, Ordering::SeqCst);
    agent.send(1, Request::Operation { id, wait_s: 60 });
    // (looked at a few times first)
    std::thread::sleep(Duration::from_millis(300));
    breaks(true);
    let Some(Frame { id: 1, body }) = agent.reply() else {
        panic!("no reply to the wait");
    };
    assert!(matches!(body, Reply::Failed { message } if message == session::BROKEN));
    for wait_s in std::iter::repeat_n(60, session::RUNNING + 1) {
        assert_eq!(
            agent.refused(Request::Operation { id, wait_s }),
            session::BROKEN
        );
    }
    breaks(false);
    agent.send(2, Request::Operation { id, wait_s: 60 });
    std::thread::sleep(Duration::from_millis(300));
    r.fake.gate.open();
    let Some(Frame { id: 2, body }) = agent.reply() else {
        panic!("no reply to the second wait");
    };
    assert!(matches!(body, Reply::Operation(op) if op.state == AgentOpState::Done));
}

fn rename_many(folder: &str, pairs: &[(&str, &str)], preview: bool) -> Request {
    let pairs = pairs.iter().map(|(from, to)| Renaming {
        from: from.to_string(),
        to: to.to_string(),
    });
    Request::RenameMany {
        folder: folder.into(),
        names: NewNames::Given(pairs.collect()),
        preview,
    }
}

fn by_rule(names: &[&str], mask: RenameMask, preview: bool) -> Request {
    Request::RenameMany {
        folder: r"D:\x".into(),
        names: NewNames::Rule {
            names: all(names),
            mask,
        },
        preview,
    }
}

#[test]
fn many_names_change_in_one_operation() {
    let r = rig();
    let mut agent = r.agent();
    // as the disk has them; what keeps its name is not renamed
    let pairs = [("a.txt", "b.txt"), ("B.TXT", "a.txt"), ("sous", "sous")];
    let (work, _) = agent.done(&r, rename_many(r"D:\x", &pairs, false));
    let names = [("a.txt", "b.txt"), ("b.txt", "a.txt")];
    let names = names.map(|(from, to)| (from.to_string(), to.to_string()));
    let (dir, names) = (r"D:\x".into(), names.to_vec());
    assert_eq!(work, Work::MultiRename { dir, names });
    let (_, undoable) = agent.started(rename_many(r"D:\x", &[("a.txt", "z.txt")], false));
    assert!(undoable);
}

#[test]
fn one_name_refused_and_nothing_is_renamed() {
    let r = rig();
    let mut agent = r.agent();
    for (pairs, why) in [
        (
            &[("a.txt", "SOUS"), ("b.txt", "c.txt")][..],
            "« a.txt » → « SOUS » : Ce nom existe déjà dans le dossier.",
        ),
        (
            &[("a.txt", "c?.txt")],
            "Windows refuse le caractère « ? » dans un nom.",
        ),
        (&[("absent.txt", "c.txt")], "absent.txt"),
        (&[("a.txt", "c.txt"), ("A.txt", "d.txt")], "deux fois"),
        (&[("a.txt", "a.txt")], "Aucun nom ne change."),
        (&[], "Aucun"),
    ] {
        let said = agent.refused(rename_many(r"D:\x", pairs, false));
        assert!(said.contains(why), "{said}");
    }
    let wsl = r"\\wsl.localhost\Ubuntu\h";
    let twin = agent.refused(rename_many(wsl, &[("a", "A")], false));
    assert!(twin.contains("existe déjà"), "{twin}");
    agent.refused(rename_many(
        r"D:\x\docs.zip",
        &[("lisez.txt", "b.txt")],
        false,
    ));
    let regex = RenameMask {
        find: "(".into(),
        regex: true,
        ..RenameMask::default()
    };
    let said = agent.refused(by_rule(&["a.txt", "b.txt"], regex, true));
    assert_eq!(said.matches("Expression régulière").count(), 1, "{said}");
    assert!(r.fake.works().is_empty());
}

#[test]
fn too_many_names_are_refused_with_the_limit() {
    let r = rig();
    let names: Vec<String> = (0..10_001).map(|i| format!("{i}")).collect();
    let pairs: Vec<_> = names.iter().map(|n| (n.as_str(), "x")).collect();
    let said = r.agent().refused(rename_many(r"D:\x", &pairs, false));
    assert!(said.contains("10000 au plus"), "{said}");
}

#[test]
fn the_first_refusals_are_named_and_the_others_counted() {
    let r = rig();
    let names: Vec<String> = (0..12).map(|i| format!("f{i:03}")).collect();
    let pairs: Vec<_> = names.iter().map(|n| (n.as_str(), "a:b")).collect();
    let said = r.agent().refused(rename_many(r"D:\grand", &pairs, false));
    assert_eq!(said.matches('→').count(), 10, "{said}");
    assert!(said.contains("2 autres"), "{said}");
    assert!(said.ends_with("Rien n'est renommé."), "{said}");
}

#[test]
fn a_preview_renames_nothing() {
    let r = rig();
    let mask = RenameMask {
        name: "p-[C]".into(),
        digits: 2,
        ..RenameMask::default()
    };
    let line = |from: &str, to: &str, refusal: Option<&str>| NewName {
        from: from.into(),
        to: to.into(),
        refusal: refusal.map(String::from),
    };
    let mut agent = r.agent();
    let lines = vec![
        line("b.txt", "p-01.txt", None),
        line("a.txt", "p-02.txt", None),
    ];
    let reply = agent.ask(by_rule(&["b.txt", "a.txt"], mask, true));
    assert_eq!(reply, Reply::NewNames { lines });
    // a refusal is a line as another
    let taken = Some("Ce nom existe déjà dans le dossier.");
    let lines = vec![line("a.txt", "sous", taken)];
    let reply = agent.ask(rename_many(r"D:\x", &[("a.txt", "sous")], true));
    assert_eq!(reply, Reply::NewNames { lines });
    assert!(r.fake.works().is_empty());
}

/// `h` of WSL has `a`, `A` and `b`: there, another case is another file.
#[test]
fn a_name_in_another_case_is_no_item_of_wsl() {
    let r = rig();
    let mut agent = r.agent();
    for wsl in [r"\\wsl.localhost\Ubuntu\h", r"U:\h"] {
        let said = agent.refused(rename_many(wsl, &[("B", "c")], false));
        assert!(said.contains("« B » n'est pas dans ce dossier"), "{said}");
    }
    assert!(r.fake.works().is_empty());
}

/// Hold could not give it its name back.
#[test]
fn a_name_windows_misreads_is_not_changed() {
    let r = rig();
    let mut agent = r.agent();
    let pairs = [("b.txt", "c.txt"), ("notes.", "notes")];
    let said = agent.refused(rename_many(r"D:\finales", &pairs, false));
    let why = "Un nom ne peut pas finir par un point ou une espace.";
    assert!(said.contains(why) && said.contains("« notes. »"), "{said}");
    let Reply::NewNames { lines } = agent.ask(rename_many(r"D:\finales", &pairs, true)) else {
        panic!("no preview")
    };
    assert_eq!(lines[0].refusal, None);
    assert!(lines[1].refusal.as_ref().is_some_and(|r| r.contains(why)));
    // left as it is, it stops nothing
    let same = [("b.txt", "c.txt"), ("notes.", "notes.")];
    agent.done(&r, rename_many(r"D:\finales", &same, false));
}

fn test(archive: &str) -> Request {
    let archive = archive.into();
    Request::TestArchive { archive }
}

#[test]
fn an_archive_is_tested_and_what_it_proves_is_told() {
    let r = rig();
    let mut agent = r.agent();
    r.fake.behave(|_, _| Outcome {
        files: 12,
        unverified: true,
        unread: 3,
        ..Outcome::default()
    });
    let (id, undoable) = agent.started(test(r"D:\x\docs.zip"));
    assert!(!undoable);
    let op = agent.operation(id, 60);
    let tested = Tested {
        files: 12,
        unverified: true,
        open_ended: false,
        unread: 3,
    };
    assert_eq!((op.state, op.tested), (AgentOpState::Done, Some(tested)));
    let archives = vec![r"D:\x\docs.zip".into()];
    assert_eq!(r.fake.works(), [Work::Check { archives }]);
    // another operation tests nothing
    let (_, op) = agent.done(&r, rename(r"D:\x\a.txt", "z.txt"));
    assert_eq!(op.tested, None);
    for path in [r"D:\x\sous", r"D:\x\absent.zip", ""] {
        agent.refused(test(path));
    }
    // testing it would download it
    let said = agent.refused(test(r"D:\x\nuage.zip"));
    assert!(said.contains("en ligne seulement"), "{said}");
}

fn tag(paths: &[&str], add: &[TagColor], remove: &[TagColor]) -> Request {
    Request::ChangeTags {
        paths: all(paths),
        add: add.to_vec(),
        remove: remove.to_vec(),
    }
}

fn tags(paths: &[&str], under: Option<&str>, colors: &[TagColor]) -> Request {
    Request::Tags {
        paths: all(paths),
        under: under.map(String::from),
        colors: colors.to_vec(),
        offset: 0,
        max: 10,
    }
}

/// The paths tagged and their colours.
#[track_caller]
fn tagged(agent: &mut Client, body: Request) -> Vec<(String, Vec<TagColor>, bool)> {
    match agent.ask(body) {
        Reply::Tags { items, total, .. } => {
            assert_eq!(items.len(), total as usize);
            (items.into_iter())
                .map(|t| (t.path, t.tags, t.gone))
                .collect()
        }
        other => panic!("no tags: {other:?}"),
    }
}

#[test]
fn tags_are_changed_then_read() {
    use TagColor::{Blue, Green, Red};
    let r = rig();
    let mut agent = r.agent();
    let (a, b) = (r"D:\x\a.txt", r"D:\x\b.txt");
    let told = |changed, before: &[(&str, &[TagColor])]| Reply::TagsChanged {
        changed,
        before: (before.iter())
            .map(|(path, tags)| TaggedItem {
                path: path.to_string(),
                tags: tags.to_vec(),
                gone: false,
            })
            .collect(),
    };
    assert_eq!(agent.ask(tag(&[a], &[Red, Blue], &[])), told(1, &[]));
    let reply = agent.ask(tag(&[a, b], &[Green], &[Red]));
    assert_eq!(reply, told(2, &[(a, &[Red, Blue])]));
    let own = |path: &str, tags: &[TagColor]| (path.to_string(), tags.to_vec(), false);
    let all = [own(a, &[Green, Blue]), own(b, &[Green])];
    assert_eq!(tagged(&mut agent, tags(&[], None, &[])), all);
    assert_eq!(
        tagged(&mut agent, tags(&[], Some(r"D:\x"), &[Blue])),
        all[..1]
    );
    assert_eq!(tagged(&mut agent, tags(&[b], None, &[])), all[1..]);
    assert!(tagged(&mut agent, tags(&[], Some(r"E:\"), &[])).is_empty());
    // the person sees the same, whose names are theirs
    r.hub().intent_wait(|core| core.tag_rename(Red, "À relire"));
    let Reply::Tags { names, .. } = agent.ask(tags(&[], None, &[])) else {
        panic!("no tags")
    };
    assert_eq!(
        (names.len(), &names[0]),
        (6, &(Red, "À relire".to_string()))
    );
    // what is gone since is said
    let gone = vec![PathBuf::from(r"D:\x\parti.txt")];
    r.hub().intent_wait(move |core| {
        core.agent_tag(&gone, &[Red], &[]);
        Effects::default()
    });
    let parti = (r"D:\x\parti.txt".to_string(), vec![Red], true);
    assert_eq!(tagged(&mut agent, tags(&[], None, &[Red])), [parti]);
}

#[test]
fn tags_in_doubt_change_nothing() {
    use TagColor::Red;
    let r = rig();
    let mut agent = r.agent();
    let a = r"D:\x\a.txt";
    for body in [
        tag(&[a, r"D:\x\absent"], &[Red], &[]),
        tag(&[a, r"D:\x\docs.zip\lisez.txt"], &[Red], &[]),
        tag(&[a], &[Red], &[Red]),
        tag(&[a], &[], &[]),
        tag(&[], &[Red], &[]),
        tag(&["a.txt"], &[Red], &[]),
        tag(&[a; 201], &[Red], &[]),
    ] {
        agent.refused(body);
    }
    assert!(tagged(&mut agent, tags(&[], None, &[])).is_empty());
    // a folder and what is in it, together
    agent.ask(tag(&[r"D:\x\sous", r"D:\x\sous\c.txt"], &[Red], &[]));
    assert_eq!(tagged(&mut agent, tags(&[], None, &[])).len(), 2);
}
