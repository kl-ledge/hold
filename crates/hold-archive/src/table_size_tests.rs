use super::*;

fn file(name: &str) -> Found {
    Found {
        name: name.into(),
        what: What::File,
        size: 1,
        packed: 0,
        modified: None,
        encrypted: false,
        checked: true,
    }
}

fn made(names: impl Iterator<Item = String>) -> Result<Table> {
    let mut t = Table::empty(Kind::Zip, Stamp(0, None));
    let mut making = Making::default();
    for name in names {
        t.add(&mut making, &file(&name))?;
    }
    t.weigh();
    Ok(t)
}

/// Many members, in many folders, in one, and all of one name: no work grows with its square.
/// (It takes some seconds, and hours otherwise: the limit is for a very busy machine.)
#[test]
fn many_members_stay_quick() {
    let begun = std::time::Instant::now();
    let n = 200_000;
    let spread = made((0..n).map(|i| format!("d{}/e{}/f{i}", i % 100, i % 1000))).unwrap();
    assert_eq!((spread.counts(), spread.weight("")), ((1100, n), n));
    assert_eq!(spread.children("d7/e7").unwrap().len(), 200);
    for _ in 0..1000 {
        assert_eq!(spread.children("").unwrap().len(), 100);
    }
    let one = made((0..n).map(|_| "d/a.txt".to_string())).unwrap();
    assert_eq!(one.counts(), (1, n));
    assert!(one.is_file(&format!("d/a ({n}).txt")));
    let took = begun.elapsed();
    assert!(took < std::time::Duration::from_secs(300), "{took:?}");
}

#[test]
fn names_have_a_limit() {
    let long = "a".repeat(30_000);
    let e = made((0..).map(|i| format!("{i}{long}"))).unwrap_err();
    assert_eq!(e, ArchiveError::TooBig);
}

/// No honest archive has a member under more folders, or a longer path; each costs its own length,
/// not its square, also when the archive holds links.
#[test]
fn a_very_deep_or_long_name_is_damage() {
    let deep = |folders: usize| format!("{}f", "a/".repeat(folders));
    let one = |name: String| made(std::iter::once(name)).err();
    let damaged = Some(ArchiveError::Damaged(None));
    assert_eq!(one(deep(1000)), None);
    assert_eq!(one(deep(1001)), damaged);
    assert_eq!(one(format!("{}..", "../".repeat(1001))), damaged);
    // (counted as Windows does: each of these is two units, and four bytes)
    let long = |chars: usize| format!("{}/f", "\u{1F600}".repeat(chars));
    assert_eq!(one(long(15_999)), None);
    assert_eq!(one(long(16_000)), damaged);

    let begun = std::time::Instant::now();
    let mut t = Table::empty(Kind::Zip, Stamp(0, None));
    let mut making = Making::default();
    let mut link = file("zz");
    link.what = What::Link;
    t.add(&mut making, &link).unwrap();
    for i in 0..1000 {
        t.add(&mut making, &file(&format!("{}{i}", deep(1000))))
            .unwrap();
    }
    link.name = "A/a".into();
    t.add(&mut making, &link).unwrap();
    assert_eq!(t.add(&mut making, &file("a/A/x")).unwrap(), None);
    let took = begun.elapsed();
    assert!(took < std::time::Duration::from_secs(300), "{took:?}");
}

#[test]
fn a_normal_name_is_one_whatever_its_writing() {
    assert_eq!(normal(r".\A//b/./C\"), "a/b/c");
    assert_eq!(normal("a/../b"), "a/../b");
}
