// SPDX-License-Identifier: AGPL-3.0-or-later
//! The AnkiConnect door: the methods Yomitan and `Obsidian_to_Anki` call,
//! in AnkiConnect's request and reply shapes, each translated onto Kata's
//! own operations. Anki's note types map onto Kata's card kinds; fields
//! arrive as HTML and go through the import's converter.

mod actions;
mod envelope;
mod ids;
mod media;
mod notes;

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, PoisonError};

use crate::backend::Backend;

/// Image names stored, remembered this many at most: a later field's
/// `<img src="name.png">` finds the image stored under that name.
const NAMES_KEPT: usize = 10_000;

/// The names images were stored under, oldest first, and where each went.
#[derive(Default)]
struct MediaNames {
    links: HashMap<String, String>,
    order: VecDeque<String>,
}

impl MediaNames {
    fn remember(&mut self, name: &str, link: String) {
        if self.links.insert(name.to_owned(), link).is_none() {
            self.order.push_back(name.to_owned());
        }
        while self.order.len() > NAMES_KEPT {
            if let Some(oldest) = self.order.pop_front() {
                self.links.remove(&oldest);
            }
        }
    }

    /// `name` now stands for something not kept, so for no image.
    fn forget(&mut self, name: &str) {
        if self.links.remove(name).is_some() {
            self.order.retain(|kept| kept != name);
        }
    }
}

/// The AnkiConnect door, kept for as long as the server runs.
#[derive(Default)]
pub struct Door {
    names: Mutex<MediaNames>,
    /// One add at a time, so a duplicate check still holds when its cards
    /// are written: two tools adding the same front at once add it once,
    /// as Anki, answering one request at a time, would.
    pub(super) adding: Mutex<()>,
    /// One change of a note's fields at a time: a picture card's are parts
    /// of one front, so two tools each changing one would undo the other's.
    pub(super) changing: Mutex<()>,
}

impl Door {
    /// The reply to `body`, sent from `origin`: listed when the address is
    /// on the allowed list and needs no key; otherwise each action must
    /// carry `key`.
    #[must_use]
    pub fn answer(
        &self,
        body: &[u8],
        origin: Option<&str>,
        listed: bool,
        key: &str,
        backend: &dyn Backend,
    ) -> Vec<u8> {
        envelope::answer(self, body, origin, listed, key, backend).to_string().into_bytes()
    }

    fn names(&self) -> std::sync::MutexGuard<'_, MediaNames> {
        self.names.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl crate::server::AnkiDoor for Door {
    fn answer(
        &self,
        body: &[u8],
        origin: Option<&str>,
        listed: bool,
        key: &str,
        backend: &dyn Backend,
    ) -> Vec<u8> {
        Self::answer(self, body, origin, listed, key, backend)
    }
}
