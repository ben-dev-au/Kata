// SPDX-License-Identifier: AGPL-3.0-or-later
//! Catching up: the days until the due work waiting today is done, each
//! later day shared as the offer shares one. Each prompt answered on the way
//! comes back as the scheduler would bring it back, counted by its chance
//! of being recalled (decision 102): with that chance it is remembered and
//! comes back on a Good's day; otherwise it is forgotten and comes back on
//! an Again's (the next day at the soonest), to be learned again. A card
//! with a 70% chance counts as 0.7 of the first and 0.3 of the second, so
//! counts here may be part prompts.
//!
//! The scheduler is asked about a few of each group's due prompts read for
//! today, spread through them, and their average stands for today's offer.
//! What waits after it is answered most overdue first, and the most overdue
//! are the most forgotten, so it is asked about a few spread through all
//! that is due, in parts in that order. What comes back is grouped by its
//! day and by the memory it comes back with, the memories rounded so like
//! ones share their working out.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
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

/// The parts, in the day's order, that what waits after today's offer is
/// answered as. Each part's prompts are answered as those asked about from
/// it are: the first part's most overdue, and most forgotten.
const PARTS: usize = 4;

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
    /// For prompts like a sample: each memory with its days since its last
    /// answer on day `from`. Answered later, they have waited longer, so
    /// what their answers lead to is worked out for each day they wait.
    like: Option<Like>,
}

struct Like {
    sample: Vec<(Memory, f32)>,
    from: u32,
    /// What answers lead to and the share forgotten, by days waited.
    by_wait: HashMap<u32, (Vec<Back>, f64)>,
}

impl At {
    const fn new(memory: Option<Memory>, elapsed: f32) -> Self {
        Self { memory, elapsed, back: None, forgotten: 0.0, like: None }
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

/// A memory rounded: its stability to the nearest half power of two, its
/// fast stability to the nearest power of two, and its difficulty to easy, middling or hard,
/// with the days since its last answer to the nearest half power of two for
/// a prompt waiting now. Few enough that a long estimate follows each day
/// quickly; the first memory of each stands for it. The fast stability
/// sets a relearned prompt's next days: memories alike in stability alone
/// come back days apart, so one standing for the other runs the estimate
/// long.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key(Option<(i32, i32, u8)>, Option<i32>);

/// Bands to each power of two. One band leaves memories too far apart to
/// stand for each other: the estimate then runs long for libraries near
/// their daily time.
const BANDS: f32 = 2.0;
/// A number's band: its power of two in `bands` steps, rounded.
#[allow(clippy::cast_possible_truncation, reason = "logarithms of days are small")]
fn band(x: f32, bands: f32) -> i32 {
    (x.max(1e-3).log2() * bands).round() as i32
}

impl Key {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "difficulties run 1 to 10")]
    fn of(memory: Option<Memory>, waited: Option<f32>) -> Self {
        Self(
            memory.map(|m| {
                (
                    band(m.stability, BANDS),
                    band(m.stability_fast, 1.0),
                    (m.difficulty.clamp(1.0, 10.0) / 3.5) as u8,
                )
            }),
            waited.map(|w| band(w, BANDS)),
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
    /// answer on day `from`, in equal parts. Each counts with its own chance
    /// of recall on the day it is answered; where they lead is worked out
    /// once for each rounded memory and wait.
    pub(super) fn like(&mut self, sample: &[(Memory, f32)], from: u32) -> Node {
        if sample.is_empty() {
            return self.gone();
        }
        // Made before what its answers lead to, so it sorts before them and
        // its prompts, waiting longest, are taken first.
        let like = Like { sample: sample.to_vec(), from, by_wait: HashMap::new() };
        self.push(At { like: Some(like), ..At::new(None, 0.0) })
    }

    /// What answering prompts like `node`'s sample `wait` days after its
    /// day leads to, and the share forgotten.
    ///
    /// # Errors
    /// `Scheduler` if FSRS rejects a step.
    fn like_after(&mut self, node: Node, wait: u32) -> Result<(Vec<Back>, f64)> {
        let Some(like) = &self.nodes[node.0 as usize].like else { return Ok((Vec::new(), 0.0)) };
        let sample = like.sample.clone();
        #[allow(clippy::cast_precision_loss, reason = "a sample of a few prompts")]
        let each = 1.0 / sample.len() as f64;
        let mut back = Vec::new();
        let mut forgotten = 0.0;
        for (memory, elapsed) in sample {
            #[allow(clippy::cast_precision_loss, reason = "days within the estimate")]
            let elapsed = elapsed + wait as f32;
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
        Ok((back, forgotten))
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

    /// What an answer to `node`'s prompts on day `day` leads to, worked out
    /// if not yet.
    fn back(&mut self, node: Node, day: u32) -> Result<&[Back]> {
        let at = &self.nodes[node.0 as usize];
        if let Some(like) = &at.like {
            let wait = day.saturating_sub(like.from);
            if !like.by_wait.contains_key(&wait) {
                let found = self.like_after(node, wait)?;
                if let Some(like) = &mut self.nodes[node.0 as usize].like {
                    like.by_wait.insert(wait, found);
                }
            }
            let at = &self.nodes[node.0 as usize];
            return Ok(at
                .like
                .as_ref()
                .and_then(|l| l.by_wait.get(&wait))
                .map_or(&[], |(back, _)| back.as_slice()));
        }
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

    /// The share of answers to `node`'s prompts on day `day` expected
    /// forgotten.
    fn forgotten(&mut self, node: Node, day: u32) -> Result<f64> {
        self.back(node, day)?;
        let at = &self.nodes[node.0 as usize];
        Ok(match &at.like {
            Some(like) => like.by_wait.get(&day.saturating_sub(like.from)).map_or(0.0, |&(_, f)| f),
            None => at.forgotten,
        })
    }
}

/// A count of prompts (in part prompts), and the part of it that is the
/// due work waiting today: due today, or come back from an answer to it.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(super) struct Count {
    all: f64,
    waited: f64,
}

impl Count {
    /// `n` prompts of the work waiting today.
    pub(super) const fn waited(n: f64) -> Self {
        Self { all: n, waited: n }
    }

    /// `n` prompts of other work: new, or falling due later.
    pub(super) const fn other(n: f64) -> Self {
        Self { all: n, waited: 0.0 }
    }

    /// `k` of these, what waited today in its share.
    fn part(self, k: f64) -> Self {
        let share = if self.all > NONE { (k / self.all).min(1.0) } else { 0.0 };
        Self { all: k, waited: self.waited * share }
    }

    fn times(self, share: f64) -> Self {
        Self { all: self.all * share, waited: self.waited * share }
    }
}

impl std::ops::AddAssign for Count {
    fn add_assign(&mut self, other: Self) {
        self.all += other.all;
        self.waited += other.waited;
    }
}

impl std::ops::SubAssign for Count {
    fn sub_assign(&mut self, other: Self) {
        self.all -= other.all;
        self.waited -= other.waited;
    }
}

/// What waits of one group and kind: how many, by what an answer to them
/// leads to. Nodes are made in turn, today's due prompts' first, so taking
/// the lowest first takes the longest waiting. Kept by node, as there are
/// few.
#[derive(Default)]
pub(super) struct Pool {
    by: Vec<Count>,
    /// The first node with any waiting.
    first: usize,
    total: Count,
}

impl Pool {
    /// Adds `n` of `node`.
    fn add(&mut self, node: Node, n: Count) {
        if n.all > NONE {
            let i = node.0 as usize;
            if self.by.len() <= i {
                self.by.resize(i + 1, Count::default());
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
            let t = k.part(k.all.min(n));
            if t.all > 0.0 {
                answered.push((group, Node(u32::try_from(self.first).unwrap_or(u32::MAX)), t));
            }
            *k -= t;
            n -= t.all;
            self.total -= t;
            if k.all <= NONE {
                *k = Count::default();
                self.first += 1;
            }
        }
        if self.first >= self.by.len() {
            self.total = Count::default();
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
            if n.all > NONE {
                let node = Node(u32::try_from(self.first).unwrap_or(u32::MAX));
                let each = price(node)?.max(1.0);
                // A part prompt that fits is taken whole.
                let k = if n.all * each <= room - used {
                    n
                } else {
                    n.part(n.all.min(((room - used) / each).floor().max(0.0)))
                };
                if k.all > 0.0 {
                    answered.push((group, node, k));
                }
                self.by[self.first] -= k;
                self.total -= k;
                used += k.all * each;
                if n.all - k.all > NONE {
                    return Ok((used, false));
                }
            }
            self.by[self.first] = Count::default();
            self.first += 1;
        }
        self.total = Count::default();
        Ok((used, true))
    }

    /// Each node's count, lowest node first.
    fn each(&self) -> impl Iterator<Item = (Node, Count)> + '_ {
        let node = |i: usize| Node(u32::try_from(i).unwrap_or(u32::MAX));
        self.by
            .iter()
            .enumerate()
            .skip(self.first)
            .filter(|&(_, n)| n.all > NONE)
            .map(move |(i, &n)| (node(i), n))
    }

    /// How many wait, in part prompts.
    fn waiting(&self) -> f64 {
        self.total.all
    }
}

/// What waits, by group in the day's order and kind (due or new).
pub(super) type Pools = BTreeMap<(Group, bool), Pool>;

/// Answers given on one day: their group, what they lead to, and how many.
type Answered = Vec<(Group, Node, Count)>;

/// What comes back, by the day it comes back on (today 0), to the last
/// day counted.
type Coming = Vec<Answered>;

/// The day within a step (1 its first) by which its days' `times` reach
/// `share` (0 to 1) of their sum.
fn within_step(times: &[u64], share: f64) -> u32 {
    #[allow(clippy::cast_precision_loss, reason = "milliseconds of a week")]
    let target = share * times.iter().sum::<u64>() as f64;
    let mut sum = 0;
    for (i, &t) in times.iter().enumerate() {
        sum += t;
        #[allow(clippy::cast_precision_loss, reason = "milliseconds of a week")]
        if t > 0 && sum as f64 >= target {
            return u32::try_from(i + 1).unwrap_or(u32::MAX);
        }
    }
    u32::try_from(times.len().max(1)).unwrap_or(u32::MAX)
}

/// Schedules what `answered` over the `step` days from `day` leads to:
/// what comes back within them comes back on the day after them.
///
/// # Errors
/// `Scheduler` if FSRS rejects a step.
fn answer(
    returns: &mut Returns,
    coming: &mut Coming,
    (day, step): (u32, u32),
    answered: &Answered,
) -> Result<()> {
    for &(group, node, n) in answered {
        for b in returns.back(node, day)? {
            if let Some(on) = coming.get_mut(day.saturating_add(b.after.max(step)) as usize) {
                on.push((group, b.node, n.times(b.share)));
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
    (returns, day): (&mut Returns, u32),
    older: bool,
    room: f64,
    costs: Costs,
    answered: &mut Answered,
) -> Result<f64> {
    let mut used = 0.0;
    for (&(group, new), pool) in left.iter_mut().filter(|((group, _), _)| (group & OLDER != 0) == older) {
        if pool.waiting() <= NONE {
            continue;
        }
        let price = |node| Ok(if new { costs.new } else { costs.due(returns.forgotten(node, day)?) });
        let (taken, all) = pool.take_within(group, room - used, price, answered)?;
        used += taken;
        if !all {
            break;
        }
    }
    Ok(used)
}

/// When a near deck's dates stop keeping it near, as the offer reads them on
/// each day ahead: the first day with none within the near days, and
/// whether another date is still coming then.
#[derive(Clone, Copy)]
pub(super) struct NearDates {
    pub(super) day: u32,
    pub(super) coming: bool,
}

/// A near rank's end by its decks' dates: the day, and by key the share of
/// its prompts the offer then keeps current (all while another date is
/// coming, else those added since the cut); the rest are older.
pub(super) struct NearEnd {
    pub(super) day: u32,
    pub(super) current: HashMap<(Group, bool), f64>,
}

/// Near ranks whose dates have ended before day `to`: their prompts, and
/// what comes back to them, take the groups the offer then gives them.
fn end_near_dates(left: &mut Pools, ends: &BTreeMap<Group, NearEnd>, to: u32) {
    for (&rank, end) in ends.iter().filter(|(_, end)| end.day < to) {
        let keys: Vec<(Group, bool)> =
            left.keys().copied().filter(|&(group, _)| group & !NICE == rank).collect();
        for (group, new) in keys {
            let pool = left.remove(&(group, new)).unwrap_or_default();
            let nice = group & NICE;
            let share = end.current.get(&(group, new)).copied().unwrap_or(0.0).clamp(0.0, 1.0);
            for (node, n) in pool.each() {
                left.entry((NOT_NEAR | nice, new)).or_default().add(node, n.times(share));
                left.entry((OLDER | nice, new)).or_default().add(node, n.times(1.0 - share));
            }
        }
    }
}

/// A near deck with no must-learn card left to learn is near no more: its
/// prompts join the other current ones.
fn end_learned_near(left: &mut Pools) {
    let learned: Vec<(Group, bool)> = left
        .keys()
        .copied()
        .filter(|&(group, _)| {
            let rank = group & !NICE;
            rank < NOT_NEAR && left.get(&(rank, true)).is_none_or(|p| p.waiting() <= NONE)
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
            let n = n.min(current.waiting());
            if n > NONE {
                current.take(NOT_NEAR | nice, n, &mut Vec::new());
                left.entry((OLDER | nice, true)).or_default().add(unseen, Count::other(n));
            }
        }
    }

    /// Current's new prompts waiting, by mark, before a day's taking.
    fn waiting(left: &Pools) -> [f64; 2] {
        [0, NICE].map(|nice| left.get(&(NOT_NEAR | nice, true)).map_or(0.0, Pool::waiting))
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
fn join(left: &mut Pools, joining: impl Iterator<Item = (Group, Node, Count)>) {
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

/// How much of the due work waiting today is still to answer: not yet
/// answered, or come back due.
fn waited(left: &Pools) -> f64 {
    left.values().map(|pool| pool.total.waited).sum()
}

/// Days until the due work waiting today is done, today counting as the
/// first. That work is what is due today (today's offer too) and what
/// answers to it bring back: the last day is the first whose offer holds
/// all of it still to answer. New prompts, prompts falling due later, and
/// what they bring back are not part of it, but they take the days' time
/// as the offer gives it them, in its order: so the estimate follows them
/// all, and which of each count is the waited work.
///
/// Each later day is shared as the offer shares one, over what waits in
/// the day's order: current up to its share (three quarters while a near
/// deck has must-learn cards to learn), older up to the day's time, then
/// current again, in whole prompts, and one prompt on a day with time too
/// short for any; so new cards that come before due ones hold them back
/// here too, each answer priced as the offer prices it. What the
/// `forecast` brings joins what waits on its day, and each answer the
/// estimate counts comes back in its turn. `arrive` adds new prompts that
/// join on a day (a spread's), and `ageing` moves current's new prompts to
/// older on the day each ages. From [`WEEKLY_FROM`] days on, a week is
/// shared as one day with the week's time, what comes back within it
/// coming back after it, and the day the work is done is the day within
/// the week its share of the week's taking is.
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
    let mut still = waited(&left);
    while still >= HALF && days < MOST_DAYS {
        // A week at a time from `WEEKLY_FROM` on: which of its days a
        // prompt is answered on matters little that far ahead.
        let step = if days < WEEKLY_FROM { 1 } else { 7.min(MOST_DAYS - days) };
        let mut day_times = Vec::with_capacity(step as usize);
        for n in days..days + step {
            let day = budget(n);
            day_times.push(day);
            let mut joining = BTreeMap::new();
            arrive(n, day, &mut joining);
            for (key, k) in joining {
                #[allow(clippy::cast_precision_loss, reason = "counts of prompts")]
                left.entry(key).or_default().add(unseen, Count::other(k as f64));
            }
            forecast.on(n, &mut left)?;
            ageing.on(n, &mut left, unseen);
        }
        let time: u64 = day_times.iter().sum();
        let with_time = day_times.iter().filter(|&&t| t > 0).count();
        end_near_dates(&mut left, &forecast.near_ends, days + step);
        end_learned_near(&mut left);
        let near = left.iter().any(|(&(group, new), p)| group < NOT_NEAR && new && p.waiting() > NONE);
        let share = if near { 75 } else { own_share.min(100) };
        #[allow(clippy::cast_precision_loss, reason = "milliseconds of a few days")]
        let (step_ms, current_ms) = (time as f64, (time * share / 100) as f64);
        answered.clear();
        let waiting = Ageing::waiting(&left);
        let returns = &mut forecast.returns;
        let mut used = take_in_order(&mut left, (returns, days), false, current_ms, costs, &mut answered)?;
        used += take_in_order(&mut left, (returns, days), true, step_ms - used, costs, &mut answered)?;
        used += take_in_order(&mut left, (returns, days), false, step_ms - used, costs, &mut answered)?;
        // Current sorts before older, so this is the offer's one prompt on
        // each day with time.
        if used <= 0.0
            && time > 0
            && let Some((&(group, _), pool)) = left.iter_mut().find(|(_, p)| p.waiting() > NONE)
        {
            #[allow(clippy::cast_precision_loss, reason = "days of a week")]
            let n = pool.waiting().min(with_time as f64);
            pool.take(group, n, &mut answered);
        }
        ageing.taken(waiting, &left);
        answer(&mut forecast.returns, &mut forecast.coming, (days, step), &answered)?;
        let before = std::mem::replace(&mut still, waited(&left));
        if still < HALF && step > 1 {
            // Done within the step: on the day the step's time reaches its
            // share of the step's taking of what waited.
            let share = ((before - HALF) / (before - still).max(NONE)).clamp(0.0, 1.0);
            return Ok(days + within_step(&day_times, share));
        }
        days += step;
    }
    Ok(days)
}

/// A prompt's memory, last answer and deck, as stored.
type Stored = (Option<f32>, Option<f32>, Option<f32>, Option<i64>, Option<Uuid>);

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
    /// What waits after today's offer, in parts in the day's order.
    parts: Vec<Node>,
    /// The decks of the prompts sampled through what waits, for pricing it.
    pub(super) decks: Vec<Uuid>,
    coming: Coming,
    falling: Option<Falling<'c>>,
    /// Each near rank's end by its dates.
    near_ends: BTreeMap<Group, NearEnd>,
}

impl<'a, 'c> Forecast<'a, 'c> {
    /// From the due prompts in `read` (in the day's order) but those in
    /// `extra`, at `now`.
    pub(super) fn read<'r>(
        scheduler: &'a Scheduler,
        read: impl Iterator<Item = &'r Candidate>,
        extra: &HashSet<PromptRef>,
        now: i64,
    ) -> Self {
        let mut groups: BTreeMap<Group, Vec<&Candidate>> = BTreeMap::new();
        for c in read.filter(|c| !c.at.new && c.at.group != AHEAD && !extra.contains(&c.prompt)) {
            groups.entry(c.at.group).or_default().push(c);
        }
        let mut likes = Self {
            returns: Returns::new(scheduler),
            by_group: HashMap::new(),
            asked: Vec::new(),
            all: None,
            parts: Vec::new(),
            decks: Vec::new(),
            coming: vec![Vec::new(); MOST_DAYS as usize],
            falling: None,
            near_ends: BTreeMap::new(),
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
                likes.by_group.insert(group, likes.returns.like(&sample, 0));
                likes.asked.extend(sample);
            }
        }
        likes
    }

    /// Asks about prompts spread evenly through the `due` prompts due by
    /// `due_by`, most overdue first, for what waits after today's offer:
    /// those read for today are the most overdue, and stand for none but
    /// them. Each is found by stepping on through the index from the last,
    /// reading no more than the prompts' places in it.
    ///
    /// # Errors
    /// Database errors.
    pub(super) fn waiting(&mut self, conn: &Connection, due_by: i64, due: u64) -> Result<()> {
        let k = u64::try_from(MOST_SAMPLED).unwrap_or(u64::MAX).min(due);
        let mut step = conn.prepare_cached(
            "SELECT p.due, p.card, p.ord, p.key FROM prompts p INDEXED BY prompts_to_study
             WHERE p.active = 1 AND p.studyable = 1 AND (p.due, p.card, p.ord) > (?1, ?2, ?3)
               AND p.due <= ?4
             ORDER BY p.due, p.card, p.ord LIMIT 1 OFFSET ?5",
        )?;
        let mut memory = conn.prepare_cached(
            "SELECT stability, difficulty, stability_fast, last_review, deck FROM prompts WHERE card = ?1 AND key = ?2",
        )?;
        let mut after: (i64, Vec<u8>, i64) = (i64::MIN, Vec::new(), i64::MIN);
        let mut place = None;
        let mut sample = Vec::with_capacity(MOST_SAMPLED);
        for j in 0..k {
            // The middle of each of `k` equal stretches of the order.
            let at = (2 * j + 1) * due / (2 * k);
            let skip = place.map_or(at, |p: u64| at.saturating_sub(p + 1));
            let found = step
                .query_row(
                    params![after.0, after.1, after.2, due_by, i64::try_from(skip).unwrap_or(i64::MAX)],
                    |r| {
                        Ok((
                            r.get::<_, i64>(0)?,
                            r.get::<_, Vec<u8>>(1)?,
                            r.get::<_, i64>(2)?,
                            r.get::<_, String>(3)?,
                        ))
                    },
                )
                .optional()?;
            let Some((due_at, card, ord, key)) = found else { break };
            let (stability, difficulty, stability_fast, last, deck): Stored = memory
                .query_row(params![card, key], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
                })?;
            if let (Some(stability), Some(difficulty), Some(stability_fast), Some(last)) =
                (stability, difficulty, stability_fast, last)
            {
                self.decks.extend(deck);
                #[allow(
                    clippy::cast_precision_loss,
                    clippy::cast_possible_truncation,
                    reason = "days need no more"
                )]
                let elapsed = ((due_by - last).max(0) as f64 / DAY_MS as f64) as f32;
                sample.push((Memory { stability, difficulty, stability_fast }, elapsed));
            }
            after = (due_at, card, ord);
            place = Some(at);
        }
        for part in sample.chunks(sample.len().div_ceil(PARTS).max(1)) {
            let node = self.returns.like(part, 0);
            self.parts.push(node);
        }
        Ok(())
    }

    /// What answering one of `group`'s due prompts leads to.
    pub(super) fn of(&mut self, group: Group) -> Node {
        if let Some(&node) = self.by_group.get(&group) {
            return node;
        }
        if let Some(all) = self.all {
            return all;
        }
        let all = self.returns.like(&self.asked.clone(), 0);
        self.all = Some(all);
        all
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
            today.push(if new {
                (group, unseen, Count::other(n))
            } else {
                (group, self.of(group), Count::waited(n))
            });
        }
        answer(&mut self.returns, &mut self.coming, (0, 1), &today)
    }

    /// Counts the prompts `falling` finds as they fall due.
    pub(super) fn falling(&mut self, falling: Falling<'c>) {
        self.falling = Some(falling);
    }

    /// Each near rank's end by its dates.
    pub(super) fn near_ends(&mut self, ends: BTreeMap<Group, NearEnd>) {
        self.near_ends = ends;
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

    /// What waits as [`Pools`]: due prompts in equal parts of
    /// [`Forecast::waiting`]'s, in order (or as their group's, without
    /// them), new ones as never answered.
    pub(super) fn pools(&mut self, left: BTreeMap<(Group, bool), u64>) -> Pools {
        let unseen = self.returns.unseen();
        let mut pools = Pools::new();
        for ((group, new), n) in left {
            #[allow(clippy::cast_precision_loss, reason = "counts of prompts")]
            let n = n as f64;
            let pool = pools.entry((group, new)).or_default();
            if new {
                pool.add(unseen, Count::other(n));
            } else if self.parts.is_empty() {
                pool.add(self.of(group), Count::waited(n));
            } else {
                #[allow(clippy::cast_precision_loss, reason = "a few parts")]
                let each = n / self.parts.len() as f64;
                for &part in &self.parts {
                    pool.add(part, Count::waited(each));
                }
            }
        }
        pools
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
    /// The near decks, their ranks, and when their dates end.
    near: (&'c [Uuid], &'c [Group], &'c [NearDates]),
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
        near: (&'c [Uuid], &'c [Group], &'c [NearDates]),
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
        let (near, ranks, ends) = self.near;
        let mut of_near = String::new();
        for &deck in near {
            args.push(Value::Blob(deck.as_bytes().to_vec()));
            let n = args.len();
            let _ = write!(
                of_near,
                ", COUNT(*) FILTER (WHERE p.deck = ?{n}), COUNT(*) FILTER (WHERE p.deck = ?{n} AND p.added >= ?{cut})"
            );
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
        let node = returns.like(&sample, middle.max(1));
        let mut stmt = self.conn.prepare_cached(&sql)?;
        let mut rows = stmt.query(params_from_iter(args))?;
        let count = |n: i64| u64::try_from(n).unwrap_or(0);
        while let Some(r) = rows.next()? {
            let (n, nice): (i64, bool) = (r.get(0)?, r.get(1)?);
            let bit = if nice { NICE } else { 0 };
            let (all, mut current) = (count(r.get(2)?), count(r.get(3)?));
            // Near decks are coming, so `current` counts their prompts: older
            // is what is left before they are taken out of it.
            let mut older = all.saturating_sub(current);
            let first = u32::try_from(n).unwrap_or(MOST_DAYS);
            let mut found = Vec::with_capacity(ranks.len() + 2);
            for (i, &rank) in ranks.iter().enumerate() {
                let k = count(r.get(4 + 2 * i)?);
                match ends.get(i).filter(|end| first >= end.day) {
                    None => {
                        current = current.saturating_sub(k);
                        found.push((rank | bit, k));
                    }
                    // Its dates no longer keep it near: current while another
                    // is coming, else as any other deck's prompts.
                    Some(end) if end.coming => {}
                    Some(_) => {
                        let past = k.saturating_sub(count(r.get(5 + 2 * i)?));
                        current = current.saturating_sub(past);
                        older += past;
                    }
                }
            }
            found.push((NOT_NEAR | bit, current));
            found.push((OLDER | bit, older));
            // A week's count is spread evenly over its days.
            let end = (first + if first < WEEKLY_FROM { 1 } else { 7 }).min(to);
            #[allow(clippy::cast_precision_loss, reason = "counts of prompts and days")]
            for day in first..end {
                let Some(of_day) = self.by_day.get_mut(day as usize) else { continue };
                of_day.extend(
                    found
                        .iter()
                        .map(|&(group, k)| (group, node, Count::other(k as f64 / f64::from(end - first)))),
                );
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A part prompt that fits is taken whole: 7.5 prompts at 10 s fit in
    /// 75 s, where taking whole prompts only would leave half of one.
    #[test]
    fn a_part_prompt_that_fits_is_taken_whole() {
        let mut pool = Pool::default();
        pool.add(Node(0), Count::waited(7.5));
        let mut answered = Vec::new();
        let (used, all) = pool.take_within(NOT_NEAR, 75_000.0, |_| Ok(10_000.0), &mut answered).unwrap();
        assert_eq!((used, all), (75_000.0, true));
        assert!(pool.waiting() <= NONE);
    }

    /// A near deck with no must-learn card left to learn is near no more,
    /// its nice prompts too, though they sort after the current group.
    #[test]
    fn a_learned_near_decks_nice_prompts_join_the_current_ones() {
        let mut left = Pools::new();
        left.entry((NOT_NEAR, false)).or_default().add(Node(0), Count::waited(1.0));
        left.entry((NICE, false)).or_default().add(Node(1), Count::other(2.0));
        end_learned_near(&mut left);
        assert!(!left.contains_key(&(NICE, false)));
        assert_eq!(left.get(&(NOT_NEAR | NICE, false)).map(Pool::waiting), Some(2.0));
    }

    /// Prompts each dearer than a week's time are taken one on each day
    /// with time, as the offer offers one: a week with four days of
    /// holiday takes three, not seven. 35 prompts are 31 by day 31, three
    /// in the week from day 32 and the last in the week after: past 39
    /// days, today counting.
    #[test]
    fn a_week_too_short_for_any_prompt_takes_one_on_each_day_with_time() {
        let scheduler = Scheduler::new(0.9).unwrap();
        let mut forecast = Forecast::read(&scheduler, std::iter::empty(), &HashSet::new(), 0);
        let left = forecast.pools(BTreeMap::from([((NOT_NEAR, false), 35)]));
        let costs = Costs { seen: 600_000.0, again: 600_000.0, new: 25_000.0 };
        let budget = |n: u32| if (33..=36).contains(&n) { 0 } else { 60_000 };
        let days =
            catching_up(left, &mut forecast, (costs, Ageing::default()), 50, budget, |_, _, _| {}).unwrap();
        assert!(days > 39, "{days}");
    }

    /// Work done within a week ends on the day its share of the week's
    /// time is reached: one prompt, nothing but a holiday until day 38's
    /// ten minutes, is answered on day 38, the 39th, today counting.
    #[test]
    fn work_done_within_a_week_ends_on_the_day_its_time_is_reached() {
        let scheduler = Scheduler::new(0.9).unwrap();
        let mut forecast = Forecast::read(&scheduler, std::iter::empty(), &HashSet::new(), 0);
        let left = forecast.pools(BTreeMap::from([((NOT_NEAR, false), 1)]));
        let costs = Costs { seen: 10_000.0, again: 10_000.0, new: 25_000.0 };
        let budget = |n: u32| if n < 38 { 0 } else { 600_000 };
        let days =
            catching_up(left, &mut forecast, (costs, Ageing::default()), 50, budget, |_, _, _| {}).unwrap();
        assert_eq!(days, 39);
    }
}
