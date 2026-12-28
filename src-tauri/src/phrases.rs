//! Finds reminders in what someone writes, in English and Turkish, such as "remind me next
//! Saturday" or "yarın 11'de hatırlat", and works out when they are due.
//!
//! All times are local wall-clock times, so "9:00" stays 9:00 wherever the computer is.

use crate::spoken::Digits;
use chrono::{Datelike, Days, Duration, Months, NaiveDate, NaiveDateTime, NaiveTime, Weekday};
use regex::{Captures, Regex};
use serde::{Deserialize, Serialize};
use std::ops::Range;
use std::sync::LazyLock;

/// When a day is given without a time.
const USUAL_HOUR: u32 = 9;
/// Hours before this one are taken to be in the afternoon, unless written as "3am" or "03:00".
const FIRST_LIKELY_HOUR: u32 = 7;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Day {
    /// This many days from today.
    In(u32),
    InMonths(u32),
    Coming(Weekday),
    /// A weekday of the week after this one.
    NextWeeks(Weekday),
    NextMonth,
    /// A day of the month, in whichever month comes first.
    OfMonth(u32),
    Date { day: u32, month: u32, year: Option<i32> },
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Clock {
    hour: u32,
    minute: u32,
    /// It can only mean one time of day.
    exact: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Morning,
    Noon,
    Afternoon,
    Evening,
    Night,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Unit {
    Minutes,
    Days,
    Weeks,
    Months,
    Years,
}

/// How a reminder comes back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repeat {
    every: u32,
    unit: Unit,
    /// For weeks, the days it falls on: Monday is the lowest bit.
    weekdays: u8,
    /// For months and years, the day of the month, which shorter months cut short.
    day: u32,
}

const WORKDAYS: u8 = 0b001_1111;

/// One recognised piece of a phrase, such as "tomorrow" or "at 11".
#[derive(Clone, Debug, Default)]
struct Piece {
    range: Range<usize>,
    minutes: Option<u32>,
    day: Option<Day>,
    part: Option<Part>,
    clock: Option<Clock>,
    repeat: Option<Repeat>,
}

impl Piece {
    fn says_day(&self) -> bool {
        self.minutes.is_some() || self.day.is_some() || self.repeat.is_some()
    }
}

/// A reminder as it is written.
#[derive(Clone, Debug)]
pub struct Phrase {
    /// The words that say when, which stay the same while the rest of the note is edited.
    pub words: String,
    /// The line it is on.
    pub line: String,
    minutes: Option<u32>,
    day: Option<Day>,
    part: Option<Part>,
    clock: Option<Clock>,
    pub repeat: Option<Repeat>,
}

/// Lower case without accents, one character for each character, so "Yarın" and "yarin" are the
/// same and places in the text stay the same.
fn plain(text: &str) -> String {
    text.chars()
        .map(|character| match character {
            'ı' | 'İ' | 'î' | 'Î' => 'i',
            'ş' | 'Ş' => 's',
            'ğ' | 'Ğ' => 'g',
            'ü' | 'Ü' | 'û' => 'u',
            'ö' | 'Ö' => 'o',
            'ç' | 'Ç' => 'c',
            'â' | 'Â' => 'a',
            '’' | '‘' => '\'',
            '\u{a0}' => ' ',
            other => other.to_ascii_lowercase(),
        })
        .collect()
}

const WEEKDAY: &str = r"(?:monday|mon|tuesday|tues|tue|wednesday|wed|thursday|thurs|thur|thu|friday|fri|saturday|sat|sunday|sun)";
const GUN: &str = r"(?:pazartesi|sali|carsamba|persembe|cumartesi|cuma|pazar)";
const MONTH: &str = r"(?:january|jan|february|feb|march|mar|april|apr|may|june|jun|july|jul|august|aug|september|sept|sep|october|oct|november|nov|december|dec|ocak|subat|mart|nisan|mayis|haziran|temmuz|agustos|eylul|ekim|kasim|aralik)";
const NUMBER: &str = r"(?:\d{1,3}|an?|one|two|three|four|five|six|seven|eight|nine|ten|twelve)";
const SAYI: &str = r"(?:\d{1,3}|bir|iki|uc|dort|bes|alti|yedi|sekiz|dokuz|on)";

fn weekday(word: &str) -> Option<Weekday> {
    use Weekday::*;
    // "pazartesi" and "cumartesi" start with the names of other days.
    [
        ("pazartesi", Mon), ("cumartesi", Sat), ("pazar", Sun), ("cuma", Fri), ("sali", Tue),
        ("carsamba", Wed), ("persembe", Thu), ("mon", Mon), ("tue", Tue), ("wed", Wed),
        ("thu", Thu), ("fri", Fri), ("sat", Sat), ("sun", Sun),
    ]
    .into_iter()
    .find_map(|(start, day)| word.starts_with(start).then_some(day))
}

fn month(word: &str) -> Option<u32> {
    [
        ("jan", 1), ("feb", 2), ("mar", 3), ("apr", 4), ("mayis", 5), ("may", 5), ("jun", 6),
        ("jul", 7), ("aug", 8), ("sep", 9), ("oct", 10), ("nov", 11), ("dec", 12), ("ocak", 1),
        ("subat", 2), ("nisan", 4), ("haziran", 6), ("temmuz", 7), ("agustos", 8), ("eylul", 9),
        ("ekim", 10), ("kasim", 11), ("aralik", 12),
    ]
    .into_iter()
    .find_map(|(start, month)| word.starts_with(start).then_some(month))
}

fn number(word: &str) -> Option<u32> {
    let count = match word {
        "a" | "an" | "one" | "bir" => 1,
        "two" | "iki" | "other" => 2,
        "three" | "uc" => 3,
        "four" | "dort" => 4,
        "five" | "bes" => 5,
        "six" | "alti" => 6,
        "seven" | "yedi" => 7,
        "eight" | "sekiz" => 8,
        "nine" | "dokuz" => 9,
        "ten" | "on" => 10,
        "twelve" => 12,
        digits => digits.parse().ok()?,
    };
    (count > 0).then_some(count)
}

fn part(word: &str) -> Option<Part> {
    Some(match word {
        "morning" | "sabah" => Part::Morning,
        "noon" | "midday" | "lunchtime" | "oglen" | "ogle" => Part::Noon,
        "afternoon" | "ogleden sonra" => Part::Afternoon,
        "evening" | "aksam" => Part::Evening,
        "night" | "gece" => Part::Night,
        _ => return None,
    })
}

fn weekdays(text: &str) -> u8 {
    text.split(|character: char| !character.is_alphabetic())
        .filter_map(weekday)
        .fold(0, |days, day| days | 1 << day.num_days_from_monday())
}

/// "day", "gun" and so on, with how many of the unit there are in one.
fn unit(word: &str) -> Option<(Unit, u32)> {
    Some(match word {
        _ if word.starts_with("min") || word.starts_with("dakika") || word == "dk" => {
            (Unit::Minutes, 1)
        }
        _ if word.starts_with("h") && !word.starts_with("hafta") => (Unit::Minutes, 60),
        _ if word.starts_with("saat") => (Unit::Minutes, 60),
        _ if word.starts_with("day") || word.starts_with("gun") => (Unit::Days, 1),
        _ if word.starts_with("week") || word.starts_with("hafta") => (Unit::Weeks, 1),
        _ if word.starts_with("month") || word.starts_with("ay") => (Unit::Months, 1),
        _ if word.starts_with("year") || word.starts_with("yil") || word == "sene" => {
            (Unit::Years, 1)
        }
        _ => return None,
    })
}

fn repeat(every: u32, unit: Unit, weekdays: u8) -> Piece {
    Piece { repeat: Some(Repeat { every, unit, weekdays, day: 0 }), ..Piece::default() }
}

fn on(day: Day) -> Piece {
    Piece { day: Some(day), ..Piece::default() }
}

fn date(day: &str, month: Option<u32>, year: Option<&str>) -> Option<Piece> {
    let day = day.parse().ok().filter(|day| (1..=31).contains(day))?;
    let month = month.filter(|month| (1..=12).contains(month))?;
    let year = match year {
        Some(year) => Some(year.parse::<i32>().ok()?).map(|y| if y < 100 { 2000 + y } else { y }),
        None => None,
    };
    Some(on(Day::Date { day, month, year }))
}

fn clock(hour: &str, minute: Option<&str>, half: Option<&str>) -> Option<Piece> {
    let written = hour;
    let mut hour: u32 = hour.parse().ok()?;
    let minute: u32 = minute.map_or(Some(0), |minute| minute.parse().ok())?;
    let mut exact = hour > 12 || hour == 0 || written.starts_with('0');
    if let Some(half) = half {
        if !(1..=12).contains(&hour) {
            return None;
        }
        hour = hour % 12 + if half.starts_with('p') { 12 } else { 0 };
        exact = true;
    }
    (hour < 24 && minute < 60).then(|| Piece {
        clock: Some(Clock { hour, minute, exact }),
        ..Piece::default()
    })
}

type Read = fn(&Captures) -> Option<Piece>;

fn group<'t>(found: &Captures<'t>, name: &str) -> Option<&'t str> {
    found.name(name).map(|found| found.as_str())
}

/// What each kind of piece looks like. Earlier ones win where two overlap.
static PIECES: LazyLock<Vec<(Regex, Read)>> = LazyLock::new(|| {
    let pieces: Vec<(String, Read)> = vec![
        // Repeats.
        (r"\b(?:(?:every|each) (?:weekday|workday|working day)|(?:on )?weekdays|(?:her )?hafta ici(?: her gun)?|her is gunu)\b".into(),
            |_| Some(repeat(1, Unit::Weeks, WORKDAYS))),
        (format!(r"\b(?:every|each) (?:(?P<other>other|second) )?(?P<days>{WEEKDAY}s?(?:(?:\s*,\s*|\s*&\s*|\s+and\s+|\s*,\s*and\s+){WEEKDAY}s?)*)\b"),
            |found| Some(repeat(1 + u32::from(group(found, "other").is_some()), Unit::Weeks, weekdays(group(found, "days")?)))),
        (r"\b(?:on )?(?P<days>(?:mon|tues|wednes|thurs|fri|satur|sun)days(?:(?:\s*,\s*|\s*&\s*|\s+and\s+)(?:mon|tues|wednes|thurs|fri|satur|sun)days)*)\b".into(),
            |found| Some(repeat(1, Unit::Weeks, weekdays(group(found, "days")?)))),
        (format!(r"\bher (?:hafta )?(?P<days>{GUN}(?:(?:\s*,\s*|\s+ve\s+){GUN})*)(?:'?(?:ye|ya|a))?(?: gunu| gunleri)?\b"),
            |found| Some(repeat(1, Unit::Weeks, weekdays(group(found, "days")?)))),
        (format!(r"\b(?P<days>{GUN})(?:leri|lari)\b"),
            |found| Some(repeat(1, Unit::Weeks, weekdays(group(found, "days")?)))),
        (r"\b(?:every|each) (?P<part>morning|afternoon|evening|night)\b|\bher (?P<bolum>sabah|ogleden sonra|oglen|ogle|aksam|gece)\b".into(),
            |found| Some(Piece {
                part: part(group(found, "part").or(group(found, "bolum"))?),
                ..repeat(1, Unit::Days, 0)
            })),
        (format!(r"\b(?:every|each) (?:(?P<count>other|{NUMBER}) )?(?P<unit>minutes?|mins?|hours?|days?|weeks?|months?|years?)\b"),
            |found| {
                let (unit, size) = unit(group(found, "unit")?)?;
                Some(repeat(number(group(found, "count").unwrap_or("one"))? * size, unit, 0))
            }),
        // "2 haftada bir" is every 2 weeks.
        (format!(r"\b(?:her )?(?P<count>{SAYI}) (?P<unit>dakika|saat|gun|hafta|ay|yil)(?:da|de|ta|te) bir\b"),
            |found| {
                let (unit, size) = unit(group(found, "unit")?)?;
                Some(repeat(number(group(found, "count")?)? * size, unit, 0))
            }),
        (r"\bher ayin (?P<day>\d{1,2})(?:'?(?:s?[iu]nda|s?inde|unde))?\b".into(),
            |found| Some(Piece {
                day: Some(Day::OfMonth(group(found, "day")?.parse().ok().filter(|day| (1..=31).contains(day))?)),
                ..repeat(1, Unit::Months, 0)
            })),
        (r"\b(?:gun asiri)\b".into(), |_| Some(repeat(2, Unit::Days, 0))),
        (r"\bher (?P<unit>saat|gun|hafta|ay|yil|sene)(?:in)?\b".into(),
            |found| {
                let (unit, size) = unit(group(found, "unit")?)?;
                Some(repeat(size, unit, 0))
            }),
        (r"\b(?P<unit>everyday|daily|weekly|monthly|yearly|annually|hourly)\b".into(),
            |found| Some(match group(found, "unit")? {
                "everyday" | "daily" => repeat(1, Unit::Days, 0),
                "weekly" => repeat(1, Unit::Weeks, 0),
                "monthly" => repeat(1, Unit::Months, 0),
                "hourly" => repeat(60, Unit::Minutes, 0),
                _ => repeat(1, Unit::Years, 0),
            })),
        // From now.
        (r"\b(?:in )?half an hour(?: from now| later)?\b|\byarim saat sonra\b".into(),
            |_| Some(Piece { minutes: Some(30), ..Piece::default() })),
        (format!(r"\b(?:in (?P<count>{NUMBER}) ?(?P<unit>minutes?|mins?|hours?|hrs?|h|days?|weeks?|months?|years?)|(?P<later>{NUMBER}) ?(?P<units>minutes?|mins?|hours?|hrs?|days?|weeks?|months?|years?) (?:from now|later)|(?P<sayi>{SAYI}) ?(?P<birim>dakika|dk|saat|gun|hafta|ay|yil|sene) sonra)\b"),
            |found| {
                let count = number(group(found, "count").or(group(found, "later")).or(group(found, "sayi"))?)?;
                let (unit, size) = unit(group(found, "unit").or(group(found, "units")).or(group(found, "birim"))?)?;
                Some(match unit {
                    Unit::Minutes => Piece { minutes: Some(count * size), ..Piece::default() },
                    Unit::Days => on(Day::In(count)),
                    Unit::Weeks => on(Day::In(7 * count)),
                    Unit::Months => on(Day::InMonths(count)),
                    Unit::Years => on(Day::InMonths(12 * count)),
                })
            }),
        // Dates.
        (r"\b(?P<year>\d{4})-(?P<month>\d{1,2})-(?P<day>\d{1,2})\b".into(),
            |found| date(group(found, "day")?, group(found, "month")?.parse().ok(), group(found, "year"))),
        (r"\b(?P<day>\d{1,2})[./](?P<month>\d{1,2})[./](?P<year>\d{4}|\d{2})\b".into(),
            |found| date(group(found, "day")?, group(found, "month")?.parse().ok(), group(found, "year"))),
        (r"\b(?P<day>\d{1,2})/(?P<month>\d{1,2})\b".into(),
            |found| date(group(found, "day")?, group(found, "month")?.parse().ok(), None)),
        (format!(r"\b(?:on )?(?:the )?(?P<day>\d{{1,2}})(?:st|nd|rd|th)?(?: of)? (?P<month>{MONTH})(?:'?(?:da|de|ta|te|a|e))?(?:,? (?P<year>20\d\d))?\b"),
            |found| date(group(found, "day")?, month(group(found, "month")?), group(found, "year"))),
        (format!(r"\b(?:on )?(?P<month>{MONTH}) (?:the )?(?P<day>\d{{1,2}})(?:st|nd|rd|th)?(?:,? (?P<year>20\d\d))?\b"),
            |found| date(group(found, "day")?, month(group(found, "month")?), group(found, "year"))),
        (r"\b(?:on )?the (?P<day>\d{1,2})(?:st|nd|rd|th)(?: of (?:the|every|each) month)?\b|\bayin (?P<gun>\d{1,2})(?:'?(?:s?[iu]nda|s?inde|unde))?\b".into(),
            |found| {
                let day = group(found, "day").or(group(found, "gun"))?.parse().ok()?;
                (1..=31).contains(&day).then(|| on(Day::OfMonth(day)))
            }),
        (r"\b(?:the )?day after tomorrow\b|\bobur gun\b|\byarindan sonra(?:ki gun)?\b".into(),
            |_| Some(on(Day::In(2)))),
        (r"\b(?:tomorrow|tommorow|tomorow|tmrw|yarin)\b".into(), |_| Some(on(Day::In(1)))),
        (r"\btonight\b|\bbu gece\b".into(),
            |_| Some(Piece { part: Some(Part::Night), ..on(Day::In(0)) })),
        (r"\b(?:today|bugun)\b".into(), |_| Some(on(Day::In(0)))),
        (r"\bhaftaya bugun\b".into(), |_| Some(on(Day::In(7)))),
        (format!(r"\b(?:(?:on )?(?P<day>{WEEKDAY}) next week|next week,?(?: on)? (?P<other>{WEEKDAY})|next (?P<next>{WEEKDAY})|(?:haftaya|gelecek hafta|onumuzdeki hafta) (?P<gun>{GUN})(?:'?(?:ye|ya|a|yi|si))?(?: gunu)?)\b"),
            |found| ["day", "other", "next", "gun"].into_iter()
                .find_map(|name| group(found, name))
                .and_then(weekday)
                .map(|day| on(Day::NextWeeks(day)))),
        (r"\bnext weekend\b".into(), |_| Some(on(Day::NextWeeks(Weekday::Sat)))),
        (r"\b(?:(?:at |on )?(?:the |this )?weekend|(?:bu )?hafta sonu)\b".into(),
            |_| Some(on(Day::Coming(Weekday::Sat)))),
        (r"\b(?:next week|haftaya|gelecek hafta|onumuzdeki hafta)\b".into(),
            |_| Some(on(Day::NextWeeks(Weekday::Mon)))),
        (r"\b(?:next month|gelecek ay|onumuzdeki ay)\b".into(), |_| Some(on(Day::NextMonth))),
        // "sun" and "sat" are words of their own, so a short "sun" needs something next to it.
        (r"\b(?:on|this|me|by) (?P<day>sun)\b".into(),
            |found| Some(on(Day::Coming(weekday(group(found, "day")?)?)))),
        (format!(r"\b(?:(?:on|this|coming|by|this coming) )?(?P<day>monday|mon|tuesday|tues|tue|wednesday|wed|thursday|thurs|thur|thu|friday|fri|saturday|sat|sunday)\b|\b(?:(?:bu|gelecek|onumuzdeki) )?(?P<gun>{GUN})(?:'?(?:ye|ya|a|yi|si))?(?: gunu)?\b"),
            |found| Some(on(Day::Coming(weekday(group(found, "day").or(group(found, "gun"))?)?)))),
        // Times.
        (r"\b(?:at |@ ?)?(?P<hour>\d{1,2})(?:[:.](?P<minute>\d{2}))? ?(?P<half>[ap])\.?m\b\.?".into(),
            |found| clock(group(found, "hour")?, group(found, "minute"), group(found, "half"))),
        (r"\b(?:at )?half past (?P<hour>\d{1,2})\b|\b(?:saat )?(?P<saat>\d{1,2}) bucuk(?:ta)?\b".into(),
            |found| clock(group(found, "hour").or(group(found, "saat"))?, Some("30"), None)),
        (r"\b(?:at |saat )?(?P<hour>\d{1,2}):(?P<minute>\d{2})(?:'?(?:da|de|ta|te|a|e|ya|ye))?\b".into(),
            |found| clock(group(found, "hour")?, group(found, "minute"), None)),
        (r"\b(?:at|saat|around|by) (?P<hour>\d{1,2})(?:\.(?P<minute>\d{2}))?(?: ?o'?clock)?(?:'?(?:da|de|ta|te|a|e|ya|ye))?\b|@ ?(?P<at>\d{1,2})\b".into(),
            |found| clock(group(found, "hour").or(group(found, "at"))?, group(found, "minute"), None)),
        (r"\b(?P<hour>\d{1,2})(?:\.(?P<minute>\d{2}))?(?:'?(?:da|de|ta|te)| ?o'?clock)\b".into(),
            |found| clock(group(found, "hour")?, group(found, "minute"), None)),
        (r"\b(?:in the |at |this )?(?P<part>morning|afternoon|evening|night|noon|midday|lunchtime)\b|\b(?:bu )?(?P<bolum>ogleden sonra|sabah|oglen|ogle|aksam|gece)(?:leyin|ustu|a|ye|yin)?\b".into(),
            |found| Some(Piece {
                part: Some(part(group(found, "part").or(group(found, "bolum"))?)?),
                ..Piece::default()
            })),
    ];
    pieces
        .into_iter()
        .map(|(pattern, read)| (Regex::new(&pattern).expect("a valid pattern"), read))
        .collect()
});

/// The hour in "tomorrow 11", which nothing marks as a time but where it stands.
static BARE_HOUR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^,? (?P<hour>\d{1,2})(?:\.(?P<minute>\d{2}))?(?:\s*$|\s*[,.;!?)](?:\s|$)|\s+(?:remind|(?:bana |bunu )*hatirlat|to|about|that|for)\b)")
        .expect("a valid pattern")
});

/// Words that ask for a reminder. "Hatırlattı" and "hatırlatıyor" only say that something did.
static ASKS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\b(?:remind(?:ers?)?(?: (?:me|us|this|it|myself))*(?: (?:to|about|that|of)\b)?|(?P<turkish>(?:(?:bana|bunu|beni) )*hatirlat(?:ma|mayi|ici|ir misin|ir|sana|in|icisi|masi|alim)?))\b",
    )
    .expect("a valid pattern")
});

static SENTENCE_END: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[.!?;](?:\s|$)").expect("a valid pattern"));

fn pieces(line: &str) -> Vec<Piece> {
    let mut left = line.to_string();
    let mut pieces: Vec<Piece> = Vec::new();
    let mut take = |left: &mut String, range: Range<usize>, piece: Piece| {
        // Nothing else may be read into the same words.
        left.replace_range(range.clone(), &"\u{1}".repeat(range.len()));
        pieces.push(Piece { range, ..piece });
    };
    for (pattern, read) in PIECES.iter() {
        let found: Vec<_> = pattern
            .captures_iter(&left)
            .filter_map(|found| Some((found.get(0)?.range(), read(&found)?)))
            .collect();
        for (range, piece) in found {
            let says_day = piece.says_day();
            let end = range.end;
            take(&mut left, range, piece);
            if !says_day {
                continue;
            }
            let hour = BARE_HOUR.captures(&left[end..]).and_then(|found| {
                let hour = found.name("hour")?;
                let last = found.name("minute").map_or(hour.end(), |minute| minute.end());
                let piece = clock(hour.as_str(), group(&found, "minute"), None)?;
                Some((end + hour.start()..end + last, piece))
            });
            if let Some((range, piece)) = hour {
                take(&mut left, range, piece);
            }
        }
    }
    pieces.sort_by_key(|piece| piece.range.start);
    pieces
}

/// The reminders on one line, each with the parts of the line that ask for it.
fn on_line(line: &str) -> Vec<(Phrase, Vec<Range<usize>>)> {
    let folded = plain(line);
    let mut asks: Vec<_> = ASKS
        .captures_iter(&folded)
        .filter_map(|found| Some((found.get(0)?.range(), found.name("turkish").is_some())))
        .collect();
    if asks.is_empty() {
        return Vec::new();
    }
    let done = line.trim_start().starts_with('☑');
    let digits = Digits::new(&folded);
    let mut pieces = pieces(&digits.text);
    for piece in &mut pieces {
        piece.range = digits.place(&piece.range);
    }
    for (ask, _) in &mut asks {
        // In "remind me this Friday", "this" belongs to the day.
        if let Some(piece) = pieces.iter().find(|p| ask.contains(&p.range.start)) {
            ask.end = piece.range.start;
        }
    }
    let ends: Vec<usize> = SENTENCE_END
        .find_iter(&folded)
        .map(|end| end.start())
        // The full stop in "11 a.m. " doesn't end the sentence.
        .filter(|end| !pieces.iter().any(|piece| piece.range.contains(end)))
        .collect();
    let mut found = Vec::new();
    for (index, (ask, turkish)) in asks.iter().enumerate() {
        let from = index.checked_sub(1).map_or(0, |index| asks[index].0.end);
        let to = asks.get(index + 1).map_or(folded.len(), |(next, _)| next.start);
        let start = ends.iter().rev().find(|end| **end < ask.start).map_or(from, |end| from.max(*end));
        let end = ends.iter().find(|end| **end >= ask.end).map_or(to, |end| to.min(*end));
        let within = |from: usize, to: usize| -> Vec<&Piece> {
            pieces.iter().filter(|p| p.range.start >= from && p.range.end <= to).collect()
        };
        let after = within(ask.end, end);
        // Counted from the reminder, so the nearest comes first.
        let before: Vec<_> = within(start, ask.start).into_iter().rev().collect();
        let earlier: Vec<_> = within(from, start).into_iter().rev().collect();
        // English says when after asking, and Turkish before.
        let sides =
            if *turkish { [before, after, earlier] } else { [after, before, earlier] };
        let Some(first) = sides.iter().position(|side| !side.is_empty()) else { continue };
        let mut used = sides[first].clone();
        if !used.iter().any(|piece| piece.says_day()) {
            let day = sides[first + 1..].iter().flatten().find(|piece| piece.says_day());
            used.extend(day.copied());
        }
        let mut phrase = Phrase {
            words: String::new(),
            line: line.trim().to_string(),
            minutes: None,
            day: None,
            part: None,
            clock: None,
            repeat: None,
        };
        let mut ranges = Vec::new();
        for piece in used {
            let news = (piece.minutes.is_some() && phrase.minutes.is_none() && phrase.day.is_none())
                || (piece.day.is_some() && phrase.day.is_none() && phrase.minutes.is_none())
                || (piece.repeat.is_some() && phrase.repeat.is_none())
                || (piece.clock.is_some() && phrase.clock.is_none())
                || (piece.part.is_some() && !piece.says_day() && phrase.part.is_none());
            if !news {
                continue;
            }
            phrase.minutes = phrase.minutes.or(piece.minutes);
            phrase.day = phrase.day.or(piece.day);
            phrase.repeat = phrase.repeat.or(piece.repeat);
            phrase.clock = phrase.clock.or(piece.clock);
            phrase.part = phrase.part.or(piece.part);
            ranges.push(piece.range.clone());
        }
        // A ticked line is done, unless it comes back.
        if done && phrase.repeat.is_none() {
            continue;
        }
        ranges.sort_by_key(|range| range.start);
        phrase.words =
            ranges.iter().map(|range| folded[range.clone()].trim()).collect::<Vec<_>>().join(" ");
        ranges.push(ask.clone());
        // From places in the plain text to places in the line.
        let place = |plain: usize| {
            let characters = folded[..plain].chars().count();
            line.char_indices().nth(characters).map_or(line.len(), |(index, _)| index)
        };
        let ranges = ranges.iter().map(|range| place(range.start)..place(range.end)).collect();
        found.push((phrase, ranges));
    }
    found
}

/// The reminders that a note asks for. The same words twice are one reminder.
pub fn find(note: &str) -> Vec<Phrase> {
    let mut found: Vec<Phrase> = Vec::new();
    for (phrase, _) in note.lines().flat_map(on_line) {
        if !found.iter().any(|other| other.words == phrase.words) {
            found.push(phrase);
        }
    }
    found
}

/// What one line is about: without its checkbox and without the words that ask for a reminder.
/// Empty when it says nothing else.
pub fn subject_of_line(line: &str) -> String {
    let mut kept = line.to_string();
    let mut ranges: Vec<_> = on_line(line).into_iter().flat_map(|(_, ranges)| ranges).collect();
    ranges.sort_by_key(|range| range.start);
    ranges.dedup();
    let asks = !ranges.is_empty();
    for range in ranges.into_iter().rev() {
        kept.replace_range(range, " ");
    }
    let kept = kept.trim_start_matches(['☐', '☑', '•', ' ', '\t']).trim_end();
    if !asks {
        return kept.to_string();
    }
    let kept = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    let kept = kept.trim_matches([' ', ',', ';', ':', '-', '.']);
    kept.strip_prefix("to ").unwrap_or(kept).to_string()
}

/// What a note is about, for comparing it with others.
pub fn subject(note: &str) -> String {
    let subject = note.lines().map(subject_of_line).collect::<Vec<_>>().join("\n");
    if subject.chars().any(char::is_alphanumeric) {
        subject
    } else {
        note.to_string()
    }
}

fn length_of_month(year: i32, month: u32) -> u32 {
    NaiveDate::from_ymd_opt(year, month, 1)
        .and_then(|first| first.checked_add_months(Months::new(1)))
        .and_then(|next| next.pred_opt())
        .map_or(28, |last| last.day())
}

/// This day of the month, or the last day of a month that is too short for it.
fn in_month(year: i32, month: u32, day: u32) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(year, month, day.clamp(1, length_of_month(year, month)))
}

fn weekday_from(from: NaiveDate, day: Weekday) -> NaiveDate {
    let ahead = (7 + day.num_days_from_monday() - from.weekday().num_days_from_monday()) % 7;
    from + Days::new(ahead.into())
}

fn monday_of(date: NaiveDate) -> NaiveDate {
    date - Days::new(date.weekday().num_days_from_monday().into())
}

impl Phrase {
    /// The times of day it could mean, most likely first.
    fn times(&self) -> Vec<NaiveTime> {
        let at = |hour, minute| NaiveTime::from_hms_opt(hour, minute, 0).unwrap_or_default();
        match (self.clock, self.part) {
            (None, None) => vec![at(USUAL_HOUR, 0)],
            (None, Some(part)) => vec![at(
                match part {
                    Part::Morning => 9,
                    Part::Noon => 12,
                    Part::Afternoon => 14,
                    Part::Evening => 18,
                    Part::Night => 20,
                },
                0,
            )],
            (Some(clock), part) => {
                let Clock { hour, minute, exact } = clock;
                match part {
                    _ if exact => vec![at(hour, minute)],
                    Some(Part::Morning) => vec![at(hour, minute)],
                    Some(_) if hour < 12 => vec![at(hour + 12, minute)],
                    Some(_) => vec![at(hour, minute)],
                    None if hour < FIRST_LIKELY_HOUR => vec![at(hour + 12, minute)],
                    None if hour < 12 => vec![at(hour, minute), at(hour + 12, minute)],
                    None => vec![at(hour, minute)],
                }
            }
        }
    }

    /// The date it falls on, for a reminder at `time`.
    fn date(&self, day: Day, time: NaiveTime, now: NaiveDateTime) -> Option<NaiveDate> {
        let today = now.date();
        let ahead = |date: &NaiveDate| date.and_time(time) > now;
        match day {
            Day::In(days) => today.checked_add_days(Days::new(days.into())),
            Day::InMonths(months) => today.checked_add_months(Months::new(months)),
            Day::Coming(day) => {
                let date = weekday_from(today, day);
                Some(if ahead(&date) { date } else { date + Days::new(7) })
            }
            Day::NextWeeks(day) => {
                Some(weekday_from(monday_of(today) + Days::new(7), day))
            }
            Day::NextMonth => today.with_day(1)?.checked_add_months(Months::new(1)),
            Day::OfMonth(day) => (0..12)
                .filter_map(|months| {
                    let month = today.with_day(1)?.checked_add_months(Months::new(months))?;
                    month.with_day(day)
                })
                .find(ahead),
            Day::Date { day, month, year: Some(year) } => NaiveDate::from_ymd_opt(year, month, day),
            Day::Date { day, month, year: None } => (today.year()..today.year() + 9)
                .filter_map(|year| NaiveDate::from_ymd_opt(year, month, day))
                .find(ahead),
        }
    }

    /// When it is first due, if that is still ahead, and how it comes back.
    pub fn first(&self, now: NaiveDateTime) -> Option<(NaiveDateTime, Option<Repeat>)> {
        if let Some(repeat) = self.repeat {
            return self.first_of_many(repeat, now);
        }
        if let Some(minutes) = self.minutes {
            return Some((now + Duration::minutes(minutes.into()), None));
        }
        let times = self.times();
        let at = match self.day {
            Some(Day::In(0)) if self.clock.is_none() && self.part.is_none() => {
                Some(now + Duration::hours(1))
            }
            Some(Day::In(0)) => times.iter().map(|time| now.date().and_time(*time)).find(|at| *at > now),
            Some(day) => Some(self.date(day, times[0], now)?.and_time(times[0])),
            None => {
                let tomorrow = now.date() + Days::new(1);
                times.iter()
                    .map(|time| now.date().and_time(*time))
                    .chain([tomorrow.and_time(times[0])])
                    .find(|at| *at > now)
            }
        };
        at.filter(|at| *at > now).map(|at| (at, None))
    }

    fn first_of_many(
        &self,
        mut repeat: Repeat,
        now: NaiveDateTime,
    ) -> Option<(NaiveDateTime, Option<Repeat>)> {
        if repeat.unit == Unit::Minutes {
            return Some((now + Duration::minutes(repeat.every.into()), Some(repeat)));
        }
        let time = self.times()[0];
        let start = match self.day {
            Some(day) => self.date(day, time, now)?,
            None => now.date(),
        };
        let ahead = |date: &NaiveDate| date.and_time(time) > now;
        let date = match repeat.unit {
            Unit::Minutes | Unit::Days => start.iter_days().find(ahead)?,
            Unit::Weeks => {
                if repeat.weekdays == 0 {
                    repeat.weekdays = 1 << start.weekday().num_days_from_monday();
                }
                start.iter_days().take(8).filter(|date| repeat.includes(date.weekday())).find(ahead)?
            }
            Unit::Months | Unit::Years => {
                repeat.day = match self.day {
                    Some(Day::OfMonth(day) | Day::Date { day, .. }) => day,
                    _ => start.day(),
                };
                let step = if repeat.unit == Unit::Years { 12 } else { 1 };
                (0..=2)
                    .filter_map(|count| {
                        let month = start.with_day(1)?.checked_add_months(Months::new(count * step))?;
                        in_month(month.year(), month.month(), repeat.day)
                    })
                    .find(ahead)?
            }
        };
        Some((date.and_time(time), Some(repeat)))
    }
}

impl Repeat {
    fn includes(&self, day: Weekday) -> bool {
        self.weekdays & (1 << day.num_days_from_monday()) != 0
    }

    /// The time after `last` that is still ahead. Times missed meanwhile are skipped.
    pub fn next(&self, last: NaiveDateTime, now: NaiveDateTime) -> Option<NaiveDateTime> {
        let every = self.every.max(1);
        if self.unit == Unit::Minutes {
            let passed = (now - last).num_minutes().max(0) / i64::from(every);
            return last.checked_add_signed(Duration::minutes((passed + 1) * i64::from(every)));
        }
        let mut date = last.date();
        loop {
            date = match self.unit {
                Unit::Minutes | Unit::Days => date.checked_add_days(Days::new(every.into()))?,
                Unit::Weeks => {
                    let week = monday_of(date);
                    let rest = date.iter_days().skip(1).take_while(|day| monday_of(*day) == week);
                    let following = week.checked_add_days(Days::new(7 * u64::from(every)))?;
                    rest.chain(following.iter_days().take(7))
                        .find(|date| self.includes(date.weekday()))?
                }
                Unit::Months | Unit::Years => {
                    let months = if self.unit == Unit::Years { 12 * every } else { every };
                    let month = date.with_day(1)?.checked_add_months(Months::new(months))?;
                    in_month(month.year(), month.month(), self.day)?
                }
            };
            let at = date.and_time(last.time());
            if at > now {
                return Some(at);
            }
        }
    }

    pub fn describe(&self) -> String {
        let (every, name) = match self.unit {
            Unit::Minutes if self.every % 60 == 0 => (self.every / 60, "hour"),
            Unit::Minutes => (self.every, "minute"),
            Unit::Days => (self.every, "day"),
            Unit::Weeks => (self.every, "week"),
            Unit::Months => (self.every, "month"),
            Unit::Years => (self.every, "year"),
        };
        if self.unit == Unit::Weeks && every == 1 && self.weekdays == WORKDAYS {
            return "every weekday".into();
        }
        let days: Vec<_> = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
            .into_iter()
            .enumerate()
            .filter(|(index, _)| self.weekdays & (1 << index) != 0)
            .map(|(_, name)| name)
            .collect();
        match every {
            1 if days.len() > 1 => format!("every {}", days.join(", ")),
            1 => format!("every {name}"),
            _ if days.len() > 1 => format!("every {every} weeks on {}", days.join(", ")),
            _ => format!("every {every} {name}s"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "26 Dec 2026 10:00" was a Saturday.
    const NOW: &str = "2026-12-26 10:00";

    fn at(text: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").expect("a time")
    }

    /// When a note is due, followed by how it repeats.
    fn due_from(now: &str, note: &str) -> Vec<String> {
        find(note)
            .iter()
            .filter_map(|phrase| phrase.first(at(now)))
            .map(|(due, repeat)| {
                let repeat = repeat.map_or(String::new(), |repeat| format!(" {}", repeat.describe()));
                format!("{}{repeat}", due.format("%Y-%m-%d %H:%M"))
            })
            .collect()
    }

    fn check(now: &str, expected: &[(&str, &str)]) {
        let wrong: Vec<_> = expected
            .iter()
            .map(|(note, due)| (note, due, due_from(now, note).join(" | ")))
            .filter(|(_, due, found)| *due != found)
            .collect();
        assert!(wrong.is_empty(), "(note, expected, found): {wrong:#?}");
    }

    #[test]
    fn reads_english() {
        check(NOW, &[
            ("remind me next saturday", "2027-01-02 09:00"),
            ("Remind this tomorrow 11am", "2026-12-27 11:00"),
            ("remind me tomorrow 11 to call Ada", "2026-12-27 11:00"),
            ("remind me to call mum at 5pm", "2026-12-26 17:00"),
            ("Call mum at 5pm, remind me tomorrow", "2026-12-27 09:00"),
            ("Dentist Friday 3pm remind me on Thursday at 8.30pm", "2026-12-31 20:30"),
            ("tomorrow remind me at 3", "2026-12-27 15:00"),
            ("remind me at 8", "2026-12-26 20:00"),
            ("remind me at 11", "2026-12-26 11:00"),
            ("remind me at 9 a.m. to buy milk", "2026-12-27 09:00"),
            ("remind me in 20 minutes", "2026-12-26 10:20"),
            ("remind me in an hour", "2026-12-26 11:00"),
            ("remind me in half an hour", "2026-12-26 10:30"),
            ("remind me in 3 days at noon", "2026-12-29 12:00"),
            ("remind me in two weeks", "2027-01-09 09:00"),
            ("remind me monday", "2026-12-28 09:00"),
            ("remind me saturday", "2027-01-02 09:00"),
            ("remind me saturday 5pm", "2026-12-26 17:00"),
            ("remind me next week", "2026-12-28 09:00"),
            ("remind me next month", "2027-01-01 09:00"),
            ("remind me tonight", "2026-12-26 20:00"),
            ("remind me tomorrow evening at 7", "2026-12-27 19:00"),
            ("remind me on 5 January", "2027-01-05 09:00"),
            ("remind me Jan 5th at 14:15", "2027-01-05 14:15"),
            ("remind me on the 30th", "2026-12-30 09:00"),
            ("remind me 03/02/2027 9:30", "2027-02-03 09:30"),
            ("Reminder: pay rent friday", "2027-01-01 09:00"),
            ("Call the plumber tomorrow at 10. Remind me.", "2026-12-27 10:00"),
            ("remind me today", "2026-12-26 11:00"),
        ]);
        check("2026-12-22 10:00", &[
            ("remind me next saturday", "2027-01-02 09:00"),
            ("remind me this saturday", "2026-12-26 09:00"),
        ]);
    }

    #[test]
    fn reads_turkish() {
        check(NOW, &[
            ("yarın 11'de hatırlat", "2026-12-27 11:00"),
            ("yarin 11de hatirlat", "2026-12-27 11:00"),
            ("Yarın saat 11:30'da bana hatırlat", "2026-12-27 11:30"),
            ("YARIN SABAH HATIRLAT", "2026-12-27 09:00"),
            ("yarın 11 hatırlat", "2026-12-27 11:00"),
            ("Cuma doktor var, yarın akşam 7'de hatırlat", "2026-12-27 19:00"),
            ("Haftaya cumartesi hatırlat", "2027-01-02 09:00"),
            ("Pazartesi günü bunu hatırlat", "2026-12-28 09:00"),
            ("cumaya hatırlat", "2027-01-01 09:00"),
            ("2 saat sonra hatırlat", "2026-12-26 12:00"),
            ("yarım saat sonra hatırlat", "2026-12-26 10:30"),
            ("üç gün sonra hatırlat", "2026-12-29 09:00"),
            ("5 Ocak'ta hatırlat", "2027-01-05 09:00"),
            ("ayın 30'unda hatırlat", "2026-12-30 09:00"),
            ("Bana yarın öğleden sonra 3'te hatırlat", "2026-12-27 15:00"),
            ("Hatırlatma: yarın 9 buçukta diş hekimi", "2026-12-27 09:30"),
            ("bu akşam hatırlat", "2026-12-26 18:00"),
        ]);
    }

    /// The way the speech model writes down what someone says.
    #[test]
    fn reads_spoken_times() {
        check(NOW, &[
            ("Remind me tomorrow at eleven to call the dentist", "2026-12-27 11:00"),
            ("Remind me tomorrow at nine thirty.", "2026-12-27 09:30"),
            ("Remind me tomorrow eleven to call Ada", "2026-12-27 11:00"),
            ("Remind me at quarter to nine tomorrow", "2026-12-27 08:45"),
            ("Remind me tomorrow at a quarter past three", "2026-12-27 15:15"),
            ("Remind me tomorrow at ten to nine", "2026-12-27 08:50"),
            ("Remind me next Saturday at half past three", "2027-01-02 15:30"),
            ("Remind me at two PM to buy milk", "2026-12-26 14:00"),
            ("Remind me tomorrow at seven o'clock", "2026-12-27 07:00"),
            ("Remind me in twenty minutes to check the oven", "2026-12-26 10:20"),
            ("Remind me in forty five minutes", "2026-12-26 10:45"),
            ("Remind me every Monday at nine thirty", "2026-12-28 09:30 every week"),
            ("Remind me every fifteen minutes", "2026-12-26 10:15 every 15 minutes"),
            ("Remind me on the third of March at two pm", "2027-03-03 14:00"),
            ("Remind me on March twenty first", "2027-03-21 09:00"),
            ("Remind me on the fifth of every month", "2027-01-05 09:00 every month"),
            ("Yarın on birde dişçiyi aramayı hatırlat", "2026-12-27 11:00"),
            ("Yarın saat on bir buçukta hatırlat.", "2026-12-27 11:30"),
            ("Yirmi dakika sonra fırına bakmayı hatırlat", "2026-12-26 10:20"),
            ("Kırk beş dakika sonra hatırlat", "2026-12-26 10:45"),
            ("Gelecek cumartesi üç buçukta hatırlat", "2026-12-26 15:30"),
            ("Yarın saat dokuza çeyrek kala hatırlat", "2026-12-27 08:45"),
            ("Yarın dokuzu çeyrek geçe hatırlat", "2026-12-27 09:15"),
            ("Her pazartesi dokuz buçukta hatırlat", "2026-12-28 09:30 every week"),
            ("Üç Mart'ta saat on dörtte hatırlat", "2027-03-03 14:00"),
            ("Üç marta saat ondörtte hatırlat", "2027-03-03 14:00"),
            ("Yarın akşam yedide hatırlat", "2026-12-27 19:00"),
            ("Bana yarın onda hatırlat", "2026-12-27 10:00"),
            ("Her ayın beşinde hatırlat", "2027-01-05 09:00 every month"),
            ("Remind me to buy three eggs", ""),
            ("Remind me to meet the two of them on the second floor", ""),
            ("Bir şey al, hatırlat", ""),
        ]);
        assert_eq!(subject("Remind me tomorrow at eleven to call the dentist"), "call the dentist");
        assert_eq!(subject("Yarın on birde dişçiyi aramayı hatırlat"), "dişçiyi aramayı");
        assert_eq!(find("Remind me tomorrow at eleven")[0].words, "tomorrow at eleven");
    }

    #[test]
    fn reads_repeats() {
        check(NOW, &[
            ("remind me every day at 8am", "2026-12-27 08:00 every day"),
            ("remind me every morning", "2026-12-27 09:00 every day"),
            ("remind me every monday", "2026-12-28 09:00 every week"),
            ("remind me every Monday and Thursday at 6pm", "2026-12-28 18:00 every Mon, Thu"),
            ("remind me on fridays", "2027-01-01 09:00 every week"),
            ("remind me every weekday at 8:30", "2026-12-28 08:30 every weekday"),
            ("remind me every other tuesday", "2026-12-29 09:00 every 2 weeks"),
            ("remind me every 2 weeks on friday", "2027-01-01 09:00 every 2 weeks"),
            ("remind me every month on the 5th", "2027-01-05 09:00 every month"),
            ("remind me on the 5th of every month", "2027-01-05 09:00 every month"),
            ("remind me every year on 3 March", "2027-03-03 09:00 every year"),
            ("remind me every 30 minutes", "2026-12-26 10:30 every 30 minutes"),
            ("remind me weekly", "2027-01-02 09:00 every week"),
            ("her gün 8'de hatırlat", "2026-12-27 08:00 every day"),
            ("her sabah hatırlat", "2026-12-27 09:00 every day"),
            ("her pazartesi ve perşembe 18:00'de hatırlat", "2026-12-28 18:00 every Mon, Thu"),
            ("pazartesileri hatırlat", "2026-12-28 09:00 every week"),
            ("iki haftada bir cuma hatırlat", "2027-01-01 09:00 every 2 weeks"),
            ("her ayın 5'inde hatırlat", "2027-01-05 09:00 every month"),
            ("hafta içi her gün 9'da hatırlat", "2026-12-28 09:00 every weekday"),
            ("her saat hatırlat", "2026-12-26 11:00 every hour"),
        ]);
    }

    #[test]
    fn leaves_other_notes_alone() {
        check(NOW, &[
            ("Dentist tomorrow at 11am", ""),
            ("yarın 11'de toplantı", ""),
            ("This reminds me of last Friday", ""),
            ("Bu şarkı bana cumayı hatırlattı", ""),
            ("remind me to buy 3 eggs", ""),
            ("remind me today 9am", ""),
            ("remind me on 31 February", ""),
            ("remind me 26/12/2025", ""),
            ("☑ call Ada, remind me tomorrow", ""),
            ("☐ call Ada, remind me tomorrow", "2026-12-27 09:00"),
            ("☑ vitamins, remind me every day", "2026-12-27 09:00 every day"),
        ]);
    }

    #[test]
    fn finds_every_reminder_in_a_note() {
        check(NOW, &[(
            "Trip\nremind me tomorrow to pack and remind me monday to pay\nremind me tomorrow",
            "2026-12-27 09:00 | 2026-12-28 09:00",
        )]);
    }

    #[test]
    fn the_words_ignore_the_rest_of_the_line() {
        let words = |note| find(note)[0].words.clone();
        assert_eq!(words("remind me to call Ada tomorrow 11am"), "tomorrow 11am");
        assert_eq!(words("Remind me tomorrow, to ring Ada, 11am"), "tomorrow 11am");
    }

    #[test]
    fn comes_back() {
        let next = |note: &str, last: &str, now: &str| {
            let (_, repeat) = find(note)[0].first(at("2026-12-26 10:00")).expect("a reminder");
            let next = repeat.expect("a repeat").next(at(last), at(now)).expect("another time");
            next.format("%Y-%m-%d %H:%M").to_string()
        };
        let day = "remind me every day";
        assert_eq!(next(day, "2026-12-27 09:00", "2026-12-27 09:00"), "2026-12-28 09:00");
        // The computer was off for a while.
        assert_eq!(next(day, "2026-12-27 09:00", "2027-01-03 12:00"), "2027-01-04 09:00");
        let days = "remind me every monday and thursday";
        assert_eq!(next(days, "2026-12-28 09:00", "2026-12-28 09:00"), "2026-12-31 09:00");
        assert_eq!(next(days, "2026-12-31 09:00", "2026-12-31 09:00"), "2027-01-04 09:00");
        let other = "remind me every other tuesday";
        assert_eq!(next(other, "2026-12-29 09:00", "2026-12-29 09:00"), "2027-01-12 09:00");
        let month = "remind me every month on the 31st";
        assert_eq!(next(month, "2027-01-31 09:00", "2027-01-31 09:00"), "2027-02-28 09:00");
        assert_eq!(next(month, "2027-02-28 09:00", "2027-02-28 09:00"), "2027-03-31 09:00");
        let often = "remind me every 30 minutes";
        assert_eq!(next(often, "2026-12-26 10:30", "2026-12-26 12:10"), "2026-12-26 12:30");
    }

    #[test]
    fn the_subject_leaves_out_when_to_remind() {
        assert_eq!(subject("Remind me tomorrow at 11 to water the plants"), "water the plants");
        assert_eq!(subject("☐ Çiçekleri sula, yarın 11'de hatırlat\n☑ Süt"), "Çiçekleri sula\nSüt");
        assert_eq!(subject("remind me tomorrow"), "remind me tomorrow");
        assert_eq!(subject("Dentist tomorrow at 11am"), "Dentist tomorrow at 11am");
    }
}
