//! The English language file against the catalogue and against the
//! storyboard's wording.

use std::collections::BTreeSet;

use crate::catalog::{SummaryPhrase, SummaryWord, Words, WordsError, english};
use dageist_catalog::{Applies, Dtypes, Entry, Family, Kind, entries};

const ENGLISH: &str = include_str!("../en.toml");

/// What the editor shows that is not Polars' own name and `changed` does not
/// list: for an entry its name without the owner, for a parameter its Python
/// name, for a choice its word.
fn unlisted_differences(words: &Words) -> Vec<String> {
    let listed: BTreeSet<&str> = words.changed().iter().map(String::as_str).collect();
    let mut differences = Vec::new();
    for entry in entries() {
        let id = entry.id();
        let polars_name = id.as_str().split_once('.').expect("an owner").1;
        if words.entry_name(id) != Some(polars_name) && !listed.contains(id.as_str()) {
            differences.push(id.as_str().to_owned());
        }
        for parameter in entry.parameters() {
            let key = format!("{}#{}", id.as_str(), parameter.name());
            if words.parameter_name(id, parameter.name()) != Some(parameter.name())
                && !listed.contains(key.as_str())
            {
                differences.push(key.clone());
            }
            if let Kind::Choice(choices) = parameter.kind() {
                for word in choices {
                    let key = format!("{key}#{word}");
                    if words.choice_word(id, parameter.name(), word) != Some(*word)
                        && !listed.contains(key.as_str())
                    {
                        differences.push(key);
                    }
                }
            }
        }
    }
    differences
}

#[test]
fn every_entry_parameter_and_choice_has_its_words() {
    let words = english();
    for entry in entries() {
        let id = entry.id();
        let shown = id.as_str();
        assert!(words.entry_name(id).is_some(), "{shown} has no name");
        assert!(words.entry_hint(id).is_some(), "{shown} has no hint");
        // Only the steps of a table's list have a head.
        assert_eq!(
            words.entry_head(id).is_some(),
            entry.applies() == Applies::Frame,
            "{shown}: a head belongs to a frame step and to nothing else"
        );
        for parameter in entry.parameters() {
            let name = parameter.name();
            assert!(
                words.parameter_name(id, name).is_some(),
                "{shown} {name} has no name"
            );
            assert!(
                words.parameter_hint(id, name).is_some(),
                "{shown} {name} has no hint"
            );
            if let Kind::Choice(choices) = parameter.kind() {
                for word in choices {
                    assert!(
                        words.choice_word(id, name, word).is_some(),
                        "{shown} {name} has no word for {word}"
                    );
                }
            }
        }
    }
}

#[test]
fn every_family_and_group_of_dtypes_has_its_words() {
    let words = english();
    for family in Family::ALL {
        assert!(
            words.family_title(family).is_some(),
            "{} has no title",
            family.key()
        );
    }
    for dtypes in Dtypes::ALL {
        assert!(
            words.dtypes_name(dtypes).is_some(),
            "{} has no name",
            dtypes.key()
        );
        assert!(
            words.dtypes_hint(dtypes).is_some(),
            "{} has no hint",
            dtypes.key()
        );
    }
}

#[test]
fn the_file_names_nothing_the_catalogue_lacks() {
    let words = english();
    let named = words.named();

    let ids: BTreeSet<&str> = entries().iter().map(|entry| entry.id().as_str()).collect();
    for id in &named.entries {
        assert!(
            ids.contains(id),
            "the file names an entry, {id}, the catalogue lacks"
        );
    }

    let parameters: BTreeSet<(&str, &str)> = entries()
        .iter()
        .flat_map(|entry| {
            entry
                .parameters()
                .iter()
                .map(move |parameter| (entry.id().as_str(), parameter.name()))
        })
        .collect();
    for pair in &named.parameters {
        assert!(
            parameters.contains(pair),
            "the file names a parameter the catalogue lacks: {pair:?}"
        );
    }

    let choices: BTreeSet<(&str, &str, &str)> = entries()
        .iter()
        .flat_map(|entry| {
            entry.parameters().iter().flat_map(move |parameter| {
                let words: &[&str] = match parameter.kind() {
                    Kind::Choice(words) => words,
                    _ => &[],
                };
                words
                    .iter()
                    .map(move |word| (entry.id().as_str(), parameter.name(), *word))
            })
        })
        .collect();
    for triple in &named.choices {
        assert!(
            choices.contains(triple),
            "the file names a choice the catalogue lacks: {triple:?}"
        );
    }

    let families: BTreeSet<&str> = Family::ALL.iter().map(|family| family.key()).collect();
    for key in &named.families {
        assert!(
            families.contains(key),
            "the file names a family the catalogue lacks: {key}"
        );
    }
    let dtypes: BTreeSet<&str> = Dtypes::ALL.iter().map(|group| group.key()).collect();
    for key in &named.dtypes {
        assert!(
            dtypes.contains(key),
            "the file names a dtype group the catalogue lacks: {key}"
        );
    }
}

#[test]
fn changed_names_only_what_the_catalogue_has() {
    let known: BTreeSet<String> = entries()
        .iter()
        .flat_map(|entry| {
            let id = entry.id().as_str().to_owned();
            let parameters: Vec<String> = entry
                .parameters()
                .iter()
                .flat_map(|parameter| {
                    let key = format!("{id}#{}", parameter.name());
                    let words: &[&str] = match parameter.kind() {
                        Kind::Choice(words) => words,
                        _ => &[],
                    };
                    let mut keys: Vec<String> =
                        words.iter().map(|word| format!("{key}#{word}")).collect();
                    keys.push(key);
                    keys
                })
                .collect();
            std::iter::once(id).chain(parameters)
        })
        .collect();
    for name in english().changed() {
        assert!(
            known.contains(name),
            "changed lists {name}, which the catalogue lacks"
        );
    }
}

#[test]
fn english_shows_polars_names_unless_the_file_lists_them_as_changed() {
    assert_eq!(unlisted_differences(english()), Vec::<String>::new());
}

#[test]
fn a_name_that_differs_from_polars_is_caught_unless_it_is_listed_as_changed() {
    let renamed = ENGLISH.replacen("name = \"shift\"", "name = \"move\"", 1);
    assert_ne!(renamed, ENGLISH, "the file names shift");
    let words = Words::parse(&renamed).expect("a language file");
    assert_eq!(unlisted_differences(&words), ["Expr.shift"]);

    let listed = renamed.replacen("changed = [", "changed = [\"Expr.shift\", ", 1);
    let words = Words::parse(&listed).expect("a language file");
    assert_eq!(unlisted_differences(&words), Vec::<String>::new());

    let parameter = ENGLISH.replacen("name = \"fill_value\"", "name = \"fill\"", 1);
    let words = Words::parse(&parameter).expect("a language file");
    assert_eq!(unlisted_differences(&words), ["Expr.shift#fill_value"]);

    let choice = ENGLISH.replacen("join = \"join\"", "join = \"collect\"", 1);
    let words = Words::parse(&choice).expect("a language file");
    assert_eq!(
        unlisted_differences(&words),
        ["Expr.over#mapping_strategy#join"]
    );
}

#[test]
fn english_steps_are_headed_as_the_storyboard_settled() {
    let words = english();
    let id = |text: &str| dageist_catalog::entry(text).expect("an entry").id();
    // `.agents/skills/dageist-view/references/step-editor.md`, section Words: a step is named
    // for what it does to the table.
    let heads = [
        ("LazyFrame.with_columns", "Add column"),
        ("LazyFrame.filter", "Filter table"),
        ("LazyFrame.sort", "Sort table"),
        ("LazyFrame.select", "Select"),
        ("LazyFrame.rename", "Rename"),
        ("LazyFrame.join", "Join table"),
        ("LazyFrame.pivot", "Pivot table"),
    ];
    for (entry, head) in heads {
        assert_eq!(words.entry_head(id(entry)), Some(head), "{entry}");
    }
    // The same section: methods keep their Polars names.
    assert_eq!(
        words.entry_name(id("Expr.dt.offset_by")),
        Some("dt.offset_by")
    );
    assert_eq!(words.entry_name(id("polars.col")), Some("col"));
}

#[test]
fn a_word_the_file_lacks_is_none() {
    let words = english();
    let shift = dageist_catalog::entry("Expr.shift").expect("an entry").id();
    assert_eq!(words.parameter_name(shift, "nope"), None);
    assert_eq!(words.choice_word(shift, "n", "word"), None);
    assert_eq!(words.entry_head(shift), None);
}

#[test]
fn a_language_file_with_a_fault_is_refused_with_where_it_is() {
    assert!(matches!(
        Words::parse("changed = ["),
        Err(WordsError::Syntax(_))
    ));

    let no_name = "[entries.\"Expr.shift\"]\nhint = \"h\"\n";
    assert_eq!(
        Words::parse(no_name).unwrap_err(),
        WordsError::Missing {
            path: "entries.\"Expr.shift\".name".to_owned()
        }
    );

    let wrong_type = "[families.rows]\ntitle = 3\n";
    assert_eq!(
        Words::parse(wrong_type).unwrap_err(),
        WordsError::WrongType {
            path: "families.rows.title".to_owned(),
            expected: "string"
        }
    );

    let unknown = "[entries.\"Expr.shift\"]\nname = \"n\"\nhint = \"h\"\nshout = \"x\"\n";
    assert_eq!(
        Words::parse(unknown).unwrap_err(),
        WordsError::Unknown {
            path: "entries.\"Expr.shift\".shout".to_owned()
        }
    );

    let in_parameter = "[entries.\"Expr.shift\"]\nname = \"n\"\nhint = \"h\"\n\
                        [entries.\"Expr.shift\".parameters.n]\nname = \"n\"\n";
    assert_eq!(
        Words::parse(in_parameter).unwrap_err(),
        WordsError::Missing {
            path: "entries.\"Expr.shift\".parameters.n.hint".to_owned()
        }
    );

    assert_eq!(
        Words::parse("mystery = 1").unwrap_err(),
        WordsError::Unknown {
            path: "mystery".to_owned()
        }
    );
}

/// One phrase for each word, with something in every placeholder.
fn one_phrase_of_each() -> Vec<SummaryPhrase<'static>> {
    vec![
        SummaryPhrase::NoColumns,
        SummaryPhrase::Columns { count: 4 },
        SummaryPhrase::Tables { count: 4 },
        SummaryPhrase::SortedBy { columns: "a" },
        SummaryPhrase::GroupedBy { columns: "a" },
        SummaryPhrase::JoinedOn {
            table: "t",
            columns: "a",
        },
        SummaryPhrase::MergedBy {
            table: "t",
            columns: "a",
        },
        SummaryPhrase::PivotedOn { column: "a" },
        SummaryPhrase::Renamed { from: "a", to: "b" },
        SummaryPhrase::EveryColumn { dtype: "Int64" },
        SummaryPhrase::Compared {
            column: "a",
            sign: "==",
            value: "1",
        },
        SummaryPhrase::Column,
        SummaryPhrase::Name,
        SummaryPhrase::Value,
        SummaryPhrase::Condition,
        SummaryPhrase::AllOf { count: 3 },
        SummaryPhrase::Worked,
        SummaryPhrase::Equal,
        SummaryPhrase::NotEqual,
        SummaryPhrase::Greater,
        SummaryPhrase::AtLeast,
        SummaryPhrase::Less,
        SummaryPhrase::AtMost,
        SummaryPhrase::Separator,
    ]
}

#[test]
fn every_summary_word_has_a_phrase_that_fills_exactly_its_placeholders() {
    let words = english();
    let phrases = one_phrase_of_each();
    let said: BTreeSet<&str> = phrases.iter().map(|phrase| phrase.word().key()).collect();
    let listed: BTreeSet<&str> = SummaryWord::ALL.iter().map(|word| word.key()).collect();
    assert_eq!(said, listed, "a phrase for each word");
    for phrase in phrases {
        let word = phrase.word();
        let mut filled: Vec<&str> = phrase
            .fill()
            .iter()
            .map(|(placeholder, _)| *placeholder)
            .collect();
        filled.sort_unstable();
        let mut expected = word.placeholders().to_vec();
        expected.sort_unstable();
        assert_eq!(
            filled,
            expected,
            "the placeholders {} is filled at",
            word.key()
        );
        let text = words.say(phrase);
        assert!(!text.is_empty(), "{} has no words", word.key());
        assert!(
            !text.contains('{'),
            "{} has a placeholder left: {text}",
            word.key()
        );
    }
    assert_eq!(
        words.say(SummaryPhrase::JoinedOn {
            table: "step_sla",
            columns: "a, b"
        }),
        "step_sla on a, b"
    );
    assert_eq!(
        words.say(SummaryPhrase::Renamed { from: "a", to: "b" }),
        "a → b"
    );
    assert_eq!(
        words.say(SummaryPhrase::EveryColumn { dtype: "Float64" }),
        "every column → Float64"
    );
    assert_eq!(words.say(SummaryPhrase::Separator), ", ");
}

#[test]
fn each_placeholder_is_filled_once_whatever_it_is_filled_with() {
    let words = english();
    assert_eq!(
        words.say(SummaryPhrase::Compared {
            column: "{value}",
            sign: "{field}",
            value: "{sign}",
        }),
        "{value} {field} {sign}"
    );
}

#[test]
fn a_language_file_with_a_summary_word_missing_or_in_the_wrong_placeholder_is_refused() {
    let english = ENGLISH.lines().collect::<Vec<_>>().join("\n");
    // A file with no summary table gives no words, as one with no entries gives no entry.
    let (without, _) = english
        .split_once("\n[summary]")
        .expect("the file has a summary");
    let words = Words::parse(without).expect("a language file");
    assert_eq!(words.say(SummaryPhrase::NoColumns), "");

    let wrong_placeholder = english.replacen("{count} columns", "{number} columns", 1);
    assert_eq!(
        Words::parse(&wrong_placeholder).unwrap_err(),
        WordsError::Placeholders {
            path: "summary.columns".to_owned(),
            expected: &["count"]
        }
    );

    let unknown = english.replacen("[summary]", "[summary]\nshout = \"x\"", 1);
    assert_eq!(
        Words::parse(&unknown).unwrap_err(),
        WordsError::Unknown {
            path: "summary.shout".to_owned()
        }
    );

    let absent = english.replacen("no_columns = \"no columns\"\n", "", 1);
    assert_eq!(
        Words::parse(&absent).unwrap_err(),
        WordsError::Missing {
            path: "summary.no_columns".to_owned()
        }
    );
}

#[test]
fn the_shown_names_of_and_or_and_not_are_those_without_pythons_underscore() {
    let words = english();
    let shown = |id: &str| {
        let entry = dageist_catalog::entry(id).expect("an entry");
        words.entry_name(entry.id())
    };
    assert_eq!(shown("Expr.and_"), Some("and"));
    assert_eq!(shown("Expr.or_"), Some("or"));
    assert_eq!(shown("Expr.not_"), Some("not"));
}

#[test]
fn the_abbreviations_of_the_maths_are_shown_as_polars_names_them_and_the_hint_says_it_in_words() {
    // A name is Polars' own unless the only change is Python's trailing underscore, so `cbrt`,
    // `erf`, `erfc` and `round_sig_figs` are shown as they are and nothing lists them as changed.
    // The hint is where the plain words go.
    let words = english();
    let cases = [
        ("Expr.cbrt", "cbrt", "cube root"),
        ("Expr.erf", "erf", "error function"),
        ("Expr.erfc", "erfc", "complementary error function"),
        (
            "Expr.round_sig_figs",
            "round_sig_figs",
            "rounded to a number of significant figures",
        ),
    ];
    for (id, name, hint) in cases {
        let entry = dageist_catalog::entry(id).expect("an entry");
        assert_eq!(words.entry_name(entry.id()), Some(name), "{id}");
        assert_eq!(words.entry_hint(entry.id()), Some(hint), "{id}");
        assert!(
            !words.changed().iter().any(|listed| listed.starts_with(id)),
            "{id} is listed as changed"
        );
    }
}

#[test]
fn every_name_listed_as_changed_is_shown_differently_from_polars() {
    let words = english();
    assert!(!words.changed().is_empty());
    for name in words.changed() {
        let mut parts = name.split('#');
        let id = parts.next().expect("an entry");
        let entry = dageist_catalog::entry(id).unwrap_or_else(|| panic!("{name} names no entry"));
        let polars_name = id.split_once('.').expect("an owner").1;
        match (parts.next(), parts.next()) {
            (None, _) => assert_ne!(
                words.entry_name(entry.id()),
                Some(polars_name),
                "{name} is listed as changed and shown as Polars names it"
            ),
            (Some(parameter), None) => assert_ne!(
                words.parameter_name(entry.id(), parameter),
                Some(parameter),
                "{name} is listed as changed and shown as Polars names it"
            ),
            (Some(parameter), Some(word)) => assert_ne!(
                words.choice_word(entry.id(), parameter, word),
                Some(word),
                "{name} is listed as changed and shown as Polars names it"
            ),
        }
    }
}

#[test]
fn only_a_parameter_that_may_be_given_none_has_the_words_for_it() {
    let words = english();
    for entry in entries() {
        for parameter in entry.parameters() {
            let has = words.parameter_none(entry.id(), parameter.name()).is_some();
            assert_eq!(
                has,
                parameter.takes_no_time_zone(),
                "{}#{}",
                entry.id().as_str(),
                parameter.name()
            );
        }
    }
}

/// The phrases of the "Not" column of `TERMINOLOGY.md` that a hint never holds, with the plural
/// of each where the noun it turns on is not the last word. "a number" is left out: as "a number
/// of", which Polars' docstrings write for a count, it names no float.
const PARAPHRASES: [&str; 52] = [
    "empty value",
    "not a number",
    "whole number",
    "number with a fraction",
    "numbers with a fraction",
    "true-or-false value",
    "a text",
    "moment of no time zone",
    "moments of no time zone",
    "calendar day",
    "time of day",
    "times of day",
    "length of time",
    "lengths of time",
    "list of one length",
    "lists of one length",
    "value of several parts",
    "values of several parts",
    "the dtype two values meet in",
    "field for a frame's column",
    "fields for a frame's column",
    "place an expression stands",
    "places an expression stands",
    "method that gives one value",
    "methods that give one value",
    "method that keeps the rows",
    "methods that keep the rows",
    "typed in",
    "written without a dtype",
    "read as",
    "bit by bit",
    "past the end",
    "text that matches",
    "texts that match",
    "text of the form",
    "texts of the form",
    "start of 1970",
    "plans the step",
    "runs the rows",
    "both its engines",
    "clock read twice",
    "clocks read twice",
    "clock never read",
    "clocks never read",
    "below nothing",
    "other than nothing",
    "for a string read into another dtype",
    "for strings read into another dtype",
    "each list",
    "each array",
    "for the value of one row",
    "for the values of one row",
];

/// The single words of the "Not" column of `TERMINOLOGY.md` that a hint never holds, unless the
/// word is the name of a parameter of the same entry.
const PARAPHRASED_WORDS: [&str; 5] = ["moment", "text", "place", "flag", "chain"];

/// The parts of the catalogue whose hints are held to the standard terms. Each entry gets its part
/// from its owner, namespace and family, and is thus held from the day it is added.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    /// The frame and group-by classes: `LazyFrame`, `LazyGroupBy` and any other.
    Frames,
    /// The `Expr` methods outside a namespace whose family is `rows`, `cumulative`, `rolling` or
    /// `window`.
    RowMethods,
    /// Every other `Expr` method outside a namespace.
    ExpressionMethods,
    /// The methods of the `str` and `name` namespaces.
    StringAndNameMethods,
    /// The methods of the `dt`, `list`, `arr` and `struct` namespaces, and of any other `Expr`
    /// namespace.
    NamespaceMethods,
    /// The functions of `polars` and the classes of the `when`-`then`-`otherwise` expression:
    /// `When`, `Then`, `ChainedWhen` and `ChainedThen`.
    Functions,
}

/// The part that holds an entry, or `None` for an entry of an owner no part holds.
fn part(entry: &Entry) -> Option<Part> {
    let (owner, method) = entry.id().as_str().split_once('.').expect("an owner");
    if owner.ends_with("Frame") || owner.ends_with("GroupBy") {
        return Some(Part::Frames);
    }
    let in_a_namespace = method.contains('.');
    match (owner, in_a_namespace, entry.family()) {
        ("Expr", false, Family::Rows | Family::Cumulative | Family::Rolling | Family::Window) => {
            Some(Part::RowMethods)
        }
        ("Expr", false, _) => Some(Part::ExpressionMethods),
        ("Expr", true, _) if method.starts_with("str.") || method.starts_with("name.") => {
            Some(Part::StringAndNameMethods)
        }
        ("Expr", true, _) => Some(Part::NamespaceMethods),
        ("polars" | "When" | "Then" | "ChainedWhen" | "ChainedThen", _, _) => Some(Part::Functions),
        _ => None,
    }
}

/// The lowercase words of a string, split at everything but a letter, a digit or `_`, so that a
/// parameter name such as `in_place` stays one word.
fn words_of(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Each phrase or word of the lists that a hint holds as whole words, its plural included; a
/// single word that names a parameter of the entry is not counted.
fn paraphrases_in(hint: &str, parameters: &BTreeSet<&str>) -> Vec<&'static str> {
    let words = words_of(hint);
    let is = |word: &str, wanted: &str| word == wanted || word.strip_suffix('s') == Some(wanted);
    let mut found = Vec::new();
    for phrase in PARAPHRASES {
        let wanted = words_of(phrase);
        let (last, before) = wanted.split_last().expect("a word");
        let held = words.windows(wanted.len()).any(|window| {
            let (window_last, window_before) = window.split_last().expect("a word");
            window_before == before && is(window_last, last)
        });
        if held {
            found.push(phrase);
        }
    }
    for wanted in PARAPHRASED_WORDS {
        if !parameters.contains(wanted) && words.iter().any(|word| is(word, wanted)) {
            found.push(wanted);
        }
    }
    found
}

/// Every hint, parameter hint and `none_hint` of the entries of a part that holds a phrase or
/// word of the lists, or that only repeats its parameter's name.
fn hints_out_of_standard_terms(words: &Words, held: Part) -> Vec<String> {
    let mut faults = Vec::new();
    for entry in entries().iter().filter(|entry| part(entry) == Some(held)) {
        let id = entry.id();
        let parameters: BTreeSet<&str> = entry
            .parameters()
            .iter()
            .map(|parameter| parameter.name())
            .collect();
        let mut hints = vec![(id.as_str().to_owned(), words.entry_hint(id))];
        for parameter in entry.parameters() {
            let name = parameter.name();
            let hint = words.parameter_hint(id, name);
            if hint.is_some_and(|hint| hint.to_lowercase().replace(' ', "_") == name) {
                faults.push(format!("{}#{name}: the hint repeats its name", id.as_str()));
            }
            hints.push((format!("{}#{name}", id.as_str()), hint));
            if let Some((_, none_hint)) = words.parameter_none(id, name) {
                hints.push((format!("{}#{name} none_hint", id.as_str()), Some(none_hint)));
            }
        }
        for (key, hint) in hints {
            let hint = hint.unwrap_or_default();
            for paraphrase in paraphrases_in(hint, &parameters) {
                faults.push(format!("{key}: \"{hint}\" holds \"{paraphrase}\""));
            }
        }
    }
    faults
}

#[test]
fn a_hint_that_holds_a_paraphrase_or_repeats_its_name_is_caught() {
    let none = BTreeSet::new();
    assert_eq!(
        paraphrases_in("the rows that hold an empty value left out", &none),
        ["empty value"]
    );
    assert_eq!(
        paraphrases_in("Empty Values filled", &none),
        ["empty value"]
    );
    assert_eq!(paraphrases_in("index of the places", &none), ["place"]);
    assert_eq!(
        paraphrases_in("lengths of time apart", &none),
        ["lengths of time"]
    );
    assert_eq!(
        paraphrases_in("replace in_place", &none),
        Vec::<&str>::new()
    );
    let text = BTreeSet::from(["text"]);
    assert_eq!(
        paraphrases_in("the text to search", &text),
        Vec::<&str>::new()
    );

    let id = |text: &str| dageist_catalog::entry(text).expect("an entry").id();
    let sort = id("LazyFrame.sort");
    let english = ENGLISH.lines().collect::<Vec<_>>().join("\n");
    let descending =
        "[entries.\"LazyFrame.sort\".parameters.descending]\nname = \"descending\"\nhint = ";
    let (before, after) = english
        .split_once(descending)
        .expect("the descending of sort");
    let (_, after) = after.split_once('\n').expect("a line after the hint");
    let repeated = format!("{before}{descending}\"descending\"\n{after}");
    let words = Words::parse(&repeated).expect("a language file");
    assert_eq!(words.parameter_hint(sort, "descending"), Some("descending"));
    assert_eq!(
        hints_out_of_standard_terms(&words, Part::Frames),
        ["LazyFrame.sort#descending: the hint repeats its name"]
    );
}

#[test]
fn the_hints_of_the_frame_steps_are_in_standard_terms() {
    assert_eq!(
        hints_out_of_standard_terms(english(), Part::Frames),
        Vec::<String>::new()
    );
}

#[test]
fn the_hints_of_the_row_cumulative_rolling_and_window_methods_are_in_standard_terms() {
    assert_eq!(
        hints_out_of_standard_terms(english(), Part::RowMethods),
        Vec::<String>::new()
    );
}

#[test]
fn the_hints_of_the_other_expression_methods_are_in_standard_terms() {
    assert_eq!(
        hints_out_of_standard_terms(english(), Part::ExpressionMethods),
        Vec::<String>::new()
    );
}

#[test]
fn the_hints_of_the_str_and_name_methods_are_in_standard_terms() {
    assert_eq!(
        hints_out_of_standard_terms(english(), Part::StringAndNameMethods),
        Vec::<String>::new()
    );
}

#[test]
fn the_hints_of_the_dt_list_arr_and_struct_methods_are_in_standard_terms() {
    assert_eq!(
        hints_out_of_standard_terms(english(), Part::NamespaceMethods),
        Vec::<String>::new()
    );
}

#[test]
fn the_hints_of_the_polars_functions_and_of_when_then_and_otherwise_are_in_standard_terms() {
    assert_eq!(
        hints_out_of_standard_terms(english(), Part::Functions),
        Vec::<String>::new()
    );
}

#[test]
fn every_entry_is_in_a_part_whose_hints_are_held() {
    let outside: Vec<&str> = entries()
        .iter()
        .filter(|entry| part(entry).is_none())
        .map(|entry| entry.id().as_str())
        .collect();
    assert_eq!(outside, Vec::<&str>::new());
}

/// Every family title, dtype hint, step head and summary word of a language file that holds a
/// phrase or word of the lists, and every summary word that calls a frame's columns fields. A
/// summary word is held as it is said, each placeholder filled by [`one_phrase_of_each`], so that
/// the name of a placeholder such as `{fields}` is not read as a word.
fn titles_heads_and_summary_out_of_standard_terms(words: &Words) -> Vec<String> {
    let mut texts = Vec::new();
    for family in Family::ALL {
        let title = words.family_title(family).unwrap_or_default().to_owned();
        texts.push((format!("families.{}", family.key()), title));
    }
    for dtypes in Dtypes::ALL {
        let hint = words.dtypes_hint(dtypes).unwrap_or_default().to_owned();
        texts.push((format!("dtypes.{} hint", dtypes.key()), hint));
    }
    for entry in entries() {
        if let Some(head) = words.entry_head(entry.id()) {
            texts.push((format!("{} head", entry.id().as_str()), head.to_owned()));
        }
    }
    let mut faults = Vec::new();
    for phrase in one_phrase_of_each() {
        let key = format!("summary.{}", phrase.word().key());
        let said = words.say(phrase);
        if words_of(&said)
            .iter()
            .any(|word| word == "field" || word == "fields")
        {
            faults.push(format!("{key}: \"{said}\" calls a frame's columns fields"));
        }
        texts.push((key, said));
    }
    let none = BTreeSet::new();
    for (key, text) in texts {
        for paraphrase in paraphrases_in(&text, &none) {
            faults.push(format!("{key}: \"{text}\" holds \"{paraphrase}\""));
        }
    }
    faults
}

#[test]
fn a_title_head_or_summary_word_that_holds_a_paraphrase_or_calls_columns_fields_is_caught() {
    let english = ENGLISH.lines().collect::<Vec<_>>().join("\n");
    let faulty = english
        .replacen(
            "title = \"Rows · filter, gather, slice, shift, diff\"",
            "title = \"Rows · some rows at other places\"",
            1,
        )
        .replacen("hint = \"UTF-8 strings\"", "hint = \"text\"", 1)
        .replacen("head = \"Fill nulls\"", "head = \"Fill empty values\"", 1)
        .replacen(
            "columns = \"{count} columns\"",
            "columns = \"{count} fields\"",
            1,
        );
    let words = Words::parse(&faulty).expect("a language file");
    assert_eq!(
        titles_heads_and_summary_out_of_standard_terms(&words),
        [
            "summary.columns: \"4 fields\" calls a frame's columns fields",
            "families.rows: \"Rows · some rows at other places\" holds \"place\"",
            "dtypes.String hint: \"text\" holds \"text\"",
            "LazyFrame.fill_null head: \"Fill empty values\" holds \"empty value\"",
        ]
    );
}

#[test]
fn the_family_titles_dtype_hints_step_heads_and_summary_words_are_in_standard_terms() {
    assert_eq!(
        titles_heads_and_summary_out_of_standard_terms(english()),
        Vec::<String>::new()
    );
}
