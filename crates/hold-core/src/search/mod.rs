//! « Rechercher partout » (Ctrl F, lot 5): what is typed ([`Query`]), how names are folded
//! ([`fold`]), the order of the results ([`rank`]), and the types `hold-engine`'s index and
//! the state share; Alt F7's rules ([`Advanced`]) and its content search ([`ContentMatcher`]).
//! Pure model: neither the disk nor Windows.

mod advanced;
mod content;
mod fold;
mod index;
pub mod messages;
mod query;
mod rank;

#[cfg(test)]
mod advanced_tests;
#[cfg(test)]
mod tests;

pub use advanced::{Advanced, ContentRule, DateRule, Places, SizeRule, Unit, size_in_bytes};
pub use content::{ContentError, ContentMatcher};
pub use fold::fold;
pub use index::{DriveIndex, Indexing, Media, RootState, indexing, root_letter};
pub use query::{Query, Word, utf16_ranges};
pub use rank::{Hit, Rank, is_system, rank};
