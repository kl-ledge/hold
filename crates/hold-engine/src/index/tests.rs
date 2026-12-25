//! The index on a fake tree in memory.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

use super::*;

const DIRECTORY: u32 = ATTR_DIRECTORY;
const HIDDEN_ATTR: u32 = ATTR_HIDDEN;
const REPARSE: u32 = ATTR_REPARSE_POINT;
const JUNCTION_TAG: u32 = 0xA000_0003;
const CLOUD_TAG: u32 = 0x9000_601A;

/// A tree in memory: each folder's entries by name.
#[derive(Default)]
struct FakeDirs {
    tree: Mutex<BTreeMap<PathBuf, BTreeMap<String, Listed>>>,
    unreadable: Mutex<HashSet<PathBuf>>,
    listed: Mutex<Vec<PathBuf>>,
    next_id: AtomicU64,
    /// Raised by the first listing of this folder (a cancel in the middle of a walk).
    cancel_at: Mutex<Option<(PathBuf, &'static AtomicBool)>>,
}

fn root() -> PathBuf {
    PathBuf::from("/r")
}

impl FakeDirs {
    fn new() -> Self {
        let f = FakeDirs::default();
        f.next_id.store(100, Ordering::Relaxed);
        f.tree.lock().unwrap().insert(root(), BTreeMap::new());
        f
    }

    fn add(&self, rel: &str, attrs: u32, tag: u32) {
        let path = root().join(rel);
        let parent = path.parent().unwrap().to_path_buf();
        if parent != root() && !self.tree.lock().unwrap().contains_key(&parent) {
            let prel = parent
                .strip_prefix(root())
                .unwrap()
                .to_string_lossy()
                .into_owned();
            self.add(&prel, DIRECTORY, 0);
        }
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let id = if attrs & DIRECTORY != 0 {
            self.next_id.fetch_add(1, Ordering::Relaxed)
        } else {
            0
        };
        let mut t = self.tree.lock().unwrap();
        t.entry(parent).or_default().insert(
            name.clone(),
            Listed {
                name,
                attrs,
                reparse_tag: tag,
                file_id: id,
            },
        );
        if attrs & DIRECTORY != 0 {
            t.entry(path).or_default();
        }
    }

    fn dir(&self, rel: &str) -> &Self {
        self.add(rel, DIRECTORY, 0);
        self
    }

    fn file(&self, rel: &str) -> &Self {
        self.add(rel, 0, 0);
        self
    }

    fn remove(&self, rel: &str) {
        let path = root().join(rel);
        let mut t = self.tree.lock().unwrap();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        t.get_mut(path.parent().unwrap()).unwrap().remove(&name);
        t.retain(|p, _| !p.starts_with(&path));
    }

    /// Renames or moves `from` to `to`, keeping its file id (and its contents).
    fn rename(&self, from: &str, to: &str) {
        let (from, to) = (root().join(from), root().join(to));
        let mut t = self.tree.lock().unwrap();
        let old = from.file_name().unwrap().to_string_lossy().into_owned();
        let mut e = t
            .get_mut(from.parent().unwrap())
            .unwrap()
            .remove(&old)
            .unwrap();
        e.name = to.file_name().unwrap().to_string_lossy().into_owned();
        t.get_mut(to.parent().unwrap())
            .unwrap()
            .insert(e.name.clone(), e);
        let moved: Vec<PathBuf> = t.keys().filter(|p| p.starts_with(&from)).cloned().collect();
        for p in moved {
            let v = t.remove(&p).unwrap();
            t.insert(to.join(p.strip_prefix(&from).unwrap()), v);
        }
    }

    fn listed(&self) -> Vec<PathBuf> {
        std::mem::take(&mut *self.listed.lock().unwrap())
    }
}

impl IndexDirs for FakeDirs {
    fn list(&self, dir: &Path) -> Option<Vec<Listed>> {
        self.listed.lock().unwrap().push(dir.to_path_buf());
        if let Some((at, cancel)) = &*self.cancel_at.lock().unwrap()
            && at == dir
        {
            cancel.store(true, Ordering::Relaxed);
        }
        if self.unreadable.lock().unwrap().contains(dir) {
            return None;
        }
        self.tree
            .lock()
            .unwrap()
            .get(dir)
            .map(|m| m.values().cloned().collect())
    }

    fn file_id(&self, path: &Path) -> Option<u64> {
        (path == root()).then_some(1)
    }

    fn spinning(&self, _root: &Path) -> bool {
        false
    }
}

fn build(f: &FakeDirs) -> Index {
    Index::build(
        &root(),
        f,
        &Excluded::default(),
        &AtomicBool::new(false),
        &AtomicUsize::new(0),
    )
}

fn find(ix: &Index, text: &str) -> Vec<String> {
    find_in(ix, text, None, false)
}

fn find_in(ix: &Index, text: &str, under: Option<&str>, hidden: bool) -> Vec<String> {
    let under = under.map(|u| root().join(u));
    let hits = ix
        .search(
            &Pattern::new(text),
            under.as_deref(),
            hidden,
            1000,
            &AtomicBool::new(false),
        )
        .unwrap();
    let mut v: Vec<String> = hits
        .iter()
        .map(|h| {
            h.path
                .strip_prefix(root())
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    v.sort();
    v
}

fn sample() -> FakeDirs {
    let f = FakeDirs::new();
    f.file("Rapport.pdf")
        .file("notes.txt")
        .file("Projets/main.rs")
        .file("Projets/RAPPORT vieux.docx")
        .file("Projets/Plans/été.png");
    f
}

fn refresh(ix: &mut Index, f: &FakeDirs, dirs: &[&str]) -> bool {
    let changed: Vec<PathBuf> = dirs
        .iter()
        .map(|d| if d.is_empty() { root() } else { root().join(d) })
        .collect();
    let plan = ix.plan_refresh(&changed);
    let r = read_refresh(plan, f, &Excluded::default(), &AtomicBool::new(false));
    ix.apply_refresh(r)
}

// ------------------------------------------------------------------ building

#[test]
fn builds_every_entry() {
    let f = sample();
    let progress = AtomicUsize::new(0);
    let ix = Index::build(
        &root(),
        &f,
        &Excluded::default(),
        &AtomicBool::new(false),
        &progress,
    );
    // the root, 2 folders, 5 files
    assert_eq!(ix.live(), 8);
    assert_eq!(progress.load(Ordering::Relaxed), 8);
    assert_eq!(
        find(&ix, "rapport"),
        ["Projets/RAPPORT vieux.docx", "Rapport.pdf"]
    );
    assert_eq!(find(&ix, "*.rs"), ["Projets/main.rs"]);
    assert_eq!(find(&ix, "plans"), ["Projets/Plans"]);
    assert_eq!(ix.frn.get(&1), Some(&0), "the root's file id is kept");
}

#[test]
fn excluded_folder_is_found_not_entered() {
    let f = sample();
    f.file("web/node_modules/left-pad/index.js")
        .file("web/target/CACHEDIR.TAG")
        .file("web/target/debug.exe");
    f.file("Gardé/a.txt");
    let ex = Excluded {
        dirs: vec![root().join("gardé")],
        ..Excluded::default()
    };
    let ix = Index::build(
        &root(),
        &f,
        &ex,
        &AtomicBool::new(false),
        &AtomicUsize::new(0),
    );
    assert_eq!(find(&ix, "node_modules"), ["web/node_modules"]);
    assert!(find(&ix, "left-pad").is_empty());
    assert!(
        !f.listed().contains(&root().join("web/node_modules")),
        "not even listed"
    );
    // a cache: found, its contents not
    assert_eq!(find(&ix, "target"), ["web/target"]);
    assert!(find(&ix, "debug").is_empty() && find(&ix, "CACHEDIR").is_empty());
    // a folder named in the settings (case ignored)
    assert_eq!(find(&ix, "gardé"), ["Gardé"]);
    assert!(find(&ix, "a.txt").is_empty());
    // a search inside a left-out folder is not the index's to answer
    assert!(
        ix.search(
            &Pattern::new("x"),
            Some(&root().join("web/node_modules")),
            false,
            10,
            &AtomicBool::new(false)
        )
        .is_none()
    );
}

#[test]
fn hidden_only_under_an_open_hidden_folder() {
    let f = sample();
    f.add(".cache", DIRECTORY | HIDDEN_ATTR, 0);
    f.file(".cache/trouvé.txt");
    f.add("secret.txt", HIDDEN_ATTR, 0);
    let ix = build(&f);
    assert!(find(&ix, "trouvé").is_empty());
    assert!(find(&ix, "secret").is_empty());
    assert_eq!(find_in(&ix, "trouvé", None, true), [".cache/trouvé.txt"]);
    assert_eq!(find_in(&ix, "secret", None, true), ["secret.txt"]);
    // searched inside the hidden folder the user opened: what is in it is found
    assert_eq!(
        find_in(&ix, "trouvé", Some(".cache"), false),
        [".cache/trouvé.txt"]
    );
}

#[test]
fn hits_carry_the_attributes_the_index_read() {
    const READONLY: u32 = 0x1;
    const SYSTEM: u32 = 0x4;
    const ARCHIVE: u32 = 0x20;
    const COMPRESSED: u32 = 0x800;
    const ENCRYPTED: u32 = 0x4000;
    let f = sample();
    f.add("caché.txt", HIDDEN_ATTR, 0);
    f.add("système.txt", SYSTEM | HIDDEN_ATTR, 0);
    f.add("lecture.txt", READONLY | ARCHIVE, 0);
    f.add("tassé.txt", COMPRESSED, 0);
    f.add("chiffré.txt", ENCRYPTED, 0);
    f.add("txt-dossier", DIRECTORY | READONLY, 0);
    let attrs_of = |ix: &Index| -> Vec<(String, u32)> {
        let hits = ix
            .search(
                &Pattern::new("txt"),
                None,
                true,
                1000,
                &AtomicBool::new(false),
            )
            .unwrap();
        let mut v: Vec<(String, u32)> = hits
            .iter()
            .map(|h| {
                let name = h.path.file_name().unwrap().to_string_lossy().into_owned();
                (name, h.attrs)
            })
            .collect();
        v.sort();
        v
    };
    // (the archive bit is not kept: no rule asks for it)
    let want = |lecture: u32| {
        vec![
            ("caché.txt".to_string(), HIDDEN_ATTR),
            ("chiffré.txt".to_string(), ENCRYPTED),
            ("lecture.txt".to_string(), lecture),
            ("notes.txt".to_string(), 0),
            ("système.txt".to_string(), SYSTEM | HIDDEN_ATTR),
            ("tassé.txt".to_string(), COMPRESSED),
            ("txt-dossier".to_string(), DIRECTORY | READONLY),
        ]
    };
    let mut ix = build(&f);
    assert_eq!(attrs_of(&ix), want(READONLY));
    // kept in the saved index
    let dir = temp("attrs");
    let file = dir.join("r.idx");
    ix.save(&file).unwrap();
    let back = Index::load(&file, &root()).unwrap();
    assert_eq!(attrs_of(&back), want(READONLY));
    std::fs::remove_dir_all(&dir).unwrap();
    // an attribute changed on the disk: read again with its folder
    f.add("lecture.txt", 0, 0);
    refresh(&mut ix, &f, &[""]);
    assert_eq!(attrs_of(&ix), want(0));
}

#[test]
fn junction_listed_not_entered_cloud_folder_entered() {
    let f = sample();
    f.add("Lien", DIRECTORY | REPARSE, JUNCTION_TAG);
    f.file("Lien/dedans.txt");
    f.add("OneDrive", DIRECTORY | REPARSE, CLOUD_TAG);
    f.file("OneDrive/nuage.docx");
    let ix = build(&f);
    assert_eq!(find(&ix, "lien"), ["Lien"]);
    assert!(find(&ix, "dedans").is_empty());
    assert_eq!(find(&ix, "nuage"), ["OneDrive/nuage.docx"]);
}

#[test]
fn unreadable_folder_is_left_out() {
    let f = sample();
    f.unreadable.lock().unwrap().insert(root().join("Projets"));
    let ix = build(&f);
    assert_eq!(find(&ix, "projets"), ["Projets"]);
    assert!(find(&ix, "main").is_empty());
    assert_eq!(ix.live(), 4, "the root, Rapport.pdf, notes.txt, Projets");
}

#[test]
fn cancel_returns_what_was_found() {
    static CANCEL: AtomicBool = AtomicBool::new(false);
    let f = sample();
    for i in 0..50 {
        f.file(&format!("Projets/Plans/p{i}/x.txt"));
    }
    *f.cancel_at.lock().unwrap() = Some((root().join("Projets"), &CANCEL));
    let ix = Index::build(
        &root(),
        &f,
        &Excluded::default(),
        &CANCEL,
        &AtomicUsize::new(0),
    );
    assert_eq!(find(&ix, "rapport.pdf"), ["Rapport.pdf"]);
    assert!(ix.live() < 8 + 100, "the walk stopped");
    // a cancelled search answers nothing
    assert!(
        ix.search(&Pattern::new("a"), None, false, 10, &CANCEL)
            .is_none()
    );
}

// ------------------------------------------------------------------ searching

/// 1 010 101 entries, 200 000 different file names (each 5 times).
struct Synth;

impl IndexDirs for Synth {
    fn list(&self, dir: &Path) -> Option<Vec<Listed>> {
        let rel: Vec<String> = dir
            .strip_prefix(root())
            .ok()?
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        let num = |s: &str| {
            s.rsplit('-')
                .next()
                .and_then(|n| n.parse::<usize>().ok())
                .unwrap_or(0)
        };
        let entry = |name: String, dir: bool| Listed {
            name,
            attrs: if dir { DIRECTORY } else { 0 },
            reparse_tag: 0,
            file_id: 0,
        };
        Some(match rel.len() {
            0 => (0..100)
                .map(|i| entry(format!("dossier-{i}"), true))
                .collect(),
            1 => (0..100)
                .map(|j| entry(format!("projet-{j}"), true))
                .collect(),
            2 => {
                let (i, j) = (num(&rel[0]), num(&rel[1]));
                (0..100)
                    .map(|k| {
                        entry(
                            format!("document-{}.pdf", (i * 10_000 + j * 100 + k) % 200_000),
                            false,
                        )
                    })
                    .collect()
            }
            _ => Vec::new(),
        })
    }

    fn file_id(&self, _: &Path) -> Option<u64> {
        None
    }

    fn spinning(&self, _: &Path) -> bool {
        false
    }
}

#[test]
#[ignore = "run in --release: cargo test --release -p hold-engine million -- --ignored --nocapture"]
fn million_names_answer_under_100_ms() {
    let t = Instant::now();
    let ix = Index::build(
        &root(),
        &Synth,
        &Excluded::default(),
        &AtomicBool::new(false),
        &AtomicUsize::new(0),
    );
    println!(
        "built {} entries ({} names) in {:?}; memory() = {} bytes ({:.1} MB)",
        ix.live(),
        ix.distinct_names(),
        t.elapsed(),
        ix.memory(),
        ix.memory() as f64 / 1e6
    );
    assert_eq!(ix.live(), 1_010_101);
    let mut times = Vec::new();
    for text in ["document-4242", "projet-7", "doc", "*.pdf", "introuvable"] {
        let t = Instant::now();
        let hits = ix
            .search(
                &Pattern::new(text),
                None,
                false,
                10_000,
                &AtomicBool::new(false),
            )
            .unwrap();
        let took = t.elapsed();
        println!("{text:>14}: {} hits in {took:?}", hits.len());
        times.push(took);
    }
    let worst = times.iter().max().unwrap();
    assert!(worst.as_millis() < 100, "worst search {worst:?}");
}

#[test]
fn under_a_folder_only() {
    let ix = build(&sample());
    assert_eq!(
        find_in(&ix, "rapport", Some("Projets"), false),
        ["Projets/RAPPORT vieux.docx"]
    );
    // case differences in the folder's path
    assert_eq!(
        find_in(&ix, "rapport", Some("projets"), false),
        ["Projets/RAPPORT vieux.docx"]
    );
    assert!(
        ix.search(
            &Pattern::new("rapport"),
            Some(&root().join("absent")),
            false,
            10,
            &AtomicBool::new(false)
        )
        .is_none()
    );
    assert!(
        ix.search(
            &Pattern::new("rapport"),
            Some(Path::new("/ailleurs")),
            false,
            10,
            &AtomicBool::new(false)
        )
        .is_none()
    );
}

/// Puts names in "system" folders last.
struct Demote(Pattern);

impl NameMatch for Demote {
    fn matches(&self, name: &str) -> bool {
        self.0.matches(name)
    }
    fn name_rank(&self, name: &str) -> u8 {
        self.0.name_rank(name)
    }
    fn demoted(&self, folder: &Path) -> bool {
        folder.file_name().is_some_and(|n| n == "Windows")
    }
}

#[test]
fn max_is_respected_and_best_ranked_kept() {
    let f = FakeDirs::new();
    for i in 0..300 {
        f.file(&format!("a/b/c/x-facture-{i}.txt"));
    }
    f.file("Windows/facture");
    f.file("a/b/facture.pdf")
        .dir("a/facture")
        .file("a/b/c/d/facture");
    let ix = build(&f);
    let hits = ix
        .search(
            &Demote(Pattern::new("facture")),
            None,
            false,
            4,
            &AtomicBool::new(false),
        )
        .unwrap();
    let got: Vec<String> = hits
        .iter()
        .map(|h| {
            h.path
                .strip_prefix(root())
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    // the exact name first, the folder before the file, then the shorter path; then the start
    // of the name; the one under Windows comes after all the rest
    assert_eq!(
        got,
        [
            "a/facture",
            "a/b/c/d/facture",
            "a/b/facture.pdf",
            "a/b/c/x-facture-0.txt"
        ]
    );
    assert_eq!(
        hits[0].rank,
        Rank {
            demoted: false,
            name: 0,
            file: false,
            path_len: 10
        }
    );
    assert!(hits[3].rank.name == 2);
    let all = ix
        .search(
            &Demote(Pattern::new("facture")),
            None,
            false,
            1000,
            &AtomicBool::new(false),
        )
        .unwrap();
    assert_eq!(all.len(), 304);
    assert!(all.last().unwrap().rank.demoted);
    assert_eq!(
        ix.search(
            &Pattern::new("facture"),
            None,
            false,
            0,
            &AtomicBool::new(false)
        )
        .unwrap()
        .len(),
        0
    );
}

#[test]
fn removed_parent_hides_its_children() {
    let f = sample();
    let mut ix = build(&f);
    f.remove("Projets");
    assert!(refresh(&mut ix, &f, &[""]));
    assert!(find(&ix, "main").is_empty());
    assert!(find(&ix, "été").is_empty());
    assert_eq!(find(&ix, "rapport"), ["Rapport.pdf"]);
}

// ------------------------------------------------------------------ keeping up

#[test]
fn refresh_adds_removes_updates() {
    let f = sample();
    let mut ix = build(&f);
    f.remove("notes.txt");
    f.file("nouveau.txt");
    f.remove("Rapport.pdf");
    f.add("Rapport.pdf", HIDDEN_ATTR, 0);
    assert!(refresh(&mut ix, &f, &["", "absent"]));
    assert!(find(&ix, "notes").is_empty());
    assert_eq!(find(&ix, "nouveau"), ["nouveau.txt"]);
    assert_eq!(
        find(&ix, "rapport"),
        ["Projets/RAPPORT vieux.docx"],
        "now hidden"
    );
    assert_eq!(find_in(&ix, "rapport.pdf", None, true), ["Rapport.pdf"]);
}

#[test]
fn renamed_folder_moves_its_contents() {
    let f = sample();
    for i in 0..1000 {
        f.file(&format!("Projets/Plans/plan-{i}.dwg"));
    }
    let mut ix = build(&f);
    f.listed();
    f.rename("Projets", "Archives");
    assert!(refresh(&mut ix, &f, &[""]));
    assert_eq!(
        f.listed(),
        [root()],
        "only the parent is listed again: no walk"
    );
    assert_eq!(find(&ix, "main"), ["Archives/main.rs"]);
    assert_eq!(find(&ix, "plan-999"), ["Archives/Plans/plan-999.dwg"]);
    assert!(find(&ix, "projets").is_empty());
    // moved into another folder: both folders changed
    f.dir("Classé");
    assert!(refresh(&mut ix, &f, &[""]));
    f.rename("Archives/Plans", "Classé/Plans");
    f.listed();
    assert!(refresh(&mut ix, &f, &["Archives", "Classé"]));
    assert_eq!(f.listed().len(), 2);
    assert_eq!(find(&ix, "plan-7.dwg"), ["Classé/Plans/plan-7.dwg"]);
    assert_eq!(find(&ix, "été"), ["Classé/Plans/été.png"]);
    // its folder is found by path again (a change inside it is followed)
    f.file("Classé/Plans/neuf.txt");
    assert!(refresh(&mut ix, &f, &["Classé/Plans"]));
    assert_eq!(find(&ix, "neuf"), ["Classé/Plans/neuf.txt"]);
    // compaction keeps it all (a moved folder sits under a newer one)
    ix.compact();
    assert_eq!(find(&ix, "plan-7.dwg"), ["Classé/Plans/plan-7.dwg"]);
    assert_eq!(find(&ix, "neuf"), ["Classé/Plans/neuf.txt"]);
}

#[test]
fn unreadable_folder_keeps_its_contents() {
    // a sharing violation or a network hiccup while relisting: nothing is lost
    let f = sample();
    let mut ix = build(&f);
    f.file("Projets/neuf.txt");
    f.unreadable.lock().unwrap().insert(root().join("Projets"));
    assert!(refresh(&mut ix, &f, &["Projets"]));
    assert_eq!(find(&ix, "main"), ["Projets/main.rs"]);
    // readable again: the change is read at the next one
    f.unreadable.lock().unwrap().clear();
    assert!(refresh(&mut ix, &f, &["Projets"]));
    assert_eq!(find(&ix, "neuf"), ["Projets/neuf.txt"]);
    // really gone: its parent's refresh removes it
    f.remove("Projets");
    assert!(refresh(&mut ix, &f, &["Projets", ""]));
    assert!(find(&ix, "main").is_empty());
}

#[test]
fn folder_filled_then_renamed_in_one_batch() {
    // an archive extracted into « Nouveau dossier », renamed before the journal is read
    let f = sample();
    f.dir("Nouveau dossier");
    let mut ix = build(&f);
    f.file("Nouveau dossier/main.c");
    f.rename("Nouveau dossier", "Archives");
    assert!(refresh(&mut ix, &f, &["Nouveau dossier", ""]));
    assert_eq!(find(&ix, "main.c"), ["Archives/main.c"]);
    assert!(find(&ix, "nouveau").is_empty());
}

#[test]
fn subfolder_of_a_folder_renamed_in_one_batch() {
    let f = sample();
    let mut ix = build(&f);
    f.file("Projets/Plans/neuf.png");
    f.rename("Projets", "Projets2");
    assert!(refresh(&mut ix, &f, &["", "Projets", "Projets/Plans"]));
    assert_eq!(find(&ix, "neuf"), ["Projets2/Plans/neuf.png"]);
}

#[test]
fn rename_into_or_out_of_left_out() {
    let f = sample();
    f.file("node_modules/autre.js");
    let mut ix = build(&f);
    assert!(find(&ix, "autre").is_empty());
    // out of what is left out: its contents are walked
    f.rename("node_modules", "vendu");
    assert!(refresh(&mut ix, &f, &[""]));
    assert_eq!(find(&ix, "autre"), ["vendu/autre.js"]);
    // into it: the contents go, the folder stays findable
    f.rename("Projets/Plans", "Projets/node_modules");
    assert!(refresh(&mut ix, &f, &["Projets"]));
    assert!(find(&ix, "été").is_empty());
    assert_eq!(find(&ix, "node_modules"), ["Projets/node_modules"]);
}

#[test]
fn new_folder_is_walked() {
    let f = sample();
    let mut ix = build(&f);
    f.file("Neuf/sous/profond.txt")
        .file("Neuf/node_modules/x.js")
        .file("Neuf/cache/CACHEDIR.TAG")
        .file("Neuf/cache/y.bin");
    assert!(refresh(&mut ix, &f, &[""]));
    assert_eq!(find(&ix, "profond"), ["Neuf/sous/profond.txt"]);
    assert_eq!(find(&ix, "node_modules"), ["Neuf/node_modules"]);
    assert!(find(&ix, "x.js").is_empty());
    assert!(find(&ix, "y.bin").is_empty());
    // a change inside a left-out folder brings nothing in
    f.file("Neuf/node_modules/z.js").file("Neuf/cache/z.bin");
    assert!(refresh(&mut ix, &f, &["Neuf/node_modules", "Neuf/cache"]));
    assert!(find(&ix, "z.").is_empty());
    // a cache made by a new folder's walk is left out too
    f.file("Cache2/CACHEDIR.TAG").file("Cache2/w.bin");
    assert!(refresh(&mut ix, &f, &[""]));
    assert!(find(&ix, "w.bin").is_empty());
    f.file("Cache2/v.bin");
    assert!(refresh(&mut ix, &f, &["Cache2"]));
    assert!(find(&ix, "v.bin").is_empty());
}

#[test]
fn refresh_planned_before_compaction_is_refused() {
    let f = sample();
    let mut ix = build(&f);
    f.file("tard.txt");
    let plan = ix.plan_refresh(&[root()]);
    let r = read_refresh(plan, &f, &Excluded::default(), &AtomicBool::new(false));
    let generation = ix.generation();
    ix.compact();
    assert_eq!(ix.generation(), generation + 1);
    assert!(!ix.apply_refresh(r));
    assert!(find(&ix, "tard").is_empty());
    assert!(refresh(&mut ix, &f, &[""]));
    assert_eq!(find(&ix, "tard"), ["tard.txt"]);
}

#[test]
fn compact_drops_removed_and_their_contents() {
    let f = sample();
    let mut ix = build(&f);
    f.remove("Projets");
    f.remove("notes.txt");
    assert!(refresh(&mut ix, &f, &[""]));
    assert_eq!(ix.removed(), 2);
    let before = ix.memory();
    ix.compact();
    assert_eq!(ix.removed(), 0);
    assert_eq!(ix.live(), 2, "the root and Rapport.pdf");
    assert!(ix.memory() <= before);
    assert_eq!(find(&ix, "rapport"), ["Rapport.pdf"]);
}

#[test]
fn journal_dirs_names_live_folders() {
    let f = sample();
    let mut ix = build(&f);
    let projets = f.tree.lock().unwrap()[&root()]["Projets"].file_id;
    let got = ix.journal_dirs(&HashSet::from([projets, 1, 999]));
    let mut got: Vec<PathBuf> = got;
    got.sort();
    assert_eq!(got, [root(), root().join("Projets")]);
    f.remove("Projets");
    assert!(refresh(&mut ix, &f, &[""]));
    assert_eq!(
        ix.journal_dirs(&HashSet::from([projets])),
        Vec::<PathBuf>::new()
    );
}

// ------------------------------------------------------------------ the file

fn temp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("hold-index-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn save_load_round_trip() {
    let dir = temp("round");
    let f = sample();
    let mut ix = build(&f);
    f.remove("notes.txt");
    assert!(refresh(&mut ix, &f, &[""]));
    ix.set_journal(Some((7, 4242)));
    let file = dir.join("r.idx");
    ix.save(&file).unwrap();
    let back = Index::load(&file, &root()).unwrap();
    assert_eq!(back.journal(), Some((7, 4242)));
    assert_eq!(back.live(), ix.live());
    assert_eq!(back.removed(), 1);
    assert_eq!(back.frn, ix.frn);
    assert_eq!(find(&back, "rapport"), find(&ix, "rapport"));
    assert_eq!(
        find_in(&back, "été", Some("Projets/plans"), false),
        ["Projets/Plans/été.png"]
    );
    // a root written in another case is the same root
    assert!(Index::load(&file, Path::new("/R")).is_ok());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn corrupt_or_foreign_file_is_ignored() {
    let dir = temp("corrupt");
    let ix = build(&sample());
    let file = dir.join("r.idx");
    ix.save(&file).unwrap();
    let good = std::fs::read(&file).unwrap();
    let refused = |bytes: &[u8]| {
        std::fs::write(&file, bytes).unwrap();
        Index::load(&file, &root()).err().unwrap().kind()
    };
    // torn at every length
    for len in 0..good.len() {
        let kind = refused(&good[..len]);
        assert!(
            matches!(
                kind,
                io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof
            ),
            "{len}: {kind:?}"
        );
    }
    // a flipped byte anywhere
    for at in (0..good.len()).step_by(3) {
        let mut b = good.clone();
        b[at] ^= 0x41;
        let kind = refused(&b);
        assert!(
            matches!(
                kind,
                io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof
            ),
            "{at}: {kind:?}"
        );
    }
    // well summed but wrong inside: a parent out of bounds, a loop of folders
    for wrong in [u32::MAX, 0] {
        let mut bad = build(&sample());
        let last = bad.parent.len() - 1;
        let projets = bad.node_of(&root().join("Projets")).unwrap();
        let plans = bad.node_of(&root().join("Projets/Plans")).unwrap();
        if wrong == u32::MAX {
            bad.parent[last] = wrong;
        } else {
            bad.parent[projets as usize] = plans;
        }
        bad.save(&file).unwrap();
        assert_eq!(
            Index::load(&file, &root()).err().unwrap().kind(),
            io::ErrorKind::InvalidData,
            "{wrong}"
        );
    }
    // another version
    let mut b = good.clone();
    b[8] = 9;
    assert_eq!(refused(&b), io::ErrorKind::InvalidData);
    // another root
    std::fs::write(&file, &good).unwrap();
    assert_eq!(
        Index::load(&file, Path::new("/autre"))
            .err()
            .unwrap()
            .kind(),
        io::ErrorKind::InvalidData
    );
    // not an index at all
    assert_eq!(
        refused(b"bonjour, ceci n'est pas un index de Hold"),
        io::ErrorKind::InvalidData
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

use std::io;

#[test]
fn position_alone_is_saved_when_unchanged() {
    let dir = temp("position");
    let f = sample();
    let mut ix = build(&f);
    ix.set_journal(Some((7, 100)));
    let file = dir.join("r.idx");
    ix.save(&file).unwrap();
    let bytes = std::fs::read(&file).unwrap();
    ix.set_journal(Some((7, 500)));
    assert!(ix.save_position(&file).unwrap());
    assert_eq!(
        std::fs::read(&file).unwrap(),
        bytes,
        "the index file is left alone"
    );
    assert_eq!(
        Index::load(&file, &root()).unwrap().journal(),
        Some((7, 500))
    );
    // the index changed: the position alone won't do
    f.file("encore.txt");
    assert!(refresh(&mut ix, &f, &[""]));
    assert!(!ix.save_position(&file).unwrap());
    // another journal: neither
    let mut other = Index::load(&file, &root()).unwrap();
    other.set_journal(Some((8, 1)));
    assert!(!other.save_position(&file).unwrap());
    // a whole save replaces the position file
    ix.save(&file).unwrap();
    assert!(!Index::position_file(&file).exists());
    assert_eq!(
        Index::load(&file, &root()).unwrap().journal(),
        Some((7, 500))
    );
    // a damaged position file is ignored
    ix.set_journal(Some((7, 900)));
    assert!(ix.save_position(&file).unwrap());
    let pos = Index::position_file(&file);
    let mut p = std::fs::read(&pos).unwrap();
    p[20] ^= 1;
    std::fs::write(&pos, &p).unwrap();
    assert_eq!(
        Index::load(&file, &root()).unwrap().journal(),
        Some((7, 500))
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn memory_is_about_nine_bytes_an_entry_plus_names() {
    let f = FakeDirs::new();
    for i in 0..2000 {
        f.file(&format!("d{}/same-name.txt", i % 100));
        f.file(&format!("d{}/f{i}.txt", i % 100));
    }
    let ix = build(&f);
    let entries = ix.live();
    let names: usize = (0..ix.distinct_names() as u32)
        .map(|k| ix.names.str(k).len())
        .sum();
    let floor = entries * 9 + names;
    assert!(ix.memory() >= floor, "{} < {floor}", ix.memory());
    // the lookups (names, folders, file ids) at most double it
    assert!(
        ix.memory() < floor * 3,
        "{} for {entries} entries",
        ix.memory()
    );
}

/// Leaves folders out of the hits.
struct FilesOnly(Pattern);

impl NameMatch for FilesOnly {
    fn matches(&self, name: &str) -> bool {
        self.0.matches(name)
    }
    fn folders(&self) -> bool {
        false
    }
}

#[test]
fn folders_left_out_do_not_take_the_room_of_files() {
    let f = FakeDirs::new();
    for i in 0..20 {
        f.dir(&format!("facture-{i}"));
    }
    f.file("facture-20/facture.pdf").file("x/facture.txt");
    let ix = build(&f);
    let hits = ix
        .search(
            &FilesOnly(Pattern::new("facture")),
            None,
            false,
            2,
            &AtomicBool::new(false),
        )
        .unwrap();
    let mut got: Vec<String> = hits
        .iter()
        .map(|h| h.path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    got.sort();
    assert_eq!(got, ["facture.pdf", "facture.txt"]);
    assert!(hits.iter().all(|h| !h.is_dir));
}

#[test]
fn excluded_from_the_settings_names_and_folders() {
    let ex = Excluded::from_list(&[
        " node_modules ".into(),
        r"D:\Projets\archives-2019".into(),
        "C:/x".into(),
        "C:foo".into(),
        r"Projets\x".into(),
        String::new(),
    ]);
    assert_eq!(ex.names, ["node_modules"]);
    assert_eq!(
        ex.dirs,
        [
            PathBuf::from(r"D:\Projets\archives-2019"),
            PathBuf::from(if cfg!(windows) { r"C:\x" } else { "C:/x" })
        ]
    );
    assert!(Excluded::read(&ex.written()).same(&ex));
    assert!(
        Excluded::from_list(&["NODE_MODULES".into()])
            .same(&Excluded::from_list(&["node_modules".into()]))
    );
    // what a change touches: any name, or a folder on that drive
    let more = Excluded::from_list(&[
        "node_modules".into(),
        r"D:\Projets\archives-2019".into(),
        "C:/x".into(),
        r"E:\Vieux".into(),
    ]);
    assert!(ex.touches(&more, Path::new(r"E:\")));
    assert!(!ex.touches(&more, Path::new(r"D:\")));
    assert!(ex.touches(&Excluded::default(), Path::new(r"D:\")));
}
