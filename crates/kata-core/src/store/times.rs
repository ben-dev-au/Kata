// SPDX-License-Identifier: AGPL-3.0-or-later
//! How long answers take, for fitting a day's prompts into its time.

use std::collections::{BTreeMap, HashMap};

use rusqlite::Connection;
use uuid::Uuid;

use super::Library;
use super::apply::NOT_RETRACTED;
use crate::error::Result;
use crate::model::Grade;

/// The time one prompt is expected to take, in milliseconds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct AnswerTimes {
    /// A prompt answered before.
    pub seen_ms: u32,
    /// A prompt never answered.
    pub new_ms: u32,
}

/// Each answer counts as 2 s at least, so a slip can't pull the estimate
/// down far.
pub(super) const SHORTEST_MS: u32 = 2_000;
/// An answer is distracted (decision 108) when it is over a minute and over
/// five times the usual answer: the app left open, not a slow answer. It is
/// left out of the mean, and counts as a usual answer in the day's time
/// used. Slow but real answers, such as long proofs, count in full.
const DISTRACTED_OVER_MS: u32 = 60_000;
const DISTRACTED_OVER_USUAL: u64 = 5;
/// A guessed Again time is a minute at most: with too few of the person's
/// own Again answers to go on, a scaled guess shouldn't price an answer
/// past where the distracted rule starts.
const GUESSED_AGAIN_MOST_MS: u32 = 60_000;

/// An answer's time, 2 s at least.
pub(super) fn floored_ms(duration_ms: i64) -> u32 {
    u32::try_from(duration_ms.max(SHORTEST_MS.into())).unwrap_or(u32::MAX)
}

/// Whether an answer is long enough that it may be distracted, whatever
/// the usual answer: only then is the usual answer needed to count it.
pub(super) fn may_be_distracted(duration_ms: i64) -> bool {
    duration_ms > i64::from(DISTRACTED_OVER_MS)
}

/// Whether an answer of `ms` is distracted, beside a usual answer of `usual`.
fn distracted(ms: u32, usual: u32) -> bool {
    ms > DISTRACTED_OVER_MS && u64::from(ms) > DISTRACTED_OVER_USUAL * u64::from(usual)
}

/// The usual answers that judge the day's answers: seen prompts' by the
/// seen set, first answers by the new set.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Usual {
    pub(super) seen_ms: u32,
    pub(super) new_ms: u32,
}

impl Usual {
    /// An answer's time in the day's time used: its own, 2 s at least, or
    /// the usual answer of its kind if it is distracted.
    pub(super) fn used_ms(self, duration_ms: i64, first: bool) -> u32 {
        let usual = if first { self.new_ms } else { self.seen_ms };
        let ms = floored_ms(duration_ms);
        if distracted(ms, usual) { usual } else { ms }
    }
}
/// The least and most weight everyone's answers in a set carry beside a
/// deck's own, counted as answers (decision 110). With decks answered at
/// about 8 s and 30 s, a full day's expected overrun (p90) fell from about
/// 40% with one set of times to 12 to 15% at 5; where decks don't differ,
/// 500 is as good as one set.
const DECK_PRIOR: (u64, u64) = (5, 500);

/// Decks with at least this many answers in a set tell how much decks
/// differ; with fewer than two such decks, every deck takes everyone's.
const DECK_ENOUGH: usize = 5;

/// Seen prompts: the last 500 answers, once there are 50; 10 s until then.
const SEEN: (u32, usize, u32) = (500, 50, 10_000);
/// New prompts: the last 100 first answers, once there are 20; 25 s until then.
const NEW: (u32, usize, u32) = (100, 20, 25_000);
/// Again answers: those among the seen prompts' last 500, once there are 20.
const AGAIN_ENOUGH: usize = 20;
/// Until then, an Again answer takes the remembered answers' time scaled by
/// how much longer Again answers to reviews take than Good ones in the
/// default costs of the FSRS simulator (fsrs-rs 7.0.0,
/// `SimulatorConfig::default`, `state_rating_costs`): 19.38 s against
/// 12.38 s.
const AGAIN_OVER_GOOD: (u32, u32) = (1938, 1238);

/// Answer times with the remembered and the Again answers' own, for pricing
/// each due prompt by its chance of recall.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Times {
    pub(super) answers: AnswerTimes,
    /// The mean answer among the seen prompts' answers but Again ones:
    /// what a remembered prompt takes. The seen mean holds Again answers
    /// too, so pricing the remembered share at it would count their extra
    /// time twice.
    pub(super) remembered_ms: u32,
    /// The mean Again answer among the seen prompts' answers.
    pub(super) again_ms: u32,
    /// The usual answers, for the day's time used.
    pub(super) usual: Usual,
}

impl Library {
    /// The mean of recent answers' times, all devices', leaving out any
    /// undone: answers to prompts seen before, and prompts' first answers.
    ///
    /// # Errors
    /// Database errors.
    pub fn answer_times(&self) -> Result<AnswerTimes> {
        answer_times_of(&self.conn)
    }
}

/// What one answer is expected to take, in ms: a new prompt's the new
/// prompts' time; a due prompt's the remembered answers' time, but for the
/// share of its answers expected forgotten, which takes the Again answers'
/// time. Today's offer and the catching-up estimate both price answers so.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Costs {
    pub(super) seen: f64,
    pub(super) again: f64,
    pub(super) new: f64,
}

impl Costs {
    pub(super) fn of(times: Times) -> Self {
        let ms = |t: u32| f64::from(t.max(1));
        Self { seen: ms(times.remembered_ms), again: ms(times.again_ms), new: ms(times.answers.new_ms) }
    }

    /// A due prompt `forgotten` (0 to 1) of whose answers are expected
    /// forgotten: with a chance of recall R, 1 minus R.
    pub(super) fn due(self, forgotten: f64) -> f64 {
        self.seen + forgotten.clamp(0.0, 1.0) * (self.again - self.seen)
    }

    /// The fewest ms any due prompt can take.
    pub(super) fn least_due(self) -> f64 {
        self.seen.min(self.again)
    }
}

/// [`Library::answer_times`], read through `conn`.
pub(super) fn answer_times_of(conn: &Connection) -> Result<AnswerTimes> {
    Ok(read_times(conn, false)?.overall.answers)
}

/// Answer times overall, and each deck's: its own recent answers blended
/// with everyone's (decision 110).
pub(super) struct DeckTimes {
    pub(super) overall: Times,
    decks: HashMap<Uuid, Times>,
}

impl DeckTimes {
    /// `deck`'s times: everyone's for a deck with no recent answers.
    pub(super) fn of(&self, deck: Uuid) -> Times {
        self.decks.get(&deck).copied().unwrap_or(self.overall)
    }

    /// Everyone's times and every deck's.
    pub(super) fn all(&self) -> impl Iterator<Item = Times> + '_ {
        std::iter::once(self.overall).chain(self.decks.values().copied())
    }
}

/// One recent answer: its time, its grade and its prompt's deck.
type Row = (u32, i64, Option<Uuid>);

/// [`answer_times_of`] with the Again answers' time, and each deck's: one
/// read of recent answers, each with its prompt's deck.
pub(super) fn times_of(conn: &Connection) -> Result<DeckTimes> {
    read_times(conn, true)
}

/// Recent answers' times: each deck's too if `by_deck`, which looks up
/// each answer's deck, or else everyone's alone.
fn read_times(conn: &Connection, by_deck: bool) -> Result<DeckTimes> {
    let (deck, join) = if by_deck {
        ("p.deck", "LEFT JOIN prompts p ON p.card = r.card AND p.key = r.key")
    } else {
        ("NULL", "")
    };
    let seen = recent_times(
        conn,
        &format!(
            "SELECT r.duration, r.grade, {deck} FROM reviews r INDEXED BY reviews_by_time {join}
             WHERE r.first = 0 AND {NOT_RETRACTED}"
        ),
        SEEN.0,
    )?;
    let new = recent_times(
        conn,
        &format!(
            "SELECT r.duration, r.grade, {deck} FROM reviews r INDEXED BY first_answers {join}
             WHERE r.first = 1"
        ),
        NEW.0,
    )?;
    Ok(deck_times_from(&seen, &new))
}

/// A set of answers' mean time and its usual answer, which judges them
/// distracted.
#[derive(Clone, Copy, Debug)]
struct Set {
    mean: u32,
    usual: u32,
    /// Measured from enough answers, not the default.
    measured: bool,
}

impl Set {
    /// A set measured on its own: its usual answer and mean, or `default`
    /// for each with fewer than `enough`.
    fn of(times: &[u32], enough: usize, default: u32) -> Self {
        Self {
            mean: estimate(times, enough, default),
            usual: usual(times, enough, default),
            measured: !times.is_empty() && times.len() >= enough,
        }
    }

    /// A deck's share of a set, `all` being everyone's, measured as if
    /// `prior` of everyone's answers were among its n own. Its usual answer
    /// is the middle one of its own and `prior` at everyone's usual, so one
    /// stray answer in a deck with few can't set the usual that judges it.
    /// Its answers but distracted ones (judged by that usual) give its
    /// mean, weighted n / (n + prior) beside everyone's; a distracted
    /// answer still counts in n, as it counts toward `enough`. Until
    /// everyone's set has enough answers to be measured, its default stands
    /// for every deck too.
    fn blended(times: &[u32], all: Self, prior: u64) -> Self {
        let n = u64::try_from(times.len()).unwrap_or(u64::MAX);
        if n == 0 || !all.measured {
            return all;
        }
        let mut own = times.to_vec();
        own.sort_unstable();
        let usual = middle_with(&own, all.usual, usize::try_from(prior).unwrap_or(usize::MAX));
        let (sum, count) = times
            .iter()
            .filter(|&&t| !distracted(t, usual))
            .fold((0_u64, 0_u64), |(sum, count), &t| (sum + u64::from(t), count + 1));
        let mean = (n * sum).checked_div(count).map_or(all.mean, |own| {
            u32::try_from((own + prior * u64::from(all.mean)) / (n + prior)).unwrap_or(u32::MAX)
        });
        Self { mean, usual, measured: true }
    }
}

/// The middle answer (the lower of two) of `own`, sorted, with `k` more at
/// `at` among them.
fn middle_with(own: &[u32], at: u32, k: usize) -> u32 {
    let middle = (own.len().saturating_add(k) - 1) / 2;
    let below = own.partition_point(|&t| t < at);
    let upto = own.partition_point(|&t| t <= at);
    if middle < below {
        own[middle]
    } else if middle < upto.saturating_add(k) {
        at
    } else {
        own[middle - k]
    }
}

/// The weight everyone's answers in a set carry beside each deck's own,
/// counted as answers: credibility weighting. Two things are measured over
/// the decks with two answers or more, leaving out answers distracted by
/// the deck's own middle one:
/// - how much a deck's answers vary about its own mean (s squared, pooled
///   over the decks);
/// - how much decks really differ: the variance of their means, less the
///   part their own answers' spread gives on its own (s squared over each
///   deck's count, on average). This is tau squared, at least 0.
///
/// The weight is s squared over tau squared, held to 5 to 500. Decks that
/// differ little next to their own spread lean on everyone's; decks that
/// differ much keep their own. With fewer than two decks of five answers
/// or more there is too little to tell: `None`, and every deck takes
/// everyone's. Decks come in a fixed order, so the sums are the same
/// every time.
fn deck_prior<'a>(decks: impl Iterator<Item = &'a [u32]>) -> Option<u64> {
    let (least, most) = DECK_PRIOR;
    let mut means = Vec::new();
    let mut inverse_counts = 0.0;
    let (mut squares, mut freedom) = (0.0, 0.0);
    let mut enough = 0;
    for times in decks {
        let mut sorted = times.to_vec();
        sorted.sort_unstable();
        let Some(&middle) = sorted.get((sorted.len().max(1) - 1) / 2) else { continue };
        let kept: Vec<f64> =
            times.iter().filter(|&&t| !distracted(t, middle)).map(|&t| f64::from(t)).collect();
        if kept.len() < 2 {
            continue;
        }
        enough += usize::from(kept.len() >= DECK_ENOUGH);
        #[allow(clippy::cast_precision_loss, reason = "a few hundred answers")]
        let count = kept.len() as f64;
        let mean = kept.iter().sum::<f64>() / count;
        squares += kept.iter().map(|t| (t - mean) * (t - mean)).sum::<f64>();
        freedom += count - 1.0;
        inverse_counts += 1.0 / count;
        means.push(mean);
    }
    if enough < 2 {
        return None;
    }
    #[allow(clippy::cast_precision_loss, reason = "a few dozen decks")]
    let decks = means.len() as f64;
    let within = squares / freedom;
    let grand = means.iter().sum::<f64>() / decks;
    let between = means.iter().map(|m| (m - grand) * (m - grand)).sum::<f64>() / (decks - 1.0)
        - within * inverse_counts / decks;
    if between <= 0.0 {
        return Some(most);
    }
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "held to 5 to 500"
    )]
    let prior = (within / between).round().clamp(least as f64, most as f64) as u64;
    Some(prior)
}

/// Seen answers split into remembered and Again ones.
fn split(seen: &[(u32, i64)]) -> (Vec<u32>, Vec<u32>) {
    let again_grade = i64::from(Grade::Again.rating());
    let (again, remembered): (Vec<_>, Vec<_>) = seen.iter().partition(|&&(_, grade)| grade == again_grade);
    (remembered.into_iter().map(|&(d, _)| d).collect(), again.into_iter().map(|&(d, _)| d).collect())
}

/// The four sets everyone's times are measured from: seen, remembered,
/// Again and new. Each judges its own answers distracted.
fn sets_from(seen: &[(u32, i64)], new: &[(u32, i64)]) -> [Set; 4] {
    let (remembered, again) = split(seen);
    let durations = |times: &[(u32, i64)]| -> Vec<u32> { times.iter().map(|&(d, _)| d).collect() };
    let seen = Set::of(&durations(seen), SEEN.1, SEEN.2);
    // Until enough are remembered, the seen mean with the Again share taken
    // out stands for them, once it is measured.
    let fallback =
        if seen.measured { remembered_from(seen.mean, remembered.len(), again.len()) } else { seen.mean };
    let remembered = Set::of(&remembered, SEEN.1, fallback);
    let again = Set::of(&again, AGAIN_ENOUGH, again_from(remembered.mean));
    [seen, remembered, again, Set::of(&durations(new), NEW.1, NEW.2)]
}

/// [`Times`] from its four sets.
fn times_of_sets([seen, remembered, again, new]: [Set; 4]) -> Times {
    Times {
        answers: AnswerTimes { seen_ms: seen.mean, new_ms: new.mean },
        remembered_ms: remembered.mean,
        again_ms: again.mean,
        usual: Usual { seen_ms: seen.usual, new_ms: new.usual },
    }
}

/// [`Times`] from the seen prompts' and the new prompts' recent durations
/// and grades.
#[cfg(test)]
fn times_from(seen: &[(u32, i64)], new: &[(u32, i64)]) -> Times {
    times_of_sets(sets_from(seen, new))
}

/// [`DeckTimes`] from the seen prompts' and the new prompts' recent
/// answers, each with its prompt's deck. Each set (seen, remembered, Again
/// and new) has its own weight for everyone's answers.
fn deck_times_from(seen: &[Row], new: &[Row]) -> DeckTimes {
    let plain = |rows: &[Row]| -> Vec<(u32, i64)> { rows.iter().map(|&(d, g, _)| (d, g)).collect() };
    let all = sets_from(&plain(seen), &plain(new));
    let again_grade = i64::from(Grade::Again.rating());
    // Each deck's seen, remembered, Again and new answers, decks in order.
    let mut by_deck: BTreeMap<Uuid, [Vec<u32>; 4]> = BTreeMap::new();
    for &(d, grade, deck) in seen {
        if let Some(deck) = deck {
            let sets = by_deck.entry(deck).or_default();
            sets[0].push(d);
            sets[if grade == again_grade { 2 } else { 1 }].push(d);
        }
    }
    for &(d, _, deck) in new {
        if let Some(deck) = deck {
            by_deck.entry(deck).or_default()[3].push(d);
        }
    }
    let priors: [Option<u64>; 4] =
        std::array::from_fn(|i| deck_prior(by_deck.values().map(|sets| &sets[i][..])));
    let decks = by_deck
        .into_iter()
        .map(|(deck, own)| {
            let sets = std::array::from_fn(|i| match priors[i] {
                Some(prior) => Set::blended(&own[i], all[i], prior),
                None => all[i],
            });
            (deck, times_of_sets(sets))
        })
        .collect();
    DeckTimes { overall: times_of_sets(all), decks }
}

/// A remembered answer's time from the seen mean, with `remembered` and
/// `again` answers among the seen ones: the mean is r R + (1 - r) R x
/// 19.38 / 12.38, Again answers taking the FSRS simulator's time beside a
/// Good's, solved for R.
fn remembered_from(seen_ms: u32, remembered: usize, again: usize) -> u32 {
    let (again_over, good) = AGAIN_OVER_GOOD;
    let count = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
    let weighed = count(remembered) * u64::from(good) + count(again) * u64::from(again_over);
    if weighed == 0 {
        return seen_ms;
    }
    u32::try_from(u64::from(seen_ms) * (count(remembered) + count(again)) * u64::from(good) / weighed)
        .unwrap_or(u32::MAX)
}
/// An Again answer's time from a remembered prompt's, as the FSRS defaults
/// scale it, a minute at most.
fn again_from(remembered_ms: u32) -> u32 {
    let (again, good) = AGAIN_OVER_GOOD;
    u32::try_from(u64::from(remembered_ms) * u64::from(again) / u64::from(good))
        .map_or(GUESSED_AGAIN_MOST_MS, |ms| ms.min(GUESSED_AGAIN_MOST_MS))
}

/// The newest `limit` durations, grades and decks `select` gives, newest
/// first.
fn recent_times(conn: &Connection, select: &str, limit: u32) -> Result<Vec<Row>> {
    let sql = format!("{select} ORDER BY r.at DESC, r.device DESC, r.seq DESC LIMIT ?1");
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map([limit], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, Option<Uuid>>(2)?))
    })?;
    rows.map(|row| {
        let (d, grade, deck) = row?;
        Ok((floored_ms(d), grade, deck))
    })
    .collect()
}

/// The usual answer among `times`: the middle one (the lower of the two
/// for an even count), or `default` with fewer than `enough`, so a stray
/// long answer is judged by the default until there are enough to judge by.
fn usual(times: &[u32], enough: usize, default: u32) -> u32 {
    if times.is_empty() || times.len() < enough {
        return default;
    }
    let mut sorted = times.to_vec();
    let middle = (sorted.len() - 1) / 2;
    *sorted.select_nth_unstable(middle).1
}

/// The mean of `times` but distracted ones, rounded down, or `default`
/// with fewer than `enough`. Distracted answers still count toward
/// `enough`: they show the person has answered that often, and leaving
/// them out would let one stray answer send pricing back to the default.
/// The mean counts the time slow answers really take.
fn estimate(times: &[u32], enough: usize, default: u32) -> u32 {
    if times.is_empty() || times.len() < enough {
        return default;
    }
    let usual = usual(times, enough, default);
    let (sum, count) = times
        .iter()
        .filter(|&&t| !distracted(t, usual))
        .fold((0_u64, 0_u64), |(sum, count), &t| (sum + u64::from(t), count + 1));
    // The usual answer itself is never distracted, so count is at least 1.
    u32::try_from(sum / count.max(1)).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn again_answers_too_few_to_trust_scale_the_seen_time_as_fsrs_does() {
        assert_eq!(again_from(10_000), 15_654);
        // 50 s would scale to 78 s: a guessed Again time is a minute at most.
        assert_eq!(again_from(50_000), GUESSED_AGAIN_MOST_MS);
        assert_eq!(estimate(&[40_000; AGAIN_ENOUGH - 1], AGAIN_ENOUGH, again_from(10_000)), 15_654);
        assert_eq!(estimate(&[40_000; AGAIN_ENOUGH], AGAIN_ENOUGH, again_from(10_000)), 40_000);
    }

    /// A distracted answer is left out of the mean but counts toward the
    /// answers there are: 49 at 12 s and one at 10 minutes price at 12 s,
    /// not the 10 s default for fewer than 50.
    #[test]
    fn a_distracted_answer_still_counts_toward_enough() {
        let good = i64::from(Grade::Good.rating());
        let seen = [vec![(12_000, good); 49], vec![(600_000, good)]].concat();
        assert_eq!(times_from(&seen, &[]).answers.seen_ms, 12_000);
    }

    /// `n` first answers in `deck`, `ms` taking turns.
    fn firsts(deck: u128, n: usize, ms: &[u32]) -> Vec<Row> {
        let good = i64::from(Grade::Good.rating());
        (0..n).map(|i| (ms[i % ms.len()], good, Some(Uuid::from_u128(deck)))).collect()
    }

    /// Decks that differ no more than their own answers' spread explains
    /// keep everyone's price: two decks' 20 first answers each at 10 s and
    /// 30 s in turn, one deck's 2 s slower, are 21 s apiece overall. The
    /// 2 s between their means is less than twenty answers spread 10 s
    /// either way would give alone, so everyone's answers weigh 500 and
    /// the slower deck's price is (20 x 22 + 500 x 21) / 520 = 21.038 s,
    /// not the 21.8 s a fixed weight of 5 gives.
    #[test]
    fn decks_of_one_speed_keep_everyones_price() {
        let new = [firsts(1, 20, &[10_000, 30_000]), firsts(2, 20, &[12_000, 32_000])].concat();
        let times = deck_times_from(&[], &new);
        assert_eq!(times.overall.answers.new_ms, 21_000);
        assert_eq!(times.of(Uuid::from_u128(2)).answers.new_ms, 21_038);
    }

    /// Decks that clearly differ keep their own: 20 first answers at 5 s
    /// and 6 s in turn in one, at 40 s and 42 s in another. Their means
    /// differ far more than their spread explains, so everyone's weigh the
    /// least, 5: the slow deck's price is (20 x 41 + 5 x 23.25) / 25 =
    /// 37.45 s, where one set of times gives it 23.25 s.
    #[test]
    fn decks_that_clearly_differ_keep_their_own_price() {
        let new = [firsts(1, 20, &[5_000, 6_000]), firsts(2, 20, &[40_000, 42_000])].concat();
        let times = deck_times_from(&[], &new);
        assert_eq!(times.overall.answers.new_ms, 23_250);
        assert_eq!(times.of(Uuid::from_u128(2)).answers.new_ms, 37_450);
    }

    /// One stray hour in a deck with no other answers can't set the usual
    /// that judges it: the middle of the hour and five of everyone's 25 s
    /// usual answers is 25 s, so the hour is distracted and left out, and
    /// the deck's new time is everyone's.
    #[test]
    fn one_stray_answer_cant_set_its_own_decks_usual() {
        let good = i64::from(Grade::Good.rating());
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let mut new: Vec<Row> = vec![(25_000, good, Some(a)); 20];
        new.push((3_600_000, good, Some(b)));
        let times = deck_times_from(&[], &new).of(b);
        assert_eq!((times.usual.new_ms, times.answers.new_ms), (25_000, 25_000));
    }

    /// Ten first answers at 45 s in one deck beside everyone's 25 s
    /// (twenty answers, enough to measure): (10 x 45 + 5 x 25) / 15. Until
    /// everyone's seen answers are enough to measure (50), a deck's few
    /// stay at the 10 s default.
    #[test]
    fn a_decks_times_lean_on_everyones_until_measured() {
        let good = i64::from(Grade::Good.rating());
        let (quick, slow) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let new: Vec<Row> =
            [vec![(5_000, good, Some(quick)); 10], vec![(45_000, good, Some(slow)); 10]].concat();
        let seen: Vec<Row> = vec![(40_000, good, Some(slow)); 3];
        let times = deck_times_from(&seen, &new);
        assert_eq!(times.overall.answers.new_ms, 25_000);
        assert_eq!(times.of(slow).answers.new_ms, 38_333);
        assert_eq!(times.of(slow).remembered_ms, 10_000);
    }

    /// Half the seen answers remembered at 8 s, half Again at 30 s: the
    /// seen mean is 19 s, but a remembered prompt
    /// takes 8 s, so a prompt with a 90% chance of recall is priced at
    /// 0.9 × 8 + 0.1 × 30 = 10.2 s, not 19 + 0.1 × 11 = 20.1 s.
    #[test]
    fn the_remembered_share_is_priced_without_again_answers() {
        let again = i64::from(Grade::Again.rating());
        let good = i64::from(Grade::Good.rating());
        let seen = [vec![(8_000, good); 50], vec![(30_000, again); 50]].concat();
        let times = times_from(&seen, &[]);
        assert_eq!((times.answers.seen_ms, times.remembered_ms, times.again_ms), (19_000, 8_000, 30_000));
        let costs = Costs::of(times);
        assert!((costs.due(0.1) - 10_200.0).abs() < 1e-6, "{}", costs.due(0.1));
    }

    /// Too few remembered answers to measure, among enough seen ones: 49
    /// at 8 s and 20 Again at 40 s, a seen mean of 17,275 ms. The
    /// remembered time is taken out of it as if Again answers took the
    /// FSRS simulator's 19.38 s to a Good's 12.38 s: 17,275 x 69 x 1238 /
    /// (49 x 1238 + 20 x 1938) = 14,842 ms. The Again answers' own 40 s,
    /// priced on the forgotten share, can't move it. With 50 remembered,
    /// they are measured: 8 s.
    #[test]
    fn too_few_remembered_answers_take_the_again_share_out_of_the_seen_mean() {
        let again = i64::from(Grade::Again.rating());
        let good = i64::from(Grade::Good.rating());
        let seen = [vec![(8_000, good); 49], vec![(40_000, again); 20]].concat();
        let times = times_from(&seen, &[]);
        assert_eq!((times.answers.seen_ms, times.remembered_ms), (17_275, 14_842));
        let seen = [vec![(8_000, good); 50], vec![(40_000, again); 20]].concat();
        assert_eq!(times_from(&seen, &[]).remembered_ms, 8_000);
        // Fewer than 50 seen answers keep the default.
        let seen = [vec![(8_000, good); 20], vec![(40_000, again); 20]].concat();
        assert_eq!(times_from(&seen, &[]).remembered_ms, SEEN.2);
    }
}
