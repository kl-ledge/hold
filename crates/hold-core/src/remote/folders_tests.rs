use super::*;

fn folders(paths: &[&str]) -> Folders {
    let mut f = Folders::default();
    for p in paths {
        f.add(p);
    }
    f
}

#[test]
fn a_path_brings_its_parents_and_keeps_the_spelling_known() {
    let mut f = folders(&["Travail", " travail / Prod ", "Perso", "Travail//Dev/"]);
    assert_eq!(f.all(), ["Travail", "Travail/Prod", "Travail/Dev", "Perso"]);
    assert_eq!(f.add("TRAVAIL/prod"), Some("Travail/Prod".into()));
    assert_eq!(f.add(" // "), None);
    assert_eq!(folders(&["A/B/C"]).all(), ["A", "A/B", "A/B/C"]);
}

#[test]
fn a_new_folder_is_last_in_its_parent_and_numbered() {
    let mut f = folders(&["A", "A/x", "B"]);
    assert_eq!(f.create(Some("A")), "A/Nouveau dossier");
    assert_eq!(f.create(Some("A")), "A/Nouveau dossier (2)");
    assert_eq!(f.create(None), "Nouveau dossier");
    assert_eq!(f.create(Some("gone")), "Nouveau dossier (2)");
    assert_eq!(
        f.all()[..5],
        [
            "A",
            "A/x",
            "A/Nouveau dossier",
            "A/Nouveau dossier (2)",
            "B"
        ]
    );
}

#[test]
fn renaming_carries_what_is_inside_and_refuses_with_the_spec_texts() {
    let mut f = folders(&["A", "A/x", "AB", "B"]);
    let moved = f.rename("A", "Clients").unwrap();
    assert_eq!(f.all(), ["Clients", "Clients/x", "AB", "B"]);
    assert_eq!(moved.of("A/x"), Some(Some("Clients/x")));
    assert_eq!(moved.of("AB"), None);
    let refused = |f: &mut Folders, n: &str| f.rename("Clients", n).unwrap_err().text;
    assert_eq!(refused(&mut f, " "), "Indiquez un nom.");
    assert_eq!(
        refused(&mut f, "a/b"),
        "Un nom de dossier ne peut pas contenir /."
    );
    assert_eq!(refused(&mut f, "b"), "Un dossier porte déjà ce nom.");
    // its own name, another case
    let moved = f.rename("Clients", "CLIENTS").unwrap();
    assert_eq!(f.all(), ["CLIENTS", "CLIENTS/x", "AB", "B"]);
    assert_eq!(moved.of("Clients"), Some(Some("CLIENTS")));
    assert_eq!(moved.of("Clients/x"), Some(Some("CLIENTS/x")));
}

#[test]
fn moving_numbers_a_name_taken_and_never_goes_inside_itself() {
    let mut f = folders(&["A", "A/x", "A/x/y", "B", "B/X"]);
    assert!(f.move_into("A", Some("A/x")).is_none());
    assert!(f.move_into("A", Some("A")).is_none());
    assert!(f.move_into("A/x", Some("A")).is_none(), "already there");
    let moved = f.move_into("A/x", Some("B")).unwrap();
    assert_eq!(moved.of("A/x/y"), Some(Some("B/x (2)/y")));
    assert_eq!(f.all(), ["A", "B", "B/X", "B/x (2)", "B/x (2)/y"]);
}

#[test]
fn removing_sends_what_is_inside_up_and_merges_namesakes() {
    let mut f = folders(&["A", "A/x", "A/x/y", "x", "x/z"]);
    let moved = f.remove("A");
    assert_eq!(f.all(), ["x", "x/y", "x/z"]);
    assert_eq!(moved.of("A"), Some(None));
    assert_eq!(moved.of("A/x/y"), Some(Some("x/y")));
}

#[test]
fn a_merged_folder_keeps_the_spelling_of_the_one_already_there() {
    let mut f = folders(&["A", "A/X", "A/X/y", "x", "x/Y"]);
    let moved = f.remove("A");
    assert_eq!(f.all(), ["x", "x/Y"]);
    assert_eq!(moved.of("A/X"), Some(Some("x")));
    assert_eq!(moved.of("A/X/y"), Some(Some("x/Y")));
}
