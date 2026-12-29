//! The stable identifier of a connection (spec, « Adresses, noms et identifiants », and
//! « Secrets »): created once, never reused, never its name. A saved connection is `c1`, `c2`…;
//! a connection of a day, made in memory for an address typed without a connection, is `t1`,
//! `t2`… and never reaches `settings.json`.

use std::fmt;

/// A connection, by its identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ConnectionId {
    /// Saved in `settings.json`: `c<n>`.
    Saved(u32),
    /// Of a day, for an address typed in a pane, kept in memory until Hold closes: `t<n>`.
    Typed(u32),
}

impl ConnectionId {
    /// The identifier written as `text` (`c3`, `t1`); `None` for anything else (`c0`, `c03`,
    /// `C3`, `vps-prod`).
    pub fn parse(text: &str) -> Option<Self> {
        let (make, digits): (fn(u32) -> Self, &str) = match text.split_at_checked(1)? {
            ("c", rest) => (Self::Saved, rest),
            ("t", rest) => (Self::Typed, rest),
            _ => return None,
        };
        number(digits).map(make)
    }

    /// Whether it is saved in `settings.json`.
    pub fn is_saved(self) -> bool {
        matches!(self, Self::Saved(_))
    }
}

/// The number of an identifier, from its digits: from 1, without a leading zero.
pub(super) fn number(digits: &str) -> Option<u32> {
    if digits.is_empty() || digits.starts_with('0') || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

impl fmt::Display for ConnectionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Saved(n) => write!(f, "c{n}"),
            Self::Typed(n) => write!(f, "t{n}"),
        }
    }
}

impl serde::Serialize for ConnectionId {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> serde::Deserialize<'de> for ConnectionId {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        Self::parse(&text).ok_or_else(|| serde::de::Error::custom("not a connection id"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_read_back_as_written() {
        for id in [
            ConnectionId::Saved(1),
            ConnectionId::Saved(42),
            ConnectionId::Typed(7),
        ] {
            assert_eq!(ConnectionId::parse(&id.to_string()), Some(id));
        }
    }

    #[test]
    fn what_is_not_an_id_is_refused() {
        for text in [
            "",
            "c",
            "c0",
            "c03",
            "C3",
            "x3",
            "c-1",
            "c3a",
            "vps-prod",
            "c99999999999",
        ] {
            assert_eq!(ConnectionId::parse(text), None, "{text}");
        }
    }

    #[test]
    fn an_id_is_json_text() {
        let id = ConnectionId::Saved(3);
        assert_eq!(serde_json::to_string(&id).unwrap(), "\"c3\"");
        assert_eq!(serde_json::from_str::<ConnectionId>("\"c3\"").unwrap(), id);
    }
}
