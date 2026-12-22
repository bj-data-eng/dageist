//! The grids of this file ask about nulls, comparisons and expression shapes. Each case is a step
//! document that runs on rows.
//!
//! These cases keep the original tables and expected answers. The Polars oracle resolves the step's
//! schema with expression tracing and, when schema resolution succeeds, collects its first 100
//! rows.

use dageist_editor::document::Document;
use dageist_engine_contract::Inputs;
use dageist_engine_contract::{RefusalSource, Rule, TimeZonePolicy};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern};
use dageist_polars::polars_types::from_polars_schema;
use dageist_polars_fuzz::ask::{self, Connected};
use dageist_polars_fuzz::doc::{
    call, choice, column, column_then, document, dtype, expression_from, float_literal,
    integer_literal, many, step, then,
};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome};
use dageist_polars_fuzz::parity;
use dageist_polars_fuzz::{fixture_engine, with_engine};
use polars::prelude::{DataFrame, DataType, IntoLazy, col, df};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug)]
enum Expected {
    Allow,
    Refuse {
        walk: WalkReason,
        polars_reason: Option<&'static str>,
    },
    StricterReplacement,
}

#[derive(Clone, Copy, Debug)]
enum WalkReason {
    Any,
    Rule(Rule),
    Contains(&'static str),
}

const ALLOW: Expected = Expected::Allow;
const REFUSE: Expected = Expected::Refuse {
    walk: WalkReason::Any,
    polars_reason: None,
};
const KEY_RULE: Expected = Expected::Refuse {
    walk: WalkReason::Rule(Rule::KeyIsElementwise),
    polars_reason: None,
};
const KEY_REASON: Expected = Expected::Refuse {
    walk: WalkReason::Contains("elementwise"),
    polars_reason: None,
};
const NON_ELEMENTWISE: Expected = Expected::Refuse {
    walk: WalkReason::Rule(Rule::KeyIsElementwise),
    polars_reason: Some("elementwise"),
};
const REPLACEMENT_LENGTH: Expected = Expected::Refuse {
    walk: WalkReason::Rule(Rule::ReplacementValuesMatchInNumber),
    polars_reason: Some("must have the same length as `old`"),
};
const REPLACEMENT_RULE: Expected = Expected::Refuse {
    walk: WalkReason::Rule(Rule::ReplacementValuesMatchInNumber),
    polars_reason: None,
};

fn source() -> DataFrame {
    df!(
        "a" => [1_i64, 2, 3],
        "b" => ["x", "y", "z"],
        "f" => [true, false, true],
        "k" => [1_i64, 1, 2],
    )
    .expect("the table")
}

fn other() -> DataFrame {
    df!("ra" => [1_i64, 2, 3], "rk" => [1_i64, 2, 3]).expect("the other table")
}

fn source_of(held: &DataType) -> DataFrame {
    df!("x" => [1_i64, 1, 2])
        .expect("the table")
        .lazy()
        .select([col("x").cast(held.clone())])
        .collect()
        .expect("the column cast to its dtype")
}

#[derive(Clone)]
struct Trial {
    label: String,
    entry: &'static str,
    arguments: Value,
    source: DataFrame,
    expected: Expected,
}

fn expression_step(
    label: impl Into<String>,
    entry: &'static str,
    expression: Value,
    expected: Expected,
) -> Trial {
    Trial {
        label: label.into(),
        entry,
        arguments: json!({ "exprs": many(vec![expression]) }),
        source: source(),
        expected,
    }
}

fn select(label: impl Into<String>, expression: Value, expected: Expected) -> Trial {
    expression_step(label, "LazyFrame.select", expression, expected)
}

fn join_on(source: DataFrame, label: impl Into<String>, key: Value, expected: Expected) -> Trial {
    Trial {
        label: label.into(),
        entry: "LazyFrame.join",
        arguments: json!({
            "left_on": many(vec![key]),
            "right_on": many(vec![column("rk")]),
            "other": { "table": "other" },
        }),
        source,
        expected,
    }
}

fn join(label: impl Into<String>, key: Value, expected: Expected) -> Trial {
    join_on(source(), label, key, expected)
}

fn join_x(held: &DataType, label: impl Into<String>, key: Value, expected: Expected) -> Trial {
    join_on(source_of(held), label, key, expected)
}

/// The legacy oracle is schema resolution with tracing, then `Engine::Auto` on up to 100 rows.
/// Guard it here as in the original tests so a panic cannot count as a refusal.
fn judge(trial: &Trial) -> Judged<Outcome> {
    let label = &trial.label;
    let text = document(vec![step("s", trial.entry, trial.arguments.clone())]);
    let document = Document::read(&text, TimeZonePolicy::Validate)
        .unwrap_or_else(|error| panic!("{label}: {error}"));
    let step = &document.steps()[0];
    let right = other().lazy();
    let tables = |name: &str| (name == "other").then(|| right.clone());
    let polars = ask::guarded(step, || {
        ask::refusal_of(step, 0, &trial.source, Connected::tables(&tables))
    });
    let mut inputs = Inputs::new();
    inputs
        .add_frame("other", "Other", &fixture_engine().frame_from_lazy(right))
        .expect("a first input");
    let walked = with_engine(|context| {
        step.walk(
            0,
            &from_polars_schema(trial.source.schema()),
            &inputs.facts(context.engine, context.request),
            context.questions(),
        )
    })
    .expect("the in-process walk");
    let refusal = walked.refusal();
    let rule = refusal.map(|refusal| refusal.refusal().source());
    let outcome = match trial.expected {
        Expected::Allow => {
            assert!(
                refusal.is_none() && polars.is_none(),
                "{label}: expected agreement to allow, walk {refusal:?}, Polars {polars:?}"
            );
            Outcome::BothAllow
        }
        Expected::Refuse {
            walk: walk_reason,
            polars_reason,
        } => {
            assert!(
                refusal.is_some() && polars.is_some(),
                "{label}: expected agreement to refuse, walk {refusal:?}, Polars {polars:?}"
            );
            match walk_reason {
                WalkReason::Any => {}
                WalkReason::Rule(expected_rule) => assert_eq!(
                    rule,
                    Some(RefusalSource::Rule(expected_rule)),
                    "{label}: {refusal:?}"
                ),
                WalkReason::Contains(words) => assert!(
                    refusal.is_some_and(|refusal| refusal.refusal().reason().contains(words)),
                    "{label}: the walk should say {words:?}, got {refusal:?}"
                ),
            }
            if let Some(words) = polars_reason {
                assert!(
                    polars.as_deref().is_some_and(|said| said.contains(words)),
                    "{label}: Polars should say {words:?}, got {polars:?}"
                );
            }
            Outcome::BothRefuse
        }
        Expected::StricterReplacement => {
            assert_eq!(
                rule,
                Some(RefusalSource::Rule(Rule::ReplacementValuesMatchInNumber)),
                "{label}: {refusal:?}"
            );
            assert!(polars.is_none(), "{label}: Polars {polars:?}");
            Outcome::WalkRefusesOnly {
                walk: format!("rule {}", Rule::ReplacementValuesMatchInNumber.name()),
            }
        }
    };
    let judged = Judged::new(outcome).decided_by("schema resolution and up to 100 rows");
    // What the worker, which the run may ask of the document, says of it.
    let case = Case {
        document: document.clone(),
        working: trial.source.clone(),
        connections: Connections::new().table("other", other()),
    };
    parity::second_judge(&case, Depth::Execution, false).apply(judged, Outcome::from)
}

fn judge_named(
    name: &'static str,
    trials: impl IntoIterator<Item = Trial>,
    known: &[Known<Kind>],
    original_cells: usize,
) {
    let trials = Choices::of(
        "case",
        trials.into_iter().map(|trial| (trial.label.clone(), trial)),
    );
    Grid::<Option<Trial>>::new(name)
        .axis(trials, |point, trial| *point = Some(trial.clone()))
        .judge(|trial| judge(trial.as_ref().expect("a named case")))
        .assert_agree(known, original_cells);
}

fn cast(word: &str) -> Value {
    call("Expr.cast", json!({ "dtype": dtype(word) }))
}

fn bare_call(entry: &str) -> Value {
    call(entry, json!({}))
}

fn null_literal() -> Value {
    expression_from(
        call("polars.lit", json!({ "value": { "boolean": null } })),
        Vec::new(),
    )
}

fn literal_of(value: Value, word: Option<&str>) -> Value {
    let mut arguments = json!({ "value": value });
    if let Some(word) = word {
        arguments["dtype"] = dtype(word);
    }
    call("polars.lit", arguments)
}

fn compare(method: &str, other: Value) -> Value {
    call(method, json!({ "other": other }))
}

const MISSING: [&str; 2] = ["Expr.eq_missing", "Expr.ne_missing"];

fn method_axis() -> Choices<&'static str> {
    Choices::of("method", MISSING.map(|method| (method, method)))
}

fn order_axis() -> Choices<bool> {
    Choices::of("order", [("column first", false), ("literal first", true)])
}

fn compared(column_name: &str, method: &str, literal: &Value, reversed: bool) -> Value {
    if reversed {
        expression_from(
            literal.clone(),
            vec![compare(method, column(column_name)), cast("Int64")],
        )
    } else {
        column_then(
            column_name,
            vec![
                compare(method, expression_from(literal.clone(), Vec::new())),
                cast("Int64"),
            ],
        )
    }
}

fn replacement(entry: &str, old: Value, new: Value) -> Value {
    call(entry, json!({ "old": old, "new": new }))
}

fn strict(old: Value, new: Value, default: Value) -> Value {
    call(
        "Expr.replace_strict",
        json!({ "old": old, "new": new, "default": default }),
    )
}

fn condition(predicate: Value, when_true: Value, otherwise: Value) -> Value {
    expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![predicate]) }),
        ),
        vec![
            call("When.then", json!({ "statement": when_true })),
            call("Then.otherwise", json!({ "statement": otherwise })),
        ],
    )
}

fn replacement_cases() -> Vec<Trial> {
    let same_ones = || {
        let one = expression_from(
            literal_of(json!({ "integer": 1 }), Some("Int32")),
            Vec::new(),
        );
        condition(column("f"), one.clone(), one)
    };
    let replace_booleans = || strict(column("a"), column("f"), column("f"));
    let replace_a = || strict(column("a"), column("a"), column("a"));
    let replace_k = || strict(column("a"), column("k"), column("k"));
    let stricter = Expected::StricterReplacement;
    let first_b = column_then("b", vec![bare_call("Expr.first")]);
    let mut cases = vec![
        select(
            "many new values beside one old",
            column_then(
                "b",
                vec![replacement(
                    "Expr.replace",
                    column_then("k", vec![bare_call("Expr.sum")]),
                    column("a"),
                )],
            ),
            REPLACEMENT_LENGTH,
        ),
        select(
            "one new value beside many old",
            column_then(
                "a",
                vec![replacement("Expr.replace", column("a"), integer_literal(7))],
            ),
            ALLOW,
        ),
        select(
            "equally many old and new values",
            column_then(
                "a",
                vec![replacement("Expr.replace", column("a"), column("a"))],
            ),
            ALLOW,
        ),
        select(
            "one new aggregate beside one old aggregate",
            column_then(
                "a",
                vec![replacement(
                    "Expr.replace",
                    column_then("k", vec![bare_call("Expr.sum")]),
                    column_then("a", vec![bare_call("Expr.sum")]),
                )],
            ),
            ALLOW,
        ),
        select(
            "remainder of a condition with identical scalar branches",
            then(
                same_ones(),
                [compare("Expr.mod", integer_literal(1)), replace_booleans()],
            ),
            ALLOW,
        ),
        select(
            "sum of a condition with identical scalar branches",
            then(same_ones(), [bare_call("Expr.sum"), replace_booleans()]),
            stricter,
        ),
        select(
            "many defaults beside a sum",
            column_then(
                "a",
                vec![
                    bare_call("Expr.sum"),
                    strict(column("a"), column("a"), column("k")),
                ],
            ),
            stricter,
        ),
        select(
            "one default beside the rows",
            column_then(
                "a",
                vec![strict(column("a"), column("a"), integer_literal(0))],
            ),
            ALLOW,
        ),
        expression_step(
            "a scalar given a column of logarithm bases",
            "LazyFrame.with_columns",
            column_then(
                "a",
                vec![
                    bare_call("Expr.has_nulls"),
                    call("Expr.log", json!({ "base": column("k") })),
                    replace_booleans(),
                ],
            ),
            ALLOW,
        ),
        select(
            "last of a condition with identical column branches",
            then(
                condition(
                    column_then(
                        "a",
                        vec![bare_call("Expr.null_count"), bare_call("Expr.is_infinite")],
                    ),
                    column("k"),
                    column("k"),
                ),
                [bare_call("Expr.last"), replace_a()],
            ),
            stricter,
        ),
        select(
            "a replacement table leaves its receiver scalar",
            column_then(
                "k",
                vec![
                    bare_call("Expr.max"),
                    replacement("Expr.replace", column("a"), column("k")),
                    replace_a(),
                ],
            ),
            stricter,
        ),
        select(
            "a condition of three scalar expressions",
            then(
                condition(
                    column_then(
                        "a",
                        vec![bare_call("Expr.min"), bare_call("Expr.is_duplicated")],
                    ),
                    first_b.clone(),
                    first_b,
                ),
                [replace_k()],
            ),
            stricter,
        ),
        select(
            "a window broadcasts the scalar to each row of its group",
            column_then(
                "k",
                vec![
                    bare_call("Expr.min"),
                    call(
                        "Expr.over",
                        json!({ "partition_by": many(vec![column("k")]) }),
                    ),
                    replace_k(),
                ],
            ),
            ALLOW,
        ),
        select(
            "an exploding window with one group",
            column_then(
                "k",
                vec![
                    bare_call("Expr.min"),
                    call(
                        "Expr.over",
                        json!({ "order_by": many(vec![column("k")]), "mapping_strategy": choice("explode") }),
                    ),
                    replace_k(),
                ],
            ),
            stricter,
        ),
        select(
            "an exploding window with a group per row",
            column_then(
                "k",
                vec![
                    bare_call("Expr.sum"),
                    call(
                        "Expr.over",
                        json!({ "partition_by": many(vec![column("a")]), "mapping_strategy": choice("explode") }),
                    ),
                    strict(column("a"), column("a"), column("k")),
                ],
            ),
            ALLOW,
        ),
        select(
            "identical column branches used as many new values",
            column_then(
                "a",
                vec![replacement(
                    "Expr.replace",
                    integer_literal(1),
                    condition(column("f"), column("k"), column("k")),
                )],
            ),
            REPLACEMENT_RULE,
        ),
    ];
    for (method, parameter, operand) in [
        ("Expr.str.starts_with", "prefix", column("k")),
        ("Expr.str.ends_with", "suffix", column("k")),
        ("Expr.str.head", "n", column("a")),
        ("Expr.str.tail", "n", column("a")),
        ("Expr.str.pad_start", "length", column("a")),
        ("Expr.str.strip_chars", "characters", column("b")),
        ("Expr.str.split", "by", column("b")),
    ] {
        let mut methods = vec![call(method, json!({ parameter: operand }))];
        if method != "Expr.str.split" {
            methods.push(replace_booleans());
        }
        cases.push(select(
            format!("{method} broadcasts a string literal beside a column"),
            expression_from(
                call("polars.lit", json!({ "value": { "string": "abc" } })),
                methods,
            ),
            ALLOW,
        ));
    }
    cases
}

#[test]
fn replacement_defaults_and_values_keep_their_counts_through_expression_shapes() {
    let known = [Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new().one_of(
            "case",
            [
                "sum of a condition with identical scalar branches",
                "many defaults beside a sum",
                "last of a condition with identical column branches",
                "a replacement table leaves its receiver scalar",
                "a condition of three scalar expressions",
                "an exploding window with one group",
            ],
        ),
        "each receiver here is a scalar, so the walk requires the same of its default. \
             Polars' row execution accepts a multi-valued default in these cases",
    )
    .saying("rule replacement-values-match-in-number")];
    judge_named("legacy-null-replacements", replacement_cases(), &known, 23);
}

fn interval(lower: Value, upper: Value) -> Value {
    call(
        "Expr.is_between",
        json!({ "lower_bound": lower, "upper_bound": upper }),
    )
}

fn null_with_dtype(word: &str) -> Value {
    expression_from(
        literal_of(json!({ "boolean": null }), Some(word)),
        Vec::new(),
    )
}

fn when_then(predicate: Value, statement: Value) -> Value {
    expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![predicate]) }),
        ),
        vec![call("When.then", json!({ "statement": statement }))],
    )
}

fn first_of_two_branches(first: Value) -> Value {
    then(
        when_then(first, column("k")),
        [
            call(
                "Then.when",
                json!({ "predicates": many(vec![column_then("a", vec![bare_call("Expr.is_null")])]) }),
            ),
            call(
                "ChainedWhen.then",
                json!({ "statement": integer_literal(1) }),
            ),
        ],
    )
}

fn compare_summed_replacement(other: Value) -> Value {
    column_then(
        "k",
        vec![
            replacement("Expr.replace_strict", column("a"), integer_literal(1)),
            bare_call("Expr.sum"),
            compare("Expr.lt", other),
        ],
    )
}

fn null_join_cases() -> Vec<Trial> {
    let fill = |word| {
        column_then(
            "k",
            vec![
                call("Expr.fill_null", json!({ "strategy": choice(word) })),
                cast("Int64"),
            ],
        )
    };
    let key_of =
        |expression, lower, upper| then(expression, [interval(lower, upper), cast("Int64")]);
    let count = || vec![bare_call("Expr.null_count"), cast("Int64")];
    let has_nulls = || bare_call("Expr.has_nulls");
    let count_interval = |upper| {
        then(
            integer_literal(1),
            [
                bare_call("Expr.len"),
                interval(column("k"), integer_literal(upper)),
                cast("Int64"),
            ],
        )
    };
    let nulls = df!("n" => [None::<i64>, None, None], "a" => [1_i64, 2, 3])
        .expect("a table")
        .lazy()
        .with_column(col("n").cast(DataType::Null))
        .collect()
        .expect("a table with a Null column");
    vec![
        join(
            "forward fill looks at other rows",
            fill("forward"),
            KEY_REASON,
        ),
        join("mean fill looks at other rows", fill("mean"), KEY_REASON),
        join("zero fill does not look at other rows", fill("zero"), ALLOW),
        join("null count alone", column_then("k", count()), ALLOW),
        join(
            "null count beside a column",
            column_then("k", vec![compare("Expr.add", column_then("a", count()))]),
            KEY_RULE,
        ),
        join(
            "a null literal without an explicit dtype bounds a column",
            key_of(column("a"), integer_literal(1), null_literal()),
            KEY_REASON,
        ),
        join(
            "a null literal without an explicit dtype has columns as bounds",
            key_of(null_literal(), column("a"), column("k")),
            ALLOW,
        ),
        join(
            "a null with an explicit dtype bounds a column of that dtype",
            key_of(column("a"), integer_literal(1), null_with_dtype("Int64")),
            ALLOW,
        ),
        join(
            "a null with another explicit dtype bounds an aggregate",
            key_of(
                column_then("a", vec![bare_call("Expr.max")]),
                column("k"),
                null_with_dtype("Int32"),
            ),
            ALLOW,
        ),
        join(
            "a bound that is a null literal without an explicit dtype drops an aggregate beside \
             a column",
            key_of(
                integer_literal(1),
                column_then(
                    "f",
                    vec![bare_call("Expr.min"), compare("Expr.mul", column("a"))],
                ),
                null_literal(),
            ),
            ALLOW,
        ),
        join(
            "a condition with an aggregate and a folded interval",
            then(
                when_then(
                    column_then("a", vec![has_nulls()]),
                    column_then(
                        "k",
                        vec![has_nulls(), interval(column("k"), null_literal())],
                    ),
                ),
                [cast("Int64")],
            ),
            ALLOW,
        ),
        join(
            "a non-Boolean condition predicate with keys on the right",
            then(
                condition(column("k"), integer_literal(1), integer_literal(0)),
                [cast("Int64")],
            ),
            Expected::Refuse {
                walk: WalkReason::Rule(Rule::ConditionPredicateIsBoolean),
                polars_reason: Some("Boolean"),
            },
        ),
        join(
            "a negative upper bound of a count is folded",
            count_interval(-1),
            ALLOW,
        ),
        join(
            "a positive upper bound of a count is kept",
            count_interval(5),
            KEY_REASON,
        ),
        join_on(
            nulls.clone(),
            "a Null column between a null literal and a Null column",
            key_of(column("n"), null_literal(), column("n")),
            ALLOW,
        ),
        join_on(
            nulls,
            "a Null column compared with another column",
            column_then("n", vec![compare("Expr.lt", column("a")), cast("Int64")]),
            ALLOW,
        ),
        join(
            "a null comparison drops the preceding replacement and aggregate",
            first_of_two_branches(compare_summed_replacement(null_literal())),
            ALLOW,
        ),
        join(
            "a non-null comparison keeps the preceding replacement and aggregate",
            first_of_two_branches(compare_summed_replacement(integer_literal(5))),
            REFUSE,
        ),
        join(
            "a live replacement branch beside one a null drops",
            condition(
                compare_summed_replacement(null_literal()),
                column_then(
                    "k",
                    vec![replacement("Expr.replace", column("k"), integer_literal(7))],
                ),
                integer_literal(1),
            ),
            KEY_RULE,
        ),
        select(
            "an interval finds a dtype for a duration bounded by a numeric column and a date",
            column_then(
                "a",
                vec![
                    cast("Duration(time_unit='us')"),
                    interval(
                        column("a"),
                        expression_from(
                            literal_of(json!({ "integer": 1 }), Some("Date")),
                            Vec::new(),
                        ),
                    ),
                ],
            ),
            ALLOW,
        ),
        select(
            "strict cast refuses strings on the rows",
            column_then("b", vec![cast("UInt8")]),
            REFUSE,
        ),
        select(
            "lenient cast allows strings on the rows",
            column_then(
                "b",
                vec![call(
                    "Expr.cast",
                    json!({ "dtype": dtype("UInt8"), "strict": { "boolean": false } }),
                )],
            ),
            ALLOW,
        ),
    ]
}

#[test]
fn null_bounds_casts_and_join_keys_keep_their_row_level_controls() {
    judge_named("legacy-null-join-controls", null_join_cases(), &[], 22);
}

fn count_compared_with(method: &str, number: Value) -> Value {
    then(
        integer_literal(1),
        [
            bare_call("Expr.len"),
            compare(method, number),
            compare("Expr.sub", column("a")),
        ],
    )
}

fn count_cases() -> Vec<Trial> {
    let mut trials = vec![join(
        "a negative integer literal without an explicit dtype precedes a count",
        then(
            integer_literal(-1),
            [
                compare(
                    "Expr.ne_missing",
                    then(integer_literal(1), [bare_call("Expr.len")]),
                ),
                compare("Expr.sub", column("a")),
            ],
        ),
        ALLOW,
    )];
    for (entry, number) in [
        ("Expr.ne_missing", 1),
        ("Expr.eq_missing", 1),
        ("Expr.ne", -1),
        ("Expr.ge", -1),
        ("Expr.gt", 1),
    ] {
        trials.push(join(
            format!("count {entry} {number} keeps the aggregate beside a column"),
            count_compared_with(entry, integer_literal(number)),
            KEY_RULE,
        ));
    }
    for entry in MISSING {
        trials.extend([
            join(
                format!("count {entry} -1 folds to a scalar beside a column"),
                count_compared_with(entry, integer_literal(-1)),
                ALLOW,
            ),
            join(
                format!("count {entry} 1.5 folds to a scalar beside a column"),
                count_compared_with(entry, float_literal(1.5)),
                ALLOW,
            ),
        ]);
    }
    trials.push(join(
        "count greater than a fractional float keeps the aggregate beside a column",
        count_compared_with("Expr.gt", float_literal(1.5)),
        KEY_RULE,
    ));
    trials
}

#[test]
fn counts_in_join_keys_fold_only_for_the_missing_comparisons_that_decide_them() {
    judge_named("legacy-null-count-comparisons", count_cases(), &[], 11);
}

fn float_cases() -> Vec<Trial> {
    let mut trials = Vec::new();
    let value = |number, word| literal_of(json!({ "float": number }), word);
    let half = value(1.5, None);
    for method in MISSING {
        for (label, literal, expected) in [
            ("a fractional float", half.clone(), NON_ELEMENTWISE),
            (
                "a fractional float with the explicit dtype Float32",
                value(1.5, Some("Float32")),
                NON_ELEMENTWISE,
            ),
            (
                "a fractional float with the explicit dtype Float16",
                value(1.5, Some("Float16")),
                ALLOW,
            ),
            ("an integral float", value(2.0, None), ALLOW),
            (
                "a fractional float with the explicit dtype Int64",
                value(1.5, Some("Int64")),
                ALLOW,
            ),
        ] {
            for reversed in [false, true] {
                trials.push(join(
                    format!("{method} a column and {label}, literal first {reversed}"),
                    compared("k", method, &literal, reversed),
                    expected,
                ));
            }
        }
        trials.extend([
            join(
                format!("{method} with a column first, then summed"),
                column_then(
                    "k",
                    vec![compare(method, float_literal(1.5)), bare_call("Expr.sum")],
                ),
                ALLOW,
            ),
            join(
                format!("{method} with a fractional float first, then summed"),
                expression_from(
                    half.clone(),
                    vec![compare(method, column("k")), bare_call("Expr.sum")],
                ),
                ALLOW,
            ),
        ]);
    }
    trials.extend([
        join(
            "the count of k compared with a fractional float",
            column_then(
                "k",
                vec![
                    bare_call("Expr.len"),
                    compare("Expr.ne_missing", float_literal(1.5)),
                    cast("Int64"),
                ],
            ),
            ALLOW,
        ),
        join(
            "a fractional float compared with the count of k",
            expression_from(
                half.clone(),
                vec![
                    compare(
                        "Expr.ne_missing",
                        column_then("k", vec![bare_call("Expr.len")]),
                    ),
                    cast("Int64"),
                ],
            ),
            ALLOW,
        ),
        select(
            "a select of a column compared with a fractional float",
            compared("k", "Expr.ne_missing", &half, false),
            ALLOW,
        ),
    ]);
    trials
}

#[test]
fn a_float_beside_integers_has_the_original_join_and_select_controls() {
    judge_named("legacy-null-float-comparisons", float_cases(), &[], 27);
}

#[derive(Clone)]
struct Compared {
    dtype: DataType,
    literal: Value,
    expected: Expected,
}

#[derive(Default)]
struct Comparison {
    compared: Option<Compared>,
    method: &'static str,
    reversed: bool,
}

fn compare_in_join(name: &'static str, operands: Choices<Compared>, cells: usize) {
    Grid::<Comparison>::new(name)
        .axis(operands, |point, operands| {
            point.compared = Some(operands.clone())
        })
        .axis(method_axis(), |point, method| point.method = method)
        .axis(order_axis(), |point, reversed| point.reversed = *reversed)
        .judge(|point| {
            let operands = point.compared.as_ref().expect("a dtype and literal");
            let label = format!(
                "{} of {} and {}, literal first {}",
                point.method, operands.dtype, operands.literal, point.reversed
            );
            judge(&join_x(
                &operands.dtype,
                label,
                compared("x", point.method, &operands.literal, point.reversed),
                operands.expected,
            ))
        })
        .assert_agree(&[], cells);
}

fn integer_operands() -> Choices<Compared> {
    // The values without an explicit dtype fit i64. Every one is within the signed 64- and 128-bit
    // ranges. Polars does not decide an i64 literal without an explicit dtype against UInt128, even
    // where it is negative.
    let bounds = [
        (DataType::Int8, i128::from(i8::MIN), i128::from(i8::MAX)),
        (DataType::Int16, i128::from(i16::MIN), i128::from(i16::MAX)),
        (DataType::Int32, i128::from(i32::MIN), i128::from(i32::MAX)),
        (DataType::Int64, i128::from(i64::MIN), i128::from(i64::MAX)),
        (DataType::Int128, i128::MIN, i128::MAX),
        (DataType::UInt8, 0, i128::from(u8::MAX)),
        (DataType::UInt16, 0, i128::from(u16::MAX)),
        (DataType::UInt32, 0, i128::from(u32::MAX)),
        (DataType::UInt64, 0, i128::from(u64::MAX)),
        (DataType::UInt128, i128::MIN, i128::MAX),
    ];
    let mut axis = Choices::new("column and integer");
    for (dtype, lowest, highest) in bounds {
        let mut numbers: Vec<i64> = vec![-1, 0, 1, 127, 128, 300, i64::MIN, i64::MAX];
        for edge in [
            lowest.checked_sub(1),
            Some(lowest),
            Some(highest),
            highest.checked_add(1),
        ]
        .into_iter()
        .flatten()
        {
            numbers.extend(i64::try_from(edge));
        }
        numbers.sort_unstable();
        numbers.dedup();
        for number in numbers {
            let expected = if (lowest..=highest).contains(&i128::from(number)) {
                ALLOW
            } else {
                NON_ELEMENTWISE
            };
            axis = axis.with(
                format!("{dtype} and {number}"),
                Compared {
                    dtype: dtype.clone(),
                    literal: literal_of(json!({ "integer": number }), None),
                    expected,
                },
            );
        }
    }
    axis
}

#[test]
fn missing_comparisons_at_integer_width_boundaries_are_judged_on_the_original_rows() {
    compare_in_join("legacy-null-integer-bounds", integer_operands(), 384);
}

fn operands_with_dtypes() -> Choices<Compared> {
    // Polars rounds a literal of 32 or 64 bit floats to the integer it is, where that integer casts
    // exactly (below 2^24 for 32 bit floats beside the 8 and 16 bit integers, whose supertype with
    // them is a 32 bit float, and below 2^53 otherwise), and decides the comparison where the
    // column cannot hold it. It leaves a literal of 16 bit floats or of `Boolean` as it is, and a
    // numeric value that casts inexactly. A literal without an explicit dtype and an integral value
    // is the integer it is, as a float with a fractional part is no integer.
    let integer = |number: i64| json!({ "integer": number });
    let float = |number: f64| json!({ "float": number });
    // The column, the literal, and whether Polars refuses the key.
    let cases: Vec<(DataType, Value, bool)> = vec![
        // Integers that no longer cast exactly are kept.
        (
            DataType::Int8,
            literal_of(integer(1_152_921_504_606_846_976), Some("Float64")),
            false,
        ),
        (
            DataType::Int8,
            literal_of(integer(100_000_000), Some("Float32")),
            false,
        ),
        // A 16 bit float and a Boolean are not rewritten.
        (
            DataType::Int8,
            literal_of(integer(300), Some("Float16")),
            false,
        ),
        (
            DataType::Int8,
            literal_of(integer(300), Some("Boolean")),
            false,
        ),
        (
            DataType::UInt8,
            literal_of(integer(-1), Some("Float16")),
            false,
        ),
        (
            DataType::UInt8,
            literal_of(integer(-1), Some("Boolean")),
            false,
        ),
        // Floats that are integers the column cannot hold are decided, with an explicit dtype or
        // not.
        (DataType::Int8, literal_of(float(300.0), None), true),
        (DataType::UInt8, literal_of(float(-1.0), None), true),
        (DataType::UInt64, literal_of(float(-1.0), None), true),
        (
            DataType::Int8,
            literal_of(float(300.0), Some("Float64")),
            true,
        ),
        (
            DataType::Int8,
            literal_of(float(300.0), Some("Float32")),
            true,
        ),
        (
            DataType::Int8,
            literal_of(integer(300), Some("Float32")),
            true,
        ),
        (
            DataType::UInt64,
            literal_of(integer(-1), Some("Float32")),
            true,
        ),
        // And are kept where it can.
        (DataType::Int16, literal_of(float(300.0), None), false),
        (DataType::Int8, literal_of(float(100.0), None), false),
        (DataType::UInt8, literal_of(float(0.0), None), false),
        // A float with a fractional part is decided for the floats that Polars rounds.
        (DataType::Int8, literal_of(float(1.5), None), true),
        (
            DataType::Int8,
            literal_of(float(1.5), Some("Float32")),
            true,
        ),
        (
            DataType::Int8,
            literal_of(float(1.5), Some("Float16")),
            false,
        ),
        (
            DataType::UInt64,
            literal_of(float(-1.5), Some("Float64")),
            true,
        ),
        // The literal is the value cast to its dtype, as the step engine makes it, so a float or a
        // string that casts to an integer dtype is an integer literal, and a string that casts to
        // a float is a float.
        (
            DataType::Int8,
            literal_of(float(300.0), Some("Int16")),
            true,
        ),
        (DataType::UInt8, literal_of(float(-1.0), Some("Int8")), true),
        (
            DataType::UInt64,
            literal_of(float(-1.0), Some("Int8")),
            true,
        ),
        (
            DataType::Int8,
            literal_of(json!({ "string": "300" }), Some("Int16")),
            true,
        ),
        (
            DataType::UInt64,
            literal_of(json!({ "string": "-1" }), Some("Int8")),
            true,
        ),
        (
            DataType::Int8,
            literal_of(json!({ "string": "1.5" }), Some("Float64")),
            true,
        ),
        (
            DataType::Int8,
            literal_of(json!({ "string": "100" }), Some("Int16")),
            false,
        ),
        // An integer above what a signed 128 bit integer holds is held by `UInt128` alone, so
        // Polars decides it for the unsigned columns of 8 to 64 bits and keeps it for the others.
        (
            DataType::UInt8,
            literal_of(
                json!({ "string": "170141183460469231731687303715884105728" }),
                Some("UInt128"),
            ),
            true,
        ),
        (
            DataType::UInt64,
            literal_of(
                json!({ "string": "340282366920938463463374607431768211455" }),
                Some("UInt128"),
            ),
            true,
        ),
        (
            DataType::UInt8,
            literal_of(float(2e38), Some("UInt128")),
            true,
        ),
        (
            DataType::UInt128,
            literal_of(
                json!({ "string": "170141183460469231731687303715884105728" }),
                Some("UInt128"),
            ),
            false,
        ),
        (
            DataType::Int64,
            literal_of(
                json!({ "string": "170141183460469231731687303715884105728" }),
                Some("UInt128"),
            ),
            false,
        ),
    ];
    Choices::of(
        "column and cast literal",
        cases.into_iter().map(|(dtype, literal, refused)| {
            let label = format!("{dtype} and {}", literal["arguments"]);
            let expected = if refused { NON_ELEMENTWISE } else { ALLOW };
            (
                label,
                Compared {
                    dtype,
                    literal,
                    expected,
                },
            )
        }),
    )
}

#[test]
fn missing_comparisons_with_literals_with_dtype_keep_the_original_coercion_edges() {
    compare_in_join(
        "legacy-null-comparisons-with-dtypes",
        operands_with_dtypes(),
        128,
    );
}

fn cast_controls() -> Vec<Trial> {
    let compared_after = |mut casts: Vec<Value>, method, other| {
        casts.extend([compare(method, other), cast("Int64")]);
        column_then("x", casts)
    };
    let mut trials = Vec::new();
    for method in MISSING {
        trials.extend([
            join_x(
                &DataType::Int8,
                format!("{method} on Int8 and an integral float"),
                compared_after(Vec::new(), method, float_literal(2.0)),
                ALLOW,
            ),
            join_x(
                &DataType::Int8,
                format!("{method} on Int8 and 300, then summed"),
                column_then(
                    "x",
                    vec![compare(method, integer_literal(300)), bare_call("Expr.sum")],
                ),
                ALLOW,
            ),
        ]);
        for (label, held, word, number, expected) in [
            ("widened", DataType::Int8, "Int16", 300, ALLOW),
            ("widened and signed", DataType::UInt8, "Int64", -1, ALLOW),
            ("narrowed", DataType::Int64, "Int8", 300, NON_ELEMENTWISE),
            (
                "narrowed and unsigned",
                DataType::Int64,
                "UInt16",
                -1,
                NON_ELEMENTWISE,
            ),
        ] {
            trials.push(join_x(
                &held,
                format!("{method} on {held} cast to {word}, {label}"),
                compared_after(vec![cast(word)], method, integer_literal(number)),
                expected,
            ));
        }
    }
    // These were also run under each iteration of the missing-comparison loop, with the same
    // six expressions both times.
    for method in [
        "Expr.eq", "Expr.ne", "Expr.gt", "Expr.ge", "Expr.lt", "Expr.le",
    ] {
        trials.push(join_x(
            &DataType::Int8,
            format!("{method} of Int8 and 300"),
            compared_after(Vec::new(), method, integer_literal(300)),
            ALLOW,
        ));
    }
    trials
}

fn struct_controls() -> Vec<Trial> {
    let in_struct = |number| {
        expression_from(
            call(
                "polars.struct",
                json!({ "exprs": many(vec![column_then("x", vec![cast("Int8")])]) }),
            ),
            vec![
                call("Expr.struct.field", json!({ "name": { "field": "x" } })),
                compare("Expr.eq_missing", integer_literal(number)),
                cast("Int64"),
            ],
        )
    };
    let mut trials = vec![
        join_x(
            &DataType::Int64,
            "a struct field of Int8 and 300",
            in_struct(300),
            NON_ELEMENTWISE,
        ),
        join_x(
            &DataType::Int64,
            "a struct field of Int8 and 1",
            in_struct(1),
            ALLOW,
        ),
    ];
    for (held, number, word, expected) in [
        (DataType::Int8, 300, "Int16", NON_ELEMENTWISE),
        (DataType::Int8, 300, "Float64", NON_ELEMENTWISE),
        (DataType::UInt8, -1, "Int8", NON_ELEMENTWISE),
        (DataType::Int16, 300, "Int16", ALLOW),
        (DataType::Int8, 100, "Int16", ALLOW),
    ] {
        let literal = literal_of(json!({ "integer": number }), Some(word));
        for reversed in [false, true] {
            trials.push(join_x(
                &held,
                format!(
                    "{held} and {number} with the explicit dtype {word}, literal first {reversed}"
                ),
                compared("x", "Expr.eq_missing", &literal, reversed),
                expected,
            ));
        }
    }
    trials
}

#[test]
fn casts_and_struct_fields_give_missing_comparisons_the_dtype_they_hold() {
    judge_named(
        "legacy-null-cast-and-struct-controls",
        cast_controls().into_iter().chain(struct_controls()),
        &[],
        30,
    );
}

fn nested_comparisons() -> Vec<Trial> {
    let mut trials = Vec::new();
    let add_to_column = |value| column_then("x", vec![cast("Int64"), compare("Expr.add", value)]);
    for method in MISSING {
        for (held, number) in [
            (DataType::Int16, 300),
            (DataType::Int64, 70_000),
            (DataType::UInt8, 200),
            (DataType::Int8, 300),
            (DataType::Int8, 100),
        ] {
            trials.push(join_x(
                &held,
                format!("{method} of {held} and {number}, summed beside the column"),
                add_to_column(column_then(
                    "x",
                    vec![
                        compare(method, integer_literal(number)),
                        bare_call("Expr.sum"),
                        cast("Int64"),
                    ],
                )),
                NON_ELEMENTWISE,
            ));
        }
        for (label, held, number) in [
            (
                "an integer the dtype cannot hold",
                DataType::Int8,
                integer_literal(300),
            ),
            ("a fractional float", DataType::Int64, float_literal(1.5)),
        ] {
            let comparison = column_then("x", vec![compare(method, number)]);
            trials.extend([
                join_x(
                    &held,
                    format!("{method} with {label}, an operand"),
                    add_to_column(then(comparison.clone(), [cast("Int64")])),
                    NON_ELEMENTWISE,
                ),
                join_x(
                    &held,
                    format!("{method} with {label}, a predicate"),
                    then(
                        condition(comparison, integer_literal(1), integer_literal(0)),
                        [cast("Int64")],
                    ),
                    NON_ELEMENTWISE,
                ),
            ]);
        }
        trials.push(join_x(
            &DataType::Int64,
            format!("null count of a column compared with {method} of a fractional float"),
            column_then(
                "x",
                vec![
                    compare(
                        "Expr.eq_missing",
                        column_then("x", vec![compare(method, float_literal(1.5))]),
                    ),
                    bare_call("Expr.null_count"),
                    cast("Int64"),
                ],
            ),
            ALLOW,
        ));
    }
    trials
}

#[test]
fn join_admissibility_depends_on_the_context_of_a_folded_comparison() {
    judge_named(
        "legacy-null-nested-comparisons",
        nested_comparisons(),
        &[],
        20,
    );
}
