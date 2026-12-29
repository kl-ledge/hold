//! The operations' pure rules (lot 3): what an operation is asked to do and what it did
//! ([`request`]), what is checked before it is asked ([`check`]), the destination typed in the Copy window ([`dest`]), where the files of a flat view go ([`flat_copy`]), the names Hold gives
//! ([`names`]), what is compressed, extracted whole and tested ([`pack`]), the queue's lanes ([`queue`]), the speed and time left ([`pace`]), undo and
//! redo ([`undo`]), what an operation touches ([`touched`]), and their French words ([`messages`]). The state that holds them is in
//! [`crate::state`]; the threads that carry them out are `hold-engine`'s.

pub mod agent_words;
pub mod check;
pub mod dest;
pub mod flat_copy;
pub mod messages;
pub mod names;
pub mod pace;
pub mod pack;
pub mod queue;
pub mod request;
pub mod touched;
pub mod undo;
pub mod view;

pub use flat_copy::{FlatPart, FromFlat};
pub use pack::PackFormat;
pub use request::{
    About, ArchiveEdit, CheckFailed, CutCopy, Done, Failure, LeftOut, Made, Member, Mode,
    OnConflict, OpId, Outcome, Progress, Resolve, SendBackEnd, SendBackQuestion, Source, Stamp,
    Step, SyncAllowed, SyncCopy, Tested, Work,
};
