// SPDX-License-Identifier: AGPL-3.0-or-later
//! Identifiers for devices, entities, prompts and events.

use std::fmt;
use std::num::NonZeroU16;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

/// Text that isn't an id as Kata writes one (kept to its first 64
/// characters).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("not an id: {0:?}")]
pub struct ParseIdError(String);

macro_rules! uuid_id {
    ($(#[$doc:meta])* $name:ident, $make:ident, $ctor:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(Uuid);

        #[allow(
            clippy::new_without_default,
            reason = "a fresh id is never a sensible default value"
        )]
        impl $name {
            #[must_use]
            pub fn $make() -> Self {
                Self(Uuid::$ctor())
            }

            #[must_use]
            pub const fn from_uuid(uuid: Uuid) -> Self {
                Self(uuid)
            }

            #[must_use]
            pub const fn as_uuid(&self) -> Uuid {
                self.0
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!(stringify!($name), "({})"), self.0)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }

        /// Only the hyphenated lower-case form `Display` writes, so one id
        /// has one spelling.
        impl FromStr for $name {
            type Err = ParseIdError;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                Uuid::try_parse(s)
                    .ok()
                    .filter(|uuid| uuid.hyphenated().to_string() == s)
                    .map(Self)
                    .ok_or_else(|| ParseIdError(s.chars().take(64).collect()))
            }
        }
    };
}

uuid_id!(
    /// One installation of Kata. Random, so two devices never collide.
    DeviceId,
    random,
    new_v4
);
uuid_id!(
    /// A group of decks. Time-ordered, so sorting by id follows creation order.
    CollectionId,
    new,
    now_v7
);
uuid_id!(
    /// A deck. Time-ordered, so sorting by id follows creation order.
    DeckId,
    new,
    now_v7
);
uuid_id!(
    /// A card the user writes. Time-ordered, so sorting by id follows creation order.
    CardId,
    new,
    now_v7
);

/// Which part of a card a prompt asks about. One card can produce several prompts:
/// a reversed card asks front and back, a cloze card asks each cloze number.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum PromptKey {
    Front,
    Back,
    /// A cloze number, 1 or more: zero can't be built, so every key that
    /// exists can be written and read back.
    Cloze(NonZeroU16),
}

impl PromptKey {
    /// The key for cloze number `n`, or `None` for 0.
    #[must_use]
    pub const fn cloze(n: u16) -> Option<Self> {
        match NonZeroU16::new(n) {
            Some(n) => Some(Self::Cloze(n)),
            None => None,
        }
    }
}

/// The text was not `front`, `back` or `c<n>` with `n` from 1 to 65535.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("not a prompt key: {0:?}")]
pub struct ParsePromptKeyError(String);

impl fmt::Display for PromptKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Front => f.write_str("front"),
            Self::Back => f.write_str("back"),
            Self::Cloze(n) => write!(f, "c{n}"),
        }
    }
}

impl FromStr for PromptKey {
    type Err = ParsePromptKeyError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let bad = || ParsePromptKeyError(s.to_owned());
        match s {
            "front" => Ok(Self::Front),
            "back" => Ok(Self::Back),
            _ => {
                let digits = s.strip_prefix('c').ok_or_else(bad)?;
                if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(bad());
                }
                digits.parse::<NonZeroU16>().map(Self::Cloze).map_err(|_| bad())
            }
        }
    }
}

impl Serialize for PromptKey {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for PromptKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

/// One prompt: a card and the part of it being asked.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PromptRef {
    pub card: CardId,
    pub key: PromptKey,
}

/// One event in a device's change log. `seq` starts at 1 on each device and has no gaps.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventId {
    pub device: DeviceId,
    pub seq: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_ids_sort_in_creation_order() {
        let ids: Vec<CardId> = (0..1000).map(|_| CardId::new()).collect();
        let mut sorted = ids.clone();
        sorted.sort();
        assert_eq!(ids, sorted);
    }

    #[test]
    fn prompt_key_round_trips() {
        for text in ["front", "back", "c1", "c12"] {
            let key: PromptKey = text.parse().unwrap();
            assert_eq!(key.to_string(), text);
        }
        assert_eq!("c12".parse::<PromptKey>().unwrap(), PromptKey::cloze(12).unwrap());
    }

    /// Found by the pull request review: `Cloze(0)` could be built and
    /// written as "c0", which is then refused when read back.
    #[test]
    fn every_key_that_can_be_built_reads_back() {
        assert_eq!(PromptKey::cloze(0), None, "zero can't be built");
        for key in [
            PromptKey::Front,
            PromptKey::Back,
            PromptKey::cloze(1).unwrap(),
            PromptKey::cloze(u16::MAX).unwrap(),
        ] {
            let json = serde_json::to_string(&key).unwrap();
            assert_eq!(serde_json::from_str::<PromptKey>(&json).ok(), Some(key), "{json}");
        }
    }

    #[test]
    fn prompt_key_rejects_bad_input() {
        for text in ["c0", "c", "cx", "C1", "", "c-1", "c70000", "front "] {
            assert!(text.parse::<PromptKey>().is_err(), "accepted {text:?}");
        }
    }

    #[test]
    fn ids_serialise_as_strings() {
        let json = serde_json::to_string(&CardId::new()).unwrap();
        assert!(json.starts_with('"'), "{json}");
        let key = serde_json::to_string(&PromptKey::cloze(3).unwrap()).unwrap();
        assert_eq!(key, "\"c3\"");
        let back: PromptKey = serde_json::from_str("\"back\"").unwrap();
        assert_eq!(back, PromptKey::Back);
    }

    #[test]
    fn device_ids_are_random() {
        assert_ne!(DeviceId::random(), DeviceId::random());
    }
}
