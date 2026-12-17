// SPDX-License-Identifier: AGPL-3.0-or-later
//! Settings that sync (decision 61): each is one JSON value under a name,
//! the later change winning on every device. A name this Kata doesn't know
//! is kept and ignored; a known one whose value doesn't read (from a newer
//! or broken build) reads as its default.

use std::str::FromStr;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::date::LocalDate;
use crate::error::{CoreError, Result};

/// The daily times on offer, in minutes (decision 56); none is no limit.
pub const DAILY_MINUTES: [u32; 7] = [5, 10, 15, 20, 30, 45, 60];

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Setting {
    /// One of `DAILY_MINUTES`, or `null` for no limit.
    DailyMinutes,
    /// The easy weekdays, 1 Monday to 7 Sunday.
    EasyDays,
    /// `[{ "from": "YYYY-MM-DD", "to": "YYYY-MM-DD" }]`, `from` not after `to`.
    Holidays,
    /// New cards a day when no daily time is set, 0 to 1,000.
    NewPerDay,
    /// Days before a holiday its due cards are offered early, 0 to 14.
    EarlyDays,
    /// Current topics' share of the daily time, in percent.
    CurrentShare,
    /// Days a card counts as current once added, 1 to 365.
    CurrentDays,
    /// Days before an assessment its deck's cards come first, 0 to 60.
    NearDays,
    /// The last days before an assessment, kept for review (decision 96), 0
    /// to 14: its deck's new cards are spread over the days before them.
    FinalDays,
    /// What those last days offer besides what's due: `"likely_forget"` or
    /// `"every_card"` (decision 96).
    FinalCards,
    /// How cards from assistants arrive: `"drafts"` or `"straight"` (decision 67).
    AssistantCards,
    /// How cards from other apps arrive: `"straight"` or `"drafts"` (decision 67).
    ToolCards,
}

impl Setting {
    pub const ALL: [Self; 12] = [
        Self::DailyMinutes,
        Self::EasyDays,
        Self::Holidays,
        Self::NewPerDay,
        Self::EarlyDays,
        Self::CurrentShare,
        Self::CurrentDays,
        Self::NearDays,
        Self::FinalDays,
        Self::FinalCards,
        Self::AssistantCards,
        Self::ToolCards,
    ];

    /// The name it syncs under.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::DailyMinutes => "daily_minutes",
            Self::EasyDays => "easy_days",
            Self::Holidays => "holidays",
            Self::NewPerDay => "new_per_day",
            Self::EarlyDays => "early_days",
            Self::CurrentShare => "current_share",
            Self::CurrentDays => "current_days",
            Self::NearDays => "near_days",
            Self::FinalDays => "final_days",
            Self::FinalCards => "final_cards",
            Self::AssistantCards => "assistant_cards",
            Self::ToolCards => "tool_cards",
        }
    }
}

impl FromStr for Setting {
    type Err = CoreError;

    fn from_str(name: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|s| s.name() == name)
            .ok_or_else(|| CoreError::InvalidInput(format!("no setting is named {name:?}")))
    }
}

/// Days off, `from` to `to` inclusive.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Holiday {
    pub from: LocalDate,
    pub to: LocalDate,
}

/// What an assessment's last days offer besides what's due, weakest first.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FinalCards {
    /// The deck's seen cards likely forgotten by the date's morning.
    LikelyForget,
    /// Every seen card in the deck.
    EveryCard,
}

impl FinalCards {
    const fn name(self) -> &'static str {
        match self {
            Self::LikelyForget => "likely_forget",
            Self::EveryCard => "every_card",
        }
    }
}

/// How cards another app writes arrive (decision 67).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Arrival {
    /// As drafts, studied once kept; an edit is a suggested change.
    Drafts,
    /// As ordinary cards; an edit is made at once.
    Straight,
}

impl Arrival {
    /// As the setting stores it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Drafts => "drafts",
            Self::Straight => "straight",
        }
    }

    fn read(json: &Value) -> Option<Self> {
        [Self::Drafts, Self::Straight].into_iter().find(|a| json.as_str() == Some(a.name()))
    }
}

/// What the workload settings say, each its default until set.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Workload {
    /// `None` is no limit.
    pub daily_minutes: Option<u32>,
    /// Sorted, each once.
    pub easy_days: Vec<u8>,
    /// Sorted, each once.
    pub holidays: Vec<Holiday>,
    pub new_per_day: u32,
    pub early_days: u32,
    pub current_share: u32,
    pub current_days: u32,
    pub near_days: u32,
    pub final_days: u32,
    pub final_cards: FinalCards,
    pub assistant_cards: Arrival,
    pub tool_cards: Arrival,
}

impl Default for Workload {
    fn default() -> Self {
        Self {
            daily_minutes: None,
            easy_days: Vec::new(),
            holidays: Vec::new(),
            new_per_day: 20,
            early_days: 2,
            current_share: 50,
            current_days: 14,
            near_days: 5,
            final_days: 2,
            final_cards: FinalCards::LikelyForget,
            assistant_cards: Arrival::Drafts,
            tool_cards: Arrival::Straight,
        }
    }
}

impl Workload {
    /// The settings stored, by name: names this Kata doesn't know are
    /// ignored, and a value that doesn't read leaves its default.
    pub(crate) fn from_stored(rows: impl IntoIterator<Item = (String, String)>) -> Self {
        let mut workload = Self::default();
        for (name, value) in rows {
            if let Ok(setting) = name.parse::<Setting>() {
                // A bad value from elsewhere is ignored, not an error.
                let _ = workload.set(setting, &value);
            }
        }
        workload
    }

    /// Reads `value` into the setting.
    fn set(&mut self, setting: Setting, value: &str) -> Result<()> {
        let json: Value = serde_json::from_str(value).map_err(|_| refused(setting, value))?;
        match setting {
            Setting::DailyMinutes => {
                self.daily_minutes = match json {
                    Value::Null => None,
                    json => Some(
                        count(&json)
                            .filter(|m| DAILY_MINUTES.contains(m))
                            .ok_or_else(|| refused(setting, value))?,
                    ),
                };
            }
            Setting::EasyDays => {
                let days = json.as_array().ok_or_else(|| refused(setting, value))?;
                let mut days = days
                    .iter()
                    .map(|d| count(d).filter(|d| (1..=7).contains(d)).and_then(|d| u8::try_from(d).ok()))
                    .collect::<Option<Vec<u8>>>()
                    .ok_or_else(|| refused(setting, value))?;
                days.sort_unstable();
                days.dedup();
                self.easy_days = days;
            }
            Setting::Holidays => {
                let mut holidays: Vec<Holiday> =
                    serde_json::from_value(json).map_err(|_| refused(setting, value))?;
                if holidays.iter().any(|h| h.from > h.to) {
                    return Err(refused(setting, value));
                }
                holidays.sort_unstable();
                holidays.dedup();
                self.holidays = holidays;
            }
            Setting::NewPerDay => self.new_per_day = whole(setting, value, &json, 0..=1_000)?,
            Setting::EarlyDays => self.early_days = whole(setting, value, &json, 0..=14)?,
            Setting::CurrentShare => self.current_share = whole(setting, value, &json, 0..=100)?,
            Setting::CurrentDays => self.current_days = whole(setting, value, &json, 1..=365)?,
            Setting::NearDays => self.near_days = whole(setting, value, &json, 0..=60)?,
            Setting::FinalDays => self.final_days = whole(setting, value, &json, 0..=14)?,
            Setting::FinalCards => {
                self.final_cards = [FinalCards::LikelyForget, FinalCards::EveryCard]
                    .into_iter()
                    .find(|c| json.as_str() == Some(c.name()))
                    .ok_or_else(|| refused(setting, value))?;
            }
            Setting::AssistantCards => {
                self.assistant_cards = Arrival::read(&json).ok_or_else(|| refused(setting, value))?;
            }
            Setting::ToolCards => {
                self.tool_cards = Arrival::read(&json).ok_or_else(|| refused(setting, value))?;
            }
        }
        Ok(())
    }

    /// The setting's value as stored: one form for each meaning, so an
    /// unchanged setting writes nothing.
    fn stored(&self, setting: Setting) -> Result<String> {
        Ok(match setting {
            Setting::DailyMinutes => serde_json::to_string(&self.daily_minutes)?,
            Setting::EasyDays => serde_json::to_string(&self.easy_days)?,
            Setting::Holidays => serde_json::to_string(&self.holidays)?,
            Setting::NewPerDay => self.new_per_day.to_string(),
            Setting::EarlyDays => self.early_days.to_string(),
            Setting::CurrentShare => self.current_share.to_string(),
            Setting::CurrentDays => self.current_days.to_string(),
            Setting::NearDays => self.near_days.to_string(),
            Setting::FinalDays => self.final_days.to_string(),
            Setting::FinalCards => serde_json::to_string(self.final_cards.name())?,
            Setting::AssistantCards => serde_json::to_string(self.assistant_cards.name())?,
            Setting::ToolCards => serde_json::to_string(self.tool_cards.name())?,
        })
    }
}

/// `value` checked for `setting` and written in its one form.
///
/// # Errors
/// `InvalidInput` for a value the setting can't hold.
/// `setting`'s value before it is set, as stored.
pub(crate) fn default_stored(setting: Setting) -> Result<String> {
    Workload::default().stored(setting)
}

pub(crate) fn normalised(setting: Setting, value: &str) -> Result<String> {
    let mut workload = Workload::default();
    workload.set(setting, value)?;
    workload.stored(setting)
}

/// A whole number from 0, written without a fraction or exponent.
fn count(json: &Value) -> Option<u32> {
    json.as_u64().and_then(|n| u32::try_from(n).ok())
}

/// A count setting's value, within `range`.
fn whole(setting: Setting, value: &str, json: &Value, range: std::ops::RangeInclusive<u32>) -> Result<u32> {
    count(json).filter(|n| range.contains(n)).ok_or_else(|| refused(setting, value))
}

fn refused(setting: Setting, value: &str) -> CoreError {
    CoreError::InvalidInput(format!("{value:?} is not a value for {}", setting.name()))
}
