// SPDX-License-Identifier: AGPL-3.0-or-later
//! A simulated cloud folder shared by several devices, misbehaving the way
//! real providers do: files reach other devices late and out of order, show
//! as placeholders until downloaded, can be seen half-written, and collide
//! into conflict copies. Seeded, so a failing run can be replayed.
#![allow(dead_code, reason = "each test file uses a different part")]

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{self, ErrorKind};
use std::sync::{Arc, Mutex, MutexGuard};

use kata_core::clock::ManualClock;
use kata_sync::folder::{Folder, Listed, valid_path};

/// How badly the folder behaves. Chances are per file per delivery.
#[derive(Clone, Copy, Debug)]
pub struct Faults {
    /// Most steps a file or removal takes to reach another device.
    pub max_delay: u64,
    /// Chance a file arrives as a placeholder, readable only once requested.
    pub placeholder: f64,
    /// Chance a file is seen half-written for a step.
    pub half_written: f64,
    /// Chance a provider adds a conflict copy (`name 2.ext`) of a file.
    pub conflict_copy: f64,
}

impl Faults {
    /// A folder that behaves: every change everywhere at the next step.
    pub const NONE: Self = Self { max_delay: 0, placeholder: 0.0, half_written: 0.0, conflict_copy: 0.0 };

    /// A folder that misbehaves in every way, often.
    pub const ROUGH: Self = Self { max_delay: 5, placeholder: 0.5, half_written: 0.2, conflict_copy: 0.05 };
}

struct File {
    bytes: Arc<Vec<u8>>,
    /// The step from which it can be read; `None` until requested.
    ready_at: Option<u64>,
    /// Before this step, only part of it can be read.
    whole_at: u64,
    part: usize,
}

enum Change {
    Put(Arc<Vec<u8>>),
    Remove,
}

struct Delivery {
    to: usize,
    at: u64,
    path: String,
    change: Change,
}

struct State {
    rng: u64,
    step: u64,
    /// Every device's wall clock: a step is a minute.
    clock: ManualClock,
    faults: Faults,
    /// What the provider's servers hold.
    cloud: BTreeMap<String, Arc<Vec<u8>>>,
    /// What each device sees.
    devices: Vec<BTreeMap<String, File>>,
    pending: Vec<Delivery>,
    /// The latest step a delivery to (device, path) is due, so changes to
    /// one file reach a device in the order they were made.
    last_due: HashMap<(usize, String), u64>,
    /// Paths whose listing or reading fails, and how.
    failing: HashMap<String, ErrorKind>,
    /// Folders whose files can't be removed.
    kept: HashSet<String>,
    /// Paths that stay placeholders however often they are requested.
    stuck: HashSet<String>,
    /// Placeholders the provider lists as downloading now.
    downloading: HashSet<String>,
}

impl State {
    /// splitmix64: small, fast and good enough to drive faults.
    fn next(&mut self) -> u64 {
        self.rng = self.rng.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.rng;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn chance(&mut self, p: f64) -> bool {
        #[allow(clippy::cast_precision_loss, reason = "a 53-bit fraction is plenty")]
        let roll = (self.next() >> 11) as f64 / (1u64 << 53) as f64;
        roll < p
    }

    fn below(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { self.next() % n }
    }

    /// Send a change to every device but `from`.
    fn spread(&mut self, from: Option<usize>, path: &str, change: &Change) {
        for to in 0..self.devices.len() {
            if Some(to) != from {
                self.send(to, path, change);
            }
        }
    }

    /// Send a change to one device, after a delay, behind any change to the
    /// same file already on its way there.
    fn send(&mut self, to: usize, path: &str, change: &Change) {
        let delay = 1 + self.below(self.faults.max_delay + 1);
        let key = (to, path.to_owned());
        let at = (self.step + delay).max(self.last_due.get(&key).copied().unwrap_or(0));
        self.last_due.insert(key, at);
        let change = match change {
            Change::Put(bytes) => Change::Put(Arc::clone(bytes)),
            Change::Remove => Change::Remove,
        };
        self.pending.push(Delivery { to, at, path: path.to_owned(), change });
    }

    /// A file as it first appears on a device that didn't write it.
    fn arriving(&mut self, path: &str, bytes: Arc<Vec<u8>>) -> File {
        let placeholder = self.chance(self.faults.placeholder) || self.stuck.contains(path);
        let ready_at = if placeholder { None } else { Some(self.step) };
        let len = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        let (whole_at, part) = if !bytes.is_empty() && self.chance(self.faults.half_written) {
            (self.step + 1, usize::try_from(self.below(len)).unwrap_or(0))
        } else {
            (self.step, bytes.len())
        };
        File { bytes, ready_at, whole_at, part }
    }

    fn deliver(&mut self, d: Delivery) {
        match d.change {
            Change::Remove => {
                self.devices[d.to].remove(&d.path);
            }
            Change::Put(bytes) => {
                if self.devices[d.to].get(&d.path).is_some_and(|f| f.bytes == bytes) {
                    return;
                }
                let file = self.arriving(&d.path, Arc::clone(&bytes));
                self.devices[d.to].insert(d.path.clone(), file);
                // Providers copy a file both sides changed, not their own
                // copies of one.
                if !is_conflict_name(&d.path) && self.chance(self.faults.conflict_copy) {
                    let copy = conflict_name(&d.path);
                    self.cloud.insert(copy.clone(), Arc::clone(&bytes));
                    let file = self.arriving(&copy, Arc::clone(&bytes));
                    self.devices[d.to].insert(copy.clone(), file);
                    self.spread(Some(d.to), &copy, &Change::Put(bytes));
                }
            }
        }
    }
}

/// `log/w/1-5.jsonl` becomes `log/w/1-5 2.jsonl`, as providers name copies.
pub fn conflict_name(path: &str) -> String {
    let (dir, name) = path.rsplit_once('/').map_or(("", path), |(d, n)| (d, n));
    let (stem, ext) = name.split_once('.').map_or((name, String::new()), |(s, e)| (s, format!(".{e}")));
    if dir.is_empty() { format!("{stem} 2{ext}") } else { format!("{dir}/{stem} 2{ext}") }
}

/// Whether `path` is named as a provider's conflict copy.
fn is_conflict_name(path: &str) -> bool {
    let name = path.rsplit_once('/').map_or(path, |(_, n)| n);
    name.split_once('.').map_or(name, |(stem, _)| stem).ends_with(" 2")
}

/// The shared folder. Clone it freely; every clone is the same folder.
/// The wall clock's time at the start, and how far a step moves it.
pub const START_MS: i64 = 1_764_800_000_000;
pub const STEP_MS: i64 = 60_000;

#[derive(Clone)]
pub struct Sim(Arc<Mutex<State>>);

impl Sim {
    pub fn new(seed: u64, faults: Faults) -> Self {
        Self(Arc::new(Mutex::new(State {
            rng: seed,
            step: 0,
            clock: ManualClock::new(START_MS),
            faults,
            cloud: BTreeMap::new(),
            devices: Vec::new(),
            pending: Vec::new(),
            last_due: HashMap::new(),
            failing: HashMap::new(),
            kept: HashSet::new(),
            stuck: HashSet::new(),
            downloading: HashSet::new(),
        })))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap()
    }

    /// A new device's view of the folder. Files already in the cloud are
    /// there, as placeholders as often as the faults say.
    pub fn device(&self) -> SimFolder {
        let mut s = self.state();
        let cloud: Vec<_> = s.cloud.iter().map(|(p, b)| (p.clone(), Arc::clone(b))).collect();
        let mut view = BTreeMap::new();
        for (path, bytes) in cloud {
            let file = s.arriving(&path, bytes);
            view.insert(path, file);
        }
        s.devices.push(view);
        SimFolder { sim: self.clone(), device: s.devices.len() - 1 }
    }

    /// The wall clock every device shares.
    pub fn clock(&self) -> ManualClock {
        self.state().clock.clone()
    }

    /// Move time on one step, delivering what is due.
    pub fn step(&self) {
        let mut s = self.state();
        s.step += 1;
        s.clock.advance(STEP_MS);
        let now = s.step;
        let (due, later): (Vec<_>, Vec<_>) =
            std::mem::take(&mut s.pending).into_iter().partition(|d| d.at <= now);
        s.pending = later;
        for d in due {
            s.deliver(d);
        }
    }

    /// Stop misbehaving from now on; changes still on their way arrive.
    pub fn calm(&self) {
        self.state().faults = Faults::NONE;
    }

    /// Whether every change has reached every device.
    pub fn quiet(&self) -> bool {
        self.state().pending.is_empty()
    }

    /// Every path in the cloud.
    pub fn paths(&self) -> BTreeSet<String> {
        self.state().cloud.keys().cloned().collect()
    }

    /// Damage a file for good, everywhere at once and with no delivery, as
    /// a provider that loses part of a file does: every device then reads
    /// `bytes` under its name, including one it is still on its way to.
    pub fn damage(&self, path: &str, bytes: &[u8]) {
        let mut s = self.state();
        let bytes = Arc::new(bytes.to_vec());
        let step = s.step;
        s.cloud.insert(path.to_owned(), Arc::clone(&bytes));
        for d in &mut s.pending {
            if d.path == path && matches!(d.change, Change::Put(_)) {
                d.change = Change::Put(Arc::clone(&bytes));
            }
        }
        for view in &mut s.devices {
            if let Some(file) = view.get_mut(path) {
                *file = File { bytes: Arc::clone(&bytes), ready_at: Some(step), whole_at: step, part: 0 };
            }
        }
    }

    /// Make listing, reading or creating `path` (or creating anything inside
    /// it) fail with `kind` on every device.
    pub fn fail(&self, path: &str, kind: ErrorKind) {
        self.state().failing.insert(path.to_owned(), kind);
    }

    /// Let `path` work again after `fail`.
    pub fn unfail(&self, path: &str) {
        self.state().failing.remove(path);
    }

    /// Refuse to remove any file in `dir`, as a provider without the right
    /// to delete does.
    pub fn keep(&self, dir: &str) {
        self.state().kept.insert(dir.to_owned());
    }

    /// Keep `path` a placeholder on every device it hasn't reached yet,
    /// however often it is requested.
    pub fn stick(&self, path: &str) {
        self.state().stuck.insert(path.to_owned());
    }

    /// Let `path` download again when requested, where it is a placeholder.
    pub fn unstick(&self, path: &str) {
        self.state().stuck.remove(path);
    }

    /// List `path`, where it is a placeholder, as downloading now or not.
    pub fn downloading(&self, path: &str, now: bool) {
        let mut s = self.state();
        if now {
            s.downloading.insert(path.to_owned())
        } else {
            s.downloading.remove(path)
        };
    }

    /// Put a file in the folder as another program would, reaching every
    /// device in time. The path is not checked.
    pub fn put(&self, path: &str, bytes: &[u8]) {
        let mut s = self.state();
        let bytes = Arc::new(bytes.to_vec());
        s.cloud.insert(path.to_owned(), Arc::clone(&bytes));
        s.spread(None, path, &Change::Put(bytes));
    }
}

/// One device's view of a `Sim`.
#[derive(Clone)]
pub struct SimFolder {
    sim: Sim,
    device: usize,
}

impl SimFolder {
    /// Whether this device sees `path`.
    pub fn has(&self, path: &str) -> bool {
        self.sim.state().devices[self.device].contains_key(path)
    }
}

fn check(path: &str) -> io::Result<()> {
    if valid_path(path) { Ok(()) } else { Err(io::Error::new(ErrorKind::InvalidInput, path.to_owned())) }
}

impl Folder for SimFolder {
    /// A simulated cloud holds no handle on a folder.
    fn round_begins(&self) {}
    fn round_ends(&self) {}
    fn list(&self, dir: &str) -> io::Result<Vec<Listed>> {
        if !dir.is_empty() {
            check(dir)?;
        }
        let s = self.sim.state();
        if let Some(&kind) = s.failing.get(dir) {
            return Err(io::Error::from(kind));
        }
        let prefix = if dir.is_empty() { String::new() } else { format!("{dir}/") };
        let mut listed = BTreeMap::new();
        for (path, file) in s.devices[self.device].range(prefix.clone()..) {
            let Some(rest) = path.strip_prefix(&prefix) else { break };
            if let Some((sub, _)) = rest.split_once('/') {
                listed.entry(sub.to_owned()).or_insert(Listed {
                    name: sub.to_owned(),
                    ready: true,
                    len: 0,
                    downloading: false,
                });
            } else {
                let ready = file.ready_at.is_some_and(|t| t <= s.step);
                // A placeholder shows no length, as iCloud's does on older
                // systems; odd devices keep the file without its data, as
                // current Macs do, and show its whole length.
                let shown = if !ready {
                    if self.device % 2 == 1 { file.bytes.len() } else { 0 }
                } else if s.step < file.whole_at {
                    file.part
                } else {
                    file.bytes.len()
                };
                let len = u64::try_from(shown).unwrap_or(u64::MAX);
                let downloading = !ready && s.downloading.contains(path);
                listed.insert(rest.to_owned(), Listed { name: rest.to_owned(), ready, len, downloading });
            }
        }
        Ok(listed.into_values().collect())
    }

    fn request(&self, path: &str) -> io::Result<()> {
        check(path)?;
        let mut s = self.sim.state();
        let wait = 1 + s.below(3);
        let step = s.step;
        let stuck = s.stuck.contains(path);
        if let Some(file) = s.devices[self.device].get_mut(path)
            && file.ready_at.is_none()
            && !stuck
        {
            file.ready_at = Some(step + wait);
        }
        Ok(())
    }

    fn read(&self, path: &str, limit: u64) -> io::Result<Vec<u8>> {
        check(path)?;
        let s = self.sim.state();
        if let Some(&kind) = s.failing.get(path) {
            return Err(io::Error::from(kind));
        }
        let file = s.devices[self.device].get(path).ok_or_else(|| io::Error::from(ErrorKind::NotFound))?;
        if file.ready_at.is_none_or(|t| t > s.step) {
            return Err(io::Error::new(ErrorKind::WouldBlock, "not downloaded yet"));
        }
        let shown = if s.step < file.whole_at { file.part } else { file.bytes.len() };
        if u64::try_from(shown).unwrap_or(u64::MAX) > limit {
            return Err(io::Error::new(ErrorKind::InvalidData, "over the limit"));
        }
        Ok(file.bytes[..shown].to_vec())
    }

    fn create(&self, path: &str, bytes: &[u8]) -> io::Result<()> {
        check(path)?;
        let mut s = self.sim.state();
        // A failing path fails creating it, or anything inside it.
        let mut at = path;
        loop {
            if let Some(&kind) = s.failing.get(at) {
                return Err(io::Error::from(kind));
            }
            match at.rsplit_once('/') {
                Some((parent, _)) => at = parent,
                None => break,
            }
        }
        if s.devices[self.device].contains_key(path) {
            return Err(io::Error::from(ErrorKind::AlreadyExists));
        }
        let bytes = Arc::new(bytes.to_vec());
        let step = s.step;
        s.devices[self.device].insert(
            path.to_owned(),
            File { bytes: Arc::clone(&bytes), ready_at: Some(step), whole_at: step, part: 0 },
        );
        // Two devices that wrote one name before seeing each other: the
        // provider keeps the first under the name, files the second as a
        // conflict copy, and gives the second writer the first's file.
        match s.cloud.get(path).cloned() {
            Some(held) if held == bytes => {}
            Some(held) => {
                let copy = conflict_name(path);
                s.cloud.insert(copy.clone(), Arc::clone(&bytes));
                s.spread(None, &copy, &Change::Put(bytes));
                s.send(self.device, path, &Change::Put(held));
            }
            None => {
                s.cloud.insert(path.to_owned(), Arc::clone(&bytes));
                s.spread(Some(self.device), path, &Change::Put(bytes));
            }
        }
        Ok(())
    }

    fn remove(&self, path: &str) -> io::Result<()> {
        check(path)?;
        let mut s = self.sim.state();
        if s.kept.iter().any(|dir| path.starts_with(&format!("{dir}/"))) {
            return Err(io::Error::from(ErrorKind::PermissionDenied));
        }
        s.devices[self.device].remove(path);
        if s.cloud.remove(path).is_some() {
            s.spread(Some(self.device), path, &Change::Remove);
        }
        Ok(())
    }

    /// Folders here are only the paths of their files, so an empty one is
    /// already gone.
    fn remove_dir(&self, dir: &str) -> io::Result<()> {
        check(dir)
    }

    fn place(&self) -> String {
        "sim".to_owned()
    }
}
