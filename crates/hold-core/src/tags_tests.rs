//! The colour tags' store (lot 8, PR 31): names, toggling, renames and moves done by Hold,
//! orphans, the file.

use std::path::{Path, PathBuf};

use super::*;

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

/// A folder of the test's own, removed when it ends.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let d = std::env::temp_dir().join(format!(
            "hold-tags-{tag}-{}-{}",
            std::process::id(),
            crate::sizes_cache::now_secs()
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Self(d)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn six_colours_named_until_renamed_and_an_empty_name_gives_the_default_back() {
    let mut s = TagStore::default();
    assert_eq!(
        s.names(),
        ["Rouge", "Orange", "Jaune", "Vert", "Bleu", "Violet"]
    );
    s.rename(TagColor::Red, "  À relire ");
    assert_eq!(s.name(TagColor::Red), "À relire");
    let r = s.revision();
    s.rename(TagColor::Red, "À relire");
    assert_eq!(s.revision(), r, "the same name changes nothing");
    s.rename(TagColor::Red, "");
    assert_eq!(s.name(TagColor::Red), "Rouge");
}

#[test]
fn a_colour_goes_on_every_path_and_comes_off_when_all_have_it() {
    let mut s = TagStore::default();
    let a = p(r"C:\Docs\a.txt");
    let b = p(r"C:\Docs\b.txt");
    s.toggle(std::slice::from_ref(&a), TagColor::Blue);
    s.toggle(&[a.clone(), b.clone()], TagColor::Blue);
    assert_eq!(s.tags_of(&a), [TagColor::Blue]);
    assert_eq!(s.tags_of(&b), [TagColor::Blue]);
    s.toggle(std::slice::from_ref(&a), TagColor::Red);
    assert_eq!(
        s.tags_of(&a),
        [TagColor::Red, TagColor::Blue],
        "in the menu's order"
    );
    s.toggle(&[a.clone(), b.clone()], TagColor::Blue);
    assert_eq!(s.tags_of(&a), [TagColor::Red]);
    assert!(s.tags_of(&b).is_empty());
    assert_eq!(s.len(), 1, "a path without colour is not kept");
    s.clear(std::slice::from_ref(&a));
    assert!(s.is_empty());
}

#[test]
fn a_path_is_read_without_case_and_with_either_separator() {
    let mut s = TagStore::default();
    s.toggle(&[p(r"C:\Docs\Note.TXT")], TagColor::Green);
    assert_eq!(s.tags_of(&p("c:/docs/note.txt")), [TagColor::Green]);
    assert_eq!(s.tags_of(&p(r"C:\Docs\Note.TXT\")), [TagColor::Green]);
}

#[test]
fn a_rename_or_move_by_hold_carries_the_tags_and_those_inside_a_folder() {
    let mut s = TagStore::default();
    s.toggle(
        &[p(r"C:\Docs\Projet\plan.md"), p(r"C:\Docs\Projet")],
        TagColor::Yellow,
    );
    s.toggle(&[p(r"C:\Docs\Projet-bis\x.md")], TagColor::Red);
    s.moved(&p(r"C:\Docs\Projet"), &p(r"D:\Archives\Projet 2026"));
    assert_eq!(
        s.tags_of(&p(r"D:\Archives\Projet 2026")),
        [TagColor::Yellow]
    );
    assert_eq!(
        s.tags_of(&p(r"D:\Archives\Projet 2026\plan.md")),
        [TagColor::Yellow]
    );
    assert!(s.tags_of(&p(r"C:\Docs\Projet\plan.md")).is_empty());
    assert_eq!(
        s.tags_of(&p(r"C:\Docs\Projet-bis\x.md")),
        [TagColor::Red],
        "a sibling with the same start stays"
    );
    let kept = s.paths();
    assert!(
        kept.contains(&p(r"D:\Archives\Projet 2026\plan.md")),
        "spelled under the new name: {kept:?}"
    );
}

#[test]
fn a_move_onto_a_stale_item_joins_their_colours() {
    let mut s = TagStore::default();
    s.toggle(&[p(r"C:\a.txt")], TagColor::Red);
    s.toggle(&[p(r"C:\b.txt")], TagColor::Blue);
    s.moved(&p(r"C:\a.txt"), &p(r"C:\b.txt"));
    assert_eq!(s.tags_of(&p(r"C:\b.txt")), [TagColor::Red, TagColor::Blue]);
    assert_eq!(s.len(), 1);
}

#[test]
fn orphans_are_the_paths_not_found_and_forget_removes_them_and_what_is_under() {
    let mut s = TagStore::default();
    s.toggle(
        &[p(r"C:\here.txt"), p(r"C:\gone"), p(r"C:\gone\in.txt")],
        TagColor::Purple,
    );
    let found = |q: &Path| q == Path::new(r"C:\here.txt");
    let mut lost = s.orphans(found);
    lost.sort();
    assert_eq!(lost, [p(r"C:\gone"), p(r"C:\gone\in.txt")]);
    s.forget(&[p(r"C:\gone")]);
    assert!(s.orphans(found).is_empty());
    assert_eq!(s.len(), 1);
}

#[test]
fn written_and_read_back_with_names_and_two_spellings_joined() {
    let mut s = TagStore::default();
    s.rename(TagColor::Red, "À relire");
    s.toggle(&[p(r"C:\Docs\a.txt")], TagColor::Red);
    s.toggle(&[p(r"C:\Docs\b.txt")], TagColor::Green);
    let back = TagStore::from_json(&s.to_json()).unwrap();
    assert_eq!(back.name(TagColor::Red), "À relire");
    assert_eq!(back.name(TagColor::Blue), "Bleu");
    assert_eq!(back.tags_of(&p(r"c:\docs\a.txt")), [TagColor::Red]);
    assert_eq!(back.revision(), 0, "read is not a change to write");
    let twice = br#"{"version":1,"items":[{"path":"C:\\A.txt","tags":["red"]},{"path":"c:/a.txt","tags":["blue"]}]}"#;
    let joined = TagStore::from_json(twice).unwrap();
    assert_eq!(
        joined.tags_of(&p(r"C:\a.txt")),
        [TagColor::Red, TagColor::Blue]
    );
    assert!(
        TagStore::from_json(br#"{"version":2,"items":[]}"#).is_none(),
        "a newer file is not read"
    );
}

#[test]
fn the_file_written_read_and_a_damaged_one_set_aside_not_written_over() {
    let dir = TempDir::new("file");
    let file = dir.0.join("tags.json");
    let (empty, note) = load(&file);
    assert!(
        empty.is_empty() && note.is_none(),
        "no file: empty, nothing to say"
    );
    let mut s = TagStore::default();
    s.toggle(&[p(r"C:\x.txt")], TagColor::Orange);
    save(&file, &s.to_json()).unwrap();
    let (back, note) = load(&file);
    assert!(note.is_none());
    assert_eq!(back.tags_of(&p(r"C:\x.txt")), [TagColor::Orange]);
    std::fs::write(&file, b"{ not json").unwrap();
    let (start, note) = load(&file);
    assert!(start.is_empty());
    assert!(note.unwrap().contains("damaged"));
    assert!(!file.exists(), "set aside");
    let aside: Vec<_> = std::fs::read_dir(&dir.0).unwrap().flatten().collect();
    assert_eq!(aside.len(), 1);
    assert!(
        aside[0]
            .file_name()
            .to_string_lossy()
            .starts_with("tags.json.bad-")
    );
}

#[test]
fn colours_are_added_and_taken_off_without_the_others() {
    let mut store = TagStore::default();
    let (a, b) = (PathBuf::from(r"C:\x\a"), PathBuf::from(r"C:\x\b"));
    store.toggle(std::slice::from_ref(&a), TagColor::Red);
    store.toggle(std::slice::from_ref(&a), TagColor::Blue);
    let revision = store.revision();
    let both = [a.clone(), b.clone()];
    let before = store.change(&both, &[TagColor::Green], &[TagColor::Red]);
    assert_eq!(store.tags_of(&a), [TagColor::Green, TagColor::Blue]);
    assert_eq!(store.tags_of(&b), [TagColor::Green]);
    let had = |path: &PathBuf, tags: &[TagColor]| Tagged {
        path: path.clone(),
        tags: tags.to_vec(),
    };
    assert_eq!(before, (2, vec![had(&a, &[TagColor::Red, TagColor::Blue])]));
    assert_eq!(store.revision(), revision + 1);
    // one that keeps its colours is told too: it is not among those that had none
    let c = PathBuf::from(r"C:\x\c");
    let mixed = [b.clone(), c.clone()];
    let before = store.change(&mixed, &[TagColor::Green], &[]);
    assert_eq!(before, (1, vec![had(&b, &[TagColor::Green])]));
    store.change(&[c], &[], &[TagColor::Green]);
    // nothing to change: nothing to write
    let revision = store.revision();
    assert_eq!(store.change(&both, &[TagColor::Green], &[]).0, 0);
    assert_eq!(store.revision(), revision);
    store.change(&both, &[], &[TagColor::Green]);
    assert_eq!(store.len(), 1, "b has no colour left");
}

#[test]
fn tagged_paths_are_found_by_folder_and_colour() {
    let mut store = TagStore::default();
    for (path, color) in [
        (r"C:\x", TagColor::Red),
        (r"C:\x\a", TagColor::Red),
        (r"C:\x\b", TagColor::Blue),
        (r"C:\xy\c", TagColor::Red),
    ] {
        store.change(&[path.into()], &[color], &[]);
    }
    let found = |under: Option<&str>, colors: &[TagColor]| -> Vec<String> {
        let found = store.tagged(under.map(Path::new), colors);
        found.map(|t| t.path.display().to_string()).collect()
    };
    assert_eq!(found(None, &[]).len(), 4);
    assert_eq!(found(Some(r"c:\X"), &[]), [r"C:\x", r"C:\x\a", r"C:\x\b"]);
    assert_eq!(found(Some(r"C:\x"), &[TagColor::Blue]), [r"C:\x\b"]);
}

/// Windows' server for WSL has two names.
#[test]
fn both_names_of_wsl_are_one_place() {
    let mut store = TagStore::default();
    store.change(&[r"\\wsl$\Ubuntu\h\a".into()], &[TagColor::Red], &[]);
    let other = Path::new(r"\\WSL.localhost\Ubuntu\h\a");
    assert_eq!(store.tags_of(other), [TagColor::Red]);
    let under = Path::new(r"\\wsl$\ubuntu\h");
    assert_eq!(store.tagged(Some(under), &[]).count(), 1);
}
