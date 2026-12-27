//! The catalogue against `api/polars/python.txt`, the committed inventory of
//! Python Polars' public API, which is the authority for item names, their
//! parameters and their defaults.

use std::collections::BTreeSet;

use crate::{
    Applies, Family, Kind, Parameter, ParameterDefault, Reason, Shape, Variadic, entries, entry,
    left_out,
};

const INVENTORY: &str = include_str!("../../../../api/polars/python.txt");

/// One line of the inventory: an item and its signature.
pub(super) struct Item {
    pub(super) id: String,
    /// The parameters as written, `*` and `/` markers left out.
    pub(super) parameters: Vec<String>,
    /// The parameters Python takes only by their names: those after a bare
    /// `*` or a starred parameter, other than a double-starred one.
    pub(super) keyword_only: Vec<String>,
    /// The parameter written `*name`, and the one written `**name`.
    pub(super) starred: Option<String>,
    pub(super) double_starred: Option<String>,
    pub(super) deprecated: bool,
}

/// Splits `text` at the commas that are not inside brackets or quotes.
fn split_parameters(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let (mut depth, mut quote, mut start) = (0_i32, None::<char>, 0);
    for (at, character) in text.char_indices() {
        match (quote, character) {
            (Some(open), _) if character == open => quote = None,
            (Some(_), _) => {}
            (None, '\'' | '"') => quote = Some(character),
            (None, '(' | '[' | '{') => depth += 1,
            (None, ')' | ']' | '}') => depth -= 1,
            (None, ',') if depth == 0 => {
                parts.push(text[start..at].trim().to_owned());
                start = at + 1;
            }
            _ => {}
        }
    }
    let last = text[start..].trim();
    if !last.is_empty() {
        parts.push(last.to_owned());
    }
    parts
}

pub(super) fn items() -> Vec<Item> {
    INVENTORY
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .map(|line| {
            let signature = line.split(" | ").next().expect("a line has a signature");
            match signature.find('(') {
                Some(open) => {
                    let close = signature.rfind(')').expect("a signature closes");
                    let written = split_parameters(&signature[open + 1..close]);
                    let mut by_name = false;
                    let mut keyword_only = Vec::new();
                    let (mut starred, mut double_starred) = (None, None);
                    for parameter in &written {
                        if let Some(name) = parameter.strip_prefix("**") {
                            double_starred = Some(name.to_owned());
                        } else if let Some(name) = parameter.strip_prefix('*')
                            && !name.is_empty()
                        {
                            starred = Some(name.to_owned());
                        }
                        if parameter.starts_with('*') && !parameter.starts_with("**") {
                            by_name = true;
                        } else if by_name && !parameter.starts_with("**") {
                            keyword_only.push(parameter.split('=').next().unwrap().to_owned());
                        }
                    }
                    Item {
                        id: signature[..open].to_owned(),
                        parameters: written
                            .into_iter()
                            .filter(|parameter| parameter != "*" && parameter != "/")
                            .collect(),
                        keyword_only,
                        starred,
                        double_starred,
                        deprecated: signature[close + 1..].trim() == "deprecated",
                    }
                }
                None => Item {
                    keyword_only: Vec::new(),
                    starred: None,
                    double_starred: None,
                    id: signature
                        .strip_suffix(" property")
                        .expect("an item without parentheses is a property")
                        .to_owned(),
                    parameters: Vec::new(),
                    deprecated: false,
                },
            }
        })
        .collect()
}

/// A parameter as Python's signature writes it: `name`, `name=default`,
/// `*name` or `**name`.
fn written(parameter: &Parameter) -> String {
    let name = parameter.name();
    match (parameter.default(), parameter.variadic()) {
        (ParameterDefault::Required, _) => name.to_owned(),
        (ParameterDefault::Python("()"), Some(Variadic::Args)) => format!("*{name}"),
        (ParameterDefault::Python("{}"), Some(Variadic::Kwargs)) => format!("**{name}"),
        (ParameterDefault::Python(text), _) => {
            // The holidays a business-day call is given are an empty collection of dates where
            // none are given: Python's `()`, which is no starred parameter's.
            let holidays = text == "()" && name == "holidays";
            assert!(
                (text != "()" || holidays) && text != "{}",
                "{name} has the default of a starred parameter without being one"
            );
            format!("{name}={text}")
        }
    }
}

#[test]
fn every_entry_has_the_parameters_and_defaults_of_its_python_signature() {
    let items = items();
    for entry in entries() {
        let item = items
            .iter()
            .find(|item| item.id == entry.id().as_str())
            .unwrap_or_else(|| panic!("{} is not in the inventory", entry.id().as_str()));
        let written: Vec<String> = entry.parameters().iter().map(written).collect();
        assert_eq!(
            written,
            item.parameters,
            "parameters of {}",
            entry.id().as_str()
        );
    }
}

/// The parameters Python 2.2.0 takes by position and deprecates passing so, with the entry that
/// has them: `deprecate_nonkeyword_arguments` allows only `start` and `end` of
/// `business_day_count` by position.
fn deprecated_by_position(entry: &str) -> &'static [&'static str] {
    match entry {
        "polars.business_day_count" => &["week_mask", "holidays"],
        _ => &[],
    }
}

#[test]
fn the_parameters_marked_keyword_only_are_those_python_takes_by_name() {
    let items = items();
    for entry in entries() {
        let item = items
            .iter()
            .find(|item| item.id == entry.id().as_str())
            .unwrap_or_else(|| panic!("{} is not in the inventory", entry.id().as_str()));
        let marked: Vec<&str> = entry
            .parameters()
            .iter()
            .filter(|parameter| parameter.is_keyword_only())
            .map(Parameter::name)
            .collect();
        // A parameter after a starred one is Python's keyword-only parameter too, though the
        // starred parameter itself is not one. A parameter Python still takes by position but
        // deprecates doing so is offered by its name only, as no deprecated form is offered.
        let mut expected: Vec<&str> = item.keyword_only.iter().map(String::as_str).collect();
        expected.extend(deprecated_by_position(entry.id().as_str()));
        assert_eq!(
            marked,
            expected,
            "the keyword-only parameters of {}",
            entry.id().as_str()
        );
    }
}

#[test]
fn the_variadic_parameters_are_those_python_writes_with_stars() {
    let items = items();
    for entry in entries() {
        let item = items
            .iter()
            .find(|item| item.id == entry.id().as_str())
            .unwrap_or_else(|| panic!("{} is not in the inventory", entry.id().as_str()));
        let named = |variadic: Variadic| {
            entry
                .parameters()
                .iter()
                .find(|parameter| parameter.variadic() == Some(variadic))
                .map(|parameter| parameter.name().to_owned())
        };
        assert_eq!(
            named(Variadic::Args),
            item.starred,
            "the starred parameter of {}",
            entry.id().as_str()
        );
        assert_eq!(
            named(Variadic::Kwargs),
            item.double_starred,
            "the double-starred parameter of {}",
            entry.id().as_str()
        );
    }
}

#[test]
fn a_choice_default_is_one_of_its_words_and_a_boolean_default_is_a_python_bool() {
    for entry in entries() {
        for parameter in entry.parameters() {
            let context = format!("{} {}", entry.id().as_str(), parameter.name());
            match (parameter.kind(), parameter.default()) {
                (Kind::Choice(words), ParameterDefault::Python(text)) if text != "None" => {
                    let word = text.trim_matches('\'');
                    assert!(
                        text.starts_with('\'') && text.ends_with('\'') && words.contains(&word),
                        "{context}: {text} is not one of {words:?}"
                    );
                }
                // A week mask is seven Booleans, which Python writes as a tuple of them.
                (Kind::Boolean, ParameterDefault::Python(text))
                    if parameter.shape() == Shape::Many =>
                {
                    let booleans: Vec<&str> = text
                        .strip_prefix('(')
                        .and_then(|text| text.strip_suffix(')'))
                        .map_or_else(Vec::new, |text| text.split(", ").collect());
                    assert!(
                        booleans.len() == 7
                            && booleans
                                .iter()
                                .all(|boolean| ["True", "False"].contains(boolean)),
                        "{context}: {text}"
                    );
                }
                (Kind::Boolean, ParameterDefault::Python(text)) => {
                    assert!(
                        ["True", "False", "None"].contains(&text),
                        "{context}: {text}"
                    );
                }
                _ => {}
            }
        }
    }
}

/// Every `Kind::Choice` held by `kind`, including those inside pairs.
fn choices(kind: Kind) -> Vec<&'static [&'static str]> {
    match kind {
        Kind::Choice(words) => vec![words],
        Kind::Pairs(key, value) => choices(*key).into_iter().chain(choices(*value)).collect(),
        _ => Vec::new(),
    }
}

#[test]
fn a_choice_has_words_and_none_is_empty_or_repeated() {
    for entry in entries() {
        for parameter in entry.parameters() {
            for words in choices(parameter.kind()) {
                let context = format!("{} {}", entry.id().as_str(), parameter.name());
                assert!(!words.is_empty(), "{context}: a choice without words");
                assert!(
                    words.iter().all(|word| !word.is_empty()),
                    "{context}: an empty word"
                );
                let unique: BTreeSet<_> = words.iter().collect();
                assert_eq!(unique.len(), words.len(), "{context}: repeated words");
            }
        }
    }
}

#[test]
fn only_expression_methods_accept_dtypes_and_each_of_them_does() {
    for entry in entries() {
        assert_eq!(
            !entry.accepts().is_empty(),
            entry.applies() == Applies::Expression,
            "{}: the dtypes an entry accepts belong to an expression method and to nothing else",
            entry.id().as_str()
        );
    }
}

#[test]
fn a_family_holds_the_entries_that_apply_to_what_it_is_for() {
    for entry in entries() {
        let id = entry.id().as_str();
        assert_eq!(
            entry.family() == Family::Steps,
            entry.applies() == Applies::Frame,
            "{id}: the Steps family is the frame entries"
        );
        assert_eq!(
            entry.family() == Family::Grouped,
            entry.applies() == Applies::Grouped,
            "{id}: the Grouped family is the methods of a lazy group by"
        );
        assert_eq!(
            entry.family() == Family::Functions,
            entry.applies() == Applies::Function,
            "{id}: the Start family is the functions"
        );
        assert_eq!(
            entry.family() == Family::Readers,
            entry.applies() == Applies::Reader,
            "{id}: the Readers family is the reader entries"
        );
        assert_eq!(
            entry.family() == Family::Writers,
            entry.applies() == Applies::Writer,
            "{id}: the Writers family is the writer entries"
        );
        assert_eq!(
            entry.family() == Family::Condition,
            entry.applies() == Applies::Condition,
            "{id}: the Condition family is the conditions"
        );
    }
}

#[test]
fn a_per_item_parameter_names_a_parameter_of_its_entry() {
    for entry in entries() {
        for parameter in entry.parameters() {
            if let Shape::PerItem(of) = parameter.shape() {
                assert!(
                    entry.parameters().iter().any(|other| other.name() == of),
                    "{} {} is per item of {of}, which it does not have",
                    entry.id().as_str(),
                    parameter.name()
                );
            }
        }
    }
}

#[test]
fn every_inventory_item_is_exactly_one_of_an_entry_or_left_out() {
    let inventory: BTreeSet<String> = items().into_iter().map(|item| item.id).collect();
    let entry_ids: BTreeSet<&str> = entries().iter().map(|entry| entry.id().as_str()).collect();
    let left_out_ids: BTreeSet<&str> = left_out().iter().map(|item| item.id()).collect();

    let named_twice: Vec<_> = entry_ids.intersection(&left_out_ids).collect();
    assert!(
        named_twice.is_empty(),
        "entries that are also left out: {named_twice:?}"
    );

    let covered: BTreeSet<String> = entry_ids
        .union(&left_out_ids)
        .map(|id| (*id).to_owned())
        .collect();
    let missing: Vec<_> = inventory.difference(&covered).collect();
    let unknown: Vec<_> = covered.difference(&inventory).collect();
    assert!(
        missing.is_empty(),
        "inventory items that are neither: {missing:?}"
    );
    assert!(unknown.is_empty(), "names the inventory lacks: {unknown:?}");
}

#[test]
fn entries_and_the_left_out_list_are_sorted_without_repeats() {
    let entry_ids: Vec<&str> = entries().iter().map(|entry| entry.id().as_str()).collect();
    assert!(
        entry_ids.windows(2).all(|pair| pair[0] < pair[1]),
        "entries"
    );
    let left_out_ids: Vec<&str> = left_out().iter().map(|item| item.id()).collect();
    assert!(
        left_out_ids.windows(2).all(|pair| pair[0] < pair[1]),
        "left out"
    );
}

#[test]
fn an_item_is_left_out_as_deprecated_exactly_when_the_inventory_says_so() {
    let deprecated: BTreeSet<String> = items()
        .into_iter()
        .filter(|item| item.deprecated)
        .map(|item| item.id)
        .collect();
    let left_out_as_deprecated: BTreeSet<String> = left_out()
        .iter()
        .filter(|item| item.reason() == Reason::Deprecated)
        .map(|item| item.id().to_owned())
        .collect();
    assert_eq!(left_out_as_deprecated, deprecated);
}

#[test]
fn an_entry_is_found_by_its_identifier_and_nothing_else_is() {
    for each in entries() {
        let found = entry(each.id().as_str()).expect("an entry is found");
        assert_eq!(found.id(), each.id());
    }
    assert!(entry("Expr.not_a_method").is_none());
    assert!(entry("").is_none());
}

#[test]
fn every_dunder_method_of_expr_is_python_syntax_that_is_never_offered_and_is_no_entry() {
    // Python's operators spell operations that have entries of their own, so offering both
    // would show one operation twice.
    let dunders: Vec<String> = items()
        .into_iter()
        .map(|item| item.id)
        .filter(|id| {
            id.strip_prefix("Expr.").is_some_and(|rest| {
                rest.starts_with("__") && rest.ends_with("__") && !rest.contains('.')
            })
        })
        .collect();
    assert!(
        dunders.len() >= 30,
        "{} dunder methods of Expr",
        dunders.len()
    );
    for id in dunders {
        assert!(entry(&id).is_none(), "{id} is an entry");
        let reason = left_out()
            .iter()
            .find(|item| item.id() == id)
            .map(|item| item.reason());
        assert_eq!(reason, Some(Reason::NeverOffered), "{id}");
    }
}
