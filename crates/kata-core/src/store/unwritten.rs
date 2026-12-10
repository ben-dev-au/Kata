// SPDX-License-Identifier: AGPL-3.0-or-later
//! Answers given but not yet written, as an app's queue holds them while a
//! write has failed. The reads that offer prompts read the library as it
//! will be once they are written: their prompts are not offered, and
//! their time counts as used.

use std::collections::HashSet;

use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension as _, params};
use uuid::Uuid;

use crate::error::Result;
use crate::ids::PromptRef;

/// One answer given but not yet written.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Unwritten {
    pub prompt: PromptRef,
    /// When it was given.
    pub at_ms: i64,
    /// How long it took.
    pub duration_ms: u32,
}

/// Unwritten answers, their prompts looked up in O(1).
pub(super) struct Pending<'a> {
    answers: &'a [Unwritten],
    prompts: HashSet<PromptRef>,
}

/// What the library holds of an unwritten answer's prompt.
pub(super) struct Held {
    /// When it is due; `None` for a prompt never answered.
    pub due: Option<i64>,
    pub added: i64,
    pub deck: Uuid,
    pub nice: bool,
    /// Active and studyable, so a read that offers prompts counts it.
    pub askable: bool,
}

impl<'a> Pending<'a> {
    pub fn of(answers: &'a [Unwritten]) -> Self {
        Self { answers, prompts: answers.iter().map(|a| a.prompt).collect() }
    }

    pub fn none() -> Pending<'static> {
        Pending { answers: &[], prompts: HashSet::new() }
    }

    /// How many prompts have an answer waiting.
    pub fn len(&self) -> usize {
        self.prompts.len()
    }

    /// Whether `prompt` has an answer waiting.
    pub fn has(&self, prompt: &PromptRef) -> bool {
        self.prompts.contains(prompt)
    }

    /// Each prompt with an answer waiting, once.
    pub fn prompts(&self) -> impl Iterator<Item = &PromptRef> {
        self.prompts.iter()
    }

    /// The answers given from `from` until before `to`, each with its time.
    pub fn given_between(&self, from: i64, to: i64) -> impl Iterator<Item = (&PromptRef, u64)> {
        self.answers
            .iter()
            .filter(move |a| a.at_ms >= from && a.at_ms < to)
            .map(|a| (&a.prompt, u64::from(a.duration_ms)))
    }

    /// The SQL that leaves out the prompt `p` when it has an answer
    /// waiting, its values added to `args`: empty with none waiting.
    pub fn sql_leaving_out(&self, args: &mut Vec<Value>) -> String {
        if self.prompts.is_empty() {
            return String::new();
        }
        let rows: Vec<String> = self
            .prompts
            .iter()
            .map(|prompt| {
                args.push(Value::Blob(prompt.card.as_uuid().as_bytes().to_vec()));
                args.push(Value::Text(prompt.key.to_string()));
                format!("(?{}, ?{})", args.len() - 1, args.len())
            })
            .collect();
        format!(" AND (p.card, p.key) NOT IN (VALUES {})", rows.join(", "))
    }
}

/// What `conn` holds of `prompt`, if it has it: one indexed look-up.
pub(super) fn held(conn: &Connection, prompt: &PromptRef) -> Result<Option<Held>> {
    Ok(conn
        .prepare_cached(
            "SELECT p.due, p.added, p.deck, p.nice, p.active = 1 AND p.studyable = 1 FROM prompts p
             WHERE p.card = ?1 AND p.key = ?2",
        )?
        .query_row(params![prompt.card.as_uuid(), prompt.key.to_string()], |r| {
            Ok(Held {
                due: r.get(0)?,
                added: r.get(1)?,
                deck: r.get(2)?,
                nice: r.get(3)?,
                askable: r.get(4)?,
            })
        })
        .optional()?)
}
