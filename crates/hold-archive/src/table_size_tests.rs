use super::*;

fn file(name: &str) -> Found {
    Found {
        name: name.into(),
        what: What::File,
        size: 1,
        packed: 0,
        modified: None,
        encrypted: false,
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
    assert!(took < std::time::Duration::from_secs(20), "{took:?}");
}

#[test]
fn names_have_a_limit() {
    let long = "a".repeat(1 << 20);
    let e = made((0..).map(|i| format!("{i}{long}"))).unwrap_err();
    assert_eq!(e, ArchiveError::TooBig);
}

#[test]
fn a_normal_name_is_one_whatever_its_writing() {
    assert_eq!(normal(r".\A//b/./C\"), "a/b/c");
    assert_eq!(normal("a/../b"), "a/../b");
}
