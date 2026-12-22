//! The strings a time zone is written as, which the time-zone grids cross: every name of the zone
//! database the contract pins, the ways a name is misspelt, and the fixed offsets by the rule that
//! writes one. A grid lists no zone and no offset by hand; what an axis leaves out is named on it,
//! with why.
//!
//! The database is the contract's own, `chrono-tz` at the version `Cargo.lock` pins, so a release
//! that adds or drops a name changes the grid with it. Polars is the oracle of what each string is:
//! these axes only write strings.

use chrono_tz::TZ_VARIANTS;
use dageist_fuzz::grid::{Choices, Scale};

/// The way a string is written, which turns a name of the database into a misspelling of it, or a
/// fixed offset into one with stray characters about it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Spelling {
    #[default]
    Written,
    Lowercase,
    Uppercase,
    Capitalised,
    LeadingSpace,
    LeadingTab,
    TrailingSpace,
    TrailingNewline,
    TrailingNul,
    Quoted,
    LastLetterDropped,
    MiddleLetterDropped,
    SlashesNewlined,
    AccentedFirstLetter,
}

impl Spelling {
    /// Every spelling.
    pub const ALL: [Self; 14] = [
        Self::Written,
        Self::Lowercase,
        Self::Uppercase,
        Self::Capitalised,
        Self::LeadingSpace,
        Self::LeadingTab,
        Self::TrailingSpace,
        Self::TrailingNewline,
        Self::TrailingNul,
        Self::Quoted,
        Self::LastLetterDropped,
        Self::MiddleLetterDropped,
        Self::SlashesNewlined,
        Self::AccentedFirstLetter,
    ];

    /// What the spelling does, which labels its choice.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Written => "as written",
            Self::Lowercase => "lowercase",
            Self::Uppercase => "uppercase",
            Self::Capitalised => "each part capitalised",
            Self::LeadingSpace => "a space before",
            Self::LeadingTab => "a tab before",
            Self::TrailingSpace => "a space after",
            Self::TrailingNewline => "a newline after",
            Self::TrailingNul => "a NUL after",
            Self::Quoted => "in quotes",
            Self::LastLetterDropped => "last character dropped",
            Self::MiddleLetterDropped => "middle character dropped",
            Self::SlashesNewlined => "slashes as newlines",
            Self::AccentedFirstLetter => "combining accent on the first character",
        }
    }

    /// The string written in this spelling.
    #[must_use]
    pub fn write(self, text: &str) -> String {
        match self {
            Self::Written => text.to_owned(),
            Self::Lowercase => text.to_lowercase(),
            Self::Uppercase => text.to_uppercase(),
            Self::Capitalised => text
                .split('/')
                .map(|part| {
                    let mut letters = part.chars();
                    letters.next().map_or_else(String::new, |first| {
                        first
                            .to_uppercase()
                            .chain(letters.flat_map(char::to_lowercase))
                            .collect()
                    })
                })
                .collect::<Vec<_>>()
                .join("/"),
            Self::LeadingSpace => format!(" {text}"),
            Self::LeadingTab => format!("\t{text}"),
            Self::TrailingSpace => format!("{text} "),
            Self::TrailingNewline => format!("{text}\n"),
            Self::TrailingNul => format!("{text}\0"),
            Self::Quoted => format!("'{text}'"),
            Self::LastLetterDropped => {
                let mut letters: Vec<char> = text.chars().collect();
                letters.pop();
                letters.into_iter().collect()
            }
            Self::MiddleLetterDropped => {
                let mut letters: Vec<char> = text.chars().collect();
                if !letters.is_empty() {
                    letters.remove(letters.len() / 2);
                }
                letters.into_iter().collect()
            }
            Self::SlashesNewlined => text.replace('/', "\n"),
            Self::AccentedFirstLetter => {
                let mut letters = text.chars();
                letters.next().map_or_else(String::new, |first| {
                    format!("{first}\u{301}{}", letters.as_str())
                })
            }
        }
    }
}

/// Every spelling of [`Spelling`], as an axis named `spelling`. A spelling made of two of these at
/// once is left out, as is the folding of a non-ASCII letter.
#[must_use]
pub fn spellings() -> Choices<Spelling> {
    Spelling::ALL
        .into_iter()
        .fold(Choices::new("spelling"), |axis, spelling| {
            axis.with(spelling.label(), spelling)
        })
        .leave_out(
            "two spellings at once",
            "the zone lookup and the offset pattern read the whole string, so each branch they \
             have is reached by one spelling, and a pair would multiply the cells fourteen times \
             over",
        )
        .leave_out(
            "a non-ASCII letter folded to another case",
            "the database holds no non-ASCII name, and Polars' lookup is an exact match, so a \
             fold of a non-ASCII letter ends in the same refusal as the accent spelling",
        )
}

/// The zone group a database name is in: its area, such as `Europe`, the fixed offsets of `Etc`
/// apart from its other names, or `no area` for a name such as `UTC`, `CET` or `Japan`.
#[must_use]
pub fn kind_of_zone(name: &str) -> &str {
    match name.split_once('/') {
        None => "no area",
        Some(("Etc", rest))
            if rest.starts_with("GMT") && rest.ends_with(|c: char| c.is_ascii_digit()) =>
        {
            "fixed offset of Etc"
        }
        Some((area, _)) => area,
    }
}

/// Every name the zone database holds, canonical or an alias of another, as an axis named
/// `database name`.
#[must_use]
pub fn database_names() -> Choices<String> {
    TZ_VARIANTS
        .iter()
        .fold(Choices::new("database name"), |axis, zone| {
            axis.with(zone.name(), zone.name().to_owned())
        })
}

/// The strings that are no name of the database or that the database spells another way, each named
/// by what it probes: none of them is a name a rule derives from the database, so each is here for
/// the branch it reaches in Polars' parsing of a string.
///
/// - the empty string is no zone, and `*` is the selector, which Polars takes before the database;
/// - a word, whitespace and blank lines are refused with the string in the reason, and the blank
///   lines split the reason from its hint;
/// - a string of a script the database does not use is refused whole;
/// - an area and a city the database lacks is the typical refusal, with a hint;
/// - a city one letter short, and an accent composed or combining inside a name, are refused whole
///   whatever the database holds near them, and the three keep the strings the first version of the
///   grid listed;
/// - `Z`, `UTC+1` and `GMT-5` are the ways other standards write UTC and an offset, which the
///   database does not spell;
/// - every `Etc/GMT` offset from -15 to +15 that the database lacks is the edge of what its fixed
///   offsets reach.
#[must_use]
pub fn probes() -> Choices<String> {
    let mut axis = Choices::new("probe");
    for (label, text) in [
        ("the empty string", ""),
        ("the selector", "*"),
        ("a word of no zone", "foo"),
        ("whitespace only", " \t"),
        ("blank lines only", "\n\n"),
        ("a non-Latin script", "東京"),
        ("an area and a city the database lacks", "Not/AZone"),
        ("the ISO 8601 designator of UTC", "Z"),
        ("UTC with an offset", "UTC+1"),
        ("GMT with an offset", "GMT-5"),
        ("a city one letter short of Berlin", "Europe/Belin"),
        (
            "a composed accented capital in an area",
            "\u{c9}urope/Berlin",
        ),
        ("a combining accent inside a city", "Europe/Be\u{301}rlin"),
    ] {
        axis = axis.with(label, text.to_owned());
    }
    for sign in ['+', '-'] {
        for hours in 0..=15 {
            let name = format!("Etc/GMT{sign}{hours}");
            if !TZ_VARIANTS.iter().any(|zone| zone.name() == name) {
                axis = axis.with(format!("{name}, which the database lacks"), name);
            }
        }
    }
    axis
}

/// Every string of [`database_names`] and [`probes`], as an axis named `string`. A quick run keeps
/// the first name of each zone group ([`kind_of_zone`]) and every probe.
#[must_use]
pub fn time_zone_strings() -> Choices<String> {
    database_names().and(probes()).named("string").one_of_each(
        Scale::of_run(),
        "zone group, and every probe",
        |label, text| {
            if label == text {
                (0, kind_of_zone(text).to_owned())
            } else {
                (1, label.to_owned())
            }
        },
    )
}

/// The signs a fixed offset is written with: none, `+`, `-`, the minus sign of Unicode, and two
/// of them. The other dashes of Unicode are left out.
#[must_use]
pub fn signs() -> Choices<&'static str> {
    Choices::of(
        "sign",
        ["", "+", "-", "\u{2212}", "++", "+-"].map(|sign| (format!("{sign:?}"), sign)),
    )
    .leave_out(
        "other dashes",
        "Polars' sign is the ASCII `-` or `+` of a character class, so every other dash is \
         refused as the minus sign of Unicode is",
    )
}

/// The hours a fixed offset is written with, by rule: each two-digit hour from 0 to 15, which is
/// every hour the pattern accepts and the first it refuses, with 19, 20, 24 and 99, which end a
/// decade, start the next, make a day and are the largest two digits; the one-digit hours; the
/// three-digit form of the first hour, the last accepted and the first refused; the last accepted
/// written in the digits of Arabic-Indic and of the full-width forms. Hours of more than three
/// digits are left out, as are the digits of other scripts.
#[must_use]
pub fn hours() -> Choices<String> {
    let mut axis = Choices::new("hour");
    for hour in (0..=15).chain([19, 20, 24, 99]) {
        axis = axis.with(format!("{hour:02}"), format!("{hour:02}"));
    }
    for hour in 0..=9 {
        axis = axis.with(hour.to_string(), hour.to_string());
    }
    for hour in [0, 14, 15] {
        axis = axis.with(format!("{hour:03}"), format!("{hour:03}"));
    }
    for (name, zero) in [("Arabic-Indic", '\u{660}'), ("full-width", '\u{ff10}')] {
        let text: String = "14"
            .chars()
            .map(|digit| {
                char::from_u32(zero as u32 + digit.to_digit(10).unwrap_or(0)).unwrap_or(digit)
            })
            .collect();
        axis = axis.with(format!("14 in {name} digits"), text);
    }
    axis.leave_out(
        "hours of four or more digits",
        "the pattern anchors both ends and reads two hour digits, so a longer run fails as the \
         three-digit forms do",
    )
    .leave_out(
        "digits of the other scripts",
        "the pattern's digits are ASCII, so every other script is refused as the two held are",
    )
}

/// The separators between the hour and the minute: none, a colon, two, a space, a colon and a
/// space, and a full stop. Every other punctuation is left out.
#[must_use]
pub fn separators() -> Choices<&'static str> {
    Choices::of(
        "separator",
        ["", ":", "::", " ", ": ", "."].map(|separator| (format!("{separator:?}"), separator)),
    )
    .leave_out(
        "other punctuation",
        "the pattern's separator is an optional colon, so any other character is refused as the \
         space and the full stop are",
    )
}

/// The minutes after the hour: none, the two-digit minutes at the edges of the hour (00, 01, 30,
/// 59, 60 and 99), the one-digit and three-digit forms of 0, and 00 in Arabic-Indic digits.
#[must_use]
pub fn minutes() -> Choices<String> {
    let mut axis = Choices::new("minute").with("none", String::new());
    for minute in [0, 1, 30, 59, 60, 99] {
        axis = axis.with(format!("{minute:02}"), format!("{minute:02}"));
    }
    axis.with("0", "0".to_owned())
        .with("000", "000".to_owned())
        .with("00 in Arabic-Indic digits", "\u{660}\u{660}".to_owned())
        .leave_out(
            "seconds",
            "the pattern ends at the minute, so a string with seconds is refused as the three-digit \
             minutes are",
        )
}

/// The string of a fixed offset written from its parts.
#[must_use]
pub fn offset(sign: &str, hour: &str, separator: &str, minute: &str) -> String {
    format!("{sign}{hour}{separator}{minute}")
}
