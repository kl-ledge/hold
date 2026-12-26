//! The Git state of a tab's folder (lot 8, PR 30): asked once the folder is listed and when
//! the watch brings changes, one run at a time; late runs dropped; what comes back reaches
//! the rows and the pane's line.

use super::tests::{Feed, at, dir, file, tab_view};
use super::*;
use crate::git::{FileState, Outcome, parse_porcelain_v2};
use crate::keymap::Action;
use crate::listing::{Changed, Changes};

fn z(records: &[&str]) -> Vec<u8> {
    let mut out = Vec::new();
    for r in records {
        out.extend_from_slice(r.as_bytes());
        out.push(0);
    }
    out
}

const H: &str = "N... 100644 100644 100644 aaaaaaa bbbbbbb";

/// `D:\repo\src` listed, with the effects of its end.
fn listed_repo() -> (Core, Effects) {
    let (mut core, mut feed) = at(r"D:\repo\src");
    feed.batch(
        &mut core,
        vec![
            dir("lib"),
            file("a.rs", 1),
            file("b.rs", 1),
            file("c.rs", 1),
        ],
        true,
    );
    let fx = core.on_listed(feed.job.tab);
    (core, fx)
}

fn repo(records: &[&str]) -> Outcome {
    Outcome::Repo {
        dir: "src".into(),
        status: parse_porcelain_v2(&z(records)),
    }
}

/// Each row's Git state, `..` included.
fn states(core: &Core) -> Option<Vec<Option<FileState>>> {
    let v = tab_view(core);
    core.rows(v.id, v.generation, 0, 100).unwrap().git
}

fn answer(core: &mut Core, job: &GitJob, outcome: Outcome) -> Effects {
    core.on_git(job.tab, job.epoch, outcome)
}

#[test]
fn a_folder_listed_asks_its_state_once_and_the_rows_take_it() {
    let (mut core, fx) = listed_repo();
    assert_eq!(fx.git.len(), 1);
    let job = fx.git[0].clone();
    assert_eq!(job.dir, PathBuf::from(r"D:\repo\src"));
    assert_eq!(job.tab, tab_view(&core).id);
    // nothing shows until it is known
    assert_eq!(states(&core), None);
    assert_eq!(tab_view(&core).git, None);
    // a sort of the list asks nothing more
    assert!(core.on_listed(job.tab).git.is_empty());
    let generation = tab_view(&core).generation;
    let fx = answer(
        &mut core,
        &job,
        repo(&[
            "# branch.oid 1234567",
            "# branch.head main",
            "# branch.ab +2 -1",
            &format!("1 .M {H} src/a.rs"),
            "? src/c.rs",
            &format!("1 A. {H} src/lib/new.rs"),
        ]),
    );
    assert!(fx.git.is_empty());
    assert_ne!(
        tab_view(&core).generation,
        generation,
        "the rows are drawn again"
    );
    assert_eq!(
        states(&core),
        Some(vec![
            None,
            Some(FileState::Modified),
            Some(FileState::Modified),
            None,
            Some(FileState::Untracked),
        ]),
        "`..`, lib, a.rs, b.rs, c.rs"
    );
    assert_eq!(
        tab_view(&core).git,
        Some(GitLine::Branch {
            head: "main".into(),
            ahead: 2,
            behind: 1
        })
    );
    // the same answer again draws nothing anew
    core.tab_mut(0, 0).git.stale();
    let fx = core.on_listed(job.tab);
    let generation = tab_view(&core).generation;
    answer(
        &mut core,
        &fx.git[0],
        repo(&[
            "# branch.head main",
            "# branch.ab +2 -1",
            &format!("1 .M {H} src/a.rs"),
            "? src/c.rs",
            &format!("1 A. {H} src/lib/new.rs"),
        ]),
    );
    assert_eq!(tab_view(&core).generation, generation);
}

#[test]
fn no_git_or_no_repository_shows_nothing_and_slow_says_so() {
    let (mut core, fx) = listed_repo();
    answer(&mut core, &fx.git[0], Outcome::Nothing);
    assert_eq!(states(&core), None);
    assert_eq!(tab_view(&core).git, None);

    let (mut core, fx) = listed_repo();
    answer(&mut core, &fx.git[0], Outcome::Slow);
    assert_eq!(states(&core), None, "the column stays empty");
    assert_eq!(tab_view(&core).git, Some(GitLine::Slow));
}

#[test]
fn a_run_of_a_folder_left_is_late() {
    let (mut core, fx) = listed_repo();
    let old = fx.git[0].clone();
    // into `lib`: a new epoch
    let tab = tab_view(&core).id;
    core.cursor_to(tab, tab_view(&core).generation, 1);
    let mut feed = Feed::of(&core.act(Action::Open, 10, 1));
    assert_eq!(feed.job.dir, PathBuf::from(r"D:\repo\src\lib"));
    answer(&mut core, &old, repo(&[&format!("1 .M {H} src/a.rs")]));
    assert_eq!(states(&core), None, "late: dropped");
    feed.batch(&mut core, vec![file("new.rs", 1)], true);
    let fx = core.on_listed(feed.job.tab);
    assert_eq!(fx.git.len(), 1, "asked for the new folder");
    assert_ne!(fx.git[0].epoch, old.epoch);
    assert_eq!(fx.git[0].dir, PathBuf::from(r"D:\repo\src\lib"));
    let status = parse_porcelain_v2(&z(&[&format!("1 A. {H} src/lib/new.rs")]));
    answer(
        &mut core,
        &fx.git[0],
        Outcome::Repo {
            dir: "src/lib".into(),
            status,
        },
    );
    assert_eq!(states(&core), Some(vec![None, Some(FileState::Added)]));
}

#[test]
fn ctrl_r_keeps_the_state_shown_and_asks_again_once_listed() {
    let (mut core, fx) = listed_repo();
    let first = fx.git[0].clone();
    let mut feed = Feed::of(&core.act(Action::Refresh, 10, 1));
    // the same folder: the run under way still counts, and nothing is asked while it lists
    let fx = answer(&mut core, &first, repo(&["? src/c.rs"]));
    assert!(fx.git.is_empty());
    feed.batch(&mut core, vec![file("c.rs", 1)], true);
    assert_eq!(states(&core), Some(vec![None, Some(FileState::Untracked)]));
    let fx = core.on_listed(feed.job.tab);
    assert_eq!(fx.git.len(), 1, "asked again");
    assert_eq!(fx.git[0].epoch, first.epoch);
}

#[test]
fn a_change_of_the_folder_asks_again_one_run_at_a_time() {
    let (mut core, fx) = listed_repo();
    let first = fx.git[0].clone();
    let id = tab_view(&core).id;
    let watch = core
        .watches()
        .into_iter()
        .find(|w| w.tab == id)
        .expect("watched");
    let changes = || Changes::Names {
        changed: vec![Changed {
            name: "d.rs".into(),
            entry: Some(file("d.rs", 1)),
        }],
        renamed: Vec::new(),
    };
    // while the first run is under way: nothing more is asked
    let fx = core.on_changes(watch.tab, watch.epoch, changes());
    assert!(fx.git.is_empty());
    // it ends: the change asks again at once
    let fx = answer(&mut core, &first, repo(&[]));
    assert_eq!(fx.git.len(), 1);
    assert_eq!(fx.git[0].epoch, first.epoch, "the same folder");
    let second = fx.git[0].clone();
    let fx = answer(&mut core, &second, repo(&["? src/d.rs"]));
    assert!(fx.git.is_empty(), "nothing more to ask");
    // a change with no run under way asks at once
    let fx = core.on_changes(watch.tab, watch.epoch, changes());
    assert_eq!(fx.git.len(), 1);
    // an answer given twice is taken once
    answer(&mut core, &fx.git[0], repo(&[]));
    assert!(
        answer(&mut core, &fx.git[0], repo(&["? src/d.rs"]))
            .git
            .is_empty()
    );
    assert!(states(&core).unwrap().iter().all(Option::is_none));
}

#[test]
fn nothing_is_asked_inside_an_archive_and_what_was_shown_goes() {
    let (mut core, fx) = listed_repo();
    answer(
        &mut core,
        &fx.git[0],
        repo(&["# branch.head main", "? src/c.rs"]),
    );
    assert!(states(&core).is_some());
    let tab = tab_view(&core).id;
    let (p, t) = core.locate(tab).unwrap();
    core.tab_mut(p, t).place = super::archive_tests::inside(r"D:\repo\src\a.zip", "");
    core.tab_mut(p, t).git.stale();
    let fx = core.on_listed(tab);
    assert!(fx.git.is_empty());
    assert_eq!(states(&core), None);
    assert_eq!(tab_view(&core).git, None);
}
