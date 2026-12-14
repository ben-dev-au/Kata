// SPDX-License-Identifier: AGPL-3.0-or-later
//! Today's view: what the day offers. With no daily time, Phase 6's rule:
//! everything due, then the day's new cards. With one, the day's time is
//! shared between current topics and older cards (half each, three
//! quarters for current while an assessment within days has must-learn
//! cards unseen), must-learn before nice-to-learn on each side, each prompt
//! costing the time your own answers take. Only what the day can use is
//! read: the most overdue of each kind, up to what the time left could
//! hold, and counts for the rest.

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::types::Value;
use rusqlite::{Connection, params, params_from_iter};
use serde::Serialize;
use uuid::Uuid;

use super::Library;
use super::apply::NOT_RETRACTED;
use super::catching_up::{Ageing, Falling, Forecast, MOST_DAYS, NearDates, NearEnd, catching_up};
use super::codec::list_from_json;
use super::queries::parse_key;
use super::settings::workload_of;
use super::study::begun_today;
use super::times::{Costs, DeckTimes, SHORTEST_MS, floored_ms, may_be_distracted, times_of};
use crate::date::LocalDate;
use crate::day::Day;
use crate::error::Result;
use crate::ids::{CardId, DeckId, PromptRef};
use crate::scheduler::{Memory, Scheduler};
use crate::settings::{FinalCards, Workload};

/// What today offers, and what Home says about it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Today {
    /// The day this is for, as worked out from the zone and instant asked.
    pub day: Day,
    /// The day's time; `None` with no daily time set.
    pub budget_ms: Option<u64>,
    /// Time today's answers took, every device's, undone ones left out,
    /// each 2 s at least, and a distracted one (over a minute and five
    /// times its deck's usual, decisions 108 and 110) counted as a usual
    /// answer in its deck.
    pub used_ms: u64,
    /// The prompts to ask, in order.
    pub offered: Vec<PromptRef>,
    /// How many of the offered each deck has, by deck id.
    pub by_deck: Vec<(DeckId, u32)>,
    /// The offered cards asked only for new prompts: the rest are due. A
    /// card with a prompt due counts as due, as the deck list counts it.
    pub offered_new_cards: u32,
    /// Whole minutes left, rounded up; `None` with no daily time.
    pub minutes_left: Option<u32>,
    /// Whether due prompts are left out: then [`Library::catching_up`]
    /// says the days their work takes, and Home keeps a line for it.
    pub due_left_out: bool,
    /// Nice-to-learn cards with a prompt due or new that today leaves out.
    pub nice_waiting: u32,
    /// On a holiday, its last local day (holidays that overlap or follow on
    /// count as one).
    pub holiday_until: Option<i32>,
    /// In the days before a holiday, the prompts that fall due during it,
    /// soonest first, to study early if you like (decision 87).
    pub early: Vec<PromptRef>,
    /// With a daily time, each assessed deck whose new cards are being
    /// spread before its last days (decision 96).
    pub plans: Vec<DeckPlan>,
}

/// An assessed deck's new cards, spread over the days before its last days.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeckPlan {
    pub deck: DeckId,
    /// New prompts to learn from today, those begun today included.
    pub new_prompts: u32,
    /// The last day of the spread.
    pub until: LocalDate,
    /// About how many minutes a day they take, rounded up.
    pub minutes_a_day: u32,
}

/// The order older due prompts are taken in (decision 57).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Order {
    MostOverdue,
    /// Lowest predicted recall first.
    MostAtRisk,
    /// Highest predicted recall first.
    LeastAtRisk,
}

/// The order today uses: the course simulation found the three within a
/// point of each other; the phase gate measures them again.
pub const ORDER: Order = Order::MostOverdue;

/// A prompt's group in the day's order: a near assessment's rank (or
/// [`NOT_NEAR`]), with [`NICE`], [`OLDER`] and [`AHEAD`] as bits above it.
pub(super) type Group = u16;

/// Groups past this rank are current prompts outside a near assessment.
pub(super) const NOT_NEAR: Group = 63;
/// The last near deck's rank, which any further near decks share.
const LAST_NEAR: Group = NOT_NEAR - 1;
pub(super) const NICE: Group = 64;
pub(super) const OLDER: Group = 128;

/// A prompt's place in the day's order: its group (side, then must-learn
/// before nice-to-learn, then a near assessment's rank), due before new,
/// then the order's value, card and card order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) struct Place {
    pub group: Group,
    pub new: bool,
    pub sort: i64,
    pub card: Uuid,
    pub ord: i64,
}

/// A prompt the day could offer.
#[derive(Clone, Copy, Debug)]
pub(super) struct Candidate {
    pub at: Place,
    pub prompt: PromptRef,
    pub deck: Uuid,
    /// Its memory and last answer, which price its answer by its chance of
    /// recall; `None` for one never answered, or read without them.
    pub memory: Option<(Memory, i64)>,
}

impl Candidate {
    /// Its chance of recall at `now`: 1 for one with no memory read.
    pub(super) fn recall(&self, scheduler: &Scheduler, now: i64) -> f32 {
        self.memory.map_or(1.0, |(memory, last)| scheduler.recall(memory, last, now))
    }
}

/// The day's offer, with its places, before Home's counts.
pub(super) struct Offer {
    pub today: Today,
    pub places: Vec<Candidate>,
    /// `today.early`, each with its place in that list.
    pub early: Vec<Candidate>,
    /// Read with [`Read::CatchingUp`] while due prompts are left out: the
    /// days, today first, their work takes at each day's time.
    pub catching_up_days: Option<u32>,
}

/// What a read of the day works out (decision 107): the offer and Home's
/// counts, or the catching-up estimate, which takes longer and so is read
/// on its own after them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Read {
    Offer,
    CatchingUp,
}

impl Library {
    /// What today offers on the user's day `day`.
    ///
    /// # Errors
    /// Database errors.
    pub fn today(&self, day: &Day) -> Result<Today> {
        self.today_with(day, ORDER)
    }

    /// [`Library::today`] with older prompts in `order`, for the simulator.
    ///
    /// # Errors
    /// As [`Library::today`].
    #[doc(hidden)]
    pub fn today_with(&self, day: &Day, order: Order) -> Result<Today> {
        let snapshot = self.read_snapshot()?;
        Ok(offer(&snapshot, &self.scheduler, day, order, self.wall.now_ms(), Read::Offer)?.today)
    }

    /// Catching up on the user's day `day`: the days, today first, the due
    /// work waiting today takes at each day's time. `None` when nothing due
    /// is left out ([`Today::due_left_out`]), with no daily time, or on a
    /// holiday. Read apart from [`Library::today`], which it takes longer
    /// than, so Home's counts never wait for it.
    ///
    /// # Errors
    /// Database errors; `Scheduler` if FSRS rejects a step.
    pub fn catching_up(&self, day: &Day) -> Result<Option<u32>> {
        self.catching_up_with(day, ORDER)
    }

    /// [`Library::catching_up`] with older prompts in `order`, for the
    /// simulator.
    ///
    /// # Errors
    /// As [`Library::catching_up`].
    #[doc(hidden)]
    pub fn catching_up_with(&self, day: &Day, order: Order) -> Result<Option<u32>> {
        let snapshot = self.read_snapshot()?;
        Ok(offer(&snapshot, &self.scheduler, day, order, self.wall.now_ms(), Read::CatchingUp)?
            .catching_up_days)
    }
}

/// The day's offer through `conn`, with prompts due by `due_by`, and with
/// [`Read::CatchingUp`] the catching-up estimate instead of the early list.
pub(super) fn offer(
    conn: &Connection,
    scheduler: &Scheduler,
    day: &Day,
    order: Order,
    due_by: i64,
    read: Read,
) -> Result<Offer> {
    let date = day.date();
    let workload = workload_of(conn)?;
    if let Some(end) = holiday_end(&workload, date) {
        return on_holiday(conn, day, &workload, end);
    }
    let mut offer = match day_budget(&workload, Some(date)) {
        None => no_limit(conn, day, &workload, due_by)?,
        Some(budget) => limited(conn, scheduler, day, (order, read), due_by, &workload, budget)?,
    };
    if read == Read::Offer {
        offer.early = early(conn, day, date, &workload, &offer.places, due_by)?;
        offer.today.early = offer.early.iter().map(|c| c.prompt).collect();
    }
    Ok(offer)
}

/// The day's offer with `budget` ms to fill.
fn limited(
    conn: &Connection,
    scheduler: &Scheduler,
    day: &Day,
    (order, read): (Order, Read),
    due_by: i64,
    workload: &Workload,
    budget: u64,
) -> Result<Offer> {
    let date = day.date();
    let times = times_of(conn)?;
    let costs = Costs::of(times.overall);
    let courses = Courses::read(conn, date, workload)?;
    // Cards added since this many days' midnight are current.
    let cut = date.add_days(-i64::from(workload.current_days)).map_or(i64::MIN, |d| day.start_of(d));
    let (used_current, used_older) =
        used_today(conn, day, Some(&times), |added, deck| courses.is_current(added, deck, cut))?;
    let used = used_current + used_older;
    let left = budget.saturating_sub(used);
    // No read needs more than the time left holds at its kind's time in
    // the quickest deck (and one more, for a day with time for none).
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "milliseconds of an answer")]
    let least_due = times.all().map(|t| Costs::of(t).least_due()).fold(f64::MAX, f64::min) as u64;
    let least_new = times.all().map(|t| t.answers.new_ms).min().unwrap_or(SHORTEST_MS);
    let limits =
        (left / least_due.max(u64::from(SHORTEST_MS)) + 1, left / u64::from(least_new.max(SHORTEST_MS)) + 1);
    let midnights = (read == Read::CatchingUp).then(|| midnights(day, workload));
    let counts = Counts::read(conn, (cut, due_by), &courses.coming, midnights.as_deref())?;
    let reads = Reads { conn, scheduler, due_by, cut, limits, order, counts: &counts };
    // A near deck's rank is its place among all near decks, learned ones
    // too, so ranks hold still while a session answers a deck's last card.
    // Decks past the last rank share it, so none is passed over.
    let mut near = Vec::new();
    let mut ranks = Vec::new();
    let mut current = Vec::new();
    for (place, &deck) in courses.near.iter().enumerate() {
        let rank = Group::try_from(place).map_or(LAST_NEAR, |p| p.min(LAST_NEAR));
        let found = reads.deck(deck, rank)?;
        if found.iter().any(|c| c.at.new && c.at.group & NICE == 0) {
            near.push(deck);
            ranks.push(rank);
            current.extend(found);
        }
    }
    let plans = courses.plans(conn, day, date, workload)?;
    let extra = read_plans(&reads, &plans, &near, day, workload.final_cards, &mut current)?;
    let share = if near.is_empty() { workload.current_share } else { 75 };
    // Near and planned decks are read on their own, so a planned deck's
    // new prompts past today's share don't use up the read for the rest.
    let mut own = near.clone();
    own.extend(plans.iter().map(|p| p.deck).filter(|deck| !near.contains(deck)));
    for nice in [false, true] {
        current.extend(reads.side(Side::Current { coming: &courses.coming, own: &own }, nice)?);
    }
    let mut behind = Vec::new();
    for nice in [false, true] {
        behind.extend(reads.side(Side::Older { coming: &courses.coming }, nice)?);
    }
    current.sort_by_key(|c| c.at);
    current.dedup_by_key(|c| c.prompt);
    hold_back_new(&mut current, &plans);
    behind.sort_by_key(|c| c.at);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "milliseconds of an answer")]
    let cost = |c: &Candidate| {
        let forgotten = || 1.0 - f64::from(c.recall(scheduler, due_by));
        let costs = Costs::of(times.of(c.deck));
        (if c.at.new { costs.new } else { costs.due(forgotten()) }).round() as u64
    };
    let (taken_current, taken_older) =
        fill(&current, &behind, cost, budget, used, used_current, budget * u64::from(share) / 100);
    let places: Vec<Candidate> =
        current[..taken_current].iter().chain(&behind[..taken_older]).copied().collect();
    // Prompts offered ahead of their time count as neither due nor waiting.
    let due_offered = places.iter().filter(|c| !c.at.new && !extra.contains(&c.prompt)).count();
    let due_all = counts.all[0][0] + counts.all[1][0];
    // A spread's own unseen prompts have their days (decision 96).
    let spreads: Vec<(Uuid, Spread)> = plans.iter().filter_map(|p| Some((p.deck, p.spread?))).collect();
    let waits = if due_all > due_offered as u64 {
        let spread: Vec<Uuid> = spreads.iter().map(|&(deck, _)| deck).collect();
        Some(waiting(&counts, (&near, &ranks), &spread))
    } else {
        None
    };
    let due_left_out = waits.is_some();
    let catching_up_days = match waits {
        Some((left, held)) if read == Read::CatchingUp => {
            let (left, ahead) = after_today(left, &held, &places, &extra, &spreads, (&near, &ranks));
            let mut forecast = Forecast::read(scheduler, current.iter().chain(&behind), &extra, due_by);
            forecast.waiting(conn, due_by, due_all)?;
            forecast.offered_today(&places, &extra)?;
            let (ends, by_rank) =
                near_ends(conn, (cut, due_by), (&courses, workload), &counts, (&near, &ranks))?;
            forecast.near_ends(by_rank);
            forecast.falling(Falling::new(conn, (day, due_by), cut, &courses.coming, (&near, &ranks, &ends)));
            let ageing = ageing(&counts, &courses.coming, &places);
            let new_waiting = counts.current_new_left_out(&places);
            let costs = waiting_costs(&times, (&forecast.decks, &new_waiting), costs);
            Some(estimate(left, ahead, forecast, (costs, ageing), workload, date)?)
        }
        _ => None,
    };
    let nice_waiting = nice_cards_waiting(conn, due_by, &places)?;
    let today = Today {
        day: day.clone(),
        budget_ms: Some(budget),
        used_ms: used,
        offered: places.iter().map(|c| c.prompt).collect(),
        by_deck: by_deck(&places),
        offered_new_cards: new_cards_offered(&places),
        minutes_left: Some(u32::try_from(left.div_ceil(60_000)).unwrap_or(u32::MAX)),
        due_left_out,
        nice_waiting: u32::try_from(nice_waiting).unwrap_or(u32::MAX),
        holiday_until: None,
        early: Vec::new(),
        plans: deck_plans(&plans, &times, u64::from(workload.daily_minutes.unwrap_or(0)) * 60_000),
    };
    Ok(Offer { today, places, early: Vec::new(), catching_up_days })
}

/// A spread's unseen prompts still to learn after today, must-learn and
/// nice, and the group its deck's must-learn new prompts take (its nice
/// ones take that with [`NICE`]).
struct Ahead {
    spread: Spread,
    group: Group,
    left: [u64; 2],
}

/// What waits once today's offer is answered, and what each spread has
/// left then, in its deck's group. Prompts offered ahead of their time, and
/// a spread's own, aren't waiting (decision 96). `held` is each spread's
/// unseen count, must-learn and nice.
fn after_today(
    mut left: Waiting,
    held: &[[u64; 2]],
    places: &[Candidate],
    extra: &HashSet<PromptRef>,
    spreads: &[(Uuid, Spread)],
    (near, ranks): (&[Uuid], &[Group]),
) -> (Waiting, Vec<Ahead>) {
    let spread_decks: HashSet<Uuid> = spreads.iter().map(|&(deck, _)| deck).collect();
    let waiting =
        |c: &&Candidate| !extra.contains(&c.prompt) && (!c.at.new || !spread_decks.contains(&c.deck));
    for c in places.iter().filter(waiting) {
        if let Some(n) = left.get_mut(&(c.at.group, c.at.new)) {
            *n = n.saturating_sub(1);
        }
    }
    let ahead = spreads
        .iter()
        .zip(held)
        .map(|(&(deck, spread), held)| {
            let offered = |nice: bool| {
                places
                    .iter()
                    .filter(|c| c.at.new && c.deck == deck && (c.at.group & NICE != 0) == nice)
                    .count() as u64
            };
            let group =
                near.iter().position(|d| *d == deck).and_then(|i| ranks.get(i).copied()).unwrap_or(NOT_NEAR);
            let left = [held[0].saturating_sub(offered(false)), held[1].saturating_sub(offered(true))];
            Ahead { spread, group, left }
        })
        .collect();
    (left, ahead)
}

/// The days until what waits is done, with what the `forecast` brings on
/// each day. Each day a spread's
/// share for it joins what waits, as new prompts of its deck taken in the
/// day's order (must-learn, then nice); once its days are over, all it has
/// left does.
fn estimate(
    left: Waiting,
    mut ahead: Vec<Ahead>,
    mut forecast: Forecast<'_, '_>,
    priced: (Costs, Ageing),
    workload: &Workload,
    date: LocalDate,
) -> Result<u32> {
    let budget = |n: u32| day_budget(workload, date.add_days(i64::from(n))).unwrap_or(0);
    let left = forecast.pools(left);
    catching_up(left, &mut forecast, priced, u64::from(workload.current_share), budget, |n, time, left| {
        for a in &mut ahead {
            let all = a.left[0] + a.left[1];
            let mut k = if i64::from(n) < a.spread.days { a.spread.share(time).min(all) } else { all };
            for (group, of_kind) in [a.group, a.group | NICE].into_iter().zip(&mut a.left) {
                let taken = k.min(*of_kind);
                if taken > 0 {
                    *left.entry((group, true)).or_insert(0) += taken;
                    *of_kind -= taken;
                    k -= taken;
                }
            }
        }
    })
}

/// The local midnights from the cut's day to tomorrow's, to age recent
/// prompts by local days, as the offer does, whatever the clocks do.
fn midnights(day: &Day, workload: &Workload) -> Vec<i64> {
    let date = day.date();
    (0..=i64::from(workload.current_days) + 1)
        .filter_map(|k| date.add_days(k - i64::from(workload.current_days)))
        .map(|d| day.start_of(d))
        .collect()
}

/// When each near deck's dates stop keeping it near, as the offer reads
/// them on each day ahead: the first day with none within the near days.
fn near_dates(courses: &Courses, workload: &Workload, near: &[Uuid]) -> Vec<NearDates> {
    let on = |n: u32| courses.date.add_days(i64::from(n));
    near.iter()
        .map(|deck| {
            let dates = courses.dates.get(deck).map_or(&[][..], Vec::as_slice);
            let within = |n: u32| {
                on(n)
                    .zip(on(n + workload.near_days))
                    .is_some_and(|(from, to)| dates.iter().any(|d| *d >= from && *d <= to))
            };
            let mut n = 1;
            while n < MOST_DAYS && within(n) {
                n += 1;
            }
            NearDates { day: n, coming: on(n).is_some_and(|from| dates.iter().any(|d| *d >= from)) }
        })
        .collect()
}

/// When each near deck's dates end, and each near rank's end by its decks'
/// dates (decks past the last rank share it): the latest of their days,
/// and by mark and kind the share of their prompts the offer then keeps
/// current. A mark and kind with none takes the rank's share, as what
/// comes back to it may be of any.
fn near_ends(
    conn: &Connection,
    (cut, due_by): (i64, i64),
    (courses, workload): (&Courses, &Workload),
    counts: &Counts,
    (near, ranks): (&[Uuid], &[Group]),
) -> Result<(Vec<NearDates>, BTreeMap<Group, NearEnd>)> {
    let ends = near_dates(courses, workload, near);
    // By rank: the day, whether every deck's dates go on, and by mark and
    // kind its prompts and those that stay current.
    let mut by_rank: BTreeMap<Group, RankEnd> = BTreeMap::new();
    for ((&deck, &rank), end) in near.iter().zip(ranks).zip(&ends) {
        let all = counts.decks.get(&deck).copied().unwrap_or_default();
        let stay = if end.coming { all } else { recent_of_deck(conn, deck, (cut, due_by))? };
        let found = by_rank.entry(rank).or_insert(RankEnd { day: 0, coming: true, counts: [[(0, 0); 2]; 2] });
        found.day = found.day.max(end.day);
        found.coming &= end.coming;
        for mark in 0..2 {
            for kind in 0..2 {
                found.counts[mark][kind].0 += all[mark][kind];
                found.counts[mark][kind].1 += stay[mark][kind];
            }
        }
    }
    let mut found = BTreeMap::new();
    for (rank, RankEnd { day, coming, counts: of_rank }) in by_rank {
        let (rank_all, rank_stay) =
            of_rank.iter().flatten().fold((0, 0), |(a, s), &(all, stay)| (a + all, s + stay));
        let mut current = HashMap::new();
        for (mark, nice) in [(0, 0), (1, NICE)] {
            for (kind, new) in [(0, false), (1, true)] {
                let (all, stay) =
                    if of_rank[mark][kind].0 > 0 { of_rank[mark][kind] } else { (rank_all, rank_stay) };
                #[allow(clippy::cast_precision_loss, reason = "counts of prompts")]
                let share = if all > 0 { stay as f64 / all as f64 } else { f64::from(u8::from(coming)) };
                current.insert((rank | nice, new), share);
            }
        }
        found.insert(rank, NearEnd { day, current });
    }
    Ok((ends, found))
}

/// A near rank's decks together, for [`near_ends`].
struct RankEnd {
    day: u32,
    coming: bool,
    /// By mark and kind, their prompts and those that stay current.
    counts: [[(u64, u64); 2]; 2],
}

/// A deck's prompts today's view could ask that were added since the cut,
/// by mark and kind.
fn recent_of_deck(conn: &Connection, deck: Uuid, (cut, due_by): (i64, i64)) -> Result<[[u64; 2]; 2]> {
    let mut found = [[0; 2]; 2];
    let mut stmt = conn.prepare_cached(
        "SELECT p.nice, p.due IS NULL, COUNT(*) FROM prompts p
         WHERE p.active = 1 AND p.studyable = 1 AND p.deck = ?1 AND (p.due IS NULL OR p.due <= ?2)
           AND p.added >= ?3
         GROUP BY 1, 2",
    )?;
    let mut rows = stmt.query(params![deck, due_by, cut])?;
    while let Some(r) = rows.next()? {
        let (nice, new, n): (bool, bool, i64) = (r.get(0)?, r.get(1)?, r.get(2)?);
        found[usize::from(nice)][usize::from(new)] = u64::try_from(n).unwrap_or(0);
    }
    Ok(found)
}

/// The new prompts outside the coming decks added since the cut that wait
/// after today's `offered`, by the day ahead each leaves current on: one
/// added on the cut's day leaves tomorrow, day 1. Days are counted from
/// the cut in whole days. Today's offer takes the longest added first.
fn ageing(counts: &Counts, coming: &HashSet<Uuid>, offered: &[Candidate]) -> Ageing {
    let mut ageing = Ageing::default();
    for (nice, by_day) in [false, true].into_iter().zip(&counts.recent_new_by_day) {
        for (days, &n) in by_day.iter().enumerate() {
            #[allow(clippy::cast_precision_loss, reason = "counts of prompts")]
            ageing.add(nice, days + 1, n as f64);
        }
    }
    for c in offered.iter().filter(|c| c.at.new && c.at.group & OLDER == 0 && !coming.contains(&c.deck)) {
        ageing.take(c.at.group & NICE != 0, 1.0);
    }
    ageing
}

/// Decision 96: each assessed deck's prompts added to `current`, read on
/// their own when the deck isn't near, and in its last days its seen
/// prompts likely forgotten by the date (or every one). Gives those
/// last-days prompts, offered ahead of their time.
fn read_plans(
    reads: &Reads<'_>,
    plans: &[Plan],
    near: &[Uuid],
    day: &Day,
    final_cards: FinalCards,
    current: &mut Vec<Candidate>,
) -> Result<HashSet<PromptRef>> {
    let under = match final_cards {
        FinalCards::LikelyForget => Some(AT_RISK),
        FinalCards::EveryCard => None,
    };
    let mut extra = HashSet::new();
    for plan in plans {
        if !near.contains(&plan.deck) {
            current.extend(reads.deck(plan.deck, NOT_NEAR)?);
        }
        if let Some(date_ms) = plan.date_ms {
            let found = reads.at_risk(plan.deck, date_ms, day.start_ms(), under)?;
            extra.extend(found.iter().map(|c| c.prompt));
            current.extend(found);
        }
    }
    Ok(extra)
}

/// Drops from `current` (in the day's order) each assessed deck's new
/// prompts past its share for today: they wait for the days after.
fn hold_back_new(current: &mut Vec<Candidate>, plans: &[Plan]) {
    let mut new_left: HashMap<Uuid, u64> = plans.iter().map(|p| (p.deck, p.new_today)).collect();
    current.retain(|c| match new_left.get_mut(&c.deck) {
        Some(left) if c.at.new => {
            let keep = *left > 0;
            *left = left.saturating_sub(1);
            keep
        }
        _ => true,
    });
}

/// What today says of each deck whose new cards are being spread, by deck.
fn deck_plans(plans: &[Plan], times: &DeckTimes, full_day_ms: u64) -> Vec<DeckPlan> {
    let mut found: Vec<DeckPlan> = plans
        .iter()
        .filter_map(|p| {
            let spread = p.spread?;
            Some(DeckPlan {
                deck: DeckId::from_uuid(p.deck),
                new_prompts: u32::try_from(spread.new_prompts).unwrap_or(u32::MAX),
                until: spread.until,
                minutes_a_day: u32::try_from(
                    spread
                        .share(full_day_ms)
                        .saturating_mul(u64::from(times.of(p.deck).answers.new_ms))
                        .div_ceil(60_000),
                )
                .unwrap_or(u32::MAX),
            })
        })
        .collect();
    found.sort_by_key(|p| p.deck);
    found
}

/// How many of current and older (`behind`) to take, in order: current up
/// to its share of the day (less its answers today), older up to the day's
/// time, then current again with what older leaves. A day with time left offers
/// at least one prompt when there is one.
fn fill(
    current: &[Candidate],
    behind: &[Candidate],
    cost: impl Fn(&Candidate) -> u64,
    budget: u64,
    used: u64,
    used_current: u64,
    current_budget: u64,
) -> (usize, usize) {
    let mut spent = used;
    let mut spent_current = used_current;
    let mut taken = (0, 0);
    while let Some(c) = current.get(taken.0) {
        let t = cost(c);
        if spent_current + t > current_budget || spent + t > budget {
            break;
        }
        (spent, spent_current, taken.0) = (spent + t, spent_current + t, taken.0 + 1);
    }
    while let Some(c) = behind.get(taken.1) {
        let t = cost(c);
        if spent + t > budget {
            break;
        }
        (spent, taken.1) = (spent + t, taken.1 + 1);
    }
    while let Some(c) = current.get(taken.0) {
        let t = cost(c);
        if spent + t > budget {
            break;
        }
        (spent, taken.0) = (spent + t, taken.0 + 1);
    }
    if taken == (0, 0) && used < budget {
        if !current.is_empty() {
            taken.0 = 1;
        } else if !behind.is_empty() {
            taken.1 = 1;
        }
    }
    taken
}

/// What waits: how many prompts of each group in the day's order and kind
/// (due or new).
type Waiting = BTreeMap<(Group, bool), u64>;

/// What waits, by group in the day's order and kind (due or new), but for
/// the unseen prompts of the decks in `spread`, which have their own days:
/// those it counts by deck, must-learn and nice, in the second value.
fn waiting(counts: &Counts, (near, ranks): (&[Uuid], &[Group]), spread: &[Uuid]) -> (Waiting, Vec<[u64; 2]>) {
    let mut found = BTreeMap::new();
    let mut held = vec![[0; 2]; spread.len()];
    for nice in [false, true] {
        let (mark, bit) = (usize::from(nice), if nice { NICE } else { 0 });
        let coming = counts.of_decks(nice, |_| true);
        for new in [false, true] {
            let kind = usize::from(new);
            let of = |deck: &Uuid| counts.decks.get(deck).map_or(0, |n| n[mark][kind]);
            let mut current = counts.recent[mark][kind] + coming[kind];
            let older = counts.all[mark][kind].saturating_sub(current);
            let mut by_near: Vec<u64> = near.iter().map(of).collect();
            if new {
                // A spread's new prompts join what waits day by day, so
                // they wait neither as current nor as near: `current` holds
                // every coming deck's, a near one's too.
                for (j, deck) in spread.iter().enumerate() {
                    let n = of(deck);
                    if let Some(of_near) =
                        near.iter().position(|d| d == deck).and_then(|i| by_near.get_mut(i))
                    {
                        *of_near = of_near.saturating_sub(n);
                    }
                    current = current.saturating_sub(n);
                    if let Some(of_deck) = held.get_mut(j) {
                        of_deck[mark] += n;
                    }
                }
            }
            let mut add = |group: Group, n: u64| *found.entry((group, new)).or_insert(0) += n;
            for (&rank, &n) in ranks.iter().zip(&by_near) {
                current = current.saturating_sub(n);
                add(rank | bit, n);
            }
            add(NOT_NEAR | bit, current);
            add(OLDER | bit, older);
        }
    }
    (found, held)
}

/// How many prompts today's view could ask, by mark (must-learn, then
/// nice) and kind (due, then new): all of them, those added since the cut
/// outside the coming decks, and each coming deck's. Each read stops once
/// it has found all it can, and what waits is worked out from these.
struct Counts {
    all: [[u64; 2]; 2],
    recent: [[u64; 2]; 2],
    decks: HashMap<Uuid, [[u64; 2]; 2]>,
    /// The recent new prompts, by mark, by local days since the cut's.
    recent_new_by_day: [Vec<u64>; 2],
    /// The recent new prompts outside the coming decks, by deck.
    recent_new_by_deck: BTreeMap<Uuid, u64>,
}

impl Counts {
    /// One pass over each range of the covering index, counting its recent
    /// prompts as it goes. A coming deck's prompts are counted in its own
    /// index, its nice ones in the nice range. For the catching-up estimate,
    /// with `midnights` (each local day's start from the cut's day on), the
    /// recent new prompts are also counted by deck and by the day they were
    /// added on.
    fn read(
        conn: &Connection,
        (cut, due_by): (i64, i64),
        coming: &HashSet<Uuid>,
        midnights: Option<&[i64]>,
    ) -> Result<Self> {
        let by_deck = midnights.is_some();
        let mut counts = Self {
            all: [[0; 2]; 2],
            recent: [[0; 2]; 2],
            decks: coming.iter().map(|&deck| (deck, [[0; 2]; 2])).collect(),
            recent_new_by_day: [Vec::new(), Vec::new()],
            recent_new_by_deck: BTreeMap::new(),
        };
        let n = |n: i64| u64::try_from(n).unwrap_or(0);
        for new in [false, true] {
            let kind = usize::from(new);
            let mut args = vec![Value::Integer(0), Value::Integer(cut)];
            let outside = list(coming.iter().copied(), &mut args)
                .map_or_else(String::new, |l| format!(" AND p.deck NOT IN ({l})"));
            let due = due_clause(new, due_by, &mut args);
            // For the estimate, the recent new prompts come as the times they
            // were added, for its ageing, so counting them is counting those;
            // and their decks, for pricing them.
            let recent = if new && by_deck { "group_concat(p.added)" } else { "COUNT(*)" };
            let decks = if new && by_deck {
                format!("group_concat(hex(p.deck)) FILTER (WHERE p.added >= ?2{outside})")
            } else {
                "NULL".to_owned()
            };
            let sql = format!(
                "SELECT COUNT(*), {recent} FILTER (WHERE p.added >= ?2{outside}), {decks}
                 FROM prompts p INDEXED BY prompts_for_today
                 WHERE p.active = 1 AND p.studyable = 1 AND p.nice = ?1 AND {due}"
            );
            for nice in [false, true] {
                args[0] = Value::Integer(i64::from(nice));
                let (all, recent, decks): (i64, Value, Option<String>) = conn
                    .prepare_cached(&sql)?
                    .query_row(params_from_iter(&args), |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
                for deck in decks.iter().flat_map(|d| d.split(',')).filter_map(|d| Uuid::try_parse(d).ok()) {
                    *counts.recent_new_by_deck.entry(deck).or_default() += 1;
                }
                counts.all[usize::from(nice)][kind] = n(all);
                counts.recent[usize::from(nice)][kind] = match recent {
                    Value::Integer(recent) => n(recent),
                    Value::Text(added) => {
                        let by_day = &mut counts.recent_new_by_day[usize::from(nice)];
                        let starts = midnights.unwrap_or_default();
                        let mut recent = 0;
                        for added in added.split(',').filter_map(|a| a.parse::<i64>().ok()) {
                            // Its local day since the cut's: the last midnight at or before it.
                            let day = starts.partition_point(|&start| start <= added).saturating_sub(1);
                            if by_day.len() <= day {
                                by_day.resize(day + 1, 0);
                            }
                            by_day[day] += 1;
                            recent += 1;
                        }
                        recent
                    }
                    _ => 0,
                };
            }
            let mut args = vec![Value::Null];
            let due = due_clause(new, due_by, &mut args);
            let sql = format!(
                "SELECT COUNT(*) FROM prompts p INDEXED BY prompts_to_study_by_deck
                 WHERE p.active = 1 AND p.studyable = 1 AND p.deck = ?1 AND {due}"
            );
            for (deck, of_deck) in &mut counts.decks {
                args[0] = Value::Blob(deck.as_bytes().to_vec());
                let all: i64 = conn.prepare_cached(&sql)?.query_row(params_from_iter(&args), |r| r.get(0))?;
                of_deck[0][kind] = n(all);
            }
            let mut args = Vec::new();
            let due = due_clause(new, due_by, &mut args);
            let Some(decks) = list(coming.iter().copied(), &mut args) else { continue };
            let sql = format!(
                "SELECT p.deck, COUNT(*) FROM prompts p INDEXED BY prompts_for_today
                 WHERE p.active = 1 AND p.studyable = 1 AND p.nice = 1 AND {due} AND p.deck IN ({decks})
                 GROUP BY p.deck"
            );
            let mut stmt = conn.prepare_cached(&sql)?;
            let mut rows = stmt.query(params_from_iter(&args))?;
            while let Some(r) = rows.next()? {
                let (deck, nice): (Uuid, i64) = (r.get(0)?, r.get(1)?);
                if let Some(of_deck) = counts.decks.get_mut(&deck) {
                    of_deck[1][kind] = n(nice);
                    of_deck[0][kind] = of_deck[0][kind].saturating_sub(n(nice));
                }
            }
        }
        Ok(counts)
    }

    /// The current new prompts, by deck: the recent ones and the coming
    /// decks'.
    fn current_new_by_deck(&self) -> BTreeMap<Uuid, u64> {
        let mut found = self.recent_new_by_deck.clone();
        for (&deck, n) in &self.decks {
            *found.entry(deck).or_default() += n[0][1] + n[1][1];
        }
        found
    }

    /// The current new prompts `offered` leaves out, by deck.
    fn current_new_left_out(&self, offered: &[Candidate]) -> BTreeMap<Uuid, u64> {
        let mut found = self.current_new_by_deck();
        for c in offered.iter().filter(|c| c.at.new && c.at.group & OLDER == 0) {
            if let Some(n) = found.get_mut(&c.deck) {
                *n = n.saturating_sub(1);
            }
        }
        found
    }

    /// The prompts of one mark in the coming decks `pick` takes, due and new.
    fn of_decks(&self, nice: bool, pick: impl Fn(Uuid) -> bool) -> [u64; 2] {
        let mark = usize::from(nice);
        let mut sum = [0; 2];
        for (_, n) in self.decks.iter().filter(|&(&deck, _)| pick(deck)) {
            sum[0] += n[mark][0];
            sum[1] += n[mark][1];
        }
        sum
    }
}

/// The filter for due prompts (by `due_by`, added to `args`) or new ones.
fn due_clause(new: bool, due_by: i64, args: &mut Vec<Value>) -> String {
    if new {
        "p.due IS NULL".to_owned()
    } else {
        args.push(Value::Integer(due_by));
        format!("p.due <= ?{}", args.len())
    }
}

/// Nice-to-learn cards with a prompt due by `due_by`, or new, that `offered`
/// leaves out. Home counts cards (decision 83), and a reversed card is two
/// prompts.
fn nice_cards_waiting(conn: &Connection, due_by: i64, offered: &[Candidate]) -> Result<u64> {
    const ELIGIBLE: &str =
        "p.active = 1 AND p.studyable = 1 AND p.nice = 1 AND (p.due <= ?1 OR p.due IS NULL)";
    let all: i64 = conn
        .prepare_cached(&format!(
            "SELECT COUNT(DISTINCT p.card) FROM prompts p INDEXED BY prompts_for_today WHERE {ELIGIBLE}"
        ))?
        .query_row(params![due_by], |r| r.get(0))?;
    let asked: HashSet<PromptRef> = offered.iter().map(|c| c.prompt).collect();
    let mut args = vec![Value::Integer(due_by)];
    let nice = offered.iter().filter(|c| c.at.group & NICE != 0).map(|c| c.at.card);
    let Some(cards) = list(nice.collect::<HashSet<_>>().into_iter(), &mut args) else {
        return Ok(u64::try_from(all).unwrap_or(0));
    };
    // An offered card waits still while any of its prompts is left out.
    let mut stmt = conn
        .prepare(&format!("SELECT p.card, p.key FROM prompts p WHERE {ELIGIBLE} AND p.card IN ({cards})"))?;
    let mut rows = stmt.query(params_from_iter(args))?;
    let mut left_out = HashMap::new();
    while let Some(r) = rows.next()? {
        let (card, key): (Uuid, String) = (r.get(0)?, r.get(1)?);
        let prompt = PromptRef { card: CardId::from_uuid(card), key: parse_key(&key)? };
        *left_out.entry(card).or_insert(false) |= !asked.contains(&prompt);
    }
    let whole = left_out.values().filter(|&&waits| !waits).count();
    Ok(u64::try_from(all).unwrap_or(0).saturating_sub(whole as u64))
}

/// The time a day gives: none on a holiday, half on an easy day (rounded
/// down to whole minutes), `None` with no daily time.
pub(super) fn day_budget(workload: &Workload, date: Option<LocalDate>) -> Option<u64> {
    let date = date?;
    if workload.holidays.iter().any(|h| h.from <= date && date <= h.to) {
        return Some(0);
    }
    let minutes = workload.daily_minutes?;
    let minutes = if workload.easy_days.contains(&date.weekday()) { minutes / 2 } else { minutes };
    Some(u64::from(minutes) * 60_000)
}

/// The holidays as runs of days: those that overlap or follow on joined,
/// in date order.
fn holiday_runs(workload: &Workload) -> Vec<(LocalDate, LocalDate)> {
    let mut spans: Vec<(LocalDate, LocalDate)> = workload.holidays.iter().map(|h| (h.from, h.to)).collect();
    spans.sort_unstable();
    let mut runs: Vec<(LocalDate, LocalDate)> = Vec::with_capacity(spans.len());
    for (from, to) in spans {
        match runs.last_mut() {
            Some(last) if last.1.add_days(1).is_none_or(|next| from <= next) => last.1 = last.1.max(to),
            _ => runs.push((from, to)),
        }
    }
    runs
}

/// The last day of the holiday `date` falls in, if it falls in one.
pub(super) fn holiday_end(workload: &Workload, date: LocalDate) -> Option<LocalDate> {
    holiday_runs(workload).into_iter().find(|&(from, to)| from <= date && date <= to).map(|(_, to)| to)
}

/// A local day as the number the app is given.
fn local_day(date: LocalDate) -> i32 {
    i32::try_from(date.days_since_1970()).unwrap_or(i32::MAX)
}

/// The offered cards asked only for new prompts.
fn new_cards_offered(places: &[Candidate]) -> u32 {
    let mut due = HashSet::new();
    let mut fresh = HashSet::new();
    for c in places {
        if c.at.new {
            fresh.insert(c.prompt.card);
        } else {
            due.insert(c.prompt.card);
        }
    }
    u32::try_from(fresh.difference(&due).count()).unwrap_or(u32::MAX)
}

/// A holiday's day: nothing offered, nothing waiting (decision 88).
fn on_holiday(conn: &Connection, day: &Day, workload: &Workload, end: LocalDate) -> Result<Offer> {
    let limited = workload.daily_minutes.is_some();
    let today = Today {
        day: day.clone(),
        budget_ms: limited.then_some(0),
        used_ms: used_today(conn, day, None, |_, _| false)?.1,
        offered: Vec::new(),
        by_deck: Vec::new(),
        offered_new_cards: 0,
        minutes_left: limited.then_some(0),
        due_left_out: false,
        nice_waiting: 0,
        holiday_until: Some(local_day(end)),
        early: Vec::new(),
        plans: Vec::new(),
    };
    Ok(Offer { today, places: Vec::new(), early: Vec::new(), catching_up_days: None })
}

/// The most prompts listed to study early: more than any days before a
/// holiday could hold, and a bound on the read for a long holiday.
const MOST_EARLY: u32 = 2_000;

/// From `early_days` before a holiday, the prompts that fall due during it,
/// soonest first, leaving out any `offered` already and any answered after
/// `since` (a session's start), as an answer moves its due time but may
/// leave it in the holiday.
fn early(
    conn: &Connection,
    day: &Day,
    date: LocalDate,
    workload: &Workload,
    offered: &[Candidate],
    since: i64,
) -> Result<Vec<Candidate>> {
    let Some((from, to)) = holiday_runs(workload).into_iter().find(|&(from, _)| from > date) else {
        return Ok(Vec::new());
    };
    let ahead = from.days_since_1970() - date.days_since_1970();
    if ahead > i64::from(workload.early_days) {
        return Ok(Vec::new());
    }
    // From the holiday's first midnight up to the one after its last day.
    let (start, end) = (day.start_of(from), day.end_of(to));
    let sql = "SELECT p.card, p.key, p.ord, p.due, p.deck FROM prompts p INDEXED BY prompts_to_study
               WHERE p.active = 1 AND p.studyable = 1 AND p.due >= ?1 AND p.due < ?2 AND p.last_review <= ?4
               ORDER BY p.due, p.card, p.ord LIMIT ?3";
    let given: HashSet<PromptRef> = offered.iter().map(|c| c.prompt).collect();
    let mut stmt = conn.prepare_cached(sql)?;
    let rows = stmt.query_map(params![start, end, MOST_EARLY, since], |r| candidate(r, 0, false, None))?;
    let mut early = Vec::new();
    for row in rows {
        let candidate = row??;
        if !given.contains(&candidate.prompt) {
            early.push(candidate);
        }
    }
    Ok(early)
}

/// Phase 6's rule: everything due, most overdue first, then new prompts of
/// up to the day's new cards, less those begun today.
fn no_limit(conn: &Connection, day: &Day, workload: &Workload, due_by: i64) -> Result<Offer> {
    // Each kind is read in due order from the covering index; merged here.
    let mut places = Vec::new();
    for nice in [0, 1] {
        let sql = "SELECT p.card, p.key, p.ord, p.due, p.deck FROM prompts p INDEXED BY prompts_for_today
                   WHERE p.active = 1 AND p.studyable = 1 AND p.nice = ?1 AND p.due <= ?2
                   ORDER BY p.due, p.card, p.ord";
        let mut stmt = conn.prepare_cached(sql)?;
        let rows = stmt.query_map(params![nice, due_by], |r| candidate(r, 0, false, None))?;
        for row in rows {
            places.push(row??);
        }
    }
    let begun = begun_today(1, 3);
    let sql = format!(
        "SELECT p.card, p.key, p.ord, p.due, p.deck FROM prompts p
         WHERE p.active = 1 AND p.studyable = 1 AND p.due IS NULL AND p.card IN (
           WITH b AS MATERIALIZED ({begun}) SELECT card FROM b
           UNION SELECT card FROM (SELECT DISTINCT q.card AS card FROM prompts q
             WHERE q.active = 1 AND q.studyable = 1 AND q.due IS NULL AND q.card NOT IN b
             ORDER BY q.card LIMIT (SELECT MAX(0, ?2 - COUNT(*)) FROM b)))
         ORDER BY p.card, p.ord"
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map(params![day.start_ms(), workload.new_per_day, day.end_ms()], |r| {
        candidate(r, 0, true, None)
    })?;
    for row in rows {
        places.push(row??);
    }
    places.sort_by_key(|c| c.at);
    let used = used_today(conn, day, None, |_, _| false)?.1;
    let today = Today {
        day: day.clone(),
        budget_ms: None,
        used_ms: used,
        offered: places.iter().map(|c| c.prompt).collect(),
        by_deck: by_deck(&places),
        offered_new_cards: new_cards_offered(&places),
        minutes_left: None,
        due_left_out: false,
        nice_waiting: 0,
        holiday_until: None,
        early: Vec::new(),
        plans: Vec::new(),
    };
    Ok(Offer { today, places, early: Vec::new(), catching_up_days: None })
}

/// A candidate from a row of card, key, ord, due, deck (and memory and
/// last review, for an order by recall), in `group`.
fn candidate(
    r: &rusqlite::Row<'_>,
    group: Group,
    new: bool,
    recall: Option<(&Scheduler, Order, i64)>,
) -> rusqlite::Result<Result<Candidate>> {
    let card: Uuid = r.get(0)?;
    let key: String = r.get(1)?;
    let ord: i64 = r.get(2)?;
    let due: Option<i64> = r.get(3)?;
    let deck: Uuid = r.get(4)?;
    let (sort, memory) = match recall {
        Some((scheduler, order, now)) if !new => {
            let memory = match (r.get(5)?, r.get(6)?, r.get(7)?) {
                (Some(stability), Some(difficulty), Some(stability_fast)) => {
                    Some(Memory { stability, difficulty, stability_fast })
                }
                _ => None,
            };
            let memory = memory.zip(r.get::<_, Option<i64>>(8)?);
            // Most overdue sorts by due; recall is worked out only to price
            // what the day takes.
            let sort = if order == Order::MostOverdue {
                due.unwrap_or(0)
            } else {
                recall_sort(order, memory.map_or(1.0, |(memory, last)| scheduler.recall(memory, last, now)))
            };
            (sort, memory)
        }
        _ => (due.unwrap_or(0), None),
    };
    Ok(parse_key(&key).map(|key| Candidate {
        at: Place { group, new, sort, card, ord },
        prompt: PromptRef { card: CardId::from_uuid(card), key },
        deck,
        memory,
    }))
}

/// A sort value for predicted recall now, lowest first for most at risk.
fn recall_sort(order: Order, recall: f32) -> i64 {
    #[allow(clippy::cast_possible_truncation, reason = "recall is between 0 and 1")]
    let scaled = (f64::from(recall) * 1e9) as i64;
    if order == Order::LeastAtRisk { -scaled } else { scaled }
}

/// Today's answer time, every device's, undone ones left out, each answer
/// as its deck's [`Usual::used_ms`](super::times::Usual::used_ms) counts
/// it: (current, older) by `current(added, deck)` of each answer's prompt.
/// The answer times are read only if an answer is long enough to need
/// them, unless `times` already has them.
fn used_today(
    conn: &Connection,
    day: &Day,
    times: Option<&DeckTimes>,
    current: impl Fn(i64, Uuid) -> bool,
) -> Result<(u64, u64)> {
    let sql = format!(
        "SELECT r.duration, p.added, p.deck, r.first FROM reviews r INDEXED BY reviews_by_time
         LEFT JOIN prompts p ON p.card = r.card AND p.key = r.key
         WHERE r.at >= ?1 AND r.at < ?2 AND {NOT_RETRACTED}"
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let mut rows = stmt.query(params![day.start_ms(), day.end_ms()])?;
    let mut used = (0, 0);
    let mut read = None;
    while let Some(r) = rows.next()? {
        let duration: i64 = r.get(0)?;
        let added: Option<i64> = r.get(1)?;
        let deck: Option<Uuid> = r.get(2)?;
        let ms = if may_be_distracted(duration) {
            if times.is_none() && read.is_none() {
                read = Some(times_of(conn)?);
            }
            let first: bool = r.get(3)?;
            let found = times.or(read.as_ref()).map(|t| deck.map_or(t.overall, |deck| t.of(deck)).usual);
            found.map_or_else(|| floored_ms(duration), |usual| usual.used_ms(duration, first))
        } else {
            floored_ms(duration)
        };
        let ms = u64::from(ms);
        match (added, deck) {
            (Some(added), Some(deck)) if current(added, deck) => used.0 += ms,
            _ => used.1 += ms,
        }
    }
    Ok(used)
}

/// The costs the catching-up estimate prices what waits at, each deck
/// counting as much as it has waiting (decision 110): due prompts at the
/// mean of the decks of the prompts sampled through what waits, and new
/// prompts at the mean of the decks of the current new prompts today's
/// offer leaves out, weighted by how many each has. Current new prompts
/// come before due ones, so they are the new prompts that hold due work
/// back; older ones come after it.
fn waiting_costs(
    times: &DeckTimes,
    (sampled, new): (&[Uuid], &BTreeMap<Uuid, u64>),
    overall: Costs,
) -> Costs {
    let mut costs = overall;
    if !sampled.is_empty() {
        #[allow(clippy::cast_precision_loss, reason = "a few dozen samples")]
        let n = sampled.len() as f64;
        let (seen, again) = sampled.iter().fold((0.0, 0.0), |(seen, again), &deck| {
            let costs = Costs::of(times.of(deck));
            (seen + costs.seen, again + costs.again)
        });
        (costs.seen, costs.again) = (seen / n, again / n);
    }
    #[allow(clippy::cast_precision_loss, reason = "prompts in a library")]
    let (sum, count) = new.iter().fold((0.0, 0.0), |(sum, count), (&deck, &n)| {
        (sum + n as f64 * Costs::of(times.of(deck)).new, count + n as f64)
    });
    if count > 0.0 {
        costs.new = sum / count;
    }
    costs
}

fn by_deck(places: &[Candidate]) -> Vec<(DeckId, u32)> {
    let mut counts: BTreeMap<Uuid, u32> = BTreeMap::new();
    for c in places {
        *counts.entry(c.deck).or_default() += 1;
    }
    counts.into_iter().map(|(deck, n)| (DeckId::from_uuid(deck), n)).collect()
}

/// Decks with an assessment today or later: all of them make their cards
/// current; those within the near days, nearest first.
struct Courses {
    coming: HashSet<Uuid>,
    near: Vec<Uuid>,
    /// Each deck with an assessment today or later, and its next date.
    next: Vec<(Uuid, LocalDate)>,
    /// Each such deck's dates today or later, soonest first.
    dates: HashMap<Uuid, Vec<LocalDate>>,
    /// Today.
    date: LocalDate,
}

/// In an assessment's last days, a seen prompt whose predicted recall on the
/// date is under this is likely forgotten, and offered again.
const AT_RISK: f32 = 0.95;
/// The last days' extra prompts take a group of their own after every
/// current one, due or new, must-learn or nice, so they have only the time
/// the day's other current work leaves. They are read into current's list
/// and never count as waiting. Its own bit, above the others, puts it after
/// every current group; neither [`NICE`] nor [`OLDER`] is set, and its rank
/// is [`NOT_NEAR`], so no test of a bit reads it as nice, older or near.
pub(super) const AHEAD: Group = 0x100 | NOT_NEAR;
const _: () = assert!(AHEAD & (NICE | OLDER) == 0 && AHEAD > (NOT_NEAR | NICE));

/// Decision 96's day for one assessed deck.
struct Plan {
    deck: Uuid,
    /// Its unseen prompts to offer today.
    new_today: u64,
    /// In the last days, the start of the assessment's day.
    date_ms: Option<i64>,
    /// Before them, the spread.
    spread: Option<Spread>,
}

#[derive(Clone, Copy)]
struct Spread {
    /// New prompts to learn from today, those begun today included.
    new_prompts: u64,
    /// The time of all its days together.
    all_ms: u64,
    /// Its days, today the first.
    days: i64,
    /// The last of them with time to learn in.
    until: LocalDate,
}

impl Spread {
    /// The new prompts a day with `time` learns: its part of them by time.
    fn share(&self, time: u64) -> u64 {
        u64::try_from(
            (u128::from(self.new_prompts) * u128::from(time)).div_ceil(u128::from(self.all_ms.max(1))),
        )
        .unwrap_or(u64::MAX)
    }
}

/// Each deck shown with its learn-by dates: its own, or else its nearest
/// dated parent's (decision 119). By id, so the plans come in a set order.
fn dated_decks(conn: &Connection) -> Result<Vec<(Uuid, String)>> {
    // Live as Home has it: a deck a card brought back counts.
    let sql = format!(
        "SELECT d.id, d.tree_parent, d.assessments FROM decks d WHERE {} AND d.hidden = 0",
        super::apply::DECK_IS_LIVE
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let decks: HashMap<Uuid, (Option<Uuid>, String)> = stmt
        .query_map([], |r| Ok((r.get::<_, Uuid>(0)?, (r.get(1)?, r.get(2)?))))?
        .collect::<rusqlite::Result<_>>()?;
    let mut dated: Vec<(Uuid, String)> = Vec::new();
    for &deck in decks.keys() {
        // Up the tree to the first dated deck. Worked-out parents never loop.
        let mut at = deck;
        let found = loop {
            let Some((parent, own)) = decks.get(&at) else { break None };
            if own != "[]" {
                break Some(own.clone());
            }
            match parent {
                Some(parent) => at = *parent,
                None => break None,
            }
        };
        if let Some(dates) = found {
            dated.push((deck, dates));
        }
    }
    dated.sort();
    Ok(dated)
}

impl Courses {
    fn read(conn: &Connection, date: LocalDate, workload: &Workload) -> Result<Self> {
        let today = date.to_string();
        let last_near = date.add_days(i64::from(workload.near_days)).map(|d| d.to_string());
        let mut coming = HashSet::new();
        let mut near = Vec::new();
        let mut next_dates = Vec::new();
        let mut all_dates = HashMap::new();
        for (deck, dates) in dated_decks(conn)? {
            // Kept sorted, so the first today or later is the next.
            let ahead: Vec<String> = list_from_json(&dates)?.into_iter().filter(|d| *d >= today).collect();
            let Some(next) = ahead.first().cloned() else { continue };
            coming.insert(deck);
            next_dates.push((deck, next.parse()?));
            let mut parsed = Vec::with_capacity(ahead.len());
            for d in &ahead {
                parsed.push(d.parse::<LocalDate>()?);
            }
            all_dates.insert(deck, parsed);
            if last_near.as_ref().is_none_or(|last| next <= *last) {
                near.push((next, deck));
            }
        }
        near.sort();
        Ok(Self {
            coming,
            near: near.into_iter().map(|(_, deck)| deck).collect(),
            next: next_dates,
            dates: all_dates,
            date,
        })
    }

    /// Each assessed deck's day: before the last days, its unseen prompts
    /// spread evenly over the days left (those begun today counting); in
    /// the last days, every one, and the date's start for the at-risk read.
    fn plans(&self, conn: &Connection, day: &Day, date: LocalDate, workload: &Workload) -> Result<Vec<Plan>> {
        let mut plans = Vec::new();
        for &(deck, next) in &self.next {
            let days_to = next.days_since_1970() - date.days_since_1970();
            if days_to < 1 {
                continue;
            }
            let unseen: i64 = conn
                .prepare_cached(
                    "SELECT COUNT(*) FROM prompts p INDEXED BY prompts_to_study_by_deck
                     WHERE p.active = 1 AND p.studyable = 1 AND p.deck = ?1 AND p.due IS NULL",
                )?
                .query_row(params![deck], |r| r.get(0))?;
            let begun: i64 = conn
                .prepare_cached(&format!(
                    "SELECT COUNT(*) FROM reviews r INDEXED BY first_answers
                     JOIN prompts p ON p.card = r.card AND p.key = r.key
                     WHERE r.first = 1 AND r.at >= ?1 AND r.at < ?2 AND p.deck = ?3 AND {NOT_RETRACTED}"
                ))?
                .query_row(params![day.start_ms(), day.end_ms(), deck], |r| r.get(0))?;
            let (unseen, begun) = (u64::try_from(unseen).unwrap_or(0), u64::try_from(begun).unwrap_or(0));
            let spread_days = (days_to - i64::from(workload.final_days)).max(0);
            let date_ms = (spread_days == 0).then(|| day.start_of(next));
            let new_prompts = unseen + begun;
            let (new_today, spread) = if spread_days == 0 {
                (unseen, None)
            } else {
                // Shared by each day's time: none on a holiday, half on an easy day.
                let times: Vec<(LocalDate, u64)> = (0..spread_days)
                    .filter_map(|n| date.add_days(n))
                    .map(|d| (d, day_budget(workload, Some(d)).unwrap_or(0)))
                    .collect();
                let until = times.iter().rev().find(|&&(_, t)| t > 0).map_or(date, |&(d, _)| d);
                let all_ms = times.iter().map(|&(_, t)| t).sum();
                let spread = Spread { new_prompts, all_ms, days: spread_days, until };
                let today = spread.share(times.first().map_or(0, |&(_, t)| t)).saturating_sub(begun);
                (today, (unseen > 0 && all_ms > 0).then_some(spread))
            };
            plans.push(Plan { deck, new_today, date_ms, spread });
        }
        Ok(plans)
    }

    fn is_current(&self, added: i64, deck: Uuid, cut: i64) -> bool {
        added >= cut || self.coming.contains(&deck)
    }
}

/// Which side a read is for, and the decks that decide it.
#[derive(Clone, Copy)]
enum Side<'a> {
    /// Added since the cut, or in a deck with an assessment coming, but not
    /// a deck read on its own (near, or planned for an assessment).
    Current {
        coming: &'a HashSet<Uuid>,
        own: &'a [Uuid],
    },
    Older {
        coming: &'a HashSet<Uuid>,
    },
}

/// Today's reads, each in order and limited to what the time left could hold.
struct Reads<'a> {
    conn: &'a Connection,
    scheduler: &'a Scheduler,
    due_by: i64,
    cut: i64,
    /// The most due and new prompts a read takes.
    limits: (u64, u64),
    order: Order,
    /// How many each read can find, so it stops once it has them.
    counts: &'a Counts,
}

/// The columns a new candidate is read from, all in the covering indexes.
const NEW_COLUMNS: &str = "p.card, p.key, p.ord, p.due, p.deck";

/// The columns a due candidate is read from: with its memory, which prices
/// it and sorts it by recall.
const CANDIDATE_COLUMNS: &str =
    "p.card, p.key, p.ord, p.due, p.deck, p.stability, p.difficulty, p.stability_fast, p.last_review";

impl Reads<'_> {
    /// One side's due prompts and then its new ones, of one kind.
    fn side(&self, side: Side<'_>, nice: bool) -> Result<Vec<Candidate>> {
        let mut args = vec![Value::Integer(i64::from(nice)), Value::Integer(self.cut)];
        let mark = usize::from(nice);
        let (filter, group, has) = match side {
            Side::Current { coming, own } => {
                let theirs = self.counts.of_decks(nice, |d| !own.contains(&d));
                let recent = self.counts.recent[mark];
                let has = [recent[0] + theirs[0], recent[1] + theirs[1]];
                let coming = list(coming.iter().copied().filter(|d| !own.contains(d)), &mut args)
                    .map_or_else(String::new, |l| format!(" OR p.deck IN ({l})"));
                let own = list(own.iter().copied(), &mut args)
                    .map_or_else(String::new, |l| format!(" AND p.deck NOT IN ({l})"));
                (format!("(p.added >= ?2{coming}){own}"), NOT_NEAR, has)
            }
            Side::Older { coming } => {
                let current = self.counts.of_decks(nice, |_| true);
                let (all, recent) = (self.counts.all[mark], self.counts.recent[mark]);
                let has = [0, 1].map(|k| all[k].saturating_sub(recent[k] + current[k]));
                let coming = list(coming.iter().copied(), &mut args)
                    .map_or_else(String::new, |l| format!(" AND p.deck NOT IN ({l})"));
                (format!("p.added < ?2{coming}"), OLDER, has)
            }
        };
        let group = group | if nice { NICE } else { 0 };
        self.both("prompts_for_today", &format!("p.nice = ?1 AND {filter}"), &args, group, has)
    }

    /// `deck`'s seen prompts not yet due nor answered since `day_start`
    /// whose predicted recall at `date_ms` is under `under` (every one for
    /// `None`), weakest first, in their own group after current's ([`AHEAD`]).
    fn at_risk(
        &self,
        deck: Uuid,
        date_ms: i64,
        day_start: i64,
        under: Option<f32>,
    ) -> Result<Vec<Candidate>> {
        let sql = "SELECT p.card, p.key, p.ord, p.stability, p.difficulty, p.stability_fast, p.last_review
                   FROM prompts p INDEXED BY prompts_to_study_by_deck
                   WHERE p.active = 1 AND p.studyable = 1 AND p.deck = ?1 AND p.due > ?2 AND p.last_review < ?3";
        let mut stmt = self.conn.prepare_cached(sql)?;
        let rows = stmt.query_map(params![deck, self.due_by, day_start], |r| {
            let memory = match (r.get(3)?, r.get(4)?, r.get(5)?) {
                (Some(stability), Some(difficulty), Some(stability_fast)) => {
                    Some(Memory { stability, difficulty, stability_fast })
                }
                _ => None,
            };
            Ok((
                r.get::<_, Uuid>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                memory,
                r.get::<_, i64>(6)?,
            ))
        })?;
        let mut found = Vec::new();
        for row in rows {
            let (card, key, ord, memory, last) = row?;
            let Some(memory) = memory else { continue };
            let recall = self.scheduler.recall(memory, last, date_ms);
            if under.is_some_and(|under| recall >= under) {
                continue;
            }
            #[allow(clippy::cast_possible_truncation, reason = "recall is between 0 and 1")]
            let sort = (f64::from(recall) * 1e9) as i64;
            found.push(Candidate {
                at: Place { group: AHEAD, new: false, sort, card, ord },
                prompt: PromptRef { card: CardId::from_uuid(card), key: parse_key(&key)? },
                deck,
                memory: Some((memory, last)),
            });
        }
        Ok(found)
    }

    /// A near deck's prompts, must-learn and nice-to-learn, due then new.
    fn deck(&self, deck: Uuid, rank: Group) -> Result<Vec<Candidate>> {
        let mut found = Vec::new();
        for nice in [false, true] {
            let args = vec![Value::Integer(i64::from(nice)), Value::Blob(deck.as_bytes().to_vec())];
            let group = rank | if nice { NICE } else { 0 };
            // Every deck read is a coming one, so counted; any other isn't held to a count.
            let has = self.counts.decks.get(&deck).map_or([u64::MAX; 2], |n| n[usize::from(nice)]);
            found.extend(self.both(
                "prompts_to_study_by_deck",
                "p.nice = ?1 AND p.deck = ?2",
                &args,
                group,
                has,
            )?);
        }
        Ok(found)
    }

    /// Due prompts by `index` in due order, then new ones in card order,
    /// each matching `filter` over `args`, up to the limit each. An order by
    /// recall reads every due prompt, as it sorts them all. `has` is how many
    /// of each match, so a read stops at the last (and one with none is
    /// skipped) rather than scanning on to the range's end.
    fn both(
        &self,
        index: &str,
        filter: &str,
        args: &[Value],
        group: Group,
        has: [u64; 2],
    ) -> Result<Vec<Candidate>> {
        let mut found = Vec::new();
        for new in [false, true] {
            let limit = match (new, self.order) {
                (true, _) => self.limits.1,
                (false, Order::MostOverdue) => self.limits.0,
                (false, _) => u64::MAX,
            }
            .min(has[usize::from(new)]);
            if limit == 0 {
                continue;
            }
            let mut args = args.to_vec();
            let due = due_clause(new, self.due_by, &mut args);
            args.push(Value::Integer(i64::try_from(limit).unwrap_or(i64::MAX)));
            let order = if new { "p.card, p.ord" } else { "p.due, p.card, p.ord" };
            let sql = format!(
                "SELECT {} FROM prompts p INDEXED BY {index}
                 WHERE p.active = 1 AND p.studyable = 1 AND {filter} AND {due} ORDER BY {order} LIMIT ?{}",
                if new { NEW_COLUMNS } else { CANDIDATE_COLUMNS },
                args.len()
            );
            let mut stmt = self.conn.prepare_cached(&sql)?;
            let recall = Some((self.scheduler, self.order, self.due_by));
            let rows = stmt.query_map(params_from_iter(args), |r| candidate(r, group, new, recall))?;
            for row in rows {
                found.push(row??);
            }
        }
        Ok(found)
    }
}

/// Placeholders for `decks`, added to `args`; `None` for none.
pub(super) fn list(decks: impl Iterator<Item = Uuid>, args: &mut Vec<Value>) -> Option<String> {
    let mut marks = Vec::new();
    for deck in decks {
        args.push(Value::Blob(deck.as_bytes().to_vec()));
        marks.push(format!("?{}", args.len()));
    }
    (!marks.is_empty()).then(|| marks.join(", "))
}
