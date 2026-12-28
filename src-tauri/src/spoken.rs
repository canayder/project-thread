//! Times are written in words when they are spoken: "remind me at quarter to nine", "yarın on
//! birde hatırlat". This turns them into digits, which is how `phrases` reads them.

use regex::{Captures, Regex};
use std::ops::Range;
use std::sync::LazyLock;

const ONES: [&str; 19] = [
    "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven",
    "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen",
];
const ORDINALS: [&str; 19] = [
    "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth",
    "eleventh", "twelfth", "thirteenth", "fourteenth", "fifteenth", "sixteenth", "seventeenth",
    "eighteenth", "nineteenth",
];
const TENS: [(&str, u32); 6] =
    [("twenty", 20), ("thirty", 30), ("forty", 40), ("fifty", 50), ("twentieth", 20), ("thirtieth", 30)];
const BIRLER: [(&str, u32); 10] = [
    ("bir", 1), ("iki", 2), ("uc", 3), ("dort", 4), ("dord", 4), ("bes", 5), ("alti", 6),
    ("yedi", 7), ("sekiz", 8), ("dokuz", 9),
];
const ONLAR: [(&str, u32); 5] =
    [("yirmi", 20), ("otuz", 30), ("kirk", 40), ("elli", 50), ("on", 10)];

const HOUR: &str = "(?:one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve)";
const NUMBER: &str = "(?:(?:twenty|thirty|forty|fifty)(?:[ -](?:one|two|three|four|five|six|seven|eight|nine))?|ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|one|two|three|four|five|six|seven|eight|nine)";
const MINUTE: &str = "(?:oh (?:one|two|three|four|five|six|seven|eight|nine)|(?:twenty|thirty|forty|fifty)(?:[ -](?:one|two|three|four|five|six|seven|eight|nine))?|ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen)";
const ORDINAL: &str = "(?:(?:twenty|thirty)[ -](?:first|second|third|fourth|fifth|sixth|seventh|eighth|ninth)|twentieth|thirtieth|first|second|third|fourth|fifth|sixth|seventh|eighth|ninth|tenth|eleventh|twelfth|thirteenth|fourteenth|fifteenth|sixteenth|seventeenth|eighteenth|nineteenth)";
const MONTH: &str = "(?:january|february|march|april|may|june|july|august|september|october|november|december)";
const DAY: &str = "(?:tomorrow|today|tonight|monday|tuesday|wednesday|thursday|friday|saturday|sunday)";
const UNIT: &str = "(?:minutes?|mins?|hours?|days?|weeks?|months?|years?)";

const SAYI: &str = "(?:(?:(?:yirmi|otuz|kirk|elli|on) ?)?(?:bir|iki|uc|dort|dord|bes|alti|yedi|sekiz|dokuz)|yirmi|otuz|kirk|elli|on)";
const AY: &str = "(?:ocak|subat|mart|nisan|mayis|haziran|temmuz|agustos|eylul|ekim|kasim|aralik)";
const BIRIM: &str = "(?:dakika|dk|saat|gun|hafta|ay|yil|sene)";
/// Words that a time of day comes right after.
const GUN: &str = "(?:yarin|bugun|gun|gunu|pazartesi|sali|carsamba|persembe|cuma|cumartesi|pazar|sabah|ogleden sonra|ogle|oglen|aksam|gece)";

type Read = fn(&Captures) -> Option<String>;

/// Each pattern has a group `said`, which the answer replaces.
static SPOKEN: LazyLock<Vec<(Regex, Read)>> = LazyLock::new(|| {
    fn english(found: &Captures) -> Option<String> {
        clock(number(&found["hour"])?, found.name("minute").map(|minute| minute.as_str()))
    }
    fn count(found: &Captures) -> Option<String> {
        Some(number(&found["said"])?.to_string())
    }
    fn ordinal(found: &Captures) -> Option<String> {
        Some(format!("{}th", number(&found["said"])?))
    }
    fn sayi(found: &Captures) -> Option<String> {
        Some(turkish(&found["said"])?.to_string())
    }
    let patterns: Vec<(String, Read)> = vec![
        // "quarter to nine", "at ten past three".
        (format!(r"\b(?P<said>(?:at )?(?:a )?(?P<minute>quarter|(?:{NUMBER}|\d{{1,2}})(?: minutes)?) (?P<side>past|after|to) (?P<hour>{HOUR}|\d{{1,2}}))\b"),
            |found| {
                let minute = found["minute"].trim_end_matches(" minutes");
                // "Ten to one" can also be about people.
                if minute != "quarter" && !found["said"].starts_with("at ") {
                    return None;
                }
                let minute = if minute == "quarter" { 15 } else { number(minute)? };
                let time = beside(number(&found["hour"])?, minute, &found["side"] == "to")?;
                Some(format!("at {time}"))
            }),
        (format!(r"\bhalf past (?P<said>{HOUR})\b"), count),
        (format!(r"\b(?P<said>(?P<hour>{HOUR})(?:[ -](?P<minute>{MINUTE}))?) ?(?:[ap]\.?m\b|o'?clock\b)"), english),
        (format!(r"\b(?:at|around|by|{DAY}) (?P<said>(?P<hour>{HOUR})(?:[ -](?P<minute>{MINUTE}))?)\b"), english),
        (format!(r"\b(?P<said>{NUMBER}) {UNIT}\b"), count),
        (format!(r"\b(?P<said>{ORDINAL})(?: of)? {MONTH}\b"), ordinal),
        (format!(r"\b{MONTH} (?:the )?(?P<said>{ORDINAL})\b"), ordinal),
        // Not "on the second floor".
        (format!(r"\bon the (?P<said>{ORDINAL})(?:\s*$|\s*[.,;!?]| at\b| to\b| of (?:the|every|each) month\b)"), ordinal),
        // "dokuza çeyrek kala", "beşi on geçe".
        (format!(r"\b(?P<said>(?P<hour>{SAYI}|\d{{1,2}})'?(?P<side>y?[aeiu]) (?P<minute>ceyrek|{SAYI}|\d{{1,2}}) (?P<word>kala|gece|var))\b"),
            |found| {
                let minute = &found["minute"];
                let minute = if minute == "ceyrek" { 15 } else { turkish(minute)? };
                let before = &found["word"] != "gece";
                // "Dokuza ... kala", but "dokuzu ... geçe".
                if before != found["side"].ends_with(['a', 'e']) {
                    return None;
                }
                Some(format!("saat {}", beside(turkish(&found["hour"])?, minute, before)?))
            }),
        (format!(r"\bsaat (?P<said>{SAYI})(?: bucuk(?:ta)?|'?(?:d[ae]|t[ae]|y?[ae]))?\b"), sayi),
        (format!(r"\b(?P<said>{SAYI}) bucuk(?:ta)?\b"), sayi),
        (format!(r"\b{GUN} (?P<said>{SAYI})'?(?:d[ae]|t[ae])\b"), sayi),
        (format!(r"\b(?P<said>{SAYI})'?(?:d[ae]|t[ae]) (?:(?:bana|bunu|beni) )*hatirlat"), sayi),
        (format!(r"\b(?P<said>{SAYI}) {BIRIM}(?:d[ae]|t[ae])?\b"), sayi),
        (format!(r"\b(?P<said>{SAYI}) {AY}(?:'?(?:d[ae]|t[ae]|[ae]))?\b"), sayi),
        (format!(r"\bayin (?P<said>{SAYI})'?s?[iu]nd[ae]\b"), sayi),
    ];
    patterns
        .into_iter()
        .map(|(pattern, read)| (Regex::new(&pattern).expect("a valid pattern"), read))
        .collect()
});

/// The time so many minutes before or after an hour.
fn beside(hour: u32, minutes: u32, before: bool) -> Option<String> {
    if !(1..=23).contains(&hour) || !(1..60).contains(&minutes) {
        return None;
    }
    Some(match (before, hour) {
        (false, _) => format!("{hour}:{minutes:02}"),
        (true, 1) => format!("12:{:02}", 60 - minutes),
        (true, _) => format!("{}:{:02}", hour - 1, 60 - minutes),
    })
}

fn clock(hour: u32, minute: Option<&str>) -> Option<String> {
    Some(match minute {
        Some(minute) => format!("{hour}:{:02}", number(minute.trim_start_matches("oh "))?),
        None => hour.to_string(),
    })
}

fn number(text: &str) -> Option<u32> {
    if let Ok(number) = text.parse() {
        return Some(number);
    }
    text.split([' ', '-']).try_fold(0, |sum, word| {
        let place = |list: &[&str]| list.iter().position(|known| *known == word);
        let one = place(&ONES).or_else(|| place(&ORDINALS)).map(|index| index as u32 + 1);
        let ten = TENS.iter().find(|(known, _)| *known == word).map(|(_, value)| *value);
        Some(sum + one.or(ten)?)
    })
}

fn turkish(text: &str) -> Option<u32> {
    if let Ok(number) = text.parse() {
        return Some(number);
    }
    let one = |text: &str| BIRLER.iter().find(|(known, _)| *known == text).map(|(_, value)| *value);
    let (ten, rest) = ONLAR
        .iter()
        .find_map(|(known, value)| Some((*value, text.strip_prefix(known)?.trim_start())))
        .unwrap_or((0, text));
    if rest.is_empty() { Some(ten) } else { Some(ten + one(rest)?) }
}

/// Text with its spoken times in digits, and where each part of it came from.
pub struct Digits {
    pub text: String,
    /// For each byte of `text`, and for its end, the place in the text it was made from.
    from: Vec<usize>,
}

impl Digits {
    /// `text` is in lower case and without accents.
    pub fn new(text: &str) -> Digits {
        let mut digits = Digits { text: text.to_string(), from: (0..=text.len()).collect() };
        for (pattern, read) in SPOKEN.iter() {
            let found: Vec<(Range<usize>, String)> = pattern
                .captures_iter(&digits.text)
                .filter_map(|found| Some((found.name("said")?.range(), read(&found)?)))
                .collect();
            // From the end, so that the earlier places stay right.
            for (range, number) in found.into_iter().rev() {
                let start = digits.from[range.start];
                digits.from.splice(range.clone(), std::iter::repeat_n(start, number.len()));
                digits.text.replace_range(range, &number);
            }
        }
        digits
    }

    pub fn place(&self, range: &Range<usize>) -> Range<usize> {
        self.from[range.start]..self.from[range.end]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_numbers_in_both_languages() {
        assert_eq!(number("twenty five"), Some(25));
        assert_eq!(number("twenty-first"), Some(21));
        assert_eq!(number("eleven"), Some(11));
        assert_eq!(number("eggs"), None);
        assert_eq!(turkish("on"), Some(10));
        assert_eq!(turkish("on bir"), Some(11));
        assert_eq!(turkish("ondort"), Some(14));
        assert_eq!(turkish("yirmi bes"), Some(25));
        assert_eq!(turkish("oncu"), None);
    }

    #[test]
    fn writes_times_in_digits() {
        for (said, written) in [
            ("at eleven", "at 11"),
            ("at nine thirty", "at 9:30"),
            ("at nine oh five", "at 9:05"),
            ("quarter to one", "at 12:45"),
            ("at a quarter past 3", "at 3:15"),
            ("in forty-five minutes", "in 45 minutes"),
            ("on the third of march", "on the 3th of march"),
            ("saat dokuz bucukta", "saat 9 bucukta"),
            ("dokuza ceyrek kala", "saat 8:45"),
            ("besi on gece", "saat 5:10"),
            ("yarin on birde", "yarin 11de"),
            ("yirmi bes aralik", "25 aralik"),
        ] {
            assert_eq!(Digits::new(said).text, written);
        }
    }

    #[test]
    fn leaves_other_words_alone() {
        for text in [
            "on monday", "on the second floor", "three eggs", "one of them", "bir sey", "onda kaldi",
            "bu gece", "ikide bir", "alti ustu", "ten people to one room",
        ] {
            assert_eq!(Digits::new(text).text, text);
        }
    }

    #[test]
    fn knows_where_the_digits_came_from() {
        let text = "remind me tomorrow at eleven to call";
        let digits = Digits::new(text);
        let start = digits.text.find("at 11").unwrap();
        assert_eq!(&text[digits.place(&(start..start + 5))], "at eleven");
        let end = digits.text.len();
        assert_eq!(&text[digits.place(&(end - 4..end))], "call");
    }
}
