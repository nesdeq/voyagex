use alloc::format;
use alloc::string::String;

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
/// 1970-01-01 was a Thursday; Sunday is day 0 of the week.
const FIRST_WEEKDAY: i64 = 4;
pub const MONDAY: i64 = 1;

/// The days from 1970-01-01 to a date of the Gregorian calendar (Howard Hinnant, "chrono-Compatible Low-Level Date Algorithms").
pub fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let day_of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The year, month and day that lie this many days after 1970-01-01.
pub fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 { shifted_month + 3 } else { shifted_month - 9 };
    (year_of_era + era * 400 + i64::from(month <= 2), month, day)
}

/// The month a name begins like, from 1 on: its first three letters tell it.
pub fn month(name: &str) -> Option<usize> {
    let short = name.get(..3)?;
    Some(MONTHS.iter().position(|month| month[..3].eq_ignore_ascii_case(short))? + 1)
}

/// The date of a feed's `Mon, 14 Dec 2026 15:18:38 +0000`, as `2026-12-14`.
pub fn feed_date(written: &str) -> Option<String> {
    let mut words = written.split_whitespace().skip_while(|word| word.ends_with(','));
    let (day, name, year) = (words.next()?.parse::<u32>().ok()?, words.next()?, words.next()?.parse::<u32>().ok()?);
    let month = month(name)?;
    Some(format!("{year:04}-{month:02}-{day:02}"))
}

/// A day of a year by a POSIX `Mm.w.d` rule, with the time of day its clocks change at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Change {
    month: i64,
    /// 1 to 4 count from the month's start; 5 is the month's last.
    week: i64,
    /// 0 is Sunday.
    weekday: i64,
    /// Seconds after midnight on the clocks that are about to change.
    time: i64,
}

impl Change {
    /// Seconds from 1970 to the change in this year, read on the clocks that are about to change.
    fn in_year(&self, year: i64) -> i64 {
        let first = days_from_civil(year, self.month, 1);
        let to_weekday = (self.weekday - (first + FIRST_WEEKDAY)).rem_euclid(7);
        let (next_year, next_month) = if self.month == 12 { (year + 1, 1) } else { (year, self.month + 1) };
        let month_days = days_from_civil(next_year, next_month, 1) - first;
        let mut day = to_weekday + 7 * (self.week - 1);
        while day >= month_days {
            day -= 7;
        }
        (first + day) * DAY + self.time
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Daylight {
    /// Seconds east of UTC.
    offset: i64,
    start: Change,
    end: Change,
}

/// The clocks of a place: a POSIX TZ rule with its changes in the `Mm.w.d` form, as a zone file's last line gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Zone {
    /// Seconds east of UTC.
    standard: i64,
    daylight: Option<Daylight>,
}

impl Zone {
    pub const UTC: Self = Self { standard: 0, daylight: None };

    /// The zone of a rule like `CET-1CEST,M3.5.0,M10.5.0/3`; none where the rule is of another form.
    pub fn parse(rule: &str) -> Option<Self> {
        let rest = name(rule)?;
        let (west, rest) = offset(rest)?;
        if rest.is_empty() {
            return Some(Self { standard: -west, daylight: None });
        }
        let rest = name(rest)?;
        let (daylight_west, rest) = match rest.strip_prefix(',') {
            Some(_) => (west - HOUR, rest),
            None => offset(rest)?,
        };
        let mut changes = rest.strip_prefix(',')?.split(',').map(change);
        let (start, end) = (changes.next()??, changes.next()??);
        let is_whole = changes.next().is_none();
        is_whole.then_some(Self { standard: -west, daylight: Some(Daylight { offset: -daylight_west, start, end }) })
    }

    /// How many seconds the zone's clocks are ahead of UTC at a moment.
    pub fn offset(&self, utc: i64) -> i64 {
        let Some(daylight) = &self.daylight else { return self.standard };
        let (year, _, _) = civil_from_days((utc + self.standard).div_euclid(DAY));
        let start = daylight.start.in_year(year) - self.standard;
        let end = daylight.end.in_year(year) - daylight.offset;
        let is_daylight = if start < end { (start..end).contains(&utc) } else { utc >= start || utc < end };
        if is_daylight { daylight.offset } else { self.standard }
    }

    fn civil(&self, utc: i64) -> (i64, i64, i64) {
        civil_from_days((utc + self.offset(utc)).div_euclid(DAY))
    }

    /// The date the zone's clocks show at a moment, as `15 December 2026`.
    pub fn date(&self, utc: i64) -> String {
        let (year, month, day) = self.civil(utc);
        format!("{day} {} {year}", MONTHS[(month - 1) as usize])
    }

    /// The date the zone's clocks show at a moment, as `2026-12-15`.
    pub fn day(&self, utc: i64) -> String {
        let (year, month, day) = self.civil(utc);
        format!("{year:04}-{month:02}-{day:02}")
    }

    /// The time of day the zone's clocks show at a moment, as `17:41`.
    pub fn time(&self, utc: i64) -> String {
        let seconds = (utc + self.offset(utc)).rem_euclid(DAY);
        format!("{:02}:{:02}", seconds / HOUR, seconds % HOUR / MINUTE)
    }

    /// The moments at which the zone's clocks show the time of day, on the days from the one of a moment on, forward or back.
    fn moments(&self, utc: i64, hour: i64, minute: i64, step: i64) -> impl Iterator<Item = i64> {
        let today = (utc + self.offset(utc)).div_euclid(DAY);
        (0..).map(move |days| {
            let shown = (today + days * step) * DAY + hour * HOUR + minute * MINUTE;
            shown - self.offset(shown - self.offset(utc))
        })
    }

    /// The first moment after this one at which the zone's clocks show the time of day.
    pub fn next(&self, utc: i64, hour: i64, minute: i64) -> i64 {
        self.moments(utc, hour, minute, 1).find(|moment| *moment > utc).unwrap_or(utc)
    }

    /// The last moment up to this one at which the zone's clocks showed the time of day.
    pub fn last(&self, utc: i64, hour: i64, minute: i64) -> i64 {
        self.moments(utc, hour, minute, -1).find(|moment| *moment <= utc).unwrap_or(utc)
    }

    /// The last moment up to this one at which they showed it on a day of the week.
    pub fn last_on(&self, utc: i64, weekday: i64, hour: i64, minute: i64) -> i64 {
        let is_on =
            |moment: i64| ((moment + self.offset(moment)).div_euclid(DAY) + FIRST_WEEKDAY).rem_euclid(7) == weekday;
        self.moments(utc, hour, minute, -1).find(|moment| *moment <= utc && is_on(*moment)).unwrap_or(utc)
    }
}

/// What follows a zone's name: letters, or anything between `<` and `>`.
fn name(rule: &str) -> Option<&str> {
    let end = match rule.strip_prefix('<') {
        Some(quoted) => quoted.find('>')? + 2,
        None => rule.find(|character: char| !character.is_ascii_alphabetic()).unwrap_or(rule.len()),
    };
    (end >= 3).then(|| &rule[end..])
}

/// A leading `[+-]hh[:mm[:ss]]` as seconds, and what follows it.
fn offset(rule: &str) -> Option<(i64, &str)> {
    let (sign, unsigned) = match rule.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, rule.strip_prefix('+').unwrap_or(rule)),
    };
    let end =
        unsigned.find(|character: char| !character.is_ascii_digit() && character != ':').unwrap_or(unsigned.len());
    let mut parts = unsigned[..end].split(':').map(|part| part.parse::<i64>().ok());
    let hours = parts.next()??;
    let (minutes, seconds) = (parts.next().unwrap_or(Some(0))?, parts.next().unwrap_or(Some(0))?);
    Some((sign * (hours * HOUR + minutes * MINUTE + seconds), &unsigned[end..]))
}

/// A change written `Mm.w.d` or `Mm.w.d/time`; without a time the clocks change at 02:00.
fn change(text: &str) -> Option<Change> {
    const DEFAULT_TIME: i64 = 2 * HOUR;
    let (day, time) = match text.split_once('/') {
        Some((day, time)) => (day, offset(time).filter(|(_, rest)| rest.is_empty())?.0),
        None => (text, DEFAULT_TIME),
    };
    let mut parts = day.strip_prefix('M')?.split('.').map(|part| part.parse::<i64>().ok());
    let (month, week, weekday) = (parts.next()??, parts.next()??, parts.next()??);
    let is_valid = parts.next().is_none() && (1..=12).contains(&month) && (1..=5).contains(&week) && weekday < 7;
    is_valid.then_some(Change { month, week, weekday, time })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CENTRAL_EUROPE: &str = "CET-1CEST,M3.5.0,M10.5.0/3";

    fn utc(year: i64, month: i64, day: i64, hour: i64, minute: i64) -> i64 {
        days_from_civil(year, month, day) * DAY + hour * HOUR + minute * MINUTE
    }

    #[test]
    fn dates_and_days() {
        assert_eq!(days_from_civil(1970, 1, 1), 0, "the epoch");
        assert_eq!(days_from_civil(2000, 3, 1), 11_017, "the day after a leap day in a year divisible by 400");
        assert_eq!(days_from_civil(2026, 12, 15), 20_802, "1797292800 seconds is this date's midnight");
        for days in [-1, 0, 59, 11_016, 11_017, 20_802] {
            let (year, month, day) = civil_from_days(days);
            assert_eq!(days_from_civil(year, month, day), days, "{year}-{month}-{day} reads back");
        }
        assert_eq!(civil_from_days(-1), (1969, 12, 31), "the day before the epoch");
    }

    #[test]
    fn central_european_clocks() {
        let zone = Zone::parse(CENTRAL_EUROPE).expect("a rule");
        assert_eq!(zone.offset(utc(2026, 12, 15, 12, 0)), HOUR, "winter is an hour ahead");
        assert_eq!(zone.offset(utc(2026, 7, 1, 12, 0)), 2 * HOUR, "summer two");
        assert_eq!(zone.offset(utc(2026, 3, 29, 0, 59)), HOUR, "the minute before the last Sunday of March, 02:00");
        assert_eq!(zone.offset(utc(2026, 3, 29, 1, 0)), 2 * HOUR, "summer time begins at 01:00 UTC");
        assert_eq!(
            zone.offset(utc(2026, 10, 25, 0, 59)),
            2 * HOUR,
            "the minute before the last Sunday of October, 03:00"
        );
        assert_eq!(zone.offset(utc(2026, 10, 25, 1, 0)), HOUR, "it ends at 01:00 UTC");
    }

    #[test]
    fn other_rules() {
        let eastern = Zone::parse("EST5EDT,M3.2.0,M11.1.0").expect("a rule with default times");
        assert_eq!(eastern.offset(utc(2026, 3, 8, 6, 59)), -5 * HOUR, "before the second Sunday of March, 02:00");
        assert_eq!(eastern.offset(utc(2026, 3, 8, 7, 0)), -4 * HOUR, "after it");
        let sydney = Zone::parse("AEST-10AEDT,M10.1.0,M4.1.0/3").expect("a southern rule");
        assert_eq!(sydney.offset(utc(2026, 1, 15, 0, 0)), 11 * HOUR, "summer spans the new year");
        assert_eq!(sydney.offset(utc(2026, 7, 15, 0, 0)), 10 * HOUR, "winter in July");
        let india = Zone::parse("IST-5:30").expect("a rule without summer time");
        assert_eq!(india.offset(0), 5 * HOUR + 30 * MINUTE, "minutes in the offset");
        let numbered = Zone::parse("<+03>-3").expect("a quoted name");
        assert_eq!(numbered.offset(0), 3 * HOUR, "a name in angle brackets");
        assert_eq!(Zone::UTC.offset(utc(2026, 7, 1, 0, 0)), 0, "UTC never changes");
    }

    #[test]
    fn rules_of_other_forms_refused() {
        assert_eq!(Zone::parse(""), None, "no rule");
        assert_eq!(Zone::parse("CET"), None, "a name without an offset");
        assert_eq!(Zone::parse("CET-1CEST"), None, "summer time without its changes");
        assert_eq!(Zone::parse("CET-1CEST,J60,J300"), None, "changes by day of the year");
        assert_eq!(Zone::parse("CET-1CEST,M3.5.0"), None, "one change alone");
        assert_eq!(Zone::parse("CET-1CEST,M13.5.0,M10.5.0"), None, "a month that does not exist");
    }

    #[test]
    fn date_of_a_feed() {
        assert_eq!(feed_date("Mon, 14 Dec 2026 15:18:38 +0000").as_deref(), Some("2026-12-14"));
        assert_eq!(feed_date("3 Mar 2026 08:00:00 GMT").as_deref(), Some("2026-03-03"), "without the weekday");
        assert_eq!(feed_date("2026-12-14T15:18:38Z"), None, "another form of date");
    }

    #[test]
    fn date_in_words() {
        let zone = Zone::parse(CENTRAL_EUROPE).expect("a rule");
        assert_eq!(zone.date(utc(2026, 12, 15, 16, 41)), "15 December 2026", "the same day in both");
        assert_eq!(zone.date(utc(2026, 12, 31, 23, 30)), "1 January 2027", "half past midnight of the new year there");
        assert_eq!(zone.day(utc(2026, 12, 31, 23, 30)), "2027-01-01", "the same date in figures");
        assert_eq!(zone.time(utc(2026, 12, 31, 23, 30)), "00:30", "and its time of day");
        assert_eq!(zone.time(utc(2026, 7, 1, 16, 5)), "18:05", "two hours ahead in summer");
    }

    #[test]
    fn next_time_of_day() {
        let zone = Zone::parse(CENTRAL_EUROPE).expect("a rule");
        assert_eq!(zone.next(utc(2026, 12, 15, 16, 41), 6, 30), utc(2026, 12, 16, 5, 30), "tomorrow morning");
        assert_eq!(zone.next(utc(2026, 12, 16, 5, 0), 6, 30), utc(2026, 12, 16, 5, 30), "later this morning");
        assert_eq!(
            zone.next(utc(2026, 12, 16, 5, 30), 6, 30),
            utc(2026, 12, 17, 5, 30),
            "the moment itself is not after itself"
        );
        assert_eq!(
            zone.next(utc(2026, 3, 28, 12, 0), 6, 30),
            utc(2026, 3, 29, 4, 30),
            "across the change to summer time"
        );
    }

    #[test]
    fn last_time_of_day() {
        let zone = Zone::parse(CENTRAL_EUROPE).expect("a rule");
        assert_eq!(zone.last(utc(2026, 12, 15, 16, 41), 6, 30), utc(2026, 12, 15, 5, 30), "this morning");
        assert_eq!(zone.last(utc(2026, 12, 15, 5, 0), 6, 30), utc(2026, 12, 14, 5, 30), "yesterday's, before today's");
        assert_eq!(zone.last(utc(2026, 12, 15, 5, 30), 6, 30), utc(2026, 12, 15, 5, 30), "the moment itself");
        let monday = |now: i64| zone.last_on(now, MONDAY, 6, 30);
        assert_eq!(monday(utc(2026, 12, 15, 16, 41)), utc(2026, 12, 14, 5, 30), "the Monday before a Tuesday");
        assert_eq!(monday(utc(2026, 12, 21, 5, 29)), utc(2026, 12, 14, 5, 30), "a minute before this week's");
        assert_eq!(monday(utc(2026, 12, 21, 5, 30)), utc(2026, 12, 21, 5, 30), "which is the moment itself");
        assert_eq!(monday(utc(2026, 3, 30, 4, 30)), utc(2026, 3, 30, 4, 30), "on the clocks of summer");
    }
}
