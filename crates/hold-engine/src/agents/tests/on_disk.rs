//! The requests through the real engine, in a folder of the test's own in the temp folder. Nothing
//! here goes to the recycle bin.

use hold_core::agents::protocol::{AsideWhy, DiffKind, SyncMode};
use hold_core::path;

use super::*;
use crate::archives::{ArchiveDirs, Tables};
use crate::temp::TempDir;
use crate::windows::bin_sweep::BinSweep;
use crate::windows::{WinDirs, WinDups, WinFind, WinOps};

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The file `at` by its short name; `None`, said, where the volume gives none.
fn short_name(at: &Path) -> Option<PathBuf> {
    let short = hold_win::open::short_path(at)?;
    let name = path::file_name(&short)?;
    if !name.contains('~') {
        eprintln!(
            "SKIPPED: this volume gives no short names ({})",
            at.display()
        );
        return None;
    }
    Some(path::join(&path::parent(at)?, name))
}

/// Hold and an agent of its, over the real disk.
struct Real {
    agent: Client,
    _hub: Hub,
    _agents: Arc<Agents>,
    root: Scratch,
    /// (what a test put in the bin and did not bring back goes, even when it failed)
    _swept: BinSweep,
}

impl Real {
    fn new(name: &str) -> Self {
        let name = format!("hold-agents-{name}-{}", std::process::id());
        let root = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let _swept = BinSweep::new(&root);
        let root = Scratch(root);
        let tables = Tables::new();
        let temp = TempDir::new(root.0.join("temp"), 0, 0);
        let ops = Arc::new(WinOps::new(tables.clone(), temp));
        let fake = Arc::new(Fake::default());
        let dirs = Arc::new(ArchiveDirs::new(Arc::new(WinDirs), tables));
        let hub = Hub::new(
            Core::new(Settings::default(), root.0.clone(), Env::plain()),
            dirs.clone(),
            Arc::new(App(fake.clone())),
            HubConfig {
                remote: None,
                settings: None,
                trace: false,
                started: Instant::now(),
                frame: FRAME,
                icons: None,
                archives: None,
                sizes: fake.clone(),
                watch: None,
                ops: Some(ops.clone()),
                clipboard: None,
                menus: None,
                previews: None,
                kept_sizes: None,
                tags: None,
                kept_olds: None,
                search: None,
                facts: None,
                git: None,
                finder: None,
                measurer: None,
                berth: None,
            },
        );
        let sources = AgentSources {
            dirs,
            index: fake,
            find: Arc::new(WinFind),
            ops,
            dups: Arc::new(WinDups),
            front: Arc::new(|| {}),
        };
        let agents = Agents::new(hub.handle(), sources);
        let (replies, mut asks) = wire_to(&agents);
        let hello = Hello {
            protocol: PROTOCOL,
            client: "claude-code".into(),
        };
        write_frame(&mut asks, &hello).unwrap();
        let agent = Client::new(replies, asks);
        assert!(matches!(agent.welcome(), Some(Welcome::Ready { .. })));
        Self {
            agent,
            _hub: hub,
            _agents: agents,
            root,
            _swept,
        }
    }

    fn at(&self, inner: &str) -> PathBuf {
        self.root.0.join(inner)
    }

    fn text(&self, inner: &str) -> String {
        self.at(inner).to_string_lossy().into_owned()
    }

    fn read(&self, inner: &str) -> Option<String> {
        std::fs::read_to_string(self.at(inner)).ok()
    }

    /// The names in the folder `inner`, as the disk has them.
    fn names(&self, inner: &str) -> Vec<String> {
        let all = std::fs::read_dir(self.at(inner)).unwrap();
        let mut all: Vec<_> = all
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        all.sort_unstable();
        all
    }

    /// `body` done without error: its number and its results.
    #[track_caller]
    fn done(&mut self, body: Request) -> (OpId, Vec<String>) {
        let (id, _) = self.agent.started(body);
        let op = self.agent.operation(id, 60);
        assert_eq!(op.state, AgentOpState::Done, "{op:?}");
        (id, op.results)
    }
}

/// A short name is another way to the item, not its name: it keeps its own when it is copied, moved,
/// put in the bin, and brought back.
#[test]
fn a_short_name_is_not_the_item_s() {
    let mut r = Real::new("short");
    let long = "Rapport annuel 2026.txt";
    for dir in ["de", "vers", "loin"] {
        std::fs::create_dir(r.at(dir)).unwrap();
    }
    std::fs::write(r.at("de").join(long), "un").unwrap();
    let Some(short) = short_name(&r.at("de").join(long)) else {
        return;
    };
    let short = short.to_string_lossy().into_owned();
    let on_conflict = OnClash::Ask;
    r.done(Request::Copy {
        sources: vec![short.clone()],
        folder: r.text("vers"),
        on_conflict,
    });
    assert_eq!(r.names("vers"), [long]);
    let (moved, _) = r.done(Request::Move {
        sources: vec![short.clone()],
        folder: r.text("loin"),
        on_conflict,
    });
    assert_eq!(
        (r.names("loin"), r.names("de").len()),
        (vec![long.to_string()], 0)
    );
    r.done(Request::Undo { id: moved });
    assert_eq!(r.names("de"), [long]);
    let paths = vec![
        short_name(&r.at("de").join(long))
            .unwrap()
            .to_string_lossy()
            .into_owned(),
    ];
    let (binned, _) = r.done(Request::Recycle { paths });
    assert!(r.names("de").is_empty());
    r.done(Request::Undo { id: binned });
    assert_eq!(r.names("de"), [long]);

    let again = short_name(&r.at("de").join(long))
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let paths = vec![again, r.at("de").join(long).to_string_lossy().into_owned()];
    let why = r.agent.refused(Request::Recycle { paths });
    assert!(why.contains("donné deux fois"), "{why}");
}

/// A junction to the folder of the sources is that folder; given as the item, it is itself.
#[test]
fn a_junction_is_the_folder_it_leads_to() {
    let mut r = Real::new("junction");
    for dir in ["de/sous", "vers"] {
        std::fs::create_dir_all(r.at(dir)).unwrap();
    }
    std::fs::write(r.at(r"de\a.txt"), "un").unwrap();
    let mut mklink = std::process::Command::new("cmd");
    let mklink = mklink
        .args(["/c", "mklink", "/J"])
        .arg(r.at("lien"))
        .arg(r.at("de"));
    assert!(mklink.output().unwrap().status.success());
    let on_conflict = OnClash::Ask;
    for (from, to) in [(r"de\a.txt", "lien"), (r"lien\a.txt", "de")] {
        let why = r.agent.refused(Request::Move {
            sources: vec![r.text(from)],
            folder: r.text(to),
            on_conflict,
        });
        assert_eq!(why, "Ces éléments sont déjà dans ce dossier.");
    }
    let why = r.agent.refused(Request::Copy {
        sources: vec![r.text("de")],
        folder: r.text(r"lien\sous"),
        on_conflict,
    });
    assert_eq!(why, "Impossible de copier « de » dans lui-même.");
    let why = r.agent.refused(Request::Recycle {
        paths: vec![r.text(r"de\a.txt"), r.text(r"lien\a.txt")],
    });
    assert!(why.contains("le même élément"), "{why}");

    // the link goes, and what it leads to stays
    r.done(Request::Move {
        sources: vec![r.text("lien")],
        folder: r.text("vers"),
        on_conflict,
    });
    assert_eq!(r.names("vers"), ["lien"]);
    assert_eq!(r.read(r"de\a.txt").as_deref(), Some("un"));
    let moved = std::fs::symlink_metadata(r.at(r"vers\lien")).unwrap();
    assert!(moved.is_symlink(), "still a link");
}

/// The engine never writes a file over itself, whatever its two names: the agent is told that
/// nothing was copied.
#[test]
fn a_file_that_looks_like_itself_is_told() {
    let mut r = Real::new("itself");
    for dir in ["de", "vers"] {
        std::fs::create_dir(r.at(dir)).unwrap();
    }
    std::fs::write(r.at(r"de\a.txt"), "un").unwrap();
    std::fs::write(r.at(r"de\b.txt"), "deux").unwrap();
    std::fs::hard_link(r.at(r"de\a.txt"), r.at(r"vers\a.txt")).unwrap();
    let (id, _) = r.agent.started(Request::Copy {
        sources: vec![r.text(r"de\a.txt"), r.text(r"de\b.txt")],
        folder: r.text("vers"),
        on_conflict: OnClash::Ask,
    });
    let op = r.agent.operation(id, 60);
    assert_eq!(op.state, AgentOpState::Failed, "{op:?}");
    assert_eq!(op.results, [r.text(r"vers\b.txt")]);
    let [one] = &op.errors[..] else {
        panic!("one error: {op:?}");
    };
    assert_eq!(one.name, "a.txt");
    assert!(one.message.contains("semblent être le même"), "{one:?}");
    assert_eq!(r.read(r"de\a.txt").as_deref(), Some("un"));
}

/// What packing leaves out is told, by name.
#[test]
fn a_link_not_packed_is_told() {
    let mut r = Real::new("packed");
    std::fs::create_dir_all(r.at("de")).unwrap();
    std::fs::create_dir_all(r.at("vers")).unwrap();
    std::fs::write(r.at(r"de\a.txt"), "un").unwrap();
    let mut mklink = std::process::Command::new("cmd");
    let mklink = mklink
        .args(["/c", "mklink", "/J"])
        .arg(r.at(r"de\lien"))
        .arg(r.at("vers"));
    assert!(mklink.output().unwrap().status.success());
    let (id, _) = r.agent.started(Request::Compress {
        sources: vec![r.text("de")],
        archive: r.text("de.zip"),
    });
    let left = r.agent.operation(id, 60).left_out;
    assert_eq!(
        (left.links, left.links_named),
        (1, vec![r"de\lien".to_string()])
    );
}

#[test]
fn copied_renamed_moved_then_undone() {
    let mut r = Real::new("real");
    for dir in ["de/sous", "vers", "loin"] {
        std::fs::create_dir_all(r.at(dir)).unwrap();
    }
    std::fs::write(r.at(r"de\a.txt"), "un").unwrap();
    std::fs::write(r.at(r"de\sous\b.txt"), "deux").unwrap();

    let (sources, folder) = (
        vec![r.text(r"de\a.txt"), r.text(r"de\sous")],
        r.text("vers"),
    );
    let on_conflict = OnClash::Ask;
    let (_, made) = r.done(Request::Copy {
        sources,
        folder,
        on_conflict,
    });
    assert_eq!(made.len(), 2, "{made:?}");
    assert_eq!(r.read(r"vers\a.txt").as_deref(), Some("un"));
    assert_eq!(r.read(r"vers\sous\b.txt").as_deref(), Some("deux"));

    let (_, made) = r.done(Request::Rename {
        path: r.text(r"vers\a.txt"),
        name: "A.txt".into(),
    });
    assert_eq!(made, [r.text(r"vers\A.txt")]);
    let (path, name) = (r.text(r"vers\A.txt"), "c.txt".into());
    r.done(Request::Rename { path, name });
    assert_eq!(r.read(r"vers\c.txt").as_deref(), Some("un"));

    let (moved, made) = r.done(Request::Move {
        sources: vec![r.text(r"vers\c.txt"), r.text(r"vers\sous")],
        folder: r.text("loin"),
        on_conflict,
    });
    assert_eq!(made.len(), 2, "{made:?}");
    assert_eq!(r.read(r"loin\sous\b.txt").as_deref(), Some("deux"));
    assert!(!r.at(r"vers\c.txt").exists() && !r.at(r"vers\sous").exists());

    r.done(Request::Undo { id: moved });
    assert_eq!(r.read(r"vers\c.txt").as_deref(), Some("un"));
    assert_eq!(r.read(r"vers\sous\b.txt").as_deref(), Some("deux"));
    assert!(!r.at(r"loin\c.txt").exists() && !r.at(r"loin\sous").exists());

    // packed, then one file taken out of the archive
    let archive = r.text(r"loin\tout.zip");
    r.done(Request::Compress {
        sources: vec![r.text(r"vers\sous")],
        archive: archive.clone(),
    });
    r.done(Request::Copy {
        sources: vec![format!(r"{archive}\sous\b.txt")],
        folder: r.text("loin"),
        on_conflict,
    });
    assert_eq!(r.read(r"loin\b.txt").as_deref(), Some("deux"));

    // what is not there, a name taken, a file or an archive as a folder: nothing starts
    for body in [
        Request::Recycle {
            paths: vec![r.text(r"de\parti.txt")],
        },
        Request::Rename {
            path: r.text(r"vers\c.txt"),
            name: "SOUS".into(),
        },
        Request::CreateFolder {
            path: format!(r"{archive}\neuf"),
        },
        Request::CreateFolder {
            path: r.text(r"vers\c.txt\neuf"),
        },
    ] {
        r.agent.refused(body);
    }
}

#[test]
fn renamed_in_number_then_undone() {
    let mut r = Real::new("nombre");
    std::fs::create_dir_all(r.at("de")).unwrap();
    for name in ["a", "b", "c"] {
        std::fs::write(r.at(&format!(r"de\{name}.txt")), name).unwrap();
    }
    let pairs = [("a.txt", "b.txt"), ("b.txt", "a.txt"), ("c.txt", "d.txt")];
    let pairs = pairs.map(|(from, to)| Renaming {
        from: from.into(),
        to: to.into(),
    });
    let (id, made) = r.done(Request::RenameMany {
        folder: r.text("de"),
        names: NewNames::Given(pairs.to_vec()),
        preview: false,
    });
    let mut made = made;
    made.sort_unstable();
    let there = ["a", "b", "d"].map(|n| r.text(&format!(r"de\{n}.txt")));
    assert_eq!(made, there);
    assert_eq!(r.read(r"de\a.txt").as_deref(), Some("b"));
    assert_eq!(r.read(r"de\b.txt").as_deref(), Some("a"));
    assert_eq!(r.names("de"), ["a.txt", "b.txt", "d.txt"]);

    r.done(Request::Undo { id });
    assert_eq!(r.names("de"), ["a.txt", "b.txt", "c.txt"]);
    for name in ["a", "b", "c"] {
        assert_eq!(r.read(&format!(r"de\{name}.txt")).as_deref(), Some(name));
    }
}

/// By their contents, and the files with the same.
#[test]
fn compared_then_searched_for_duplicates() {
    let mut r = Real::new("compare");
    for dir in ["g", "d"] {
        std::fs::create_dir_all(r.at(dir)).unwrap();
    }
    let now = std::time::SystemTime::now();
    for (at, text) in [
        (r"g\pareil.txt", "abc"),
        (r"d\pareil.txt", "abc"),
        (r"g\autre.txt", "abd"),
        (r"d\autre.txt", "xyz"),
        (r"g\seul.txt", "abc"),
    ] {
        std::fs::write(r.at(at), text).unwrap();
        let file = std::fs::File::options().write(true).open(r.at(at)).unwrap();
        file.set_modified(now).unwrap();
    }
    let body = Request::Compare {
        left: r.text("g"),
        right: r.text("d"),
        subfolders: true,
        contents: true,
        ignore_date: false,
        max: 10,
        wait_s: 60,
    };
    let patience = Duration::from_secs(60) + LONG;
    let Reply::Compared(c) = r.agent.ask_within(body, patience) else {
        panic!("not compared")
    };
    assert!(!c.running);
    assert_eq!(c.equal, 1);
    let found: Vec<_> = c.items.iter().map(|d| (d.path.as_str(), d.kind)).collect();
    assert_eq!(
        found,
        [
            ("autre.txt", DiffKind::Contents),
            ("seul.txt", DiffKind::OnlyLeft)
        ]
    );

    let body = Request::Duplicates {
        path: r.root.0.to_string_lossy().into_owned(),
        min: 1,
        max: 10,
        wait_s: 60,
    };
    let Reply::Duplicates(d) = r.agent.ask_within(body, patience) else {
        panic!("not searched")
    };
    assert_eq!((d.running, d.groups_total, d.wasted), (false, 1, 6));
    assert_eq!(d.groups[0].copies_total, 3);
}

/// Windows drops the dot at the end of a plain path: `a.txt.` is not to be read as `a.txt`.
#[test]
fn a_name_that_ends_with_a_dot_is_read_as_itself() {
    let mut r = Real::new("point");
    let now = std::time::SystemTime::now();
    for (at, text) in [
        (r"g\a.txt", "aaaa"),
        (r"d\a.txt", "aaaa"),
        (r"g\a.txt.", "aaab"),
        (r"d\a.txt.", "aaac"),
    ] {
        let path = PathBuf::from(format!(r"\\?\{}", r.text(at)));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(now).unwrap();
    }
    let body = Request::Compare {
        left: r.text("g"),
        right: r.text("d"),
        subfolders: true,
        contents: true,
        ignore_date: false,
        max: 10,
        wait_s: 60,
    };
    let patience = Duration::from_secs(60) + LONG;
    let Reply::Compared(c) = r.agent.ask_within(body, patience) else {
        panic!("not compared")
    };
    let found: Vec<_> = c.items.iter().map(|d| (d.path.as_str(), d.kind)).collect();
    assert_eq!((found, c.equal), (vec![("a.txt.", DiffKind::Contents)], 1));
}

/// An archive just made is good; one byte of its content changed, it is not.
#[test]
fn an_archive_is_tested_good_then_damaged() {
    let mut r = Real::new("teste");
    std::fs::create_dir_all(r.at("de")).unwrap();
    let text = "contenu qui ne se compresse pas : 8f3a91c7e2";
    std::fs::write(r.at(r"de\a.txt"), text).unwrap();
    let archive = r.text("a.zip");
    r.done(Request::Compress {
        sources: vec![r.text("de")],
        archive: archive.clone(),
    });
    let test = Request::TestArchive {
        archive: archive.clone(),
    };
    let (id, _) = r.agent.started(test.clone());
    let op = r.agent.operation(id, 60);
    let good = Tested {
        files: 1,
        unverified: false,
        open_ended: false,
        unread: 0,
    };
    assert_eq!((op.state, op.tested), (AgentOpState::Done, Some(good)));

    let mut bytes = std::fs::read(&archive).unwrap();
    // (the content follows the first local headers: the name of the file, then its data)
    let name = b"a.txt";
    let at = bytes.windows(name.len()).position(|w| w == name).unwrap();
    let data = at + name.len() + 24;
    bytes[data] ^= 0xFF;
    std::fs::write(&archive, bytes).unwrap();
    let (id, _) = r.agent.started(test);
    let op = r.agent.operation(id, 60);
    assert_eq!(op.state, AgentOpState::Failed, "{op:?}");
    assert!(op.errors_total > 0);
}

/// A mirror waits for the yes, does what it showed and no more, and is undone in one go. A file that
/// changed between the plan and the yes is not thrown away.
#[test]
fn mirrored_once_allowed_then_undone() {
    let mut r = Real::new("miroir");
    for dir in [r"g\neuf", r"d\album", r"d\rempli"] {
        std::fs::create_dir_all(r.at(dir)).unwrap();
    }
    std::fs::write(r.at(r"d\album\1.txt"), "1").unwrap();
    let now = std::time::SystemTime::now();
    let hour = Duration::from_secs(3600);
    for (at, text, when) in [
        (r"g\neuf\x.txt", "x", now),
        (r"g\a.txt", "nouveau", now),
        (r"d\a.txt", "ancien", now - hour),
        (r"g\b.txt", "ancien", now - hour),
        (r"d\b.txt", "nouveau", now),
        (r"d\trop.txt", "trop", now),
        (r"d\change.txt", "avant", now - hour),
    ] {
        std::fs::write(r.at(at), text).unwrap();
        let file = std::fs::File::options().write(true).open(r.at(at)).unwrap();
        file.set_modified(when).unwrap();
    }
    let body = Request::Sync {
        left: r.text("g"),
        right: r.text("d"),
        mode: SyncMode::Mirror,
        contents: false,
        max: 10,
        wait_s: 60,
    };
    let Reply::Sync(said) = r.agent.ask_within(body, BIN_READ) else {
        panic!("not synchronised")
    };
    assert!(!said.running);
    assert_eq!((said.to_right, said.replaced), (2, 1), "{said:?}");
    assert_eq!((said.to_bin, said.erased), (4, 0), "{said:?}");
    let aside: Vec<_> = said.aside.iter().map(|a| (&*a.path, a.why)).collect();
    assert_eq!(aside, [("b.txt", AsideWhy::NewerRight)]);
    let before = [
        "a.txt",
        "album",
        "b.txt",
        "change.txt",
        "rempli",
        "trop.txt",
    ];
    assert_eq!(r.names("d"), before, "nothing before the yes");

    std::fs::write(r.at(r"d\change.txt"), "après, plus long").unwrap();
    std::fs::write(r.at(r"d\rempli\depuis.txt"), "ajouté").unwrap();
    let id = said.asked.unwrap();
    r._hub.intent_wait(move |core| {
        core.agent_question_open(id);
        core.agent_approve(id, true)
    });
    let op = r.agent.operation(id, 60);
    // what changed since the question stays, and is named
    let after = ["a.txt", "b.txt", "change.txt", "neuf", "rempli"];
    assert_eq!(r.names("d"), after, "{op:?}");
    let mut named: Vec<_> = op.errors.iter().map(|e| &*e.name).collect();
    named.sort_unstable();
    assert_eq!(named, ["change.txt", "rempli"], "{op:?}");
    assert_eq!(r.read(r"d\a.txt").as_deref(), Some("nouveau"));
    assert_eq!(r.read(r"d\b.txt").as_deref(), Some("nouveau"));
    assert_eq!(r.read(r"d\neuf\x.txt").as_deref(), Some("x"));
    assert_eq!(
        r.names("g"),
        ["a.txt", "b.txt", "neuf"],
        "the left is as it was"
    );

    r.done(Request::Undo { id });
    assert_eq!(r.names("d"), before);
    assert_eq!(r.read(r"d\a.txt").as_deref(), Some("ancien"));
    assert_eq!(r.read(r"d\album\1.txt").as_deref(), Some("1"));
}
