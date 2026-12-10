// SPDX-License-Identifier: AGPL-3.0-or-later
//! Catching up: the days until the due work today leaves is done, each
//! later day shared as the offer shares one. Each prompt answered on the way
//! comes back as the scheduler would bring it back, counted by its chance
//! of being recalled (decision 102): with that chance it is remembered and
//! comes back on a Good's day; otherwise it is forgotten and comes back on
//! an Again's (the next day at the soonest), to be learned again. A card
//! with a 70% chance counts as 0.7 of the first and 0.3 of the second, so
//! counts here may be part prompts.
//!
//! The scheduler is asked about a few of each group's due prompts read for
//! today, spread through them, and their average stands for the group. What
//! comes back is grouped by its day and by the memory it comes back with,
//! the memories rounded so like ones share their working out.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

use rusqlite::types::Value;
use rusqlite::{Connection, params, params_from_iter};
use uuid::Uuid;

use super::times::Costs;
use super::today::{AHEAD, Candidate, Group, NICE, NOT_NEAR, OLDER, list};
use crate::date::LocalDate;
use crate::day::Day;
use crate::error::Result;
use crate::ids::PromptRef;
use crate::scheduler::{DAY_MS, Memory, Scheduler};

/// Every day's estimate stops counting here, a year ahead: with what comes
/// back counted, work that takes longer is more than the daily time keeps
/// up with.
pub(super) const MOST_DAYS: u32 = 366;

/// The most due prompts of one group the scheduler is asked about.
const SAMPLE: usize = 8;

/// The most due prompts the scheduler is asked about in all: the groups
/// past them take what all those asked about lead to.
const MOST_SAMPLED: usize = 4 * SAMPLE;

/// The most times one estimate asks the scheduler what an answer leads to:
/// enough for every memory a few months of catching up meets, and a bound
/// on the time a long one takes. Past it, what an answer leads to is not
/// counted (as before decision 102).
const MOST_STEPS: u32 = 400;

/// Under half a prompt waiting counts as none: the counts are expected
/// values, and the offer asks whole prompts.
const HALF: f64 = 0.5;

/// A count too small to follow.
const NONE: f64 = 1e-9;

/// What an answer to a waiting prompt leads to, as an index into
/// [`Returns`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub(super) struct Node(u32);

/// A share of the prompts answered on one day coming back `after` days on,
/// with what their answer then leads to.
#[derive(Clone, Copy, Debug)]
struct Back {
    after: u32,
    node: Node,
    share: f64,
}

/// A memory at its answer: the memory (none for a prompt never answered)
/// and the days since its last answer. What comes back, and the share of
/// answers forgotten, are worked out once, when first needed.
struct At {
    memory: Option<Memory>,
    elapsed: f32,
    back: Option<Vec<Back>>,
    forgotten: f64,
}

impl At {
    const fn new(memory: Option<Memory>, elapsed: f32) -> Self {
        Self { memory, elapsed, back: None, forgotten: 0.0 }
    }
}

/// What one answer leads to: a Good's days and node, and an Again's, each
/// `None` past the last day counted.
#[derive(Clone, Copy)]
struct Next {
    recall: f64,
    good: Option<(u32, Node)>,
    again: Option<(u32, Node)>,
}

impl Next {
    /// What comes back, with `recall` as the chance of a Good.
    fn back(self, recall: f64, of: f64) -> impl Iterator<Item = Back> {
        [(self.good, recall), (self.again, 1.0 - recall)]
            .into_iter()
            .filter_map(move |(to, share)| to.map(|(after, node)| Back { after, node, share: share * of }))
            .filter(|b| b.share > NONE)
    }
}

/// The memories the estimate follows, and what an answer to each leads to.
pub(super) struct Returns<'a> {
    scheduler: &'a Scheduler,
    nodes: Vec<At>,
    /// Each rounded memory's node, so like memories share one.
    known: HashMap<Key, Node>,
    /// What an answer to each memory a prompt waits with leads to, by its
    /// rounded memory and days waited.
    asked: HashMap<Key, Next>,
    gone: Option<Node>,
    steps_left: u32,
}

/// A memory rounded: its stability to the nearest half power of two, and
/// its difficulty to easy, middling or hard, with the days since its last
/// answer to the nearest half power of two for a prompt waiting now. Few enough
/// that a long estimate follows each day quickly; the first memory of each
/// stands for it.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key(Option<(i32, u8)>, Option<i32>);

/// Bands to each power of two. One band leaves memories too far apart to
/// stand for each other: the estimate then runs long for libraries near
/// their daily time.
const BANDS: f32 = 2.0;
/// A number's half power of two, rounded.
#[allow(clippy::cast_possible_truncation, reason = "logarithms of days are small")]
fn band(x: f32) -> i32 {
    (x.max(1e-3).log2() * BANDS).round() as i32
}

impl Key {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "difficulties run 1 to 10")]
    fn of(memory: Option<Memory>, waited: Option<f32>) -> Self {
        Self(
            memory.map(|m| (band(m.stability), (m.difficulty.clamp(1.0, 10.0) / 3.5) as u8)),
            waited.map(band),
        )
    }
}

/// The days until an interval's prompt comes back: the next day at the
/// soonest, as the estimate counts whole days.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "clamped to the days counted, a few hundred"
)]
fn days_after(interval: f32) -> u32 {
    let days = if interval.is_finite() { interval.round().max(1.0) } else { 1.0 };
    days.min(MOST_DAYS as f32) as u32
}

impl<'a> Returns<'a> {
    pub(super) fn new(scheduler: &'a Scheduler) -> Self {
        Self {
            scheduler,
            nodes: Vec::new(),
            known: HashMap::new(),
            asked: HashMap::new(),
            gone: None,
            steps_left: MOST_STEPS,
        }
    }

    /// A node of answers that never come back: a group the scheduler was
    /// asked nothing about.
    pub(super) fn gone(&mut self) -> Node {
        if let Some(gone) = self.gone {
            return gone;
        }
        let gone = self.push(At { back: Some(Vec::new()), ..At::new(None, 0.0) });
        self.gone = Some(gone);
        gone
    }

    /// A prompt never answered: its first answer learns it.
    pub(super) fn unseen(&mut self) -> Node {
        self.node(None, 0)
    }

    /// Prompts like `sample`, each a memory and the days since its last
    /// answer, in equal parts. Each counts with its own chance of recall;
    /// where they lead is worked out once for each rounded memory.
    ///
    /// # Errors
    /// `Scheduler` if FSRS rejects a step.
    pub(super) fn like(&mut self, sample: &[(Memory, f32)]) -> Result<Node> {
        if sample.is_empty() {
            return Ok(self.gone());
        }
        // Made before what its answers lead to, so it sorts before them and
        // its prompts, waiting longest, are taken first.
        let node = self.push(At::new(None, 0.0));
        #[allow(clippy::cast_precision_loss, reason = "a sample of a few prompts")]
        let each = 1.0 / sample.len() as f64;
        let mut back = Vec::new();
        let mut forgotten = 0.0;
        for &(memory, elapsed) in sample {
            let key = Key::of(Some(memory), Some(elapsed));
            let next = if let Some(&next) = self.asked.get(&key) {
                Some(next)
            } else {
                let next = self.work_out(Some(memory), elapsed)?;
                if let Some(next) = next {
                    self.asked.insert(key, next);
                }
                next
            };
            let recall = f64::from(self.scheduler.recall_after(memory, elapsed).clamp(0.0, 1.0));
            forgotten += (1.0 - recall) * each;
            if let Some(next) = next {
                back.extend(next.back(recall, each));
            }
        }
        let at = &mut self.nodes[node.0 as usize];
        (at.back, at.forgotten) = (Some(back), forgotten);
        Ok(node)
    }

    fn push(&mut self, at: At) -> Node {
        let node = Node(u32::try_from(self.nodes.len()).unwrap_or(u32::MAX));
        self.nodes.push(at);
        node
    }

    /// The node for `memory` answered `after` days after its last answer.
    fn node(&mut self, memory: Option<Memory>, after: u32) -> Node {
        let key = Key::of(memory, None);
        if let Some(&node) = self.known.get(&key) {
            return node;
        }
        #[allow(clippy::cast_precision_loss, reason = "days within the estimate")]
        let node = self.push(At::new(memory, after as f32));
        self.known.insert(key, node);
        node
    }

    /// What answering `memory` `elapsed` days on leads to: remembered with
    /// its chance of recall, back on a Good's day; forgotten otherwise,
    /// back on an Again's. `None` once the steps run out.
    fn work_out(&mut self, memory: Option<Memory>, elapsed: f32) -> Result<Option<Next>> {
        if self.steps_left == 0 {
            return Ok(None);
        }
        self.steps_left -= 1;
        let next = self.scheduler.outcomes(memory, elapsed)?;
        let mut to = |(memory, interval): (Memory, f32)| {
            let after = days_after(interval);
            (after < MOST_DAYS).then(|| (after, self.node(Some(memory), after)))
        };
        let (good, again) = (to(next.good), to(next.again));
        Ok(Some(Next { recall: f64::from(next.recall.clamp(0.0, 1.0)), good, again }))
    }

    /// What an answer to `node`'s prompts leads to, worked out if not yet.
    fn back(&mut self, node: Node) -> Result<&[Back]> {
        let at = &self.nodes[node.0 as usize];
        if at.back.is_none() {
            let (back, forgotten) = match self.work_out(at.memory, at.elapsed)? {
                Some(next) => (next.back(next.recall, 1.0).collect(), 1.0 - next.recall),
                None => (Vec::new(), 0.0),
            };
            let at = &mut self.nodes[node.0 as usize];
            (at.back, at.forgotten) = (Some(back), forgotten);
        }
        Ok(self.nodes[node.0 as usize].back.as_deref().unwrap_or_default())
    }

    /// The share of answers to `node`'s prompts expected forgotten.
    fn forgotten(&mut self, node: Node) -> Result<f64> {
        self.back(node)?;
        Ok(self.nodes[node.0 as usize].forgotten)
    }
}

/// What waits of one group and kind: how many (in part prompts), by what
/// an answer to them leads to. Nodes are made in turn, today's due
/// prompts' first, so taking the lowest first takes the longest waiting.
/// Kept by node, as there are few.
#[derive(Default)]
pub(super) struct Pool {
    by: Vec<f64>,
    /// The first node with any waiting.
    first: usize,
    total: f64,
}

impl Pool {
    /// Adds `n` of `node`.
    fn add(&mut self, node: Node, n: f64) {
        if n > NONE {
            let i = node.0 as usize;
            if self.by.len() <= i {
                self.by.resize(i + 1, 0.0);
            }
            self.by[i] += n;
            self.first = self.first.min(i);
            self.total += n;
        }
    }

    /// Takes `n` from the front, noting what was taken as answered.
    fn take(&mut self, group: Group, mut n: f64, answered: &mut Answered) {
        while n > NONE && self.first < self.by.len() {
            let k = &mut self.by[self.first];
            let t = k.min(n);
            if t > 0.0 {
                answered.push((group, Node(u32::try_from(self.first).unwrap_or(u32::MAX)), t));
            }
            *k -= t;
            n -= t;
            self.total -= t;
            if *k <= NONE {
                *k = 0.0;
                self.first += 1;
            }
        }
        if self.first >= self.by.len() {
            self.total = 0.0;
        }
    }

    /// Takes whole prompts from the front while they fit in `room` ms, each
    /// at its node's `price`, stopping at the first that doesn't; part
    /// prompts are taken whole when they fit. Gives the ms taken, and
    /// whether all were taken.
    fn take_within(
        &mut self,
        group: Group,
        room: f64,
        mut price: impl FnMut(Node) -> Result<f64>,
        answered: &mut Answered,
    ) -> Result<(f64, bool)> {
        let mut used = 0.0;
        while self.first < self.by.len() {
            let n = self.by[self.first];
            if n > NONE {
                let node = Node(u32::try_from(self.first).unwrap_or(u32::MAX));
                let each = price(node)?.max(1.0);
                let k = n.min(((room - used) / each).floor().max(0.0));
                if k > 0.0 {
                    answered.push((group, node, k));
                }
                self.by[self.first] -= k;
                self.total -= k;
                used += k * each;
                if n - k > NONE {
                    return Ok((used, false));
                }
            }
            self.by[self.first] = 0.0;
            self.first += 1;
        }
        self.total = 0.0;
        Ok((used, true))
    }

    /// Each node's count, lowest node first.
    fn each(&self) -> impl Iterator<Item = (Node, f64)> + '_ {
        let node = |i: usize| Node(u32::try_from(i).unwrap_or(u32::MAX));
        self.by
            .iter()
            .enumerate()
            .skip(self.first)
            .filter(|&(_, &n)| n > NONE)
            .map(move |(i, &n)| (node(i), n))
    }
}

/// What waits, by group in the day's order and kind (due or new).
pub(super) type Pools = BTreeMap<(Group, bool), Pool>;

/// Answers given on one day: their group, what they lead to, and how many.
type Answered = Vec<(Group, Node, f64)>;

/// What comes back, by the day it comes back on (today 0), to the last
/// day counted.
type Coming = Vec<Answered>;

/// Schedules what `answered` on day `day` leads to.
///
/// # Errors
/// `Scheduler` if FSRS rejects a step.
fn answer(returns: &mut Returns, coming: &mut Coming, day: u32, answered: &Answered) -> Result<()> {
    for &(group, node, n) in answered {
        for b in returns.back(node)? {
            if let Some(on) = coming.get_mut(day.saturating_add(b.after) as usize) {
                on.push((group, b.node, n * b.share));
            }
        }
    }
    Ok(())
}

/// Takes whole prompts of one side (older or current) in the day's order
/// while they fit in `room` ms, stopping at the first that doesn't, as the
/// offer does; the ms taken. Part prompts are taken whole when they fit.
/// Each is priced as the offer prices it ([`Costs`]).
///
/// # Errors
/// `Scheduler` if FSRS rejects a step.
fn take_in_order(
    left: &mut Pools,
    returns: &mut Returns,
    older: bool,
    room: f64,
    costs: Costs,
    answered: &mut Answered,
) -> Result<f64> {
    let mut used = 0.0;
    for (&(group, new), pool) in left.iter_mut().filter(|((group, _), _)| (group & OLDER != 0) == older) {
        if pool.total <= NONE {
            continue;
        }
        let price = |node| Ok(if new { costs.new } else { costs.due(returns.forgotten(node)?) });
        let (taken, all) = pool.take_within(group, room - used, price, answered)?;
        used += taken;
        if !all {
            break;
        }
    }
    Ok(used)
}

/// A near deck with no must-learn card left to learn is near no more: its
/// prompts join the other current ones.
fn end_learned_near(left: &mut Pools) {
    if left.first_key_value().is_none_or(|(&(group, _), _)| group & !NICE >= NOT_NEAR) {
        return;
    }
    let learned: Vec<(Group, bool)> = left
        .keys()
        .copied()
        .filter(|&(group, _)| {
            let rank = group & !NICE;
            rank < NOT_NEAR && left.get(&(rank, true)).is_none_or(|p| p.total <= NONE)
        })
        .collect();
    for (group, new) in learned {
        let pool = left.remove(&(group, new)).unwrap_or_default();
        let to = left.entry((NOT_NEAR | (group & NICE), new)).or_default();
        for (node, n) in pool.each() {
            to.add(node, n);
        }
    }
}

/// New prompts outside the coming decks are current for the days a
/// setting gives, then older, as the offer has it each day: those that wait
/// after today, by mark (must-learn, nice), counted by the day ahead they
/// leave current on. Current's new prompts are taken in card order, the
/// longest added first, so each day's taking comes off the soonest to leave.
#[derive(Default)]
pub(super) struct Ageing {
    by_mark: [Vec<f64>; 2],
}

impl Ageing {
    /// `n` of `nice` new prompts leave current on day `day`.
    pub(super) fn add(&mut self, nice: bool, day: usize, n: f64) {
        let of_mark = &mut self.by_mark[usize::from(nice)];
        if of_mark.len() <= day {
            of_mark.resize(day + 1, 0.0);
        }
        of_mark[day] += n;
    }

    /// Takes `n` of `nice` ones from the soonest to leave.
    pub(super) fn take(&mut self, nice: bool, mut n: f64) {
        for left in &mut self.by_mark[usize::from(nice)] {
            let k = left.min(n);
            *left -= k;
            n -= k;
            if n <= NONE {
                break;
            }
        }
    }

    fn total(&self, mark: usize) -> f64 {
        self.by_mark[mark].iter().sum()
    }

    /// On day `day`, those leaving current move to older's new prompts.
    fn on(&mut self, day: u32, left: &mut Pools, unseen: Node) {
        for (mark, nice) in [(0, 0), (1, NICE)] {
            let Some(n) = self.by_mark[mark].get_mut(day as usize).map(std::mem::take) else { continue };
            let Some(current) = left.get_mut(&(NOT_NEAR | nice, true)) else { continue };
            let n = n.min(current.total);
            if n > NONE {
                current.take(NOT_NEAR | nice, n, &mut Vec::new());
                left.entry((OLDER | nice, true)).or_default().add(unseen, n);
            }
        }
    }

    /// Current's new prompts waiting, by mark, before a day's taking.
    fn waiting(left: &Pools) -> [f64; 2] {
        [0, NICE].map(|nice| left.get(&(NOT_NEAR | nice, true)).map_or(0.0, |p| p.total))
    }

    /// What a day took of current's new prompts, from `before`, comes off
    /// those that age, in their share of what waited.
    fn taken(&mut self, before: [f64; 2], left: &Pools) {
        let after = Self::waiting(left);
        for (mark, nice) in [(0, false), (1, true)] {
            let taken = before[mark] - after[mark];
            if taken > NONE && before[mark] > NONE {
                let share = (self.total(mark) / before[mark]).min(1.0);
                self.take(nice, taken * share);
            }
        }
    }
}

/// Adds `joining` to what waits, as due prompts of their groups.
fn join(left: &mut Pools, joining: impl Iterator<Item = (Group, Node, f64)>) {
    let mut last: Option<(Group, &mut Pool)> = None;
    for (group, node, n) in joining {
        let pool = match last.take() {
            Some((g, pool)) if g == group => pool,
            _ => left.entry((group, false)).or_default(),
        };
        pool.add(node, n);
        last = Some((group, pool));
    }
}

fn due_waits(left: &Pools) -> bool {
    left.iter().filter(|((_, new), _)| !new).map(|(_, pool)| pool.total).sum::<f64>() >= HALF
}

/// Days until the due work today leaves is done, today counting as the
/// first: the last is the first day whose offer holds all that is due.
/// Each later day is shared as the offer shares one, over what waits
/// in the day's order: current up to its share (three quarters while a
/// near deck has must-learn cards to learn), older up to the day's time,
/// then current again, in whole prompts, and one prompt on a day with time
/// too short for any; so new cards that come before due ones hold them
/// back here too, each answer priced as the offer prices it. What the `forecast` brings joins what
/// waits on its day, and each answer the estimate counts comes back in its
/// turn. `arrive` adds new prompts that join on a day (a spread's), and
/// `ageing` moves current's new prompts to older on the day each ages.
///
/// # Errors
/// `Scheduler` if FSRS rejects a step.
pub(super) fn catching_up(
    mut left: Pools,
    forecast: &mut Forecast,
    (costs, mut ageing): (Costs, Ageing),
    own_share: u64,
    budget: impl Fn(u32) -> u64,
    mut arrive: impl FnMut(u32, u64, &mut BTreeMap<(Group, bool), u64>),
) -> Result<u32> {
    let unseen = forecast.returns.unseen();
    let mut days = 1;
    let mut answered = Vec::new();
    while due_waits(&left) && days < MOST_DAYS {
        let day = budget(days);
        let mut joining = BTreeMap::new();
        arrive(days, day, &mut joining);
        for (key, n) in joining {
            #[allow(clippy::cast_precision_loss, reason = "counts of prompts")]
            left.entry(key).or_default().add(unseen, n as f64);
        }
        forecast.on(days, &mut left)?;
        ageing.on(days, &mut left, unseen);
        end_learned_near(&mut left);
        let near = left.iter().any(|(&(group, new), p)| group < NOT_NEAR && new && p.total > NONE);
        let share = if near { 75 } else { own_share.min(100) };
        #[allow(clippy::cast_precision_loss, reason = "milliseconds of a day")]
        let (day_ms, current_ms) = (day as f64, (day * share / 100) as f64);
        answered.clear();
        let waiting = Ageing::waiting(&left);
        let returns = &mut forecast.returns;
        let mut used = take_in_order(&mut left, returns, false, current_ms, costs, &mut answered)?;
        used += take_in_order(&mut left, returns, true, day_ms - used, costs, &mut answered)?;
        used += take_in_order(&mut left, returns, false, day_ms - used, costs, &mut answered)?;
        // Current sorts before older, so this is the offer's one prompt.
        if used <= 0.0
            && day > 0
            && let Some((&(group, _), pool)) = left.iter_mut().find(|(_, p)| p.total > NONE)
        {
            let n = pool.total.min(1.0);
            pool.take(group, n, &mut answered);
        }
        ageing.taken(waiting, &left);
        answer(&mut forecast.returns, &mut forecast.coming, days, &answered)?;
        days += 1;
    }
    Ok(days)
}

/// What the days ahead bring to what waits: the answers the estimate counts
/// coming back, and prompts not yet due falling due.
///
/// What answering each group's due prompts leads to comes from a few of
/// those read for today, spread through them; a group with none asked
/// about takes all those asked about together. Prompts falling due are
/// answered on time, each stretch's as a few from its middle on are.
pub(super) struct Forecast<'a, 'c> {
    returns: Returns<'a>,
    by_group: HashMap<Group, Node>,
    asked: Vec<(Memory, f32)>,
    all: Option<Node>,
    coming: Coming,
    falling: Option<Falling<'c>>,
}

impl<'a, 'c> Forecast<'a, 'c> {
    /// From the due prompts in `read` (in the day's order) but those in
    /// `extra`, at `now`.
    ///
    /// # Errors
    /// Database errors; `Scheduler` if FSRS rejects a step.
    pub(super) fn read<'r>(
        scheduler: &'a Scheduler,
        read: impl Iterator<Item = &'r Candidate>,
        extra: &HashSet<PromptRef>,
        now: i64,
    ) -> Result<Self> {
        let mut groups: BTreeMap<Group, Vec<&Candidate>> = BTreeMap::new();
        for c in read.filter(|c| !c.at.new && c.at.group != AHEAD && !extra.contains(&c.prompt)) {
            groups.entry(c.at.group).or_default().push(c);
        }
        let mut likes = Self {
            returns: Returns::new(scheduler),
            by_group: HashMap::new(),
            asked: Vec::new(),
            all: None,
            coming: vec![Vec::new(); MOST_DAYS as usize],
            falling: None,
        };
        for (group, prompts) in groups {
            let room = MOST_SAMPLED.saturating_sub(likes.asked.len()).min(SAMPLE);
            if room == 0 {
                break;
            }
            let k = prompts.len().min(room);
            let mut sample = Vec::with_capacity(k);
            for i in 0..k {
                if let Some((memory, last)) = prompts[i * prompts.len() / k].memory {
                    #[allow(
                        clippy::cast_precision_loss,
                        clippy::cast_possible_truncation,
                        reason = "days need no more"
                    )]
                    let elapsed = ((now - last).max(0) as f64 / DAY_MS as f64) as f32;
                    sample.push((memory, elapsed));
                }
            }
            if !sample.is_empty() {
                likes.by_group.insert(group, likes.returns.like(&sample)?);
                likes.asked.extend(sample);
            }
        }
        Ok(likes)
    }

    /// What answering one of `group`'s due prompts leads to.
    ///
    /// # Errors
    /// `Scheduler` if FSRS rejects a step.
    pub(super) fn of(&mut self, group: Group) -> Result<Node> {
        if let Some(&node) = self.by_group.get(&group) {
            return Ok(node);
        }
        if let Some(all) = self.all {
            return Ok(all);
        }
        let all = self.returns.like(&self.asked.clone())?;
        self.all = Some(all);
        Ok(all)
    }

    /// Counts what today's `offered` prompts (but those in `extra`) bring
    /// back, answered today.
    ///
    /// # Errors
    /// `Scheduler` if FSRS rejects a step.
    pub(super) fn offered_today(&mut self, offered: &[Candidate], extra: &HashSet<PromptRef>) -> Result<()> {
        let mut answered: BTreeMap<(Group, bool), f64> = BTreeMap::new();
        for c in offered.iter().filter(|c| c.at.group != AHEAD && !extra.contains(&c.prompt)) {
            *answered.entry((c.at.group, c.at.new)).or_insert(0.0) += 1.0;
        }
        let unseen = self.returns.unseen();
        let mut today = Vec::with_capacity(answered.len());
        for ((group, new), n) in answered {
            today.push((group, if new { unseen } else { self.of(group)? }, n));
        }
        answer(&mut self.returns, &mut self.coming, 0, &today)
    }

    /// Counts the prompts `falling` finds as they fall due.
    pub(super) fn falling(&mut self, falling: Falling<'c>) {
        self.falling = Some(falling);
    }

    /// What joins what waits on day `n`: what comes back, and what falls due.
    fn on(&mut self, n: u32, left: &mut Pools) -> Result<()> {
        let back = self.coming.get_mut(n as usize).map_or_default(std::mem::take);
        join(left, back.into_iter());
        if let Some(falling) = &mut self.falling {
            join(left, falling.on(n, &mut self.returns)?.into_iter());
        }
        Ok(())
    }

    /// What waits as [`Pools`]: due prompts as their group's, new ones as
    /// never answered.
    ///
    /// # Errors
    /// `Scheduler` if FSRS rejects a step.
    pub(super) fn pools(&mut self, left: BTreeMap<(Group, bool), u64>) -> Result<Pools> {
        let unseen = self.returns.unseen();
        let mut pools = Pools::new();
        for ((group, new), n) in left {
            let node = if new { unseen } else { self.of(group)? };
            #[allow(clippy::cast_precision_loss, reason = "counts of prompts")]
            pools.entry((group, new)).or_default().add(node, n as f64);
        }
        Ok(pools)
    }
}

/// Prompts not yet due falling due on the days ahead, by group, read a
/// stretch of days at a time as the estimate reaches them, each stretch
/// twice the last, so a long estimate reads few times.
pub(super) struct Falling<'c> {
    conn: &'c Connection,
    day: &'c Day,
    date: LocalDate,
    due_by: i64,
    /// Added since this is current, as are the prompts of `coming` decks.
    cut: i64,
    coming: &'c HashSet<Uuid>,
    /// The near decks and their ranks.
    near: (&'c [Uuid], &'c [Group]),
    /// The first day not read yet.
    read_to: u32,
    by_day: Vec<Answered>,
}

/// The days the first read of what falls due covers.
const FIRST_STRETCH: u32 = 8;

/// From this many days on, what falls due is read a week at a time and
/// spread evenly over the week's days: which of them it falls on matters
/// little that far ahead, and reading by day would cost a read a day.
const WEEKLY_FROM: u32 = 32;

impl<'c> Falling<'c> {
    pub(super) fn new(
        conn: &'c Connection,
        (day, due_by): (&'c Day, i64),
        cut: i64,
        coming: &'c HashSet<Uuid>,
        near: (&'c [Uuid], &'c [Group]),
    ) -> Self {
        Self {
            conn,
            day,
            date: day.date(),
            due_by,
            cut,
            coming,
            near,
            read_to: 1,
            by_day: vec![Vec::new(); MOST_DAYS as usize],
        }
    }

    /// What falls due on day `n` (today 0), by group, with what answering
    /// it leads to; day 1 takes what falls due later today too.
    fn on(&mut self, n: u32, returns: &mut Returns) -> Result<Answered> {
        while n >= self.read_to && self.read_to < MOST_DAYS {
            let to = (self.read_to * 2).clamp(FIRST_STRETCH, MOST_DAYS);
            self.read(self.read_to, to, returns)?;
            self.read_to = to;
        }
        Ok(self.by_day.get_mut(n as usize).map_or_default(std::mem::take))
    }

    /// The memories of the prompts soonest to fall due from `from` on, each
    /// with the days from its last answer to its due time.
    fn sample(&self, from: i64) -> Result<Vec<(Memory, f32)>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT p.stability, p.difficulty, p.stability_fast, p.last_review, p.due
             FROM prompts p INDEXED BY prompts_to_study
             WHERE p.active = 1 AND p.studyable = 1 AND p.due >= ?1 ORDER BY p.due LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![from, i64::try_from(SAMPLE).unwrap_or(i64::MAX)], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, Option<i64>>(3)?, r.get::<_, i64>(4)?))
        })?;
        let mut found = Vec::new();
        for row in rows {
            if let (Some(stability), Some(difficulty), Some(stability_fast), Some(last), due) = row? {
                #[allow(
                    clippy::cast_precision_loss,
                    clippy::cast_possible_truncation,
                    reason = "days need no more"
                )]
                let elapsed = ((due - last).max(0) as f64 / DAY_MS as f64) as f32;
                found.push((Memory { stability, difficulty, stability_fast }, elapsed));
            }
        }
        Ok(found)
    }

    /// Reads days `from` to `to`, not including `to`. The stretch's prompts
    /// are answered as a few from its middle on are: prompts falling due
    /// later have longer intervals, and a stretch is twice the days before it.
    fn read(&mut self, from: u32, to: u32, returns: &mut Returns) -> Result<()> {
        let at = |n: u32| self.date.add_days(i64::from(n)).map_or(i64::MAX, |d| self.day.start_of(d));
        let mut args = Vec::new();
        let mut days = Vec::new();
        let mut n = from;
        while n < to {
            let end = (n + if n < WEEKLY_FROM { 1 } else { 7 }).min(to);
            let lo = if n == 1 { self.due_by.saturating_add(1) } else { at(n) };
            args.extend([Value::Integer(i64::from(n)), Value::Integer(lo), Value::Integer(at(end))]);
            days.push(format!("(?{}, ?{}, ?{})", args.len() - 2, args.len() - 1, args.len()));
            n = end;
        }
        args.push(Value::Integer(self.cut));
        let cut = args.len();
        let coming = list(self.coming.iter().copied(), &mut args)
            .map_or_else(String::new, |l| format!(" OR p.deck IN ({l})"));
        let (near, ranks) = self.near;
        let mut of_near = String::new();
        for &deck in near {
            args.push(Value::Blob(deck.as_bytes().to_vec()));
            let _ = write!(of_near, ", COUNT(*) FILTER (WHERE p.deck = ?{})", args.len());
        }
        let sql = format!(
            "WITH days(n, lo, hi) AS (VALUES {})
             SELECT d.n, p.nice, COUNT(*), COUNT(*) FILTER (WHERE p.added >= ?{cut}{coming}){of_near}
             FROM days d JOIN prompts p INDEXED BY prompts_for_today
               ON p.nice IN (0, 1) AND p.due >= d.lo AND p.due < d.hi
             WHERE p.active = 1 AND p.studyable = 1
             GROUP BY d.n, p.nice",
            days.join(", ")
        );
        // The stretch's prompts are answered as those from its middle on are.
        let middle = u32::midpoint(from, to);
        let mut sample = self.sample(if middle <= 1 { self.due_by.saturating_add(1) } else { at(middle) })?;
        if sample.is_empty() {
            sample = self.sample(if from <= 1 { self.due_by.saturating_add(1) } else { at(from) })?;
        }
        let node = returns.like(&sample)?;
        let mut stmt = self.conn.prepare_cached(&sql)?;
        let mut rows = stmt.query(params_from_iter(args))?;
        let count = |n: i64| u64::try_from(n).unwrap_or(0);
        while let Some(r) = rows.next()? {
            let (n, nice): (i64, bool) = (r.get(0)?, r.get(1)?);
            let bit = if nice { NICE } else { 0 };
            let (all, mut current) = (count(r.get(2)?), count(r.get(3)?));
            let mut found = Vec::with_capacity(ranks.len() + 2);
            for (i, &rank) in ranks.iter().enumerate() {
                let k = count(r.get(4 + i)?);
                current = current.saturating_sub(k);
                found.push((rank | bit, k));
            }
            found.push((NOT_NEAR | bit, current));
            found.push((OLDER | bit, all.saturating_sub(current)));
            // A week's count is spread evenly over its days.
            let first = u32::try_from(n).unwrap_or(MOST_DAYS);
            let end = (first + if first < WEEKLY_FROM { 1 } else { 7 }).min(to);
            #[allow(clippy::cast_precision_loss, reason = "counts of prompts and days")]
            for day in first..end {
                let Some(of_day) = self.by_day.get_mut(day as usize) else { continue };
                of_day
                    .extend(found.iter().map(|&(group, k)| (group, node, k as f64 / f64::from(end - first))));
            }
        }
        Ok(())
    }
}
