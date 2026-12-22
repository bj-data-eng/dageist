//! The grid of this file asks Polars alone about each join-key case, at schema resolution. The
//! engine tests of the same join keys check the walk's refusal paths, rules and contexts.

use dageist_fuzz::grid::{Choices, Grid, Judged, Kind, Outcome};
use dageist_polars_fuzz::ask::{self, Connected};
use dageist_polars_fuzz::doc::{call, column, column_then, expression_from, integer_literal, many};
use dageist_polars_fuzz::judge::{Case, Connections};
use dageist_polars_fuzz::parity;
use polars::prelude::*;
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug)]
enum Expected {
    Allows,
    Refuses,
    RepeatedNames,
    RefusesForAnotherReason,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum SchemaKind {
    Expected,
    Unexpected,
}

impl Kind for SchemaKind {
    const ALL: &'static [Self] = &[Self::Expected, Self::Unexpected];

    fn words(self) -> &'static str {
        match self {
            Self::Expected => "schema resolution matches the expected outcome",
            Self::Unexpected => "unexpected outcome at schema resolution",
        }
    }

    fn is_agreed(self) -> bool {
        self == Self::Expected
    }

    fn is_judged(self) -> bool {
        true
    }
}

#[derive(Clone)]
enum SchemaOutcome {
    Expected,
    Unexpected(String),
}

impl Outcome for SchemaOutcome {
    type Kind = SchemaKind;

    fn kind(&self) -> SchemaKind {
        match self {
            Self::Expected => SchemaKind::Expected,
            Self::Unexpected(_) => SchemaKind::Unexpected,
        }
    }

    fn said(&self) -> String {
        match self {
            Self::Expected => String::new(),
            Self::Unexpected(reason) => reason.clone(),
        }
    }
}

#[derive(Clone)]
struct Join {
    left: DataFrame,
    right: DataFrame,
    arguments: Value,
    expected: Expected,
}

impl Join {
    fn new(left: DataFrame, right: DataFrame, mut arguments: Value, expected: Expected) -> Self {
        arguments["other"] = json!({ "table": "other" });
        Self {
            left,
            right,
            arguments,
            expected,
        }
    }

    fn judge(&self) -> Judged<SchemaOutcome> {
        let case = Case::of_step(
            "LazyFrame.join",
            self.arguments.clone(),
            self.left.clone(),
            Connections::new(),
        );
        let outcome = match case {
            Ok(case) => self.judge_schema(&case),
            Err(reason) => SchemaOutcome::Unexpected(reason),
        };
        Judged::new(outcome).decided_by("the schema")
    }

    fn judge_schema(&self, case: &Case) -> SchemaOutcome {
        let tables = |name: &str| (name == "other").then(|| self.right.clone().lazy());
        let step = &case.document.steps()[0];
        let Some(planned) = ask::guarded(step, || {
            ask::resolve_schema(step, 0, &case.working, Connected::tables(&tables))
        }) else {
            return SchemaOutcome::Unexpected(
                "Polars cannot resolve the schema of the join".to_owned(),
            );
        };
        match (self.expected, planned.schema) {
            (Expected::Allows, Ok(_)) | (Expected::Refuses, Err(_)) => SchemaOutcome::Expected,
            (Expected::RepeatedNames, Err(refused))
                if refused.reason.contains("repeated key names") =>
            {
                SchemaOutcome::Expected
            }
            (Expected::RefusesForAnotherReason, Err(refused))
                if !refused.reason.contains("elementwise") =>
            {
                SchemaOutcome::Expected
            }
            (expected, Err(refused)) => SchemaOutcome::Unexpected(format!(
                "expected {expected:?}, but Polars refused the join at schema resolution: {}",
                refused.reason
            )),
            (expected, Ok(_)) => SchemaOutcome::Unexpected(format!(
                "expected {expected:?}, but Polars allowed the join at schema resolution"
            )),
        }
    }
}

fn left() -> DataFrame {
    df!(
        "a" => [1_i64, 2, 3],
        "k" => [1_i64, 1, 2],
        "g" => ["x", "y", "x"],
        "f" => [true, false, true],
    )
    .expect("the left table")
}

fn right() -> DataFrame {
    df!(
        "ra" => [1_i64, 2, 3],
        "rk" => [1_i64, 2, 3],
        "rg" => ["x", "y", "z"],
        "rf" => [true, false, true],
    )
    .expect("the right table")
}

fn keys(left: Vec<Value>, right: Vec<Value>) -> Value {
    json!({ "left_on": many(left), "right_on": many(right) })
}

fn first(name: &str) -> Value {
    column_then(name, vec![call("Expr.first", json!({}))])
}

fn condition(then: Value, otherwise: Value) -> Value {
    expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![column("f")]) }),
        ),
        vec![
            call("When.then", json!({ "statement": then })),
            call("Then.otherwise", json!({ "statement": otherwise })),
        ],
    )
}

fn named_pairs() -> Vec<(&'static str, Join)> {
    use Expected::{Allows, Refuses, RepeatedNames};

    let normal = |arguments, expected| Join::new(left(), right(), arguments, expected);
    let paired = |left, right, expected| normal(keys(left, right), expected);
    let left_twice = || vec![column("k"), first("k")];
    let right_twice = || vec![column("rk"), first("rk")];
    let mut cases = vec![
        (
            "same pair twice",
            paired(left_twice(), right_twice(), RepeatedNames),
        ),
        (
            "left name twice",
            paired(left_twice(), vec![column("rk"), column("ra")], Allows),
        ),
        (
            "right name twice",
            paired(vec![column("k"), column("a")], right_twice(), Allows),
        ),
        (
            "same left column twice",
            paired(
                vec![column("k"), column("k")],
                vec![column("rk"), column("ra")],
                Allows,
            ),
        ),
        (
            "two literal pairs",
            paired(
                vec![integer_literal(1), integer_literal(2)],
                vec![integer_literal(1), integer_literal(2)],
                Refuses,
            ),
        ),
        (
            "condition repeats first value's name",
            paired(
                vec![condition(column("a"), column("k")), column("a")],
                vec![column("rk"), column("rk")],
                Refuses,
            ),
        ),
        (
            "condition does not repeat otherwise name",
            paired(
                vec![condition(column("k"), column("a")), column("a")],
                vec![column("rk"), column("rk")],
                Allows,
            ),
        ),
    ];
    let paired_expressions = |entry, left_args, right_args| {
        paired(
            vec![column("k"), column_then("k", vec![call(entry, left_args)])],
            vec![
                column("rk"),
                column_then("rk", vec![call(entry, right_args)]),
            ],
            Refuses,
        )
    };
    cases.extend([
        (
            "an expression returning Boolean keeps its root's name",
            paired_expressions("Expr.is_null", json!({}), json!({})),
        ),
        (
            "an aggregation keeps its root's name",
            paired_expressions("Expr.sum", json!({}), json!({})),
        ),
        (
            "an expression with another column keeps its root's name",
            paired_expressions(
                "Expr.sub",
                json!({ "other": column("a") }),
                json!({ "other": column("ra") }),
            ),
        ),
    ]);
    cases
}

fn shared_keys() -> [(&'static str, Join); 5] {
    use Expected::{Allows, Refuses};

    let shared = df!("k" => [1_i64, 1, 2], "a" => [1_i64, 2, 3]).expect("shared columns");
    let k_only = df!("k" => [1_i64, 1, 2]).expect("a shared column");
    let on = |keys| json!({ "on": many(keys) });
    [
        (
            "on repeats a paired name",
            Join::new(
                shared.clone(),
                shared.clone(),
                on(vec![column("k"), first("k")]),
                Refuses,
            ),
        ),
        (
            "on pairs distinct names",
            Join::new(
                shared.clone(),
                shared,
                on(vec![column("k"), column("a")]),
                Allows,
            ),
        ),
        (
            "on reads strings on the right of a sum",
            Join::new(
                df!("x" => [1_i64, 2]).expect("integers"),
                df!("x" => ["a", "b"]).expect("strings"),
                on(vec![column_then("x", vec![call("Expr.sum", json!({}))])]),
                Refuses,
            ),
        ),
        (
            "on names a column absent on the right",
            Join::new(left(), right(), on(vec![column("k")]), Refuses),
        ),
        (
            "on names a column on both tables",
            Join::new(k_only.clone(), k_only, on(vec![column("k")]), Allows),
        ),
    ]
}

fn expanded_pairs() -> [(&'static str, Join); 4] {
    use Expected::{Allows, Refuses};

    let left = df!("a" => [1_i64, 2], "b" => [1_i64, 2], "k" => [1_i64, 2]).expect("wide left");
    let right = df!("p" => [1_i64, 2], "z" => [1_i64, 2], "w" => [1_i64, 2], "rk" => [1_i64, 2])
        .expect("wide right");
    let paired = |left_keys, right_keys, expected| {
        Join::new(
            left.clone(),
            right.clone(),
            keys(left_keys, right_keys),
            expected,
        )
    };
    let columns = |names: &[&str]| {
        expression_from(
            call("polars.col", json!({ "name": { "columns": names } })),
            vec![],
        )
    };
    let expanded = |names| {
        paired(
            vec![columns(names), column("k"), column("k")],
            vec![column("p"), column("z"), column("z"), column("w")],
            Allows,
        )
    };
    let mixed = |held, other| {
        column_then(
            held,
            vec![
                call("Expr.sum", json!({})),
                call("Expr.gt", json!({ "other": column(other) })),
            ],
        )
    };
    [
        (
            "a list of column names shifts later pairs",
            expanded(&["a", "b"]),
        ),
        (
            "a regular expression shifts later pairs",
            expanded(&["^[ab]$"]),
        ),
        (
            "a repeated pair precedes the expansion",
            paired(
                vec![column("k"), first("k"), columns(&["a", "b"])],
                vec![column("rk"), first("rk"), column("p"), column("z")],
                Refuses,
            ),
        ),
        (
            "a repeated key also holds an aggregate beside a column",
            paired(
                vec![column("k"), mixed("k", "a")],
                vec![column("rk"), mixed("rk", "p")],
                Refuses,
            ),
        ),
    ]
}

fn with_lists() -> DataFrame {
    let lists = Series::new(
        "l".into(),
        [vec![1_i64, 2], vec![3], vec![4, 5]].map(|values| Series::new("".into(), values)),
    );
    let arrays = Series::new(
        "arr".into(),
        [[1_i64, 2], [3, 4], [5, 6]].map(|pair| Series::new("".into(), pair)),
    )
    .cast(&DataType::Array(Box::new(DataType::Int64), 2))
    .expect("arrays of two");
    df!("a" => [1_i64, 2, 3], "f" => [true, false, true])
        .expect("integers and Booleans")
        .hstack(&[lists.into(), arrays.into()])
        .expect("columns of three rows")
}

fn membership() -> [(&'static str, Join); 11] {
    use Expected::{Allows, Refuses, RefusesForAnotherReason};

    let is_in = |other| call("Expr.is_in", json!({ "other": other }));
    let lookup = |other| column_then("a", vec![is_in(other)]);
    let implode = || call("Expr.implode", json!({}));
    let literal = |methods| {
        expression_from(
            call(
                "polars.lit",
                json!({ "value": { "integer": 1 }, "dtype": { "dtype": "Int64" } }),
            ),
            methods,
        )
    };
    let left_key = |key, expected| {
        Join::new(
            with_lists(),
            right(),
            keys(vec![key], vec![column("rf")]),
            expected,
        )
    };
    let twice = expression_from(
        call(
            "polars.when",
            json!({
                "predicates": many(vec![column_then(
                    "a",
                    vec![call("Expr.gt", json!({ "other": column("a") }))]
                )])
            }),
        ),
        vec![call(
            "When.then",
            json!({ "statement": literal(vec![implode(), implode()]) }),
        )],
    );
    [
        (
            "left membership in a list column",
            left_key(lookup(column("l")), Allows),
        ),
        (
            "left membership in an array column",
            left_key(lookup(column("arr")), Allows),
        ),
        (
            "left membership followed by not",
            left_key(
                column_then("a", vec![is_in(column("l")), call("Expr.not_", json!({}))]),
                Allows,
            ),
        ),
        (
            "left membership in a plain column",
            left_key(lookup(column("a")), Refuses),
        ),
        (
            "left membership in an imploded literal",
            left_key(lookup(literal(vec![implode()])), Allows),
        ),
        (
            "left membership in an imploded method result",
            left_key(
                lookup(literal(vec![call("Expr.abs", json!({})), implode()])),
                Refuses,
            ),
        ),
        (
            "left membership in an imploded column",
            left_key(lookup(column_then("a", vec![implode()])), Refuses),
        ),
        (
            "left membership in the first list",
            left_key(lookup(first("l")), Refuses),
        ),
        (
            "left membership of an aggregate",
            left_key(
                column_then("a", vec![call("Expr.sum", json!({})), is_in(column("l"))]),
                Refuses,
            ),
        ),
        (
            "right membership in a list column",
            Join::new(
                right(),
                with_lists(),
                keys(vec![column("rf")], vec![lookup(column("l"))]),
                Allows,
            ),
        ),
        (
            "a twice-imploded literal in a conditional is elementwise",
            left_key(twice, RefusesForAnotherReason),
        ),
    ]
}

#[test]
fn the_named_join_key_cases_match_polars_at_schema_resolution() {
    let choices = named_pairs()
        .into_iter()
        .chain(shared_keys())
        .chain(expanded_pairs())
        .chain(membership());
    let grid = Grid::<Option<Join>>::new("join-keys-plan")
        .axis(Choices::of("case", choices), |point, case| {
            *point = Some(case.clone())
        });
    assert_eq!(grid.size(), 30);
    grid.judge(|case| {
        case.as_ref()
            .expect("a join case")
            .judge()
            .second_judge(parity::unwired())
    })
    .assert_agree(&[], 30);
}
