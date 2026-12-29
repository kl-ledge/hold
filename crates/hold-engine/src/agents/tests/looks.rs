//! What goes on between two requests: a comparison, a search of duplicates.

use hold_core::agents::protocol::{
    AsideWhy, ComparedReply, DiffKind, DuplicatesReply, LookupKind as About, Reply, Request,
    SyncMode, SyncReply,
};

use hold_core::ops::view::{QuestionView, SyncAskView};
use hold_core::ops::{OpId, Resolve, Work};

use super::*;
use crate::duplicates::{DupSource, FileFacts, FileKey};

const ONLINE: u32 = 0x40_0000;

fn at(name: &str, size: u64, ms: i64) -> Entry {
    Entry::new(name, EntryKind::File, size, ms, 0)
}

pub(super) fn left() -> Vec<Entry> {
    vec![
        file("pareil.txt", 1),
        file("Seul.txt", 1),
        at("neuf.txt", 1, 90_000),
        at("vieux.txt", 1, 1_000),
        file("taille.txt", 1),
        file("nuage.bin", 4),
        dir("sous"),
        dir("album"),
        file("mixte", 1),
    ]
}

pub(super) fn right() -> Vec<Entry> {
    vec![
        file("PAREIL.txt", 1),
        at("neuf.txt", 1, 1_000),
        at("vieux.txt", 1, 90_000),
        file("taille.txt", 2),
        file("nuage.bin", 4),
        dir("sous"),
        dir("mixte"),
        file("là.txt", 1),
    ]
}

/// `a.bin`, `b.bin` and the one of `programmes` are the same.
pub(super) fn doubles() -> Vec<Entry> {
    vec![
        file("a.bin", 4),
        file("b.bin", 4),
        file("c.bin", 4),
        Entry::new("nuage.bin", EntryKind::File, 4, 1000, ONLINE),
        file("petit.txt", 1),
        dir("programmes"),
    ]
}

impl DupSource for Fake {
    fn facts(&self, file: &Path) -> Option<FileFacts> {
        let online = file.to_string_lossy().contains("nuage");
        Some(FileFacts {
            size: 4,
            modified_ms: 1000,
            attrs: if online { ONLINE } else { 0 },
        })
    }

    fn open(&self, file: &Path) -> Option<(FileKey, Box<dyn Read + Send>)> {
        assert!(!file.ends_with("nuage.bin"), "it would be downloaded");
        let bytes = if file.ends_with("c.bin") {
            b"cccc"
        } else {
            b"aaaa"
        };
        let key = file.to_string_lossy().bytes().map(u64::from).sum();
        Some(((1, key), Box::new(io::Cursor::new(bytes.to_vec()))))
    }

    fn protected_roots(&self) -> Vec<PathBuf> {
        vec![r"D:\doubles\programmes".into()]
    }
}

fn compare(left: &str, right: &str, wait_s: u32) -> Request {
    Request::Compare {
        left: left.into(),
        right: right.into(),
        subfolders: true,
        contents: false,
        ignore_date: false,
        max: 200,
        wait_s,
    }
}

fn more(id: u64, about: About, offset: u32, max: u32, wait_s: u32) -> Request {
    Request::Lookup {
        id,
        about,
        offset,
        max,
        wait_s,
    }
}

#[track_caller]
fn compared(agent: &mut Client, body: Request) -> ComparedReply {
    match agent.ask(body) {
        Reply::Compared(reply) => reply,
        other => panic!("not compared: {other:?}"),
    }
}

#[track_caller]
fn searched(agent: &mut Client, body: Request) -> DuplicatesReply {
    match agent.ask(body) {
        Reply::Duplicates(reply) => reply,
        other => panic!("not searched: {other:?}"),
    }
}

fn sync(left: &str, right: &str, mode: SyncMode, wait_s: u32) -> Request {
    Request::Sync {
        left: left.into(),
        right: right.into(),
        mode,
        contents: false,
        max: 200,
        wait_s,
    }
}

#[track_caller]
fn synced(agent: &mut Client, body: Request) -> SyncReply {
    match agent.ask(body) {
        Reply::Sync(reply) => *reply,
        other => panic!("not synchronised: {other:?}"),
    }
}

/// The question on screen, once `op`'s is opened.
#[track_caller]
fn question(r: &Rig, op: OpId) -> SyncAskView {
    r.hub().intent_wait(move |core| {
        core.agent_question_open(op);
        Effects::default()
    });
    let shown = |core: &Core| core.snapshot().ops.question;
    match r.hub().handle().read(shown) {
        Some(Some(QuestionView::AgentSync(view))) => view,
        other => panic!("no question: {other:?}"),
    }
}

fn answer(r: &Rig, op: OpId, allow: bool) {
    r.hub()
        .intent_wait(move |core| core.agent_approve(op, allow));
}

fn aside(reply: &SyncReply) -> Vec<(&str, AsideWhy)> {
    let mut all: Vec<_> = reply.aside.iter().map(|a| (&*a.path, a.why)).collect();
    all.sort();
    all
}

#[test]
fn a_synchronisation_waits_for_the_person_s_yes() {
    use AsideWhy::{FileAndFolder, NewerRight, OnlyRight, Size};
    let r = rig();
    let mut agent = r.agent();
    let reply = synced(
        &mut agent,
        sync(r"D:\gauche", r"D:\droite", SyncMode::Update, 20),
    );
    assert!(!reply.running);
    // `Seul.txt`, `neuf.txt` over the older, `sous\d.txt`, and the two files of `album`
    assert_eq!((reply.to_right, reply.to_left, reply.replaced), (5, 0, 1));
    assert_eq!((reply.bytes, reply.erased, reply.to_bin), (33, 0, 0));
    let expected = [
        ("là.txt", OnlyRight),
        ("mixte", FileAndFolder),
        ("taille.txt", Size),
        ("vieux.txt", NewerRight),
    ];
    assert_eq!(aside(&reply), expected);
    let op = reply.asked.expect("a question");
    assert_eq!(agent.operation(op, 0).state, AgentOpState::Approval);
    assert!(r.fake.works().is_empty(), "nothing before the yes");

    // asked once, however often it is followed
    let again = synced(&mut agent, more(reply.id, About::Sync, 0, 10, 0));
    assert_eq!(again.asked, Some(op));

    let view = question(&r, op);
    assert_eq!((&*view.left, &*view.right), (r"D:\gauche", r"D:\droite"));
    let parts: Vec<_> = (view.parts.iter())
        .map(|p| (&*p.label, &*p.what, p.items.len()))
        .collect();
    let copies = (
        "Copier vers la droite",
        "5 fichiers, 33\u{a0}o, dont 1 dossier entier",
        3,
    );
    let over = ("dont remplacer, à droite", "1 fichier", 1);
    assert_eq!(parts, [copies, over]);
    assert!(view.erased.is_empty());

    answer(&r, op, true);
    assert_eq!(agent.operation(op, 60).state, AgentOpState::Done);
    let works = r.fake.works();
    let [
        Work::Sync {
            copies,
            bin,
            answers,
            ..
        },
    ] = works.as_slice()
    else {
        panic!("{works:?}");
    };
    assert_eq!((copies.len(), bin.len()), (4, 0));
    let over = PathBuf::from(r"D:\droite\neuf.txt");
    assert_eq!(*answers, [(over, Resolve::Replace)]);
}

#[test]
fn a_synchronisation_refused_changes_nothing() {
    let r = rig();
    let mut agent = r.agent();
    let body = sync(r"D:\gauche", r"D:\droite", SyncMode::Mirror, 20);
    let reply = synced(&mut agent, body);
    assert_eq!(reply.to_bin, 1);
    let op = reply.asked.unwrap();
    let view = question(&r, op);
    let bin = view.parts.last().unwrap();
    assert_eq!(bin.label, "Envoyer à la corbeille, à droite");
    assert_eq!(bin.items[0].path, r"D:\droite\là.txt");
    answer(&r, op, false);
    assert_eq!(agent.operation(op, 60).state, AgentOpState::Refused);
    assert!(r.fake.works().is_empty());
    // the agent can take its question back
    let body = sync(r"D:\gauche", r"D:\droite", SyncMode::Mirror, 20);
    let op = synced(&mut agent, body).asked.unwrap();
    assert_eq!(agent.ask(Request::Cancel { id: op }), Reply::Done);
    assert_eq!(agent.operation(op, 60).state, AgentOpState::Cancelled);
    assert!(r.fake.works().is_empty());
}

#[test]
fn a_synchronisation_goes_both_ways_when_asked() {
    let r = rig();
    let mut agent = r.agent();
    let body = sync(r"D:\gauche", r"D:\droite", SyncMode::Both, 20);
    let reply = synced(&mut agent, body);
    assert_eq!((reply.to_right, reply.to_left), (5, 2));
    assert_eq!((reply.replaced, reply.to_bin), (2, 0));
    // the same folders again: nothing left aside but what no date settles
    assert_eq!(aside(&reply).len(), 2);
}

#[test]
fn a_synchronisation_with_nothing_to_do_asks_nothing() {
    let r = rig();
    let mut agent = r.agent();
    // (what only the right has stays)
    let body = sync(r"D:\copie", r"D:\gauche", SyncMode::Update, 20);
    let reply = synced(&mut agent, body);
    assert_eq!((reply.asked, reply.to_right), (None, 0));
    assert!(reply.aside.iter().all(|a| a.why == AsideWhy::OnlyRight));
    for (left, right) in [
        (r"D:\gauche", r"D:\gauche"),
        (r"D:\gauche", r"D:\gauche\sous"),
        (r"D:\x", r"D:\gauche\absent"),
        (r"D:\x\a.txt", r"D:\gauche"),
    ] {
        agent.refused(sync(left, right, SyncMode::Both, 20));
    }
}

/// Only online, it would be downloaded.
#[test]
fn a_synchronisation_leaves_what_is_only_online() {
    let r = rig();
    let mut agent = r.agent();
    let body = sync(r"D:\gauche", r"D:\copie", SyncMode::Update, 20);
    let reply = synced(&mut agent, body);
    let nuage = ("nuage.bin", AsideWhy::Online);
    assert!(aside(&reply).contains(&nuage), "{reply:?}");
}

/// In WSL, `SOUS` is not `sous`: a copy into it would make another folder.
#[test]
fn a_synchronisation_makes_no_folder_of_another_case() {
    let r = rig();
    let mut agent = r.agent();
    let to = r"\\wsl.localhost\Ubuntu\cible";
    let reply = synced(&mut agent, sync(r"D:\gauche", to, SyncMode::Update, 20));
    let inside = [r"sous\c.txt", r"sous\d.txt"].map(|p| (p, AsideWhy::OtherCase));
    let aside = aside(&reply);
    assert!(inside.iter().all(|i| aside.contains(i)), "{aside:?}");
}

/// Where no recycle bin is, the window says what is erased, and that nothing brings it back; where the
/// bin is only full, the old file is kept in its place.
#[test]
fn a_synchronisation_says_what_no_bin_keeps() {
    let r = rig();
    let mut agent = r.agent();
    let nas = r"\\nas\part\copie";
    let reply = synced(&mut agent, sync(r"D:\gauche", nas, SyncMode::Mirror, 20));
    assert_eq!((reply.replaced, reply.erased), (1, 1), "{reply:?}");
    // (nothing is thrown away there: it stays)
    assert_eq!(reply.to_bin, 0);
    assert!(aside(&reply).contains(&("trop.txt", AsideWhy::NoBin)));
    let op = reply.asked.unwrap();
    let view = question(&r, op);
    assert_eq!((view.erased.len(), view.undoable), (1, false));
    assert!(!agent.operation(op, 0).undoable);

    let full = synced(
        &mut agent,
        sync(r"D:\gauche", r"D:\pleine", SyncMode::Mirror, 20),
    );
    assert_eq!((full.replaced, full.erased, full.to_bin), (0, 0, 0));
    let aside = aside(&full);
    assert!(aside.contains(&("neuf.txt", AsideWhy::NoBin)), "{aside:?}");
}

/// A folder that is not wholly read may hold what is only online.
#[test]
fn a_synchronisation_leaves_a_folder_it_cannot_read() {
    let r = rig();
    let mut agent = r.agent();
    let reply = synced(
        &mut agent,
        sync(r"D:\refus", r"D:\copie", SyncMode::Update, 20),
    );
    assert_eq!(aside(&reply)[0], ("fermé", AsideWhy::Unreadable));
    assert_eq!(reply.asked, None);
}

/// Its comparison goes on after the answer; the question comes with the reply that ends it.
#[test]
fn a_long_synchronisation_asks_once_followed_to_its_end() {
    let r = rig();
    let mut agent = r.agent();
    let first = synced(
        &mut agent,
        sync(r"D:\gauche", r"D:\lent", SyncMode::Update, 0),
    );
    assert_eq!((first.running, first.asked), (true, None));
    r.fake.gate.open();
    let over = synced(&mut agent, more(first.id, About::Sync, 0, 10, 20));
    assert!(!over.running && over.asked.is_some());
    // stopped, it asks nothing
    let (id, about) = (over.id, About::Sync);
    assert_eq!(agent.ask(Request::StopLookup { id, about }), Reply::Done);
}

/// Goes on until the gate opens.
fn slow(agent: &mut Client) -> ComparedReply {
    compared(agent, compare(r"D:\lent", r"D:\x", 0))
}

#[test]
fn two_folders_are_compared_by_what_differs() {
    let r = rig();
    let mut agent = r.agent();
    let c = compared(&mut agent, compare(r"D:\gauche", r"D:\droite", 20));
    assert!(!c.running);
    // pareil.txt, nuage.bin, sous\c.txt (by size and date alone, an online file is no matter)
    assert_eq!(c.equal, 3);
    let mut found: Vec<_> = (c.items.iter())
        .map(|d| (d.path.as_str(), d.kind, d.is_dir))
        .collect();
    found.sort_unstable();
    let expected = [
        ("Seul.txt", DiffKind::OnlyLeft, false),
        ("album", DiffKind::OnlyLeft, true),
        ("là.txt", DiffKind::OnlyRight, false),
        ("mixte", DiffKind::FileAndFolder, true),
        ("neuf.txt", DiffKind::NewerLeft, false),
        (r"sous\d.txt", DiffKind::OnlyLeft, false),
        ("taille.txt", DiffKind::Size, false),
        ("vieux.txt", DiffKind::NewerRight, false),
    ];
    assert_eq!(found, expected);
    assert_eq!(c.counts[0], (DiffKind::OnlyLeft, 3));
    assert_eq!(c.items_total, 8);

    // read again by parts, in the same order
    let part = compared(&mut agent, more(c.id, About::Compare, 6, 5, 0));
    assert_eq!(part.items, c.items[6..]);
    assert_eq!((part.items_total, part.running), (8, false));
}

/// The files of `D:\gauche` are not on this disk: only one read by its contents is unreadable.
#[test]
fn a_file_only_online_is_never_read() {
    let r = rig();
    let mut agent = r.agent();
    let mut body = compare(r"D:\gauche", r"D:\droite", 20);
    if let Request::Compare { contents, .. } = &mut body {
        *contents = true;
    }
    let c = compared(&mut agent, body);
    // (nor is it counted as the same)
    assert_eq!((c.online_only, c.equal), (1, 0));
    let unread = |name: &str| {
        let of = c.items.iter().find(|d| d.path == name);
        of.is_some_and(|d| d.kind == DiffKind::Unreadable)
    };
    assert!(unread("pareil.txt") && !unread("nuage.bin"));
}

#[test]
fn what_cannot_be_compared_is_refused() {
    let r = rig();
    let mut agent = r.agent();
    for (left, right, why) in [
        (r"D:\gauche", r"D:\x\a.txt", "dossier"),
        (r"D:\x\docs.zip", r"D:\x", "dossier"),
        (r"D:\absent", r"D:\x", ""),
        (r"D:\x", r"S:\", "deux fois le même dossier"),
        (
            r"\\wsl.localhost\Ubuntu\mnt",
            r"D:\x",
            "lecteurs de Windows",
        ),
        ("x", r"D:\x", "chemin complet"),
    ] {
        let said = agent.refused(compare(left, right, 20));
        assert!(said.contains(why), "{left}, {right}: {said}");
    }
}

#[test]
fn one_that_lasts_is_followed_then_stopped() {
    let r = rig();
    let mut agent = r.agent();
    let first = slow(&mut agent);
    assert!(first.running);
    let second = slow(&mut agent);
    // two at once, no more
    let said = agent.refused(compare(r"D:\gauche", r"D:\droite", 0));
    assert!(said.contains(&format!("n° {}", first.id)), "{said}");
    // it goes on while nobody asks, and answers in time
    let still = compared(&mut agent, more(first.id, About::Compare, 0, 10, 1));
    assert!(still.running);
    // the tool that did not start it does not know it, nor does another agent
    for (id, about) in [(first.id, About::Duplicates), (99, About::Compare)] {
        agent.refused(more(id, about, 0, 10, 0));
        agent.refused(Request::StopLookup { id, about });
    }
    r.agent().refused(more(first.id, About::Compare, 0, 10, 0));
    // stopped, its place is free, though its thread still waits for the disk
    let (id, about) = (first.id, About::Compare);
    assert_eq!(agent.ask(Request::StopLookup { id, about }), Reply::Done);
    agent.refused(more(id, about, 0, 10, 0));
    assert!(!compared(&mut agent, compare(r"D:\gauche", r"D:\droite", 20)).running);
    // the other comes to its end
    r.fake.gate.open();
    let over = compared(&mut agent, more(second.id, About::Compare, 0, 10, 20));
    assert!(!over.running);
    assert_eq!(over.counts, [(DiffKind::OnlyRight, 3)]);
}

#[test]
fn one_that_goes_on_does_not_hold_its_session() {
    let r = rig();
    let mut agent = r.agent();
    slow(&mut agent);
    until("the comparison", || r.fake.gate.waiting() == 1);
    drop(agent);
    r.gone();
}

#[test]
fn the_last_ones_over_can_be_read_again() {
    let r = rig();
    let mut agent = r.agent();
    for id in 1..=9 {
        let c = compared(&mut agent, compare(r"D:\gauche", r"D:\droite", 20));
        assert_eq!(c.id, id);
    }
    agent.refused(more(1, About::Compare, 0, 10, 0));
    compared(&mut agent, more(2, About::Compare, 0, 10, 0));
}

#[test]
fn files_with_the_same_content_are_found() {
    let r = rig();
    let mut agent = r.agent();
    let search = |min| Request::Duplicates {
        path: r"D:\doubles".into(),
        min,
        max: 50,
        wait_s: 20,
    };
    let d = searched(&mut agent, search(2));
    assert!(!d.running);
    assert_eq!((d.files, d.online_only, d.groups_total), (6, 1, 1));
    let group = &d.groups[0];
    // the one of the programs stays: the two others can go
    assert_eq!((group.size, group.wasted, d.wasted), (4, 8, 8));
    let copies: Vec<_> = (group.copies.iter())
        .map(|c| (c.path.replace('/', r"\"), c.protected))
        .collect();
    let expected = [
        (r"D:\doubles\a.bin".to_string(), false),
        (r"D:\doubles\b.bin".to_string(), false),
        (r"D:\doubles\programmes\a.bin".to_string(), true),
    ];
    assert_eq!(copies, expected);
    assert_eq!(searched(&mut agent, search(5)).groups_total, 0);
    for path in [r"D:\x\a.txt", r"D:\absent", r"D:\refusé"] {
        agent.refused(Request::Duplicates {
            path: path.into(),
            min: 1,
            max: 50,
            wait_s: 20,
        });
    }
}

/// What the disk says of itself as it is walked and read.
struct Odd {
    /// Its folders have each another.
    deep: bool,
    facts: bool,
}

impl DirSource for Odd {
    fn list(
        &self,
        _: &Path,
        _: usize,
        _: &dyn Fn() -> bool,
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError> {
        on_batch(vec![if self.deep { dir("d") } else { file("a", 4) }]);
        Ok(1)
    }
}

impl DupSource for Odd {
    fn facts(&self, _: &Path) -> Option<FileFacts> {
        let (size, modified_ms, attrs) = (4, 1000, 0);
        self.facts.then_some(FileFacts {
            size,
            modified_ms,
            attrs,
        })
    }

    fn open(&self, _: &Path) -> Option<(FileKey, Box<dyn Read + Send>)> {
        panic!("not asked")
    }
}

fn odd(odd: Odd) -> ComparedReply {
    let mut r = rig();
    let odd = Arc::new(odd);
    let fake = r.fake.clone();
    r.agents = Agents::new(
        r.hub().handle(),
        AgentSources {
            dirs: odd.clone(),
            index: fake.clone(),
            find: fake.clone(),
            ops: fake,
            dups: odd,
            front: Arc::new(|| {}),
        },
    );
    let mut body = compare(r"D:\gauche", r"D:\droite", 20);
    if let Request::Compare { contents, .. } = &mut body {
        *contents = true;
    }
    compared(&mut r.agent(), body)
}

#[test]
fn folders_too_deep_are_said() {
    let deep = odd(Odd {
        deep: true,
        facts: true,
    });
    assert_eq!((deep.running, deep.too_deep), (false, 1));
}

/// It could be only online: opening it would download it.
#[test]
fn a_file_that_says_nothing_of_itself_is_not_opened() {
    let mute = odd(Odd {
        deep: false,
        facts: false,
    });
    assert_eq!(mute.counts, [(DiffKind::Unreadable, 1)]);
}

/// A disk that no longer answers keeps its threads: there is an end to them.
#[test]
fn threads_that_do_not_end_are_not_piled_up() {
    let r = rig();
    let mut agent = r.agent();
    for stuck in 1..=8 {
        let id = slow(&mut agent).id;
        let about = About::Compare;
        // (stopped sooner, it would end before it reads the disk)
        until("the disk", || r.fake.gate.waiting() == stuck);
        agent.ask(Request::StopLookup { id, about });
    }
    let said = agent.refused(compare(r"D:\lent", r"D:\x", 0));
    assert!(said.contains("ne répond"), "{said}");
}
