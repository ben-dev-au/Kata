// SPDX-License-Identifier: AGPL-3.0-or-later
//! Version vectors: for each device, how much of its change log has been seen.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::ids::{DeviceId, EventId};

/// For each device, the highest sequence number `n` such that every event
/// `1..=n` from that device has been seen. Zero is stored as absent, so equal
/// knowledge always compares equal.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct VersionVector(BTreeMap<DeviceId, u64>);

impl VersionVector {
    #[must_use]
    pub fn get(&self, device: DeviceId) -> u64 {
        self.0.get(&device).copied().unwrap_or(0)
    }

    pub fn set(&mut self, device: DeviceId, seq: u64) {
        if seq == 0 {
            self.0.remove(&device);
        } else {
            self.0.insert(device, seq);
        }
    }

    /// Whether the event is among those already seen.
    #[must_use]
    pub fn covers(&self, id: &EventId) -> bool {
        id.seq <= self.get(id.device)
    }

    /// Raises each device to the larger of the two.
    pub fn merge(&mut self, other: &Self) {
        for (&device, &seq) in &other.0 {
            if seq > self.get(device) {
                self.set(device, seq);
            }
        }
    }

    /// Whether this has seen everything `other` has.
    #[must_use]
    pub fn dominates(&self, other: &Self) -> bool {
        other
            .0
            .iter()
            .all(|(&device, &seq)| self.get(device) >= seq)
    }

    /// Devices and their counts, in device order.
    pub fn iter(&self) -> impl Iterator<Item = (DeviceId, u64)> + '_ {
        self.0.iter().map(|(&device, &seq)| (device, seq))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{DeviceId, EventId};

    fn device(n: u128) -> DeviceId {
        DeviceId::from_uuid(uuid::Uuid::from_u128(n))
    }

    #[test]
    fn missing_device_is_zero() {
        assert_eq!(VersionVector::default().get(device(1)), 0);
    }

    #[test]
    fn covers_up_to_and_including() {
        let mut v = VersionVector::default();
        v.set(device(1), 3);
        assert!(v.covers(&EventId {
            device: device(1),
            seq: 1
        }));
        assert!(v.covers(&EventId {
            device: device(1),
            seq: 3
        }));
        assert!(!v.covers(&EventId {
            device: device(1),
            seq: 4
        }));
        assert!(!v.covers(&EventId {
            device: device(2),
            seq: 1
        }));
    }

    #[test]
    fn merge_takes_maximum() {
        let mut a = VersionVector::default();
        a.set(device(1), 5);
        a.set(device(2), 1);
        let mut b = VersionVector::default();
        b.set(device(1), 2);
        b.set(device(2), 7);
        b.set(device(3), 4);
        a.merge(&b);
        assert_eq!(
            [a.get(device(1)), a.get(device(2)), a.get(device(3))],
            [5, 7, 4]
        );
    }

    #[test]
    fn dominates_is_reflexive_and_partial() {
        let mut a = VersionVector::default();
        a.set(device(1), 2);
        let mut b = VersionVector::default();
        b.set(device(2), 2);
        assert!(a.dominates(&a));
        assert!(!a.dominates(&b));
        assert!(!b.dominates(&a));
        let mut both = a.clone();
        both.merge(&b);
        assert!(both.dominates(&a) && both.dominates(&b));
        assert!(a.dominates(&VersionVector::default()));
    }

    #[test]
    fn setting_zero_equals_absent() {
        let mut a = VersionVector::default();
        a.set(device(1), 0);
        assert_eq!(a, VersionVector::default());
    }

    #[test]
    fn serde_round_trip() {
        let mut a = VersionVector::default();
        a.set(device(1), 9);
        let json = serde_json::to_string(&a).unwrap();
        assert_eq!(serde_json::from_str::<VersionVector>(&json).unwrap(), a);
    }
}
