//! How long the quick filter (Ctrl S) takes on a folder of 100 000 entries, off the state's
//! lock: every name filtered and sorted, a text that grows (the order shown filtered), the
//! filter taken away (every name sorted). Ignored by default; run it in release:
//! `cargo test --release -p hold-core --test filter_speed -- --ignored --nocapture`.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use hold_core::entry::{Entry, EntryKind, Filter};
use hold_core::jump::fold;
use hold_core::listing::TabId;
use hold_core::sort::SortSpec;
use hold_core::state::SortJob;

fn entries(count: usize) -> Arc<[Entry]> {
    let words = [
        "Rapport", "photo", "Été", "facture", "notes", "IMG", "projet", "École", "devis", "data",
    ];
    let exts = ["pdf", "jpg", "txt", "rs", "docx"];
    let mut seed = 7u64;
    (0..count)
        .map(|i| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            let w = words[(seed >> 33) as usize % words.len()];
            let e = exts[(seed >> 40) as usize % exts.len()];
            let kind = if i % 50 == 0 {
                EntryKind::Dir
            } else {
                EntryKind::File
            };
            Entry::new(
                &format!("{w}_{} {i}.{e}", seed % 9973),
                kind,
                seed % 100_000,
                0,
                0,
            )
        })
        .collect()
}

fn job(entries: &Arc<[Entry]>, text: &str, within: Option<Arc<[u32]>>) -> SortJob {
    SortJob {
        tab: TabId(1),
        generation: 1,
        entries: entries.clone(),
        sort: SortSpec::default(),
        filter: Filter {
            show_hidden: false,
            name: (!text.is_empty()).then(|| fold(text).into()),
        },
        sizes: Arc::new(HashMap::new()),
        within,
    }
}

fn best(mut f: impl FnMut() -> Arc<[u32]>) -> (Duration, usize) {
    let mut best = Duration::MAX;
    let mut len = 0;
    for _ in 0..5 {
        let at = Instant::now();
        len = f().len();
        best = best.min(at.elapsed());
    }
    (best, len)
}

#[test]
#[ignore = "a measure, in release"]
fn quick_filter_on_100_000_entries() {
    let all = entries(100_000);
    let shown = job(&all, "", None).order();
    for (what, text, within) in [
        ("« a », filtered and sorted", "a", None),
        (
            "« ra », within « r »",
            "ra",
            Some(job(&all, "r", None).order()),
        ),
        (
            "« rap », within « ra »",
            "rap",
            Some(job(&all, "ra", None).order()),
        ),
        ("« é », filtered and sorted", "é", None),
        ("taken away, sorted", "", None),
        ("« ra », within every name", "ra", Some(shown.clone())),
        ("taken away, within every name", "", Some(shown.clone())),
    ] {
        let (time, len) = best(|| job(&all, text, within.clone()).order());
        println!("{what}: {len} entries in {time:?}");
    }
}
