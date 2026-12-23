//! The French texts of « Rechercher partout » (spec lot 5, Partie 1), word for word.

use crate::messages::count_fr;

/// The list's header, left: `1 284 résultats`; at the bound, `Plus de 10 000 résultats`.
pub fn results(n: usize, capped: bool) -> String {
    let n = n as u64;
    if capped {
        return format!("Plus de {} résultats", count_fr(n));
    }
    let word = if n <= 1 { "résultat" } else { "résultats" };
    format!("{} {word}", count_fr(n))
}

/// The line of a search that found nothing: `Aucun nom ne contient « facture 2025 ».`
pub fn no_name_contains(text: &str) -> String {
    format!("Aucun nom ne contient « {} ».", text.trim())
}
