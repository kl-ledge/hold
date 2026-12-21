// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-core/tests/properties.rs at 00303a5, adapted for Hold.

// Property tests: a rule that must hold for every input, tried on a few hundred generated ones. The example tests next to the code
// pin the cases someone thought of; these look for the ones nobody did.

use hold_core::path::clean;
use hold_core::sort::natural_cmp;
use proptest::prelude::*;
use std::cmp::Ordering;

// Names made of the characters that matter (spaces, dots, digits, letters, accented and other scripts), so the generator
// hits them far more often than a plain `any::<String>()` would.
fn namey() -> impl Strategy<Value = String> {
    proptest::string::string_regex("[ab01 9.\\-_ZéÉçİı白\\x01]{0,24}").unwrap()
}

// Paths made of the pieces that matter to `clean`: drive letters, separators of both kinds, `.` and `..`.
fn pathy() -> impl Strategy<Value = String> {
    proptest::string::string_regex(
        "(c:|D:|\\\\\\\\nas\\\\p|\\\\\\\\\\?\\\\C:)([\\\\/](\\.|\\.\\.|a|é|b1)){0,8}[\\\\/]?",
    )
    .unwrap()
}

proptest! {
    // Guards the file list's sort: natural_cmp must be a total order (a sort that is handed an inconsistent one may panic or
    // give a different order each time).
    #[test]
    fn natural_cmp_is_a_total_order(a in namey(), b in namey(), c in namey()) {
        prop_assert_eq!(natural_cmp(&a, &a), Ordering::Equal);
        prop_assert_eq!(natural_cmp(&a, &b), natural_cmp(&b, &a).reverse());
        if natural_cmp(&a, &b) != Ordering::Greater && natural_cmp(&b, &c) != Ordering::Greater {
            prop_assert!(natural_cmp(&a, &c) != Ordering::Greater, "{a:?} {b:?} {c:?}");
        }
        if natural_cmp(&a, &b) == Ordering::Equal {
            prop_assert_eq!(a, b);
        }
    }

    // A tidied path is tidy: cleaning it again changes nothing, and it never ends with a separator but at a drive's root.
    #[test]
    fn clean_is_idempotent(s in pathy()) {
        let once = clean(&s).expect("an absolute path");
        let text = once.to_string_lossy().into_owned();
        prop_assert_eq!(clean(&text), Some(once.clone()));
        prop_assert!(!text.contains('/') && !text.contains(r"\\?\"), "{text:?}");
        prop_assert!(!text.ends_with('\\') || (text.len() == 3 && text.ends_with(r":\")), "{text:?}");
    }
}
