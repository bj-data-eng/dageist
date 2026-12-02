//! The rule that a call may make no more values than the engine's budget, which the walk judges
//! of every call whose count or length a number typed in decides, wherever it stands, and leaves to
//! the engine where only the rows decide it.

use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::{Dtype, Inputs, RefusalSource, TimeZonePolicy};
use serde_json::{Value, json};

use crate::support::{
    RequestContext, call, chain, document, field_then, fixture_engine, schema, step, whole,
};

const RULE: &str = "values-fit-the-budget";

/// The most values a call may make, as the engine states it.
const BUDGET: i64 = 1_000_000;

/// The most characters `str.zfill` pads to: Polars writes the zeros by a width of 16 bits and
/// panics on a longer one.
const ZFILL_MOST: i64 = 65_535;

/// The walk of `select(expression)` on a table of a text, `s`, and whole numbers, `a` and `n`.
fn walked(expression: Value) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(3600));
    let context = fixture_engine().context(&request);
    let written = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": { "many": [expression] } }),
    )]);
    Document::read(&written, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .walk(
            0,
            &schema([
                ("s", Dtype::String),
                ("a", Dtype::Int64),
                ("n", Dtype::Int64),
            ]),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the scripted editor questions are answered")
}

fn the_rule_of(walk: &Walk) -> String {
    let refusal = walk.refusal().expect("the walk refuses it");
    match refusal.refusal().source() {
        RefusalSource::Rule(rule) => rule.name().to_owned(),
        other => panic!("a refusal of {other:?}, not of a rule: {refusal:?}"),
    }
}

fn padded(entry: &str, length: Value) -> Value {
    field_then("s", vec![call(entry, json!({ "length": length }))])
}

#[test]
fn a_text_padded_to_more_characters_than_the_budget_is_refused_by_the_rule() {
    for entry in ["Expr.str.pad_start", "Expr.str.pad_end", "Expr.str.zfill"] {
        let walk = walked(padded(entry, whole(BUDGET + 1)));
        assert_eq!(the_rule_of(&walk), RULE, "{entry}");
        let reason = walk
            .refusal()
            .expect("refused")
            .refusal()
            .reason()
            .to_owned();
        assert!(
            reason.contains("1000001"),
            "the count is in the words: {reason}"
        );
        let walk = walked(padded(entry, whole(i64::from(i32::MAX))));
        assert_eq!(
            the_rule_of(&walk),
            RULE,
            "{entry} at the largest length a literal is read as"
        );
    }
}

#[test]
fn a_text_padded_to_the_budget_or_less_or_to_what_the_rows_decide_is_taken() {
    for (entry, most) in [
        ("Expr.str.pad_start", BUDGET),
        ("Expr.str.pad_end", BUDGET),
        ("Expr.str.zfill", ZFILL_MOST),
    ] {
        for length in [whole(0), whole(8), whole(most), field_then("n", vec![])] {
            let walk = walked(padded(entry, length.clone()));
            assert_eq!(walk.refusal(), None, "{entry} {length}");
        }
    }
}

#[test]
fn zfill_is_refused_past_what_polars_writes_zeros_for() {
    let walk = walked(padded("Expr.str.zfill", whole(ZFILL_MOST + 1)));
    assert_eq!(the_rule_of(&walk), RULE);
    let reason = walk
        .refusal()
        .expect("refused")
        .refusal()
        .reason()
        .to_owned();
    assert!(
        reason.contains("65536"),
        "the count is in the words: {reason}"
    );
}

#[test]
fn a_text_split_into_more_fields_than_the_budget_is_refused_by_the_rule() {
    let split = |entry: &str, count: i64| {
        field_then(
            "s",
            vec![call(
                entry,
                json!({ "by": { "expression": { "start": call("polars.lit", json!({ "value": { "string": "," } })), "then": [] } }, "n": { "integer": count } }),
            )],
        )
    };
    for entry in ["Expr.str.splitn", "Expr.str.split_exact"] {
        let walk = walked(split(entry, BUDGET + 1));
        assert_eq!(the_rule_of(&walk), RULE, "{entry}");
        assert_eq!(walked(split(entry, 3)).refusal(), None, "{entry}");
    }
}

#[test]
fn a_padded_text_is_refused_wherever_the_call_stands() {
    // After other links, as an argument of another call, and as a part of a condition.
    let long = padded("Expr.str.pad_start", whole(BUDGET + 1));
    let after = field_then(
        "s",
        vec![
            call("Expr.str.to_lowercase", json!({})),
            call("Expr.str.pad_end", json!({ "length": whole(BUDGET + 1) })),
        ],
    );
    let inside = field_then(
        "s",
        vec![call("Expr.add", json!({ "other": long.clone() }))],
    );
    for (place, expression) in [
        ("alone", long),
        ("after a link", after),
        ("inside a call", inside),
    ] {
        assert_eq!(the_rule_of(&walked(expression)), RULE, "{place}");
    }
}

/// The walk of a repeat of a value, a number of times that the engine says passes the budget.
#[test]
fn a_range_or_a_repeat_the_engine_says_makes_more_than_the_budget_is_refused_by_the_rule() {
    use dageist_engine_contract::limits::{Limit, LimitExceeded};
    use dageist_engine_contract::polars::{RangeCount, RangeError, RangeRequest};

    use crate::support::FixtureEngine;

    let repeat = chain(
        call(
            "polars.repeat",
            json!({ "value": whole(1), "n": whole(BUDGET + 1) }),
        ),
        vec![],
    );
    let walk_with = |reply: fn(&RangeRequest) -> Result<RangeCount, RangeError>| {
        let request = RequestContext::within(std::time::Duration::from_secs(3600));
        let engine = FixtureEngine::with_range(reply);
        let context = engine.context(&request);
        let written = document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": { "many": [repeat.clone()] } }),
        )]);
        Document::read(&written, TimeZonePolicy::Validate)
            .expect("a document")
            .steps()[0]
            .walk(
                0,
                &schema([("a", Dtype::Int64)]),
                &Inputs::new().facts(context.engine, context.request),
                context.questions(),
            )
            .expect("the scripted editor questions are answered")
    };
    let walk = walk_with(|_| {
        Err(RangeError::OverBudget(LimitExceeded::new(
            Limit::MadeValues,
            1_000_001,
        )))
    });
    assert_eq!(the_rule_of(&walk), RULE);
    let reason = walk
        .refusal()
        .expect("refused")
        .refusal()
        .reason()
        .to_owned();
    assert!(
        reason.contains("1000001"),
        "the count is in the words: {reason}"
    );
    // The same repeat the engine counts within the budget is made.
    let walk = walk_with(|_| Ok(RangeCount::Exact(5)));
    assert_eq!(walk.refusal(), None);
}

/// The walk of a group by of `keys` on a table of a text, `s`, and whole numbers, `a` and `n`,
/// finished by `len`.
fn walked_group_by(keys: Vec<Value>) -> Walk {
    walked_grouping(keys, vec![call("LazyGroupBy.len", json!({}))])
}

/// The walk of a group by of `keys` finished by `then`.
fn walked_grouping(keys: Vec<Value>, then: Vec<Value>) -> Walk {
    use crate::support::grouping;

    let request = RequestContext::within(std::time::Duration::from_secs(3600));
    // Every range or repeat makes three values.
    let engine = crate::support::FixtureEngine::with_range(|_| {
        Ok(dageist_engine_contract::polars::RangeCount::Exact(3))
    });
    let context = engine.context(&request);
    let written = document(vec![grouping("g", json!({ "by": { "many": keys } }), then)]);
    Document::read(&written, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .walk(
            0,
            &schema([
                ("s", Dtype::String),
                ("a", Dtype::Int64),
                ("n", Dtype::Int64),
            ]),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the scripted editor questions are answered")
}

#[test]
fn a_group_by_of_keys_all_typed_in_one_of_which_makes_a_count_is_refused_by_the_rule() {
    let range = chain(
        call(
            "polars.int_range",
            json!({ "start": whole(0), "end": whole(3) }),
        ),
        vec![],
    );
    let repeat = chain(
        call("polars.repeat", json!({ "value": whole(1), "n": whole(3) })),
        vec![],
    );
    let literal = chain(
        call("polars.lit", json!({ "value": { "integer": 1 } })),
        vec![],
    );
    for keys in [
        vec![range.clone()],
        vec![repeat.clone()],
        vec![repeat, range.clone()],
        vec![literal, range],
    ] {
        let walk = walked_group_by(keys);
        assert_eq!(the_rule_of(&walk), "group-keys-read-a-column");
    }
}

#[test]
fn a_group_by_with_a_key_that_reads_a_column_or_of_one_literal_is_taken() {
    let range = chain(
        call(
            "polars.int_range",
            json!({ "start": whole(0), "end": whole(3) }),
        ),
        vec![],
    );
    let literal = chain(
        call("polars.lit", json!({ "value": { "integer": 1 } })),
        vec![],
    );
    let column = field_then("a", vec![]);
    // A column among the keys gives the table a column to size the groups by, and one literal is
    // planned apart from the range, as the Polars draft on it says.
    for keys in [vec![column.clone()], vec![range, column], vec![literal]] {
        let walk = walked_group_by(keys);
        // Another rule may refuse the keys, as one that makes a count of values beside the rows
        // is, but not this one.
        if walk.refusal().is_some() {
            assert_ne!(the_rule_of(&walk), "group-keys-read-a-column");
        }
    }
}

#[test]
fn a_group_by_of_typed_keys_that_aggregates_a_column_or_a_literal_is_taken() {
    let range = chain(
        call(
            "polars.int_range",
            json!({ "start": whole(0), "end": whole(3) }),
        ),
        vec![],
    );
    let of_a_column = call(
        "LazyGroupBy.agg",
        json!({ "aggs": { "many": [field_then("a", vec![call("Expr.sum", json!({}))])] } }),
    );
    let of_a_literal = call(
        "LazyGroupBy.agg",
        json!({ "named_aggs": { "pairs": [[
            { "columns": ["out"] },
            chain(call("polars.lit", json!({ "value": { "integer": 1 } })), vec![]),
        ]] } }),
    );
    let of_none = call("LazyGroupBy.agg", json!({}));
    // Polars' streaming engine panics only where no aggregate reads a column either, as the count of
    // the groups does, so the rule does not refuse these: the walk takes the step with an aggregate
    // of a column or of a literal, and refuses one with none by no rule of the keys.
    for then in [of_a_column, of_a_literal] {
        let walk = walked_grouping(vec![range.clone()], vec![then]);
        assert!(walk.refusal().is_none(), "refused: {:?}", walk.refusal());
    }
    let walk = walked_grouping(vec![range], vec![of_none]);
    if walk.refusal().is_some() {
        assert_ne!(the_rule_of(&walk), "group-keys-read-a-column");
    }
}
