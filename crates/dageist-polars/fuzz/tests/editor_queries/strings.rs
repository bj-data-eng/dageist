//! What the tables and the offers say of the methods of the `str` namespace, against what Polars
//! does when its own API is called straight, which is the oracle of each test.

use super::local::{fit, offer};

use polars::prelude::{DataType, JoinType, col, lit};

use dageist_catalog::allowed::{Context, Outer, ResultLength};
use dageist_catalog::allowed::{Inner, Representative};
use dageist_editor::allowed::{
    After, ArgumentSlot, Candidate, Chosen, InsertionPoint, Literal, Slot, Verdict,
};
use dageist_engine_contract::Stage;
use dageist_engine_contract::{RefusalSource, Rule};

use super::oracle::{Seen, selected};

fn entry(id: &str) -> &'static dageist_catalog::Entry {
    dageist_catalog::entry(id).unwrap_or_else(|| panic!("no entry {id}"))
}

fn at(context: Context, dtype: Representative, shape: ResultLength) -> InsertionPoint {
    InsertionPoint::new(
        context,
        After::Value {
            dtype,
            result_length: shape,
        },
    )
}

fn select_after(dtype: Representative) -> InsertionPoint {
    at(
        Context::step(Outer::Select),
        dtype,
        ResultLength::FrameLength,
    )
}

fn result_of(verdict: &Verdict) -> Option<String> {
    verdict
        .allowance()
        .and_then(|allowance| allowance.result())
        .map(ToString::to_string)
}

#[test]
fn a_str_method_is_offered_after_a_string_and_refused_after_what_is_not() {
    for id in [
        "Expr.str.to_lowercase",
        "Expr.str.to_uppercase",
        "Expr.str.to_titlecase",
        "Expr.str.reverse",
        "Expr.str.strip_chars",
    ] {
        let after_string = offer(
            entry(id),
            &select_after(Representative::String),
            &Chosen::default(),
        );
        assert_eq!(
            result_of(&after_string).as_deref(),
            Some("String"),
            "{id}: {after_string:?}"
        );
        for receiver in [
            Representative::Int64,
            Representative::Boolean,
            Representative::Date,
            Representative::Null,
            Representative::List(Inner::String),
        ] {
            let refused = offer(entry(id), &select_after(receiver), &Chosen::default());
            let Some(refusal) = refused.refusal() else {
                panic!("{id} is refused after {receiver}");
            };
            // Polars resolves the schema and refuses the rows, as the oracle shows.
            assert_eq!(
                refusal.source(),
                RefusalSource::Polars(Stage::Execution),
                "{id}"
            );
            let plan = match id {
                "Expr.str.to_lowercase" => col("a").str().to_lowercase(),
                "Expr.str.to_uppercase" => col("a").str().to_uppercase(),
                "Expr.str.to_titlecase" => col("a").str().to_titlecase(),
                "Expr.str.reverse" => col("a").str().reverse(),
                _ => col("a").str().strip_chars(lit(polars::prelude::NULL)),
            };
            assert_eq!(
                selected(receiver, Representative::Int64, plan),
                Seen::Refused(Stage::Execution),
                "{id} after {receiver}"
            );
        }
    }
}

#[test]
fn a_length_is_an_unsigned_integer_and_a_test_is_a_boolean() {
    let insertion_point = select_after(Representative::String);
    for id in ["Expr.str.len_chars", "Expr.str.len_bytes"] {
        let verdict = offer(entry(id), &insertion_point, &Chosen::default());
        assert_eq!(result_of(&verdict).as_deref(), Some("UInt32"), "{id}");
    }
    assert_eq!(
        selected(
            Representative::String,
            Representative::Int64,
            col("a").str().len_chars()
        ),
        Seen::Ran(polars::prelude::DataType::UInt32)
    );
    let starts = offer(
        entry("Expr.str.starts_with"),
        &insertion_point,
        &Chosen::default().with_arguments(&[("prefix", Representative::String)]),
    );
    assert_eq!(result_of(&starts).as_deref(), Some("Boolean"), "{starts:?}");
    // Where a test is wanted, `str.starts_with` or `str.ends_with` may be one: a filter takes a
    // Boolean.
    let in_a_filter = offer(
        entry("Expr.str.ends_with"),
        &at(
            Context::step(Outer::Filter),
            Representative::String,
            ResultLength::FrameLength,
        ),
        &Chosen::default().with_arguments(&[("suffix", Representative::String)]),
    );
    assert!(in_a_filter.is_allowed(), "{in_a_filter:?}");
    assert!(
        in_a_filter
            .allowance()
            .is_some_and(|allowance| allowance.can_end().is_allowed()),
        "{in_a_filter:?}"
    );
}

#[test]
fn what_is_trimmed_or_tested_for_must_be_a_string_or_a_value_polars_casts_to_one() {
    let insertion_point = select_after(Representative::String);
    // Trimming and splitting take a string, or a null that is no characters.
    for (id, parameter) in [
        ("Expr.str.strip_chars", "characters"),
        ("Expr.str.strip_prefix", "prefix"),
        ("Expr.str.strip_suffix", "suffix"),
        ("Expr.str.split", "by"),
    ] {
        let string_offer = offer(
            entry(id),
            &insertion_point,
            &Chosen::default().with_arguments(&[(parameter, Representative::String)]),
        );
        assert!(string_offer.is_allowed(), "{id}: {string_offer:?}");
        let number = offer(
            entry(id),
            &insertion_point,
            &Chosen::default().with_arguments(&[(parameter, Representative::Int64)]),
        );
        assert!(number.refusal().is_some(), "{id} is refused an integer");
    }
    assert_eq!(
        selected(
            Representative::String,
            Representative::Int64,
            col("a").str().strip_chars(col("b"))
        ),
        Seen::Refused(Stage::Execution)
    );
    // A test for a prefix or a suffix is the exception: Polars casts what it is given to a string,
    // and refuses only a dtype it cannot cast.
    for argument in [
        Representative::Int64,
        Representative::Date,
        Representative::Boolean,
    ] {
        let tested = offer(
            entry("Expr.str.starts_with"),
            &insertion_point,
            &Chosen::default().with_arguments(&[("prefix", argument)]),
        );
        assert!(tested.is_allowed(), "{argument}: {tested:?}");
        assert!(matches!(
            selected(
                Representative::String,
                argument,
                col("a").str().starts_with(col("b"))
            ),
            Seen::Ran(_)
        ));
    }
    let list = offer(
        entry("Expr.str.starts_with"),
        &insertion_point,
        &Chosen::default().with_arguments(&[("prefix", Representative::List(Inner::Int64))]),
    );
    assert!(list.refusal().is_some(), "{list:?}");
}

#[test]
fn a_count_of_characters_is_cast_to_an_integer_so_a_float_is_taken_and_a_string_is_not() {
    let insertion_point = select_after(Representative::String);
    for (id, parameter) in [
        ("Expr.str.head", "n"),
        ("Expr.str.tail", "n"),
        ("Expr.str.slice", "offset"),
        ("Expr.str.pad_start", "length"),
        ("Expr.str.pad_end", "length"),
        ("Expr.str.zfill", "length"),
    ] {
        for (argument, allowed) in [
            (Representative::Int64, true),
            (Representative::UInt8, true),
            (Representative::Float64, true),
            (Representative::Boolean, true),
            // Polars reads the offset of a slice from a string, where it casts the other counts.
            (Representative::String, id == "Expr.str.slice"),
            (Representative::List(Inner::Int64), false),
        ] {
            let verdict = offer(
                entry(id),
                &insertion_point,
                &Chosen::default().with_arguments(&[(parameter, argument)]),
            );
            assert_eq!(
                verdict.is_allowed(),
                allowed,
                "{id} given {argument}: {verdict:?}"
            );
        }
    }
    assert!(matches!(
        selected(
            Representative::String,
            Representative::String,
            col("a").str().slice(col("b"), lit(polars::prelude::NULL))
        ),
        Seen::Ran(_)
    ));
    // Polars, called straight, takes a column of floats as the number of characters and refuses one
    // of strings, which is not numeric.
    assert!(matches!(
        selected(
            Representative::String,
            Representative::Float64,
            col("a").str().head(col("b"))
        ),
        Seen::Ran(_)
    ));
    assert_eq!(
        selected(
            Representative::String,
            Representative::String,
            col("a").str().head(col("b"))
        ),
        Seen::Refused(Stage::Execution)
    );
}

#[test]
fn a_join_casts_what_it_joins_to_a_string_and_refuses_what_cannot_be_cast() {
    for (receiver, allowed) in [
        (Representative::Int64, true),
        (Representative::Float64, true),
        (Representative::Boolean, true),
        (Representative::Date, true),
        (Representative::String, true),
        (Representative::Duration, false),
        (Representative::List(Inner::Int64), false),
        (Representative::Array(Inner::Int64), false),
    ] {
        let verdict = offer(
            entry("Expr.str.join"),
            &select_after(receiver),
            &Chosen::default(),
        );
        assert_eq!(verdict.is_allowed(), allowed, "{receiver}: {verdict:?}");
        let seen = selected(
            receiver,
            Representative::Int64,
            col("a").str().join("-", true),
        );
        assert_eq!(
            matches!(seen, Seen::Ran(_)),
            allowed,
            "{receiver}: {seen:?}"
        );
    }
}

/// Whether Polars accepts a join on `left` and `right` as the keys of tables whose column `a`, and
/// `ra`, are strings, at schema resolution and at execution.
fn joins_on(left: polars::prelude::Expr, right: polars::prelude::Expr) -> bool {
    use super::sample::Frames;
    let frames = Frames::new(
        Representative::String,
        Representative::String,
        &DataType::Int64,
    );
    let _session = dageist_polars::PolarsSession::start();
    let Ok(mut joined) = frames
        .left(false)
        .join_builder()
        .with(frames.other(false))
        .left_on([left])
        .right_on([right])
        .how(JoinType::Inner)
        .finish()
    else {
        return false;
    };
    joined.collect_schema().is_ok() && joined.collect().is_ok()
}

#[test]
fn a_split_may_be_in_a_join_key_as_polars_joins_on_a_list_of_strings() {
    // Polars joins on lists, so a split of a string is a key whose other side is a list of strings
    // too.
    let split = || col("a").str().split(lit(","));
    let other_split = || col("ra").str().split(lit(","));
    assert!(joins_on(split(), other_split()));
    for outer in [Outer::JoinLeft, Outer::JoinRight] {
        let verdict = offer(
            entry("Expr.str.split"),
            &at(
                Context::step(outer),
                Representative::String,
                ResultLength::FrameLength,
            ),
            &Chosen::default().with_arguments(&[("by", Representative::String)]),
        );
        assert!(verdict.is_allowed(), "{outer:?}: {verdict:?}");
    }
    // A cast of a string to an integer leaves the keys unmatched: the key that the other table has
    // is a list of the same strings, and the list is not cast. The other key is an integer column,
    // for Python Polars 2.2.0's streaming engine does not evaluate a key where the other side
    // has no key that holds a value.
    assert!(!joins_on(split().cast(DataType::Int64), col("rk")));
}

/// What a literal given as the argument `parameter` of `id` after a string gives, as the offers
/// say.
fn given_a_literal(id: &str, parameter: &'static str, literal: Literal) -> Option<String> {
    let insertion_point = InsertionPoint::new(
        Context::step(Outer::Select),
        After::Value {
            dtype: Representative::String,
            result_length: ResultLength::FrameLength,
        },
    );
    let slot = Slot::new(
        None,
        Some(ArgumentSlot::new(entry(id), parameter, insertion_point)),
    )
    .expect("a slot");
    let found = fit(&Candidate::Literal(literal), &slot).expect("a class");
    let allowance = found.verdict().allowance().expect("the tables allow it");
    allowance.result().map(|result| result.to_string())
}

#[test]
fn a_negative_integer_given_as_a_length_is_refused_by_polars_and_gives_no_dtype() {
    // Polars casts a length to an unsigned integer, and refuses a negative one at schema
    // resolution, where a count from the end, an offset and the head or the tail may be negative.
    // The tables measured a column of the sample's rows, so they cannot say it.
    for (id, parameter, length) in [
        ("Expr.str.pad_start", "length", true),
        ("Expr.str.pad_end", "length", true),
        ("Expr.str.zfill", "length", true),
        ("Expr.str.slice", "length", true),
        ("Expr.str.head", "n", false),
        ("Expr.str.tail", "n", false),
        ("Expr.str.slice", "offset", false),
    ] {
        let given = given_a_literal(id, parameter, Literal::Integer(-1));
        assert_eq!(
            given.as_deref(),
            if length { None } else { Some("String") },
            "{id} {parameter}"
        );
    }
    assert_eq!(
        selected(
            Representative::String,
            Representative::Int64,
            col("a").str().pad_start(lit(-1), ' ')
        ),
        Seen::Refused(Stage::SchemaResolution)
    );
    assert!(matches!(
        selected(
            Representative::String,
            Representative::Int64,
            col("a").str().head(lit(-1))
        ),
        Seen::Ran(_)
    ));
}

// ---------------------------------------------------------------------------
// The methods that take a pattern

#[test]
fn what_a_method_of_a_pattern_gives_is_what_polars_gives_of_it() {
    let insertion_point = select_after(Representative::String);
    for (id, result) in [
        ("Expr.str.contains", "Boolean"),
        ("Expr.str.count_matches", "UInt32"),
        ("Expr.str.find", "UInt32"),
        ("Expr.str.extract", "String"),
        ("Expr.str.extract_all", "List(String)"),
        ("Expr.str.escape_regex", "String"),
    ] {
        let verdict = offer(entry(id), &insertion_point, &Chosen::default());
        assert_eq!(
            result_of(&verdict).as_deref(),
            Some(result),
            "{id}: {verdict:?}"
        );
    }
    let replaced = offer(
        entry("Expr.str.replace_all"),
        &insertion_point,
        &Chosen::default().with_arguments(&[("value", Representative::String)]),
    );
    assert_eq!(
        result_of(&replaced).as_deref(),
        Some("String"),
        "{replaced:?}"
    );
    // Polars refuses each where it follows what is not a string, at the stage the tables say.
    for (id, plan) in [
        ("Expr.str.contains", col("a").str().contains(lit("a"), true)),
        ("Expr.str.extract_all", col("a").str().extract_all(lit("a"))),
    ] {
        let refused = offer(
            entry(id),
            &select_after(Representative::Int64),
            &Chosen::default(),
        );
        let Some(Seen::Refused(stage)) =
            Some(selected(Representative::Int64, Representative::Int64, plan))
        else {
            panic!("Polars refuses {id} after an integer");
        };
        assert_eq!(
            refused.refusal().map(|refusal| refusal.source()),
            Some(RefusalSource::Polars(stage)),
            "{id}"
        );
    }
}

#[test]
fn a_pattern_polars_cannot_compile_is_refused_by_a_rule_in_polars_words_and_before_the_tables() {
    let insertion_point = select_after(Representative::String);
    for id in [
        "Expr.str.contains",
        "Expr.str.replace_all",
        "Expr.str.extract_groups",
    ] {
        let verdict = offer(
            entry(id),
            &insertion_point,
            &Chosen::default().with_patterns(&[("pattern", "(a")]),
        );
        let refusal = verdict
            .refusal()
            .unwrap_or_else(|| panic!("{id}: {verdict:?}"));
        assert_eq!(
            refusal.source(),
            RefusalSource::Rule(Rule::PatternIsValid),
            "{id}"
        );
        assert!(
            refusal.reason().starts_with(
                "A pattern must be a valid regular expression, such as `[0-9]+`. Correct it. "
            ),
            "{refusal}"
        );
        assert!(refusal.reason().contains("unclosed group"), "{refusal}");
    }
    // It is refused where the value it follows is no string too: the pattern is no matter of it.
    let after_an_integer = offer(
        entry("Expr.str.contains"),
        &select_after(Representative::Int64),
        &Chosen::default().with_patterns(&[("pattern", "(a")]),
    );
    assert_eq!(
        after_an_integer.refusal().map(|refusal| refusal.source()),
        Some(RefusalSource::Rule(Rule::PatternIsValid))
    );
    // A valid one is judged by the tables as it was.
    let valid = offer(
        entry("Expr.str.contains"),
        &insertion_point,
        &Chosen::default().with_patterns(&[("pattern", "(a)")]),
    );
    assert!(valid.is_allowed(), "{valid:?}");
}
