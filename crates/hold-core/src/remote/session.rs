//! What a remote source answers when Hold connects to it, without any real kind (PR 2c): the
//! step a connection is at, and why it did not open. The engine's `RemoteSource` gives
//! these; the state turns them into the connection states of the spec.

use serde::{Deserialize, Serialize};

/// Why a connection did not open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Refusal {
    /// Nothing answers at that address (« injoignable »).
    Unreachable,
    /// The server answered no, in its words (« refusée »): a wrong password, an account
    /// locked… Never a secret.
    Refused {
        /// The server's answer.
        why: String,
    },
    /// It needs a secret Hold does not have: the person is asked for it.
    NeedsSecret,
}

/// How a session that was open is now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Health {
    /// It answers.
    #[default]
    Open,
    /// It answers slowly (« lente »).
    Slow,
    /// It no longer answers: Hold tries again, three times (« perdue »).
    Lost {
        /// The tries made, 1 to [`LOST_TRIES`].
        tries: u8,
    },
}

/// How many times Hold tries a lost session again before giving up (spec).
pub const LOST_TRIES: u8 = 3;
