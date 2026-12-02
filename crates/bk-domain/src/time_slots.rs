//! Official HUST `Kíp` / `Tiết` / `HHMM-HHMM` Time-Slot & Half-Open Interval Utilities.
//!
//! Uses `time` crate exclusively (never `chrono`). All intervals follow half-open `[start_min, end_min)`
//! semantics matching PostgreSQL `TSTZRANGE '[start, end)'`.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::Weekday;
use utoipa::ToSchema;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum TimeSlotError {
    #[error("invalid HHMM-HHMM time range '{0}'")]
    InvalidTimeRange(String),
    #[error("inverted or empty time range: start={start_min}, end={end_min}")]
    EmptyOrInvertedRange { start_min: i16, end_min: i16 },
    #[error("invalid HUST period number {0}: expected 1..=15")]
    InvalidPeriod(u8),
    #[error("invalid weeks expression '{0}'")]
    InvalidWeeksExpr(String),
}

/// Official HUST academic shift (`Kíp`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum HustShift {
    Morning,
    Afternoon,
    Evening,
}

impl HustShift {
    #[must_use]
    pub const fn vi_label(self) -> &'static str {
        match self {
            Self::Morning => "Sáng",
            Self::Afternoon => "Chiều",
            Self::Evening => "Tối",
        }
    }

    #[must_use]
    pub const fn minute_bounds(self) -> MinuteRange {
        match self {
            Self::Morning => MinuteRange {
                start_min: 6 * 60 + 45, // 06:45
                end_min: 11 * 60 + 45,  // 11:45
            },
            Self::Afternoon => MinuteRange {
                start_min: 12 * 60 + 30, // 12:30
                end_min: 17 * 60 + 30,   // 17:30
            },
            Self::Evening => MinuteRange {
                start_min: 17 * 60 + 45, // 17:45
                end_min: 21 * 60 + 30,   // 21:30
            },
        }
    }
}

/// Half-open minute-of-day interval `[start_min, end_min)` in `0..=1440`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ToSchema,
)]
pub struct MinuteRange {
    pub start_min: i16,
    pub end_min: i16,
}

impl MinuteRange {
    pub fn new(start_min: i16, end_min: i16) -> Result<Self, TimeSlotError> {
        if !(0..1440).contains(&start_min) || !(1..=1440).contains(&end_min) || end_min <= start_min
        {
            return Err(TimeSlotError::EmptyOrInvertedRange { start_min, end_min });
        }
        Ok(Self { start_min, end_min })
    }

    #[must_use]
    pub const fn duration_minutes(self) -> i16 {
        self.end_min - self.start_min
    }

    /// Strict half-open overlap test: `[a.start, a.end) ∩ [b.start, b.end) ≠ ∅`.
    /// Edge-touching intervals `[405, 550)` and `[550, 650)` do NOT overlap.
    #[must_use]
    pub const fn overlaps(self, other: Self) -> bool {
        self.start_min < other.end_min && other.start_min < self.end_min
    }

    #[must_use]
    pub const fn contains_minute(self, minute: i16) -> bool {
        minute >= self.start_min && minute < self.end_min
    }

    #[must_use]
    pub fn format_hhmm_colon(self) -> String {
        format!(
            "{}–{}",
            format_minutes(self.start_min),
            format_minutes(self.end_min)
        )
    }
}

/// Official HUST 15-period (`Tiết`) timetable lookup table (minutes since midnight).
pub const HUST_PERIODS: [(u8, i16, i16); 15] = [
    (1, 6 * 60 + 45, 7 * 60 + 30),    // 06:45 - 07:30
    (2, 7 * 60 + 30, 8 * 60 + 15),    // 07:30 - 08:15
    (3, 8 * 60 + 25, 9 * 60 + 10),    // 08:25 - 09:10
    (4, 9 * 60 + 20, 10 * 60 + 5),    // 09:20 - 10:05
    (5, 10 * 60 + 15, 11 * 60),       // 10:15 - 11:00
    (6, 11 * 60, 11 * 60 + 45),       // 11:00 - 11:45
    (7, 12 * 60 + 30, 13 * 60 + 15),  // 12:30 - 13:15
    (8, 13 * 60 + 15, 14 * 60),       // 13:15 - 14:00
    (9, 14 * 60 + 10, 14 * 60 + 55),  // 14:10 - 14:55
    (10, 15 * 60 + 5, 15 * 60 + 50),  // 15:05 - 15:50
    (11, 16 * 60, 16 * 60 + 45),      // 16:00 - 16:45
    (12, 16 * 60 + 45, 17 * 60 + 30), // 16:45 - 17:30
    (13, 17 * 60 + 45, 18 * 60 + 30), // 17:45 - 18:30
    (14, 18 * 60 + 30, 19 * 60 + 15), // 18:30 - 19:15
    (15, 19 * 60 + 25, 20 * 60 + 10), // 19:25 - 20:10
];

/// Resolves a HUST period range `(start_period..=end_period)` into exact minutes.
pub fn period_range_to_minutes(
    start_period: u8,
    end_period: u8,
) -> Result<MinuteRange, TimeSlotError> {
    if !(1..=15).contains(&start_period) {
        return Err(TimeSlotError::InvalidPeriod(start_period));
    }
    if !(1..=15).contains(&end_period) || end_period < start_period {
        return Err(TimeSlotError::InvalidPeriod(end_period));
    }
    let start_min = HUST_PERIODS[(start_period - 1) as usize].1;
    let end_min = HUST_PERIODS[(end_period - 1) as usize].2;
    MinuteRange::new(start_min, end_min)
}

/// Parses HUST TKB time strings like `"0645-0910"`, `"06:45-09:10"`, or `"1800-2000"`.
pub fn parse_hhmm_range(raw: &str) -> Result<MinuteRange, TimeSlotError> {
    let cleaned = raw.trim().replace(['–', '—', ' '], "-");
    let parts: Vec<&str> = cleaned.split('-').filter(|p| !p.is_empty()).collect();
    if parts.len() != 2 {
        return Err(TimeSlotError::InvalidTimeRange(raw.to_owned()));
    }
    let start_min = parse_single_hhmm(parts[0])
        .ok_or_else(|| TimeSlotError::InvalidTimeRange(raw.to_owned()))?;
    let end_min = parse_single_hhmm(parts[1])
        .ok_or_else(|| TimeSlotError::InvalidTimeRange(raw.to_owned()))?;
    MinuteRange::new(start_min, end_min)
}

fn parse_single_hhmm(token: &str) -> Option<i16> {
    let digits: String = token.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() != 4 {
        return None;
    }
    let hh: i16 = digits[0..2].parse().ok()?;
    let mm: i16 = digits[2..4].parse().ok()?;
    if !(0..=24).contains(&hh) || !(0..=59).contains(&mm) || (hh == 24 && mm > 0) {
        return None;
    }
    Some(hh * 60 + mm)
}

/// Formats minute-of-day as `"HH:MM"` (e.g. `405 -> "06:45"`).
#[must_use]
pub fn format_minutes(min: i16) -> String {
    let clamped = min.clamp(0, 1440);
    format!("{:02}:{:02}", clamped / 60, clamped % 60)
}

/// Infers canonical HUST shift from `start_min` (correctly classifies `1800-2000` as `Evening`!).
#[must_use]
pub const fn infer_shift(start_min: i16) -> HustShift {
    if start_min < 12 * 60 {
        HustShift::Morning
    } else if start_min < 17 * 60 + 30 {
        HustShift::Afternoon
    } else {
        HustShift::Evening
    }
}

/// Expands HUST TKB week strings (e.g. `"2-9,11-18"` or dot-typo `"11.13"`) into a sorted deduplicated vector.
pub fn parse_weeks_expr(raw: &str) -> Result<Vec<i16>, TimeSlotError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let mut weeks = Vec::new();
    for part in trimmed.split([',', ';']) {
        let token = part.trim().replace('.', "-");
        if token.is_empty() {
            continue;
        }
        if let Some((a, b)) = token.split_once('-') {
            let start: i16 = a
                .trim()
                .parse()
                .map_err(|_| TimeSlotError::InvalidWeeksExpr(raw.to_owned()))?;
            let end: i16 = b
                .trim()
                .parse()
                .map_err(|_| TimeSlotError::InvalidWeeksExpr(raw.to_owned()))?;
            if start < 1 || end > 53 || end < start {
                return Err(TimeSlotError::InvalidWeeksExpr(raw.to_owned()));
            }
            for w in start..=end {
                weeks.push(w);
            }
        } else {
            let w: i16 = token
                .parse()
                .map_err(|_| TimeSlotError::InvalidWeeksExpr(raw.to_owned()))?;
            if !(1..=53).contains(&w) {
                return Err(TimeSlotError::InvalidWeeksExpr(raw.to_owned()));
            }
            weeks.push(w);
        }
    }
    weeks.sort_unstable();
    weeks.dedup();
    Ok(weeks)
}

/// Returns true iff two week arrays share at least one active academic week.
#[must_use]
pub fn weeks_overlap(a: &[i16], b: &[i16]) -> bool {
    a.iter().any(|w| b.contains(w))
}

/// Computes all free sub-intervals inside `window` given a slice of occupied intervals.
#[must_use]
pub fn free_gaps(occupied: &[MinuteRange], window: MinuteRange) -> Vec<MinuteRange> {
    let mut clipped: Vec<MinuteRange> = occupied
        .iter()
        .filter_map(|r| {
            let s = r.start_min.max(window.start_min);
            let e = r.end_min.min(window.end_min);
            if e > s {
                Some(MinuteRange {
                    start_min: s,
                    end_min: e,
                })
            } else {
                None
            }
        })
        .collect();
    clipped.sort_unstable();

    let mut gaps = Vec::new();
    let mut cursor = window.start_min;
    for r in clipped {
        if r.start_min > cursor {
            gaps.push(MinuteRange {
                start_min: cursor,
                end_min: r.start_min,
            });
        }
        cursor = cursor.max(r.end_min);
    }
    if cursor < window.end_min {
        gaps.push(MinuteRange {
            start_min: cursor,
            end_min: window.end_min,
        });
    }
    gaps
}

/// Returns the earliest occupied interval starting at or after `at_min` (used for `"Trống đến HH:MM"` badges).
#[must_use]
pub fn next_occupied_after(occupied: &[MinuteRange], at_min: i16) -> Option<MinuteRange> {
    occupied
        .iter()
        .copied()
        .filter(|r| r.start_min >= at_min)
        .min_by_key(|r| (r.start_min, r.end_min))
}

/// Returns true if an activity occurs after 18:00 ICT or on Saturday/Sunday (`hust_dow` 7 or 8).
#[must_use]
pub const fn is_after_hours(range: MinuteRange, hust_dow: i16) -> bool {
    hust_dow >= 7 || range.start_min >= 18 * 60 || range.end_min > 18 * 60
}

/// Converts `time::Weekday` into HUST Vietnamese day-of-week (`Thứ 2 = 2 .. Thứ 7 = 7, CN = 8`).
#[must_use]
pub const fn weekday_to_hust_dow(wd: Weekday) -> i16 {
    match wd {
        Weekday::Monday => 2,
        Weekday::Tuesday => 3,
        Weekday::Wednesday => 4,
        Weekday::Thursday => 5,
        Weekday::Friday => 6,
        Weekday::Saturday => 7,
        Weekday::Sunday => 8,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hhmm_and_fixes_evening_shift() {
        let morning = parse_hhmm_range("0645-0910").unwrap();
        assert_eq!(morning.start_min, 405);
        assert_eq!(morning.end_min, 550);
        assert_eq!(infer_shift(morning.start_min), HustShift::Morning);

        let evening = parse_hhmm_range("1800-2000").unwrap();
        assert_eq!(infer_shift(evening.start_min), HustShift::Evening);
        assert!(is_after_hours(evening, 4));
    }

    #[test]
    fn half_open_edge_touching_intervals_do_not_overlap() {
        let slot1 = parse_hhmm_range("0645-0910").unwrap();
        let slot2 = parse_hhmm_range("0910-1145").unwrap();
        let slot3 = parse_hhmm_range("0825-1005").unwrap();
        assert!(!slot1.overlaps(slot2));
        assert!(slot1.overlaps(slot3));
    }

    #[test]
    fn expands_weeks_including_dot_typo() {
        let w = parse_weeks_expr("2-4, 11.13, 15").unwrap();
        assert_eq!(w, vec![2, 3, 4, 11, 12, 13, 15]);
        assert!(weeks_overlap(&w, &[12, 20]));
        assert!(!weeks_overlap(&w, &[5, 6, 7]));
    }

    #[test]
    fn computes_free_gaps_and_next_occupied() {
        let window = parse_hhmm_range("0645-1730").unwrap();
        let occupied = vec![
            parse_hhmm_range("0645-0910").unwrap(),
            parse_hhmm_range("1230-1505").unwrap(),
        ];
        let gaps = free_gaps(&occupied, window);
        assert_eq!(gaps.len(), 2);
        assert_eq!(gaps[0], parse_hhmm_range("0910-1230").unwrap());
        assert_eq!(gaps[1], parse_hhmm_range("1505-1730").unwrap());
        assert_eq!(
            next_occupied_after(&occupied, 555),
            Some(parse_hhmm_range("1230-1505").unwrap())
        );
    }

    #[test]
    fn period_lookup_matches_hust_schedule() {
        let p1_3 = period_range_to_minutes(1, 3).unwrap();
        assert_eq!(p1_3.format_hhmm_colon(), "06:45–09:10");
        assert_eq!(weekday_to_hust_dow(Weekday::Monday), 2);
        assert_eq!(weekday_to_hust_dow(Weekday::Sunday), 8);
    }
}
