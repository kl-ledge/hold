//! « Rechercher partout » (Ctrl F, lot 5): what is typed ([`Query`]), how names are folded
//! ([`fold`]), the order of the results ([`rank`]), and the types `hold-engine`'s index and
//! the state share. Pure model: neither the disk nor Windows.

mod fold;
mod index;
pub mod messages;
mod query;
mod rank;

#[cfg(test)]
mod tests;

pub use fold::fold;
pub use index::{Indexing, RootState, indexing, root_letter};
pub use query::{Query, Word, utf16_ranges};
pub use rank::{Hit, Rank, is_system, rank};
