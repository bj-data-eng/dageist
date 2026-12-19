//! `Expr.sample` and `Expr.list.sample`: the rule that refuses a call that gives both `n` and a
//! `fraction`, the one value `Expr.sample` reads its count as, the count it gives and the seed. The
//! walk says each before and without asking Polars of the rows. The grids of the adapter's harness
//! hold all of them to Polars; these are the walk's own answers to the document, each refused by
//! exactly one named rule.

use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::{
    Dtype, Inputs, RefusalSource, Schema, Segment, Stage, TimeZonePolicy,
};
use serde_json::{Value, json};

use crate::support::{
    RequestContext, call, document, engine_context, expression_from, fixture_engine, grouping,
    many, named, schema, step,
};

const BOTH: &str = "sample-takes-n-or-a-fraction";

fn columns() -> Schema {
    schema([
        ("n", Dtype::Int64),
        ("f", Dtype::Float64),
        ("l", Dtype::List(Box::new(Dtype::Int64))),
    ])
}

fn walked(exprs: Vec<Value>) -> Walk {
    let written = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": { "list": exprs } }),
    )]);
    let request = RequestContext::within(std::time::Duration::from_secs(3600));
    let context = engine_context(&request);
    Document::read(&written, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .walk(
            0,
            &columns(),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the scripted editor questions are answered")
}

fn column(name: &str) -> Value {
    call("polars.col", json!({ "name": { "columns": [name] } }))
}

fn number(value: Value) -> Value {
    expression_from(call("polars.lit", json!({ "value": value })), Vec::new())
}

fn integer_literal(number_given: i64) -> Value {
    number(json!({ "integer": number_given }))
}

fn share(number_given: f64) -> Value {
    number(json!({ "float": number_given }))
}

/// The expression `receiver.entry(arguments)`.
fn sampled(receiver: &str, entry: &str, arguments: Value) -> Value {
    expression_from(column(receiver), vec![call(entry, arguments)])
}

/// The receiver each entry follows: a column of integers and a column of lists.
const ENTRIES: [(&str, &str); 2] = [("Expr.sample", "n"), ("Expr.list.sample", "l")];

/// The name of the rule the walk refused a step by, and where, or `None` where it allows it.
fn the_rule_of(walk: &Walk) -> Option<(String, String)> {
    let refusal = walk.refusal()?;
    let rule = match refusal.refusal().source() {
        RefusalSource::Rule(rule) => rule.name().to_owned(),
        other => panic!("a refusal of {other:?}, not of a rule: {refusal:?}"),
    };
    Some((rule, format!("{:?}", refusal.location())))
}

#[test]
fn a_call_given_both_n_and_a_fraction_is_refused_at_the_fraction_in_pythons_words() {
    for (entry, receiver) in ENTRIES {
        for (n, fraction) in [
            (integer_literal(1), share(0.5)),
            (integer_literal(0), share(0.0)),
        ] {
            let walk = walked(vec![sampled(
                receiver,
                entry,
                json!({ "n": n, "fraction": fraction }),
            )]);
            let (rule, location) = the_rule_of(&walk).expect("refused");
            assert_eq!(rule, BOTH, "{entry}");
            assert!(location.contains("fraction"), "{entry}: {location}");
            assert!(
                walk.refusal()
                    .expect("refused")
                    .refusal()
                    .reason()
                    .contains("cannot specify both `n` and `fraction`"),
                "{entry}"
            );
        }
    }
}

#[test]
fn a_null_literal_is_given_and_a_call_given_one_of_the_two_or_neither_is_not_refused_by_the_rule() {
    for (entry, receiver) in ENTRIES {
        let null_with_dtype = number(json!({ "boolean": null }));
        let walk = walked(vec![sampled(
            receiver,
            entry,
            json!({ "n": null_with_dtype, "fraction": share(0.5) }),
        )]);
        assert_eq!(
            the_rule_of(&walk).map(|(rule, _)| rule).as_deref(),
            Some(BOTH)
        );
        for arguments in [
            json!({}),
            json!({ "n": integer_literal(1) }),
            json!({ "fraction": share(0.5) }),
        ] {
            let walk = walked(vec![sampled(receiver, entry, arguments.clone())]);
            assert_eq!(the_rule_of(&walk), None, "{entry} {arguments}");
        }
    }
}

#[test]
fn a_call_that_gives_both_and_a_negative_seed_is_refused_for_giving_both() {
    for (entry, receiver) in ENTRIES {
        let walk = walked(vec![sampled(
            receiver,
            entry,
            json!({ "n": integer_literal(1), "fraction": share(0.5), "seed": { "integer": -1 } }),
        )]);
        assert_eq!(
            the_rule_of(&walk).map(|(rule, _)| rule).as_deref(),
            Some(BOTH),
            "{entry}"
        );
        let alone = walked(vec![sampled(
            receiver,
            entry,
            json!({ "seed": { "integer": -1 } }),
        )]);
        assert_eq!(
            the_rule_of(&alone).map(|(rule, _)| rule).as_deref(),
            Some("seed-is-unsigned"),
            "{entry}"
        );
    }
}

#[test]
fn a_sample_reads_its_count_as_a_scalar_and_the_sample_of_a_list_may_be_given_a_column() {
    let as_a_column = walked(vec![sampled(
        "n",
        "Expr.sample",
        json!({ "n": expression_from(column("n"), Vec::new()) }),
    )]);
    assert_eq!(
        the_rule_of(&as_a_column).map(|(rule, _)| rule).as_deref(),
        Some("parameter-takes-one-value")
    );
    let one_value = walked(vec![sampled(
        "n",
        "Expr.sample",
        json!({ "n": expression_from(column("n"), vec![call("Expr.first", json!({}))]) }),
    )]);
    assert_eq!(the_rule_of(&one_value), None);
    let each = walked(vec![sampled(
        "l",
        "Expr.list.sample",
        json!({ "n": expression_from(column("n"), Vec::new()) }),
    )]);
    assert_eq!(the_rule_of(&each), None);
}

#[test]
fn the_count_of_a_sample_intersects_the_count_of_a_slice_and_of_another_sample_where_it_is_known() {
    let two = || sampled("n", "Expr.sample", json!({ "n": integer_literal(2) }));
    let three = || sampled("n", "Expr.sample", json!({ "n": integer_literal(3) }));
    assert_eq!(the_rule_of(&walked(vec![two(), two()])), None);
    assert_eq!(
        the_rule_of(&walked(vec![two(), three()]))
            .map(|(rule, _)| rule)
            .as_deref(),
        Some("values-meet-in-count")
    );
    // The count is exact: a sample of one value of the first value of a column is one value, which
    // meets the column beside it.
    let of_the_first = |count: i64| {
        expression_from(
            column("n"),
            vec![
                call("Expr.first", json!({})),
                call("Expr.sample", json!({ "n": integer_literal(count) })),
            ],
        )
    };
    assert_eq!(
        the_rule_of(&walked(vec![
            of_the_first(1),
            expression_from(column("n"), Vec::new())
        ])),
        None
    );
    // A sample of two values beside the column that it samples is not as many as its rows.
    assert_eq!(
        the_rule_of(&walked(vec![
            two(),
            expression_from(column("n"), Vec::new())
        ]))
        .map(|(rule, _)| rule)
        .as_deref(),
        Some("values-meet-in-count")
    );
    // A call given neither is one value, and the first value of a column is one too.
    let one = sampled("n", "Expr.sample", json!({}));
    let first = expression_from(column("n"), vec![call("Expr.first", json!({}))]);
    assert_eq!(the_rule_of(&walked(vec![one, first])), None);
}

#[test]
fn a_count_given_an_integer_dtype_is_read_and_one_given_another_dtype_is_not() {
    // `lit(2, Boolean)` is `true`, which Polars reads as a count of 1: the walk does not say it
    // is 2, so it meets a sample of one value and a sample of three alike.
    let literal_with_dtype = |dtype: &str| {
        expression_from(
            call(
                "polars.lit",
                json!({ "value": { "integer": 2 }, "dtype": { "dtype": dtype } }),
            ),
            Vec::new(),
        )
    };
    let sample = |n: Value| sampled("n", "Expr.sample", json!({ "n": n }));
    let pair = |first: Value, second: Value| {
        the_rule_of(&walked(vec![first, second])).map(|(rule, _)| rule)
    };
    for beside in [1, 2, 3] {
        assert_eq!(
            pair(
                sample(literal_with_dtype("Boolean")),
                sample(integer_literal(beside))
            ),
            None,
            "Boolean beside {beside}"
        );
        assert_eq!(
            pair(
                sample(literal_with_dtype("Float64")),
                sample(integer_literal(beside))
            ),
            None,
            "Float64 beside {beside}"
        );
    }
    // A dtype of integers keeps the number: 2 of `Int8` is a count of 2.
    assert_eq!(
        pair(
            sample(literal_with_dtype("Int8")),
            sample(integer_literal(2))
        ),
        None,
        "Int8 beside 2"
    );
    assert_eq!(
        pair(
            sample(literal_with_dtype("Int8")),
            sample(integer_literal(3))
        )
        .as_deref(),
        Some("values-meet-in-count")
    );
    assert_eq!(
        pair(
            sample(literal_with_dtype("UInt64")),
            sample(integer_literal(1))
        )
        .as_deref(),
        Some("values-meet-in-count")
    );
}

/// The columns of the table a window's key is read at: integer columns `n` and `k`, a Boolean
/// column `f` and a column of lists `l`.
fn keyed_columns() -> Schema {
    schema([
        ("n", Dtype::Int64),
        ("f", Dtype::Boolean),
        ("k", Dtype::Int64),
        ("l", Dtype::List(Box::new(Dtype::Int64))),
    ])
}

/// The walk of one step of `written`, with a table `other` for a join to take.
fn walked_step(written: Value) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(3600));
    let context = engine_context(&request);
    let mut inputs = Inputs::new();
    inputs
        .add_frame(
            "other",
            "Other",
            &fixture_engine().frame(schema([("rn", Dtype::Int64)])),
        )
        .expect("a first input");
    Document::read(&document(vec![written]), TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .walk(
            0,
            &keyed_columns(),
            &inputs.facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the scripted editor questions are answered")
}

/// The expression `host.over(partition_by=[key])`, or `order_by` for the key of an order.
fn windowed(host: &str, argument: &str, key: Value) -> Value {
    expression_from(
        column(host),
        vec![call("Expr.over", json!({ argument: { "list": [key] } }))],
    )
}

/// Who refused a window's key, where in the document and with what reason.
struct WindowKeyRefusal {
    source: RefusalSource,
    path: Vec<Segment>,
    reason: String,
}

impl WindowKeyRefusal {
    /// Whether the way ends with these segments.
    fn stands_at(&self, end: &[Segment]) -> bool {
        self.path.ends_with(end)
    }
}

/// Where the walk refuses a window whose key is `receiver` followed by `methods` and by a sample
/// that gives both `n` and a `fraction`, in the context of a grid: who refused it, where in the
/// document and with what reason.
fn refusal_of_a_window_key(
    location: &str,
    entry: &str,
    receiver: &str,
    methods: Vec<Value>,
) -> WindowKeyRefusal {
    let mut then = methods;
    then.push(call(
        entry,
        json!({ "n": integer_literal(1), "fraction": share(0.5) }),
    ));
    let key = expression_from(column(receiver), then);
    let by_k = || json!({ "list": [expression_from(column("k"), Vec::new())] });
    let walk = match location {
        "aggregate > over.partition_by" => walked_step(json!({
            "id": "g",
            "call": call("LazyFrame.group_by", json!({ "by": by_k() })),
            "methods": [call("LazyGroupBy.agg", json!({
                "named_aggs": named(vec![("out", windowed("n", "partition_by", key))]),
            }))],
        })),
        "having > over.partition_by" => walked_step(grouping(
            "g",
            json!({ "by": by_k() }),
            vec![
                call(
                    "LazyGroupBy.having",
                    json!({ "predicates": many(vec![windowed("f", "partition_by", key)]) }),
                ),
                call("LazyGroupBy.len", json!({})),
            ],
        )),
        "join_left > over.partition_by" | "join_left > over.order_by" => {
            let argument = location.trim_start_matches("join_left > over.");
            walked_step(step(
                "j",
                "LazyFrame.join",
                json!({
                    "other": { "table": "other" },
                    "left_on": many(vec![windowed("n", argument, key)]),
                    "right_on": many(vec![expression_from(column("rn"), Vec::new())]),
                }),
            ))
        }
        other => panic!("no location {other}"),
    };
    let refusal = walk.refusal().expect("refused");
    WindowKeyRefusal {
        source: refusal.refusal().source(),
        path: refusal.location().path().to_vec(),
        reason: refusal.refusal().reason().to_owned(),
    }
}

#[test]
fn a_window_key_that_is_a_scalar_or_in_a_join_is_refused_before_the_call_that_gives_both() {
    let first = || vec![call("Expr.first", json!({}))];
    let head = || vec![call("Expr.head", json!({ "n": integer_literal(1) }))];
    let parameter = |name: &str| Segment::Parameter(name.to_owned());
    for (entry, receiver) in ENTRIES {
        // In what `group_by` evaluates, the key of a window that is one value is refused for what
        // it follows, before the walk reaches the call, and a key that is a column is not:
        // the call is refused for giving both. The refusal of the key stands at the call
        // that makes it one value, which the sample follows, and says Polars' words for a
        // key that is not elementwise; the refusal for giving both stands at the `fraction`
        // of the sample.
        for location in [
            "aggregate > over.partition_by",
            "having > over.partition_by",
        ] {
            for (form, methods) in [("one value", first()), ("the first row", head())] {
                let refused = refusal_of_a_window_key(location, entry, receiver, methods);
                assert_eq!(
                    refused.source,
                    RefusalSource::Polars(Stage::Execution),
                    "{entry} {location} {form}"
                );
                assert!(
                    refused.stands_at(&[
                        parameter("partition_by"),
                        Segment::Item(0),
                        Segment::Method(0)
                    ]),
                    "{entry} {location} {form}: {:?}",
                    refused.path
                );
                assert!(
                    refused
                        .reason
                        .starts_with("window expression with non-elementwise"),
                    "{entry} {location} {form}: {}",
                    refused.reason
                );
            }
            let refused = refusal_of_a_window_key(location, entry, receiver, Vec::new());
            assert!(
                matches!(refused.source, RefusalSource::Rule(_)),
                "{entry} {location} a column"
            );
            assert!(
                refused.stands_at(&[
                    parameter("partition_by"),
                    Segment::Item(0),
                    Segment::Method(0),
                    parameter("fraction"),
                ]),
                "{entry} {location} a column: {:?}",
                refused.path
            );
        }
        // In the key of a join, the key of a window is refused whatever it follows, at the first
        // call of the key, with Polars' words for a join key that is not elementwise.
        for location in ["join_left > over.partition_by", "join_left > over.order_by"] {
            let argument = location.trim_start_matches("join_left > over.");
            for (form, methods) in [
                ("a column", Vec::new()),
                ("one value", first()),
                ("the first row", head()),
            ] {
                let refused = refusal_of_a_window_key(location, entry, receiver, methods);
                assert_eq!(
                    refused.source,
                    RefusalSource::Polars(Stage::SchemaResolution),
                    "{entry} {location} {form}"
                );
                assert!(
                    refused.stands_at(&[parameter(argument), Segment::Item(0), Segment::Root]),
                    "{entry} {location} {form}: {:?}",
                    refused.path
                );
                assert!(
                    refused
                        .reason
                        .starts_with("all join key expressions must be elementwise"),
                    "{entry} {location} {form}: {}",
                    refused.reason
                );
            }
        }
    }
}
