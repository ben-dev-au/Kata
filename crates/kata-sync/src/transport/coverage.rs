// SPDX-License-Identifier: AGPL-3.0-or-later
//! Which events the folder holds, by the files counted as holding them.

use std::collections::HashMap;

use kata_core::ids::DeviceId;
use kata_core::version_vector::VersionVector;

use super::survey::Found;
use crate::format::Range;

/// Each writer's events the folder holds, as sorted spans that never touch.
pub(super) struct Coverage(HashMap<DeviceId, Vec<(u64, u64)>>);

impl Coverage {
    pub(super) fn of<'f>(files: impl Iterator<Item = &'f Found>) -> Self {
        let mut by_writer: HashMap<DeviceId, Vec<(u64, u64)>> = HashMap::new();
        for range in files.flat_map(|f| &f.ranges) {
            by_writer.entry(range.writer).or_default().push((range.first, range.last));
        }
        for spans in by_writer.values_mut() {
            spans.sort_unstable();
            let mut merged: Vec<(u64, u64)> = Vec::with_capacity(spans.len());
            for &(first, last) in spans.iter() {
                match merged.last_mut() {
                    Some(prev) if first <= prev.1.saturating_add(1) => prev.1 = prev.1.max(last),
                    _ => merged.push((first, last)),
                }
            }
            *spans = merged;
        }
        Self(by_writer)
    }

    /// For each writer, the events held without a gap from the first.
    pub(super) fn unbroken(&self) -> VersionVector {
        let mut vv = VersionVector::default();
        for (&writer, spans) in &self.0 {
            if let Some(&(1, last)) = spans.first() {
                vv.set(writer, last);
            }
        }
        vv
    }

    /// Whether any file claims any of `range`'s events.
    pub(super) fn claims_any(&self, range: &Range) -> bool {
        self.0.get(&range.writer).is_some_and(|spans| {
            let at = spans.partition_point(|&(_, last)| last < range.first);
            spans.get(at).is_some_and(|&(first, _)| first <= range.last)
        })
    }

    /// Whether a library holding `known` holds every event claimed.
    pub(super) fn held_by(&self, known: &VersionVector) -> bool {
        self.0.iter().all(|(&writer, spans)| spans.last().is_none_or(|&(_, last)| last <= known.get(writer)))
    }

    pub(super) fn covers(&self, writer: DeviceId, seq: u64) -> bool {
        self.0.get(&writer).is_some_and(|spans| {
            let at = spans.partition_point(|&(first, _)| first <= seq);
            at > 0 && spans[at - 1].1 >= seq
        })
    }
}
