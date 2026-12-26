//! Utilisation du disque through the hub (lot 8, PR 7): a real [`Measurer`] over the slow fake
//! disk of Alt F7's tests.
//!
//! [`Measurer`]: crate::disk_usage::Measurer

use hold_core::snapshot::ListingState;

use super::rig;

#[test]
fn the_measure_walks_and_comes_back_to_the_state() {
    let rig = rig(None);
    rig.ready();
    rig.hub.intent(|core| core.disk_usage_toggle());
    let s = rig.until(|s| s.disk_usage.as_ref().is_some_and(|u| !u.running));
    let u = s.disk_usage.unwrap();
    assert_eq!(u.path, r"D:\x");
    assert_eq!((u.total, u.files, u.folders), (2, 2, 2));
    assert!(!u.stopped);
    let names: Vec<&str> = u.rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["ailleurs 1.txt", "lent"]);
}

#[test]
fn arreter_ends_the_walk_with_what_it_found() {
    let rig = rig(None);
    rig.ready();
    let tab = rig.hub.snapshot().panes[0].tab.id;
    rig.hub.intent(move |core| core.navigate(tab, r"D:\grand"));
    rig.until(|s| {
        s.panes[0].tab.path == r"D:\grand" && s.panes[0].tab.listing == ListingState::Ready
    });
    // (a walk without end: only Arrêter ends it)
    rig.hub.intent(|core| core.disk_usage_toggle());
    // Arrêter once the walk has found something: the folder's own entries, its first news
    // (`folders` stays 0 until the tree comes). Right after `running`, the walk's thread may
    // not have listed anything yet on a busy machine, and it would end with nothing.
    rig.until(|s| {
        s.disk_usage
            .as_ref()
            .is_some_and(|u| u.running && !u.rows.is_empty())
    });
    rig.hub.intent(|core| core.disk_usage_stop());
    let s = rig.until(|s| s.disk_usage.as_ref().is_some_and(|u| !u.running));
    let u = s.disk_usage.unwrap();
    assert_eq!(u.path, r"D:\grand");
    assert!(u.stopped);
    assert!(u.folders > 0, "what it found is kept");
}
