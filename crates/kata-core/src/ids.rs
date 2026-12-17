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

/// A random id.
fn fresh_v4() -> Uuid {
    #[cfg(feature = "testing")]
    if let Some((_, bytes)) = seeded::next() {
        return uuid::Builder::from_random_bytes(bytes).into_uuid();
    }
    Uuid::new_v4()
}

/// A time-ordered id: later ones sort after earlier ones.
fn fresh_v7() -> Uuid {
    #[cfg(feature = "testing")]
    if let Some((n, bytes)) = seeded::next() {
        let mut tail = [0; 10];
        tail.copy_from_slice(&bytes[6..]);
        return uuid::Builder::from_unix_timestamp_millis(n, &tail).into_uuid();
    }
    Uuid::now_v7()
}

/// Ids drawn from a seed, for tests that must replay exactly: a saved
/// random case then makes the same files and draws the same faults.
#[cfg(feature = "testing")]
mod seeded {
    use std::cell::Cell;

    thread_local! {
        static SEED: Cell<Option<(u64, u64)>> = const { Cell::new(None) };
    }

    /// Make every new id on this thread come from `seed`, in order. For
    /// tests only: real ids must never repeat across devices.
    pub fn seed_ids(seed: u64) {
        SEED.set(Some((seed, 0)));
    }

    /// The next count and its bytes, if this thread is seeded. The count
    /// goes first, low byte first: an id's version and variant bits (bytes
    /// 6 and 8) then fall on bytes no test's count reaches, so no two ids
    /// are alike.
    pub(super) fn next() -> Option<(u64, [u8; 16])> {
        let (seed, n) = SEED.get()?;
        let n = n + 1;
        SEED.set(Some((seed, n)));
        let mut bytes = [0; 16];
        bytes[..8].copy_from_slice(&n.to_le_bytes());
        bytes[8..].copy_from_slice(&seed.to_le_bytes());
        Some((n, bytes))
    }
}

#[cfg(feature = "testing")]
pub use seeded::seed_ids;

/// The number AnkiConnect tools store for a card or deck (they read ids as
/// JSON numbers): the first 8 bytes of the SHA-256 of its 16 id bytes, kept
/// to 53 bits so JavaScript reads it exactly, and never 0. Worked out the
/// same on every device.
#[must_use]
pub fn api_id(id: &Uuid) -> i64 {
    use sha2::Digest as _;
    let hash = sha2::Sha256::digest(id.as_bytes());
    let mut first = [0; 8];
    first.copy_from_slice(&hash[..8]);
    // 53 bits always fit an i64.
    i64::try_from(u64::from_be_bytes(first) >> 11).unwrap_or(0) + 1
}

/// The tables whose rows have an [`api_id`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ApiTable {
    Collections,
    Decks,
    Cards,
}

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
                Self($ctor())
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
    fresh_v4
);
uuid_id!(
    /// A group of decks. Time-ordered, so sorting by id follows creation order.
    CollectionId,
    new,
    fresh_v7
);
uuid_id!(
    /// A deck. Time-ordered, so sorting by id follows creation order.
    DeckId,
    new,
    fresh_v7
);
uuid_id!(
    /// A card the user writes. Time-ordered, so sorting by id follows creation order.
    CardId,
    new,
    fresh_v7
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
                // One spelling per key: "c01" would name the same prompt as "c1".
                if digits.is_empty() || digits.starts_with('0') || !digits.bytes().all(|b| b.is_ascii_digit())
                {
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

/// `device:seq`, as the app hands a review back to undo it.
impl fmt::Display for EventId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.device, self.seq)
    }
}

/// Only the form `Display` writes: a device id, a colon, and a sequence
/// number from 1 with no sign or leading zero, so one event has one
/// spelling.
impl FromStr for EventId {
    type Err = ParseIdError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let bad = || ParseIdError(s.chars().take(64).collect());
        let (device, seq) = s.split_once(':').ok_or_else(bad)?;
        let digits = !seq.is_empty() && seq.bytes().all(|b| b.is_ascii_digit()) && !seq.starts_with('0');
        let seq = seq.parse().ok().filter(|_| digits).ok_or_else(bad)?;
        Ok(Self { device: device.parse().map_err(|_| bad())?, seq })
    }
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
    fn an_event_id_reads_back_only_as_written() {
        let id = EventId { device: DeviceId::random(), seq: 42 };
        assert_eq!(id.to_string().parse::<EventId>().unwrap(), id);
        let device = id.device.to_string();
        let max = format!("{device}:{}", u64::MAX);
        assert_eq!(max.parse::<EventId>().unwrap().seq, u64::MAX);
        let upper = device.to_uppercase();
        for bad in [
            String::new(),
            device.clone(),
            format!("{device}:"),
            format!("{device}:0"),
            format!("{device}:042"),
            format!("{device}:+42"),
            format!("{device}:-1"),
            format!("{device}: 42"),
            format!("{device}:18446744073709551616"),
            format!("{upper}:42"),
            format!("{device}:42:1"),
            "x:1".into(),
        ] {
            assert!(bad.parse::<EventId>().is_err(), "{bad:?}");
        }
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
        for text in ["c0", "c", "cx", "C1", "", "c-1", "c70000", "front ", "c01", "c007", "c+1"] {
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

#[cfg(all(test, feature = "testing"))]
mod seeded_tests {
    use std::collections::HashSet;

    use super::*;

    /// Seeded ids never repeat, and time-ordered ones still sort in the
    /// order they were made (found while seeding: the variant bits made
    /// every 64th id a repeat).
    #[test]
    fn seeded_ids_are_unique_and_ordered() {
        seed_ids(7);
        let mut seen = HashSet::new();
        let mut last = CardId::new();
        for _ in 0..100_000 {
            assert!(seen.insert(DeviceId::random().as_uuid()));
            let card = CardId::new();
            assert!(seen.insert(card.as_uuid()));
            assert!(card > last);
            last = card;
        }
        seed_ids(7);
        assert_eq!(DeviceId::random().as_uuid().as_bytes()[0], 1, "a seed starts its count again");
    }
}
