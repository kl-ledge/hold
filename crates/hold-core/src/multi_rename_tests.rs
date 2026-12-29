use super::*;
use crate::format::FixedOffset;

/// 2026-12-25 10:00 UTC.
const NOEL: i64 = 1_798_192_800_000;

fn file(name: &str) -> RenameItem {
    RenameItem {
        name: name.to_string(),
        folder: String::new(),
        is_dir: false,
        modified_ms: NOEL,
    }
}

fn folder(name: &str) -> RenameItem {
    RenameItem {
        name: name.to_string(),
        folder: String::new(),
        is_dir: true,
        modified_ms: NOEL,
    }
}

fn mask(name: &str, ext: &str) -> RenameMask {
    RenameMask {
        name: name.to_string(),
        ext: ext.to_string(),
        ..RenameMask::default()
    }
}

fn run_in(items: &[RenameItem], mask: &RenameMask, others: &[&str]) -> Vec<Line> {
    let others: Vec<String> = others.iter().map(|s| s.to_string()).collect();
    let place = Place {
        parent: "Noël",
        others: &others,
        tz: &FixedOffset(3600),
    };
    compute(items, mask, &place)
}

fn names_of(items: &[RenameItem], mask: &RenameMask) -> Vec<String> {
    let lines = run_in(items, mask, &[]);
    assert!(lines.iter().all(|l| l.refusal.is_none()), "{lines:?}");
    lines.into_iter().map(|l| l.to).collect()
}

fn refusal(items: &[RenameItem], mask: &RenameMask, others: &[&str]) -> Vec<Option<String>> {
    (run_in(items, mask, others).into_iter())
        .map(|l| l.refusal.map(|r| r.text()))
        .collect()
}

#[test]
fn the_default_masks_keep_every_name() {
    let items = [
        file("IMG_2041.JPG"),
        file(".gitignore"),
        folder("v1.2"),
        file("sans"),
    ];
    let lines = run_in(&items, &RenameMask::default(), &[]);
    assert!(
        lines.iter().all(|l| !l.changes() && l.refusal.is_none()),
        "{lines:?}"
    );
    assert_eq!(summary(&lines), "Aucun nom ne change.");
}

#[test]
fn total_commander_masks() {
    let items = [file("IMG_2041.jpg"), file("IMG_2042.jpg")];
    let mut m = mask("[P] [A]-[M]-[J] [C]", "[E]");
    m.digits = 3;
    assert_eq!(
        names_of(&items, &m),
        ["Noël 2026-12-25 001.jpg", "Noël 2026-12-25 002.jpg"]
    );
    // [N1-3], the extension's mask on its own, and Total Commander's [Y] and [D] taken in silence
    assert_eq!(
        names_of(&items[..1], &mask("[N1-3]_[Y][D]", "txt")),
        ["IMG_202625.txt"]
    );
    // masks are read without case
    assert_eq!(
        names_of(&items[..1], &mask("[n]-[c]", "[e]")),
        ["IMG_2041-1.jpg"]
    );
}

#[test]
fn ranges_of_characters_as_total_commander_counts_them() {
    let one = [file("abcdefgh.txt")];
    let take = |m: &str| names_of(&one, &mask(m, ""))[0].clone();
    assert_eq!(take("[N3]"), "c");
    assert_eq!(take("[N2-4]"), "bcd");
    assert_eq!(take("[N6-]"), "fgh");
    assert_eq!(take("[N2,3]"), "bcd");
    assert_eq!(take("[N-3-]"), "fgh", "from the third last to the end");
    assert_eq!(take("[N-3,2]"), "fg");
    assert_eq!(take("[N2--2]"), "bcdefg");
    assert_eq!(take("x[N20-30]"), "x", "past the end: nothing");
    assert_eq!(take("[E1-2]"), "tx");
    // characters, not bytes
    assert_eq!(
        names_of(&[file("Été.txt")], &mask("[N1-2]", "[E]")),
        ["Ét.txt"]
    );
}

#[test]
fn brackets_that_are_no_mask_are_written_as_typed() {
    let one = [file("a.txt")];
    assert_eq!(
        names_of(&one, &mask("[[N]] [X] [N", "[E]")),
        ["[N] [X] [N.txt"]
    );
    assert_eq!(names_of(&one, &mask("[C9]", "[E]")), ["[C9].txt"]);
}

#[test]
fn a_folder_has_no_extension_and_a_dot_name_no_extension_either() {
    assert_eq!(
        names_of(&[folder("v1.2")], &mask("[N]_old", "[E]")),
        ["v1.2_old"]
    );
    assert_eq!(
        names_of(&[file(".env")], &mask("[N].bak", "[E]")),
        [".env.bak"]
    );
    // an extension's mask emptied takes the dot away
    assert_eq!(names_of(&[file("a.txt")], &mask("[N]", "")), ["a"]);
}

#[test]
fn the_counter_starts_steps_and_pads() {
    let items = [file("a"), file("b"), file("c")];
    let mut m = mask("f[C]", "");
    m.start = 9;
    m.step = 2;
    m.digits = 2;
    assert_eq!(names_of(&items, &m), ["f09", "f11", "f13"]);
    m.start = 1;
    m.step = -1;
    m.digits = 2;
    assert_eq!(names_of(&items, &m), ["f01", "f00", "f-01"]);
}

#[test]
fn an_unknown_date_leaves_its_masks_empty() {
    let mut it = file("a.txt");
    it.modified_ms = 0;
    assert_eq!(names_of(&[it], &mask("[N] [A]", "[E]")), ["a .txt"]);
}

#[test]
fn the_date_is_the_local_day() {
    // 23:30 UTC on 31 December is already 1 January at UTC+1
    let mut it = file("a.txt");
    it.modified_ms = 1_798_759_800_000;
    assert_eq!(
        names_of(&[it], &mask("[A]-[M]-[J]", "[E]")),
        ["2027-01-01.txt"]
    );
}

#[test]
fn search_and_replace_plain_and_case() {
    let items = [file("IMG_1.jpg"), file("img_2.jpg")];
    let mut m = RenameMask {
        find: "img".into(),
        replace: "Photo".into(),
        ..RenameMask::default()
    };
    assert_eq!(names_of(&items, &m), ["Photo_1.jpg", "Photo_2.jpg"]);
    m.case_sensitive = true;
    assert_eq!(names_of(&items, &m), ["IMG_1.jpg", "Photo_2.jpg"]);
    // `$` is a dollar unless it is a regular expression
    let m = RenameMask {
        find: "1".into(),
        replace: "$1".into(),
        ..RenameMask::default()
    };
    assert_eq!(names_of(&items[..1], &m), ["IMG_$1.jpg"]);
    // the whole name, as in Total Commander: the extension too
    let m = RenameMask {
        find: "jpg".into(),
        replace: "jpeg".into(),
        ..RenameMask::default()
    };
    assert_eq!(names_of(&items[..1], &m), ["IMG_1.jpeg"]);
}

#[test]
fn a_regular_expression_and_its_groups() {
    let m = RenameMask {
        find: r"(\d{4})-(\d{2})-(\d{2})".into(),
        replace: "$3.$2.$1".into(),
        regex: true,
        ..RenameMask::default()
    };
    assert_eq!(
        names_of(&[file("rapport 2026-12-25.pdf")], &m),
        ["rapport 25.12.2026.pdf"]
    );
    let bad = RenameMask {
        find: "(".into(),
        regex: true,
        ..RenameMask::default()
    };
    let lines = run_in(&[file("a"), file("b")], &bad, &[]);
    assert!(
        lines
            .iter()
            .all(|l| matches!(l.refusal, Some(Refusal::BadRegex(_)))),
        "{lines:?}"
    );
    let text = lines[0].refusal.as_ref().unwrap().text();
    assert!(
        text.starts_with("Expression régulière invalide : "),
        "{text}"
    );
    assert!(
        text.len() > "Expression régulière invalide : ".len(),
        "the fault is named: {text}"
    );
    // not a regular expression: the same text is plain
    let plain = RenameMask {
        regex: false,
        ..bad
    };
    assert!(run_in(&[file("a(")], &plain, &[])[0].refusal.is_none());
}

#[test]
fn the_case_of_the_whole_name() {
    let one = [file("Rapport Annuel.PDF")];
    let with = |casing| RenameMask {
        casing,
        ..RenameMask::default()
    };
    assert_eq!(names_of(&one, &with(Casing::Lower)), ["rapport annuel.pdf"]);
    assert_eq!(names_of(&one, &with(Casing::Upper)), ["RAPPORT ANNUEL.PDF"]);
    assert_eq!(names_of(&one, &with(Casing::First)), ["Rapport annuel.pdf"]);
    assert_eq!(
        names_of(&[file("été.txt")], &with(Casing::First)),
        ["Été.txt"]
    );
}

#[test]
fn the_refusals_line_by_line() {
    let one = [file("a.txt")];
    let empty = refusal(&one, &mask("", ""), &[]);
    assert_eq!(empty, [Some("Le nom serait vide.".to_string())]);
    assert_eq!(
        refusal(&one, &mask("x:y", "[E]"), &[]),
        [Some(
            "Windows refuse le caractère « : » dans un nom.".to_string()
        )]
    );
    assert_eq!(
        refusal(&one, &mask("[N].", ""), &[]),
        [Some(
            "Windows refuse un nom qui finit par un point ou une espace.".to_string()
        )]
    );
    assert_eq!(
        refusal(&one, &mask("[N] ", ""), &[]),
        [Some(
            "Windows refuse un nom qui finit par un point ou une espace.".to_string()
        )]
    );
    assert_eq!(
        refusal(&one, &mask("NUL", "[E]"), &[]),
        [Some(
            "Windows réserve ce nom (CON, PRN, AUX, NUL, COM1…).".to_string()
        )]
    );
    assert_eq!(
        refusal(&one, &mask(&"a".repeat(252), "[E]"), &[]),
        [Some("Le nom dépasse 255 caractères.".to_string())]
    );
    // a control character, from a replacement, is named by its number
    let tab = RenameMask {
        find: "a".into(),
        replace: "\t".into(),
        ..RenameMask::default()
    };
    assert_eq!(
        refusal(&one, &tab, &[]),
        [Some(
            "Windows refuse le caractère « U+0009 » dans un nom.".to_string()
        )]
    );
}

#[test]
fn two_hundred_and_fifty_five_utf16_units_at_most() {
    let at = |stem: &str| {
        run_in(&[file("a")], &mask(stem, ""), &[])[0]
            .refusal
            .clone()
    };
    assert_eq!(at(&"a".repeat(255)), None);
    assert_eq!(at(&"a".repeat(256)), Some(Refusal::TooLong));
    // an emoji is two units: 127 of them pass, 128 do not
    assert_eq!(at(&"😀".repeat(127)), None);
    assert_eq!(at(&"😀".repeat(128)), Some(Refusal::TooLong));
}

#[test]
fn two_new_names_alike_without_case_are_both_refused() {
    let items = [file("a.txt"), file("b.txt"), file("c.txt")];
    let m = RenameMask {
        find: "[ab]".into(),
        replace: "X".into(),
        regex: true,
        ..RenameMask::default()
    };
    let lines = run_in(&items, &m, &[]);
    assert_eq!(lines[0].refusal, Some(Refusal::Duplicate));
    assert_eq!(lines[1].refusal, Some(Refusal::Duplicate));
    assert_eq!(lines[2].refusal, None);
    // without case: « x.txt » and « X.TXT » are one name for Windows
    let items = [file("x.txt"), file("y.txt")];
    let m = RenameMask {
        find: "y".into(),
        replace: "X".into(),
        case_sensitive: true,
        casing: Casing::Upper,
        ..RenameMask::default()
    };
    let lines = run_in(&items, &m, &[]);
    assert_eq!(lines[0].to, "X.TXT");
    assert_eq!(lines[1].refusal, Some(Refusal::Duplicate));
    assert_eq!(
        Refusal::Duplicate.text(),
        "Un autre fichier recevrait ce nom."
    );
}

#[test]
fn a_name_another_entry_of_the_folder_has_is_refused() {
    let items = [file("a.txt"), file("b.txt")];
    let m = mask("[N]2", "[E]");
    let lines = run_in(&items, &m, &["A2.TXT", "autre.pdf"]);
    assert_eq!(lines[0].refusal, Some(Refusal::Exists));
    assert_eq!(lines[1].refusal, None);
    assert_eq!(
        Refusal::Exists.text(),
        "Ce nom existe déjà dans le dossier."
    );
    // the entries renamed are not in their own way: names swapped, a case changed
    let items = [file("a"), file("b")];
    let m = RenameMask {
        casing: Casing::Upper,
        ..RenameMask::default()
    };
    let lines = run_in(&items, &m, &["a", "b"]);
    assert!(lines.iter().all(|l| l.refusal.is_none()), "{lines:?}");
}

#[test]
fn names_swapped_are_no_refusal() {
    // 1 → 2 and 2 → 1: each new name is the other's old one, and neither is taken for good
    let mut m = mask("[C]", "");
    m.start = 2;
    m.step = -1;
    let lines = run_in(&[file("1"), file("2")], &m, &[]);
    assert_eq!(
        lines.iter().map(|l| l.to.as_str()).collect::<Vec<_>>(),
        ["2", "1"]
    );
    assert!(lines.iter().all(|l| l.refusal.is_none()), "{lines:?}");
}

#[test]
fn the_window_s_words() {
    let items = [file("a.txt"), file("b.txt"), file("c.txt")];
    assert_eq!(title(3), "Renommer 3 fichiers");
    assert_eq!(title(1), "Renommer 1 fichier");
    let lines = run_in(&items, &mask("[N]2", "[E]"), &[]);
    assert_eq!(
        summary(&lines),
        "3 fichiers changeront de nom. Ctrl Z défait le tout."
    );
    assert_eq!(button(&lines), "Renommer 3 fichiers");
    let m = RenameMask {
        find: "a".into(),
        replace: "z".into(),
        ..RenameMask::default()
    };
    let lines = run_in(&items, &m, &[]);
    assert_eq!(
        summary(&lines),
        "1 fichier changera de nom, 2 gardent le leur. Ctrl Z défait le tout."
    );
    assert_eq!(button(&lines), "Renommer 1 fichier");
    let lines = run_in(&items, &mask("same", ""), &[]);
    assert_eq!(refused(&lines), 3);
    assert_eq!(
        summary(&lines),
        "3 noms refusés : rien ne sera renommé tant qu’il en reste."
    );
    let lines = run_in(&items[..2], &mask("x:[N]", "[E]"), &[]);
    let one = [
        lines[0].clone(),
        Line {
            refusal: None,
            ..lines[1].clone()
        },
    ];
    assert_eq!(
        summary(&one),
        "1 nom refusé : rien ne sera renommé tant qu’il en reste."
    );
}

#[test]
fn what_the_alert_line_says_when_windows_stops_the_renaming() {
    assert_eq!(
        stopped("rapport.docx", &Stopped::InUse),
        "« rapport.docx » est ouvert dans un autre programme : rien n’est renommé."
    );
    assert_eq!(
        stopped("Comptes", &Stopped::Denied),
        "Windows refuse l’accès à « Comptes » : rien n’est renommé."
    );
    assert_eq!(
        stopped(
            "a",
            &Stopped::Other("Le périphérique n’est pas prêt.".into())
        ),
        "« a » : Le périphérique n’est pas prêt. Rien n’est renommé."
    );
}

fn st(a: &str, b: &str) -> Step {
    Step {
        from: a.into(),
        to: b.into(),
    }
}

#[test]
fn a_swap_goes_through_temporary_names() {
    let pairs = vec![
        ("a".to_string(), "b".to_string()),
        ("b".to_string(), "a".to_string()),
    ];
    let steps = plan(&pairs, |i| format!("~tmp{i}"));
    assert_eq!(
        steps,
        vec![
            st("a", "~tmp0"),
            st("b", "~tmp1"),
            st("~tmp0", "b"),
            st("~tmp1", "a")
        ]
    );
}

#[test]
fn a_chain_never_writes_over_a_name_still_there() {
    let pairs = vec![
        ("a".to_string(), "b".to_string()),
        ("b".to_string(), "c".to_string()),
        ("x".into(), "y".into()),
        ("same".into(), "same".into()),
    ];
    let steps = plan(&pairs, |i| format!("~t{i}"));
    let mut disk: HashSet<String> = ["a", "b", "x", "same"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    for Step { from, to } in steps {
        assert!(disk.remove(&from), "missing {from}");
        assert!(disk.insert(to.clone()), "overwrite {to}");
    }
    let want: HashSet<String> = ["b", "c", "y", "same"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    assert_eq!(disk, want);
    // a change of case alone goes straight
    assert_eq!(
        plan(&[("a.txt".into(), "A.txt".into())], |i| format!("~t{i}")),
        vec![st("a.txt", "A.txt")]
    );
}

fn refusals(pairs: &[(&str, &str)], others: &[&str]) -> Vec<Option<Refusal>> {
    let pairs: Vec<_> = (pairs.iter())
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
    let others: Vec<_> = others.iter().map(|n| n.to_string()).collect();
    (given(&pairs, &others).into_iter())
        .map(|l| l.refusal)
        .collect()
}

#[test]
fn names_given_are_checked_as_a_rule_s() {
    assert_eq!(refusals(&[("a", "b"), ("b", "a")], &["c"]), [None, None]);
    assert_eq!(refusals(&[("a", "C")], &["c"]), [Some(Refusal::Exists)]);
    assert_eq!(
        refusals(&[("a", "x"), ("b", "X")], &[]),
        [Some(Refusal::Duplicate), Some(Refusal::Duplicate)]
    );
    assert_eq!(
        refusals(&[("a", "b?"), ("c", "CON")], &[]),
        [Some(Refusal::Forbidden('?')), Some(Refusal::Reserved)]
    );
}

/// In WSL, `a` and `A` are two files.
#[test]
fn a_twin_by_case_is_another_file() {
    assert_eq!(refusals(&[("a", "A")], &["A"]), [Some(Refusal::Exists)]);
    assert_eq!(refusals(&[("a", "A")], &[]), [None]);
    assert_eq!(refusals(&[("a", "a")], &["A"]), [None]);
    // Ctrl M's rule sees it too
    let upper = RenameMask {
        casing: Casing::Upper,
        ..RenameMask::default()
    };
    let lines = run_in(&[file("a")], &upper, &["A"]);
    assert_eq!(lines[0].refusal, Some(Refusal::Exists));
}

#[test]
fn a_name_that_does_not_change_blocks_nothing() {
    // WSL: two twins by case and a name Windows reserves, all left alone
    let pairs = [
        ("Makefile", "Makefile"),
        ("makefile", "makefile"),
        ("aux.c", "aux.c"),
        ("a", "b"),
    ];
    assert_eq!(refusals(&pairs, &[]), [None, None, None, None]);
    // but its name is still taken
    assert_eq!(
        refusals(&[("a", "B"), ("b", "b")], &[]),
        [Some(Refusal::Duplicate), None]
    );
}

#[test]
fn a_twin_by_case_leaves_its_name_first() {
    // WSL: `A` is there until it is renamed
    let pairs = [("a", "A"), ("A", "x")].map(|(a, b)| (a.to_string(), b.to_string()));
    let mut disk: HashSet<String> = ["a", "A"].iter().map(|s| s.to_string()).collect();
    for Step { from, to } in plan(&pairs, |i| format!("~t{i}")) {
        assert!(disk.remove(&from), "missing {from}");
        assert!(disk.insert(to.clone()), "overwrite {to}");
    }
    assert_eq!(disk, ["A", "x"].iter().map(|s| s.to_string()).collect());
}
