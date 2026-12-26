//! « Regrouper par » in the state (lot 8): the layout under headers, folding, the cursor on a
//! header, the groups following the tags, and the grouping kept with the session. Masked on
//! main (decision 216): only [`Core::group_by`] sets one.

use std::path::PathBuf;

use super::ops_tests::sample;
use super::tests::{names, run_sorts, tab_view};
use super::*;
use crate::format::FixedOffset;
use crate::groups::{DateBand, GroupBy, SizeBand, date_band, size_band};
use crate::keymap::Action;
use crate::rows::{FOLDED, RowKind};
use crate::tags::TagColor;

fn act(core: &mut Core, action: Action) -> Effects {
    core.act(action, 10, 1)
}

fn group(core: &mut Core, by: GroupBy) {
    let tab = tab_view(core).id;
    core.group_by(tab, by);
}

/// The rows' kinds and flags, `..` included.
fn kinds(core: &Core) -> Vec<(RowKind, u8)> {
    let v = tab_view(core);
    let page = core.rows(v.id, v.generation, 0, 1000).unwrap();
    page.rows.into_iter().map(|r| (r.4, r.6)).collect()
}

#[test]
fn ungrouped_the_rows_are_as_before() {
    let core = sample();
    assert_eq!(names(&core), ["..", "docs", "a.txt", "b.txt", "c.txt"]);
    assert!(kinds(&core).iter().all(|(k, _)| *k != RowKind::Group));
}

#[test]
fn by_type_the_folders_then_each_extension_under_its_header() {
    let mut core = sample();
    group(&mut core, GroupBy::Type);
    assert_eq!(
        names(&core),
        [
            "..",
            "Dossiers",
            "docs",
            "Fichiers TXT",
            "a.txt",
            "b.txt",
            "c.txt"
        ]
    );
    let v = tab_view(&core);
    let page = core.rows(v.id, v.generation, 0, 100).unwrap();
    assert_eq!(
        (page.rows[1].4, page.rows[1].2.as_str()),
        (RowKind::Group, "1")
    );
    assert_eq!(
        (page.rows[3].4, page.rows[3].2.as_str()),
        (RowKind::Group, "3")
    );
    assert_eq!(v.row_count, 7);
    // « Rien »: as before
    group(&mut core, GroupBy::None);
    assert_eq!(names(&core), ["..", "docs", "a.txt", "b.txt", "c.txt"]);
}

#[test]
fn the_sort_holds_in_each_group() {
    let mut core = sample();
    let fx = act(&mut core, Action::SortSize);
    run_sorts(&mut core, &fx);
    let sorted = names(&core);
    group(&mut core, GroupBy::Type);
    let files: Vec<String> = names(&core).into_iter().skip(4).collect();
    let expected: Vec<String> = sorted.into_iter().filter(|n| n.ends_with(".txt")).collect();
    assert_eq!(
        files, expected,
        "the files in the sort's order, under their header"
    );
}

#[test]
fn left_folds_a_header_right_opens_it_enter_changes_it_the_cursor_stays_on_it() {
    let mut core = sample();
    group(&mut core, GroupBy::Type);
    act(&mut core, Action::Down);
    act(&mut core, Action::Down);
    act(&mut core, Action::Down);
    assert_eq!(tab_view(&core).cursor, 3, "on « Fichiers TXT »");
    act(&mut core, Action::Left);
    assert_eq!(names(&core), ["..", "Dossiers", "docs", "Fichiers TXT"]);
    assert_eq!(kinds(&core)[3], (RowKind::Group, FOLDED));
    assert_eq!(tab_view(&core).cursor, 3);
    assert_eq!(tab_view(&core).cursor_name, None, "a header is no entry");
    act(&mut core, Action::Right);
    assert_eq!(names(&core).len(), 7);
    assert_eq!(kinds(&core)[3], (RowKind::Group, 0));
    act(&mut core, Action::Open);
    assert_eq!(
        names(&core).len(),
        4,
        "Entrée folds it too, and goes nowhere"
    );
    assert_eq!(tab_view(&core).path, r"D:\x");
    // a click on the header opens it
    let tab = tab_view(&core).id;
    core.group_toggle(tab, 3);
    assert_eq!(names(&core).len(), 7);
}

#[test]
fn a_header_above_the_cursor_folding_keeps_the_cursor_on_its_entry() {
    let mut core = sample();
    group(&mut core, GroupBy::Type);
    // the cursor on c.txt, then « Dossiers » folds: still c.txt, one row up
    act(&mut core, Action::Last);
    assert_eq!(tab_view(&core).cursor_name.as_deref(), Some("c.txt"));
    let tab = tab_view(&core).id;
    core.group_toggle(tab, 1);
    assert_eq!(
        names(&core),
        ["..", "Dossiers", "Fichiers TXT", "a.txt", "b.txt", "c.txt"]
    );
    // (the cursor went to the header folded)
    assert_eq!(tab_view(&core).cursor, 1);
}

#[test]
fn by_tag_the_groups_follow_the_tags_and_their_names() {
    let mut core = sample();
    act(&mut core, Action::Last);
    let tab = tab_view(&core).id;
    core.tag_toggle(tab, TagColor::Blue);
    group(&mut core, GroupBy::Tag);
    assert_eq!(
        names(&core),
        [
            "..",
            "Bleu",
            "c.txt",
            "Sans étiquette",
            "docs",
            "a.txt",
            "b.txt"
        ]
    );
    core.tag_rename(TagColor::Blue, "À relire");
    assert_eq!(names(&core)[1], "À relire");
    // c.txt red too: the first colour of the menu wins
    core.tag_toggle(tab, TagColor::Red);
    assert_eq!(names(&core)[1], "Rouge");
    core.tag_clear(tab);
    assert_eq!(
        names(&core),
        ["..", "Sans étiquette", "docs", "a.txt", "b.txt", "c.txt"]
    );
}

#[test]
fn by_git_state_nothing_is_grouped_while_the_state_is_unknown() {
    let mut core = sample();
    group(&mut core, GroupBy::Git);
    assert_eq!(names(&core), ["..", "docs", "a.txt", "b.txt", "c.txt"]);
}

#[test]
fn the_grouping_is_kept_with_the_session_and_comes_back() {
    let mut core = sample();
    group(&mut core, GroupBy::Size);
    let settings = core.settings();
    assert_eq!(settings.session.panes[0].tabs[0].group_by, GroupBy::Size);
    let json = serde_json::to_string(&settings.session).unwrap();
    assert!(json.contains("\"groupBy\":\"size\""));
    let back = Core::new(settings, PathBuf::from(r"D:\x"), Env::plain());
    let s = back.snapshot();
    let id = s.panes[s.active_pane].tab.id;
    let (p, t) = back.locate(id).unwrap();
    assert_eq!(back.tab(p, t).group_by, GroupBy::Size);
    // « Rien » is not written
    let plain = serde_json::to_string(&sample().settings().session).unwrap();
    assert!(!plain.contains("groupBy"));
}

#[test]
fn a_new_tab_is_grouped_as_the_one_it_comes_from() {
    let mut core = sample();
    group(&mut core, GroupBy::Type);
    act(&mut core, Action::TabNew);
    assert_eq!(names(&core)[1], "Dossiers");
}

#[test]
fn the_dates_fall_in_their_band_in_the_local_day() {
    let paris = FixedOffset(3600);
    // Saturday 26/12/2026 10:00 in Paris
    let now = 1_798_275_600_000;
    let hour = 3_600_000;
    assert_eq!(date_band(now - hour, now, &paris), DateBand::Today);
    assert_eq!(date_band(now + hour, now, &paris), DateBand::Today);
    assert_eq!(date_band(now - 24 * hour, now, &paris), DateBand::Yesterday);
    // Monday 21/12
    assert_eq!(
        date_band(now - 5 * 24 * hour, now, &paris),
        DateBand::ThisWeek
    );
    // Sunday 20/12: last week, this month
    assert_eq!(
        date_band(now - 6 * 24 * hour, now, &paris),
        DateBand::ThisMonth
    );
    assert_eq!(
        date_band(now - 30 * 24 * hour, now, &paris),
        DateBand::Older
    );
    assert_eq!(date_band(0, now, &paris), DateBand::Older);
}

#[test]
fn the_sizes_fall_in_their_band() {
    assert_eq!(size_band(0), SizeBand::Empty);
    assert_eq!(size_band(1_048_575), SizeBand::Small);
    assert_eq!(size_band(1_048_576), SizeBand::Medium);
    assert_eq!(size_band(104_857_600), SizeBand::Large);
}

#[test]
fn the_tab_view_says_its_grouping_and_leaves_it_out_when_there_is_none() {
    let mut core = sample();
    let json = serde_json::to_value(tab_view(&core)).unwrap();
    assert!(json.get("groupBy").is_none());
    group(&mut core, GroupBy::Date);
    assert_eq!(tab_view(&core).group_by, GroupBy::Date);
    let json = serde_json::to_value(tab_view(&core)).unwrap();
    assert_eq!(json["groupBy"], "date");
    let page = {
        let v = tab_view(&core);
        core.rows(v.id, v.generation, 0, 100).unwrap()
    };
    let row = serde_json::to_value(&page.rows[1]).unwrap();
    assert_eq!(row[4], "group");
}
