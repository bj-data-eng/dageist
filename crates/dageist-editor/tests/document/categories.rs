//! What the walk says of `Categorical` and `Enum` columns: the categories it follows through the
//! calls of a step, and the string literals it reads beside them. The grids of the engine-fuzz
//! package hold the same rules to Polars cell by cell.

use dageist_catalog::allowed::{Context, Outer, Representative, ResultDtype, ResultLength};
use dageist_editor::allowed::{self, After, Allowance, Chosen, InsertionPoint, Verdict};
use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::polars::{LiteralError, RangeCount};
use dageist_engine_contract::{
    DocumentDtype, Dtype, EnumCategories, Inputs, ListOrigin, LiteralValue, RefusalSource, Scalar,
    ScalarValue, Schema, TimeZonePolicy,
};
use serde_json::{Value, json};

use crate::support::{
    FixtureEngine, RequestContext, call, categorical, col_call, document, engine_context,
    enumeration, expression_from, fixture_engine, many, schema, step,
};

/// An `Enum` of the categories `categories`.
fn enum_of(categories: &[&str]) -> Dtype {
    Dtype::Enum(EnumCategories::listed_of(
        categories
            .iter()
            .map(|category| (*category).to_owned())
            .collect(),
    ))
}

fn table() -> Schema {
    let many_categories: Vec<String> = (0..1_001).map(|at| format!("c{at}")).collect();
    schema([
        ("e", enumeration()),
        ("r", enum_of(&["b", "a"])),
        ("c", categorical()),
        ("s", Dtype::String),
        (
            "reversed",
            Dtype::Enum(EnumCategories::listed_of(
                many_categories.iter().rev().cloned().collect(),
            )),
        ),
        ("m", Dtype::Enum(EnumCategories::listed_of(many_categories))),
        ("i", Dtype::Int64),
        ("le", Dtype::List(Box::new(enumeration()))),
        ("ae", Dtype::Array(Box::new(enumeration()), 2)),
        ("lr", Dtype::List(Box::new(enum_of(&["b", "a"])))),
        ("ar", Dtype::Array(Box::new(enum_of(&["b", "a"])), 2)),
        (
            "lae",
            Dtype::List(Box::new(Dtype::Array(Box::new(enumeration()), 2))),
        ),
        (
            "ale",
            Dtype::Array(Box::new(Dtype::List(Box::new(enumeration()))), 2),
        ),
        ("wide", Dtype::Array(Box::new(enumeration()), 3)),
    ])
}

fn walk_of(text: &str, inputs: &Inputs) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    let document = Document::read(text, TimeZonePolicy::Validate).expect("a document");
    document.steps()[0]
        .walk(
            0,
            &table(),
            &inputs.facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the in-process engine answers")
}

/// What the walk says of a select of the one expression of `root` and `methods`.
fn selected(root: Value, methods: Vec<Value>) -> Walk {
    let text = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression_from(root, methods)]) }),
    )]);
    walk_of(&text, &Inputs::new())
}

/// What the walk says of a join with a connected table of the columns of [`table`].
fn joined(arguments: Value) -> Walk {
    let mut arguments = arguments;
    arguments["other"] = json!({ "table": "other" });
    let mut inputs = Inputs::new();
    inputs
        .add_frame("other", "Other", &fixture_engine().frame(table()))
        .expect("a first input");
    walk_of(
        &document(vec![step("s", "LazyFrame.join", arguments)]),
        &inputs,
    )
}

fn literal(word: &str) -> Value {
    json!({ "expression": { "root": call("polars.lit", json!({ "value": { "string": word } })), "methods": [] } })
}

fn column(name: &str) -> Value {
    json!({ "expression": { "root": col_call(name), "methods": [] } })
}

/// The name of the rule that refuses the walk, or `None` where nothing does.
fn rule_of(walk: &Walk) -> Option<&'static str> {
    walk.refusal().map(|found| match found.refusal().source() {
        RefusalSource::Rule(rule) => rule.name(),
        _ => "not a rule",
    })
}

#[test]
fn a_literal_cast_to_an_enum_is_one_of_its_categories() {
    for method in ["Expr.lt", "Expr.le", "Expr.gt", "Expr.ge"] {
        let compared = |word| {
            selected(
                col_call("e"),
                vec![call(method, json!({ "other": literal(word) }))],
            )
        };
        assert_eq!(rule_of(&compared("a")), None, "{method}");
        assert_eq!(
            rule_of(&compared("z")),
            Some("enum-literal-is-a-category"),
            "{method}"
        );
    }
    // A comparison of equality takes any string, and so does a `Categorical` and a `String`.
    for (name, method) in [("e", "Expr.eq"), ("c", "Expr.lt"), ("s", "Expr.lt")] {
        let walk = selected(
            col_call(name),
            vec![call(method, json!({ "other": literal("z") }))],
        );
        assert_eq!(rule_of(&walk), None, "{name} {method}");
    }
    // The categories follow a call that keeps them, and a cast gives its own.
    let after_first = selected(
        col_call("e"),
        vec![
            call("Expr.first", json!({})),
            call("Expr.lt", json!({ "other": literal("z") })),
        ],
    );
    assert_eq!(rule_of(&after_first), Some("enum-literal-is-a-category"));
    let cast = |word| {
        selected(
            col_call("s"),
            vec![
                call(
                    "Expr.cast",
                    json!({ "dtype": { "dtype": "Enum(categories=['z'])" } }),
                ),
                call("Expr.lt", json!({ "other": literal(word) })),
            ],
        )
    };
    assert_eq!(rule_of(&cast("z")), None);
    assert_eq!(rule_of(&cast("a")), Some("enum-literal-is-a-category"));
}

#[test]
fn the_walk_judges_no_category_of_an_enum_past_its_bound() {
    let walk = selected(
        col_call("m"),
        vec![call("Expr.lt", json!({ "other": literal("z") }))],
    );
    assert_eq!(rule_of(&walk), None);
}

#[test]
fn a_string_literal_fills_no_enum() {
    let filled = |name, value: Value| {
        selected(
            col_call(name),
            vec![call("Expr.fill_null", json!({ "value": value }))],
        )
    };
    let renamed = json!({ "expression": {
        "root": call("polars.lit", json!({ "value": { "string": "a" } })),
        "methods": [call("Expr.alias", json!({ "name": { "string": "q" } }))]
    } });
    for value in [literal("a"), renamed] {
        assert_eq!(
            rule_of(&filled("e", value.clone())),
            Some("enum-fill-takes-no-string-literal")
        );
        assert_eq!(rule_of(&filled("c", value)), None);
    }
    assert_eq!(rule_of(&filled("e", column("s"))), None);
    let coalesced = selected(
        call(
            "polars.coalesce",
            json!({ "exprs": column("e"), "more_exprs": many(vec![literal("a")]) }),
        ),
        Vec::new(),
    );
    assert_eq!(
        rule_of(&coalesced),
        Some("enum-fill-takes-no-string-literal")
    );
}

#[test]
fn two_values_of_other_categories_are_put_in_no_dtype() {
    let compared = |one, other| {
        rule_of(&selected(
            col_call(one),
            vec![call("Expr.eq", json!({ "other": column(other) }))],
        ))
    };
    for (one, other) in [("e", "r"), ("e", "c"), ("c", "r")] {
        assert_eq!(
            compared(one, other),
            Some("categories-are-the-same"),
            "{one} {other}"
        );
    }
    for (one, other) in [("e", "e"), ("c", "c"), ("e", "s"), ("c", "s")] {
        assert_eq!(compared(one, other), None, "{one} {other}");
    }
}

#[test]
fn a_join_takes_keys_of_the_same_categories() {
    let on = |left: &str, right: &str| {
        rule_of(&joined(json!({
            "left_on": many(vec![column(left)]),
            "right_on": many(vec![column(right)]),
        })))
    };
    assert_eq!(on("e", "r"), Some("categories-are-the-same"));
    assert_eq!(on("e", "e"), None);
    assert_eq!(on("c", "c"), None);
}

#[test]
fn a_condition_gives_the_categories_of_the_value_that_holds_them() {
    // `when(..).then(e).otherwise(lit)` is an `Enum`, which a literal is cast to after it.
    let condition = |first: Value, second: Value, word: &str| {
        selected(
            call(
                "polars.when",
                json!({ "predicates": many(vec![expression_from(col_call("s"), vec![call("Expr.is_null", json!({}))])]) }),
            ),
            vec![
                call("When.then", json!({ "statement": first })),
                call("Then.otherwise", json!({ "statement": second })),
                call("Expr.lt", json!({ "other": literal(word) })),
            ],
        )
    };
    assert_eq!(
        rule_of(&condition(column("e"), literal("a"), "z")),
        Some("enum-literal-is-a-category")
    );
    assert_eq!(rule_of(&condition(column("e"), literal("a"), "a")), None);
    // A `String` column beside an `Enum` gives a `String`.
    assert_eq!(rule_of(&condition(column("e"), column("s"), "z")), None);
}

/// The clause the walk says of its refusal.
fn said(walk: &Walk) -> String {
    walk.refusal()
        .map(|found| found.refusal().reason().to_owned())
        .unwrap_or_default()
}

fn field(name: &str) -> Value {
    call("Expr.struct.field", json!({ "name": { "field": name } }))
}

fn equal(other: &str) -> Value {
    call("Expr.eq", json!({ "other": column(other) }))
}

/// The first value of the column `name`.
fn first(name: &str) -> Value {
    expression_from(col_call(name), vec![call("Expr.first", json!({}))])
}

/// `polars.struct` of the columns `names`.
fn struct_of(names: &[&str]) -> Value {
    call(
        "polars.struct",
        json!({ "exprs": many(names.iter().map(|name| column(name)).collect()) }),
    )
}

#[test]
fn a_field_read_of_a_struct_has_the_categories_of_that_field() {
    // The second field of `struct(e, r)` is of the categories of `r`.
    let read = |name: &str, other: &str| {
        rule_of(&selected(
            struct_of(&["e", "r"]),
            vec![field(name), equal(other)],
        ))
    };
    assert_eq!(read("r", "r"), None);
    assert_eq!(read("r", "e"), Some("categories-are-the-same"));
    assert_eq!(read("e", "e"), None);
    // The field of an `Enum` beside a `Categorical` is an `Enum`.
    let read = selected(struct_of(&["c", "e"]), vec![field("e"), equal("c")]);
    assert_eq!(rule_of(&read), Some("categories-are-the-same"));
}

#[test]
fn value_counts_and_rle_give_the_values_of_the_categories_of_the_receiver() {
    for (method, name) in [("Expr.value_counts", "e"), ("Expr.rle", "value")] {
        let compared = |other: &str| {
            selected(
                col_call("e"),
                vec![
                    call(method, json!({})),
                    field(name),
                    call("Expr.eq", json!({ "other": first(other) })),
                ],
            )
        };
        assert_eq!(compared("e").not_known(), None, "{method}");
        assert_eq!(rule_of(&compared("e")), None, "{method}");
        assert_eq!(
            rule_of(&compared("r")),
            Some("categories-are-the-same"),
            "{method}"
        );
    }
}

#[test]
fn the_categories_field_of_hist_is_a_categorical() {
    let walk = selected(
        col_call("i"),
        vec![
            call(
                "Expr.hist",
                json!({ "include_category": { "boolean": true } }),
            ),
            call("Expr.struct.json_encode", json!({})),
        ],
    );
    assert_eq!(walk.not_known(), None);
    assert_eq!(rule_of(&walk), None);
}

#[test]
fn a_connected_list_given_to_is_in_keeps_its_categories() {
    let looked_up = |dtype: Dtype| {
        let mut inputs = Inputs::new();
        inputs
            .add_list(
                "values",
                ListOrigin::Parameter,
                fixture_engine().column(dtype),
            )
            .expect("a list");
        let other = json!({ "expression": { "root": { "input": "values" }, "methods": [] } });
        let text = document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression_from(
                col_call("r"),
                vec![call("Expr.is_in", json!({ "other": other }))],
            )]) }),
        )]);
        rule_of(&walk_of(&text, &inputs))
    };
    assert_eq!(looked_up(enum_of(&["b", "a"])), None);
    assert_eq!(looked_up(enumeration()), Some("categories-are-the-same"));
    assert_eq!(looked_up(categorical()), Some("categories-are-the-same"));
}

#[test]
fn a_correlation_by_ranks_takes_two_values_of_the_same_categories() {
    let correlated = |one: &str, other: &str| {
        rule_of(&selected(
            call(
                "polars.corr",
                json!({
                    "a": column(one),
                    "b": column(other),
                    "method": { "choice": "spearman" },
                }),
            ),
            Vec::new(),
        ))
    };
    assert_eq!(correlated("e", "r"), Some("categories-are-the-same"));
    assert_eq!(correlated("e", "e"), None);
}

fn replaced(new: Value, default: Value, return_dtype: Option<&str>) -> Walk {
    let mut arguments = json!({
        "old": { "expression": { "root": call("polars.lit", json!({ "value": { "integer": 1 } })), "methods": [] } },
        "new": new,
        "default": default,
    });
    if let Some(dtype) = return_dtype {
        arguments["return_dtype"] = json!({ "dtype": dtype });
    }
    selected(col_call("i"), vec![call("Expr.replace_strict", arguments)])
}

#[test]
fn a_strict_replacement_casts_its_literals_to_its_return_dtype() {
    let dtype = Some("Enum(categories=['a', 'b'])");
    assert_eq!(rule_of(&replaced(literal("a"), literal("b"), dtype)), None);
    for (new, default) in [("z", "a"), ("a", "z")] {
        assert_eq!(
            rule_of(&replaced(literal(new), literal(default), dtype)),
            Some("enum-literal-is-a-category"),
            "{new} {default}"
        );
    }
    // Each value is cast to the dtype given, whatever categories it has.
    let walk = replaced(first("r"), column("e"), dtype);
    assert_eq!(rule_of(&walk), None);
}

#[test]
fn a_coalesce_of_more_than_two_values_takes_a_string_literal_beside_an_enum() {
    let coalesced = |values: &[Value]| {
        rule_of(&selected(
            call(
                "polars.coalesce",
                json!({ "exprs": values[0], "more_exprs": many(values[1..].to_vec()) }),
            ),
            Vec::new(),
        ))
    };
    let zz = || literal("z");
    let e = || column("e");
    let s = || column("s");
    for values in [
        [s(), e(), zz()],
        [s(), zz(), e()],
        [e(), s(), zz()],
        [e(), zz(), e()],
    ] {
        assert_eq!(coalesced(&values), None);
    }
    // Polars plans a `String` and gives the `Enum` of two values alone.
    for values in [[e(), zz()], [zz(), e()]] {
        assert_eq!(
            coalesced(&values),
            Some("enum-fill-takes-no-string-literal")
        );
    }
}

#[test]
fn an_array_of_categories_is_judged_as_the_tables_measured_it() {
    // Polars panics where it reverses an `Array` of them in memory, as of any non-numeric one.
    let reversed = selected(col_call("ae"), vec![call("Expr.reverse", json!({}))]);
    assert_eq!(rule_of(&reversed), Some("element-dtype-is-implemented"));
    for method in [
        call("Expr.cast", json!({ "dtype": { "dtype": "List(String)" } })),
        call("Expr.eq", json!({ "other": column("ae") })),
    ] {
        let walk = selected(col_call("ae"), vec![method.clone()]);
        assert_eq!(rule_of(&walk), None, "{method}");
        assert_eq!(walk.not_known(), None, "{method}");
    }
}

#[test]
fn a_clause_says_what_differs_of_two_enums_of_many_categories() {
    let walk = selected(col_call("m"), vec![equal("reversed")]);
    assert!(said(&walk).contains("in another order"), "{}", said(&walk));
}

/// The string Polars casts a number to, for the one the test writes; another number is not cast.
fn cast_to_string(value: &LiteralValue, dtype: &DocumentDtype) -> Result<Scalar, LiteralError> {
    assert_eq!(dtype.as_dtype(), &Dtype::String, "{value:?}");
    match value {
        LiteralValue::Integer(65_535) => Ok(Scalar::new(
            Dtype::String,
            ScalarValue::String("65535".to_owned()),
        )
        .expect("a string")),
        _ => Err(LiteralError::new("not cast".to_owned())),
    }
}

#[test]
fn a_number_given_string_is_held_to_the_categories_as_the_string_it_casts_to() {
    let engine = FixtureEngine::with_cast_literal(cast_to_string);
    let below = |number: i64| {
        let other = json!({ "expression": { "root": call(
            "polars.lit",
            json!({ "value": { "integer": number }, "dtype": { "dtype": "String" } }),
        ), "methods": [] } });
        let text = document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression_from(
                col_call("e"),
                vec![call("Expr.lt", json!({ "other": other }))],
            )]) }),
        )]);
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let context = engine.context(&request);
        let document = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
        let walk = document.steps()[0]
            .walk(
                0,
                &table(),
                &Inputs::new().facts(context.engine, context.request),
                context.questions(),
            )
            .expect("the scripted engine answers");
        rule_of(&walk)
    };
    assert_eq!(below(65_535), Some("enum-literal-is-a-category"));
    // A number the engine does not cast is refused where the literal is built, and not here.
    assert_eq!(below(1), None);
}

#[test]
fn a_chain_without_otherwise_folds_its_values_and_a_null() {
    let predicate = || json!({ "predicates": many(vec![expression_from(col_call("s"), vec![call("Expr.is_null", json!({}))])]) });
    let chain = |first: Value, second: Value| {
        selected(
            call("polars.when", predicate()),
            vec![
                call("When.then", json!({ "statement": first })),
                call("Then.when", predicate()),
                call("ChainedWhen.then", json!({ "statement": second })),
            ],
        )
    };
    // The last value and a null give the last value, which a literal before it is cast to; a
    // literal and a null give a `String` that is no literal.
    assert_eq!(rule_of(&chain(literal("a"), column("e"))), None);
    assert_eq!(
        rule_of(&chain(literal("z"), column("e"))),
        Some("enum-literal-is-a-category")
    );
    assert_eq!(rule_of(&chain(column("e"), literal("z"))), None);
    // Of an `Enum` and an integer, Polars finds no supertype, which the walk does not tell.
    assert!(chain(column("e"), column("i")).not_known().is_some());
    assert_eq!(
        rule_of(&chain(column("e"), column("r"))),
        Some("categories-are-the-same")
    );
}

#[test]
fn a_string_literal_cast_to_an_enum_is_one_of_its_categories() {
    let cast = |word: &str, strict: bool| {
        rule_of(&selected(
            call("polars.lit", json!({ "value": { "string": word } })),
            vec![call(
                "Expr.cast",
                json!({
                    "dtype": { "dtype": "Enum(categories=['a', 'b'])" },
                    "strict": { "boolean": strict },
                }),
            )],
        ))
    };
    assert_eq!(cast("a", true), None);
    assert_eq!(cast("z", true), Some("enum-literal-is-a-category"));
    assert_eq!(cast("z", false), None);
    let typed = |value: Value, dtype: &str| {
        rule_of(&selected(
            call(
                "polars.lit",
                json!({ "value": value, "dtype": { "dtype": dtype } }),
            ),
            Vec::new(),
        ))
    };
    let list = json!({ "list": [{ "string": "z" }] });
    assert_eq!(
        typed(list, "List(Enum(categories=['a', 'b']))"),
        Some("enum-literal-is-a-category")
    );
    assert_eq!(
        typed(json!({ "string": "a" }), "Enum(categories=['a', 'b'])"),
        None
    );
}

#[test]
fn a_predicate_of_two_tables_compares_values_of_the_same_categories() {
    let joined_where = |name: &str| {
        let mut inputs = Inputs::new();
        inputs
            .add_frame(
                "other",
                "Other",
                &fixture_engine().frame(schema([("o", enum_of(&["b", "a"]))])),
            )
            .expect("a table");
        let text = document(vec![step(
            "s",
            "LazyFrame.join_where",
            json!({
                "other": { "table": "other" },
                "predicates": many(vec![expression_from(
                    col_call(name),
                    vec![call("Expr.eq", json!({ "other": column("o") }))],
                )]),
            }),
        )]);
        rule_of(&walk_of(&text, &inputs))
    };
    assert_eq!(joined_where("r"), None);
    assert_eq!(joined_where("e"), Some("categories-are-the-same"));
}

#[test]
fn a_column_a_selector_reads_holds_its_categories() {
    let compared = |other: &str| {
        let walk = selected(
            call(
                "polars.nth",
                json!({ "indices": many(vec![json!({ "integer": 1 })]) }),
            ),
            vec![call("Expr.eq", json!({ "other": column(other) }))],
        );
        rule_of(&walk)
    };
    // The second column of the table is `r`.
    assert_eq!(compared("r"), None);
    assert_eq!(compared("e"), Some("categories-are-the-same"));
}

/// Python Polars 2.2.0 refuses `match_to_schema` of an `Enum` whose categories differ from those of
/// the dtype that `schema` gives, the same categories in another order among them.
#[test]
fn a_matched_column_has_the_categories_of_the_dtype_given() {
    let matched = |categories: &str| {
        let pairs = json!([[{ "columns": ["e"] }, { "dtype": categories }]]);
        let text = document(vec![step(
            "s",
            "LazyFrame.match_to_schema",
            json!({ "schema": { "pairs": pairs }, "extra_columns": { "choice": "ignore" } }),
        )]);
        walk_of(&text, &Inputs::new())
    };
    assert_eq!(rule_of(&matched("Enum(categories=['a', 'b'])")), None);
    let reversed = matched("Enum(categories=['b', 'a'])");
    assert_eq!(
        rule_of(&reversed),
        Some("matched-column-casts-to-its-dtype")
    );
    let words = reversed.refusal().expect("refused").refusal().to_string();
    assert!(
        words.contains(r#"gives another: `Enum` of `["a", "b"]` and `Enum` of `["b", "a"]`"#),
        "{words}"
    );
}

/// What the walk says of a call of `methods` after the root `root`, on the columns of [`table`].
fn rule_after(root: Value, methods: &[Value]) -> Option<&'static str> {
    rule_of(&selected(root, methods.to_vec()))
}

/// `entry`, a function of two expressions, given `first` and `second`.
fn function_of(entry: &str, first: Value, second: Value) -> Value {
    call(
        entry,
        json!({ "exprs": first, "more_exprs": many(vec![second]) }),
    )
}

/// A literal that is no category of the `Enum` columns.
fn lower_than(word: &str) -> Value {
    call("Expr.lt", json!({ "other": literal(word) }))
}

#[test]
fn a_function_that_gives_a_string_holds_no_categories_of_its_values() {
    for (one, other) in [("s", "e"), ("e", "s")] {
        for methods in [
            vec![lower_than("z")],
            vec![call("Expr.eq", json!({ "other": first("r") }))],
            vec![call("Expr.fill_null", json!({ "value": literal("z") }))],
        ] {
            let made = function_of("polars.coalesce", column(one), column(other));
            assert_eq!(rule_after(made, &methods), None, "{one} {other}");
        }
        let listed = function_of("polars.concat_list", column(one), column(other));
        let held = call("Expr.list.contains", json!({ "item": first("r") }));
        assert_eq!(rule_after(listed, &[held]), None, "{one} {other}");
        // A `Struct` field and a condition of what a function gives hold none either.
        let coalesced = json!({ "expression": { "root": function_of("polars.coalesce", column(one), column(other)), "methods": [] } });
        let of_a_struct = call(
            "polars.struct",
            json!({ "exprs": many(vec![coalesced.clone()]) }),
        );
        assert_eq!(
            rule_after(of_a_struct, &[field(one), lower_than("z")]),
            None,
            "{one} {other}"
        );
        let condition = call(
            "polars.when",
            json!({ "predicates": many(vec![expression_from(col_call("s"), vec![call("Expr.is_null", json!({}))])]) }),
        );
        let then = call("When.then", json!({ "statement": coalesced }));
        let otherwise = call("Then.otherwise", json!({ "statement": column("r") }));
        assert_eq!(rule_after(condition, &[then, otherwise]), None);
    }
    // A chain without `otherwise` of values of other classes, whose dtype the walk does not tell,
    // holds none.
    let predicate = || json!({ "predicates": many(vec![expression_from(col_call("s"), vec![call("Expr.is_null", json!({}))])]) });
    let chain = expression_from(
        call("polars.when", predicate()),
        vec![
            call("When.then", json!({ "statement": column("e") })),
            call("Then.when", predicate()),
            call("ChainedWhen.then", json!({ "statement": column("le") })),
        ],
    );
    assert_eq!(
        rule_after(col_call("r"), &[call("Expr.eq", json!({ "other": chain }))]),
        None
    );
    // Two values of one `Enum` give that `Enum`.
    assert_eq!(
        rule_after(
            function_of("polars.coalesce", column("e"), column("e")),
            &[lower_than("z")]
        ),
        Some("enum-literal-is-a-category")
    );
}

/// `polars.repeat` of the first value of `name`, three times, given `dtype`.
fn repeated(name: &str, dtype: Option<&str>) -> Value {
    let mut arguments = json!({
        "value": first(name),
        "n": { "expression": { "root": call("polars.lit", json!({ "value": { "integer": 3 } })), "methods": [] } },
    });
    if let Some(dtype) = dtype {
        arguments["dtype"] = json!({ "dtype": dtype });
    }
    call("polars.repeat", arguments)
}

const REVERSED: &str = "Enum(categories=['b', 'a'])";

#[test]
fn the_dtype_that_repeat_is_given_decides_its_categories() {
    let engine = FixtureEngine::with_range(|_| Ok(RangeCount::Exact(3)));
    let rule = |root: Value, method: Value| {
        let text = document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression_from(root, vec![method])]) }),
        )]);
        let request = RequestContext::within(std::time::Duration::from_secs(60));
        let context = engine.context(&request);
        let document = Document::read(&text, TimeZonePolicy::Validate).expect("a document");
        let walk = document.steps()[0]
            .walk(
                0,
                &table(),
                &Inputs::new().facts(context.engine, context.request),
                context.questions(),
            )
            .expect("the scripted engine answers");
        rule_of(&walk)
    };
    let equal_to = |name: &str| call("Expr.eq", json!({ "other": first(name) }));
    let clash = Some("categories-are-the-same");
    assert_eq!(rule(repeated("e", None), equal_to("e")), None);
    assert_eq!(rule(repeated("e", None), equal_to("r")), clash);
    assert_eq!(rule(repeated("e", Some(REVERSED)), equal_to("r")), None);
    assert_eq!(rule(repeated("e", Some(REVERSED)), equal_to("e")), clash);
    assert_eq!(
        rule(repeated("e", Some("Categorical")), equal_to("c")),
        None
    );
    assert_eq!(
        rule(repeated("e", Some("Categorical")), equal_to("e")),
        clash
    );
    assert_eq!(rule(repeated("e", Some("String")), equal_to("r")), None);
    assert_eq!(rule(repeated("e", Some("String")), lower_than("z")), None);
}

#[test]
fn the_schema_that_a_struct_is_given_decides_the_categories_of_its_fields() {
    let made = |dtype: &str| {
        call(
            "polars.struct",
            json!({
                "exprs": many(vec![column("e")]),
                "schema": { "pairs": [[{ "columns": ["e"] }, { "dtype": dtype }]] },
            }),
        )
    };
    let equal_to = |name: &str| call("Expr.eq", json!({ "other": first(name) }));
    let clash = Some("categories-are-the-same");
    assert_eq!(
        rule_after(made(REVERSED), &[field("e"), equal_to("r")]),
        None
    );
    assert_eq!(
        rule_after(made(REVERSED), &[field("e"), equal_to("e")]),
        clash
    );
    for methods in [
        vec![field("e"), lower_than("z")],
        vec![
            field("e"),
            call("Expr.fill_null", json!({ "value": literal("z") })),
        ],
        vec![field("e"), call("Expr.str.len_chars", json!({}))],
    ] {
        let walk = selected(made("String"), methods);
        assert_eq!(rule_of(&walk), None);
        assert_eq!(walk.not_known(), None);
    }
    // The fields are those of the schema, and a name it does not give is no field.
    let walk = selected(made(REVERSED), vec![field("s")]);
    assert!(walk.refusal().is_some());
}

/// The dtype the walk tells of the call numbered `at` of the last expression of `walk`, its root
/// first.
fn told_by(walk: &Walk, at: usize) -> Option<Dtype> {
    walk.expressions().last()?.calls()[at]
        .verdict()
        .and_then(Verdict::allowance)
        .and_then(Allowance::result)
        .and_then(ResultDtype::dtype)
        .cloned()
}

/// Python Polars 2.2.0 plans `List(Array(Enum(categories=['a', 'b']), 2))` of `concat_list` of an
/// array of that `Enum` with itself, and `Array(List(Enum(categories=['a', 'b'])), 2)` of
/// `concat_arr` of a list of it with itself.
#[test]
fn a_function_that_gathers_arrays_or_lists_holds_the_categories_of_its_values() {
    for (function, one, other, own, dtype) in [
        (
            "polars.concat_list",
            "ae",
            "ar",
            "lae",
            Dtype::List(Box::new(Dtype::Array(Box::new(enumeration()), 2))),
        ),
        (
            "polars.concat_arr",
            "le",
            "lr",
            "ale",
            Dtype::Array(Box::new(Dtype::List(Box::new(enumeration()))), 2),
        ),
    ] {
        let gathered = |name: &str| function_of(function, column(name), column(name));
        let told = selected(gathered(one), Vec::new());
        assert_eq!(told_by(&told, 0), Some(dtype), "{function}");
        let argument =
            |name: &str| json!({ "expression": { "root": gathered(name), "methods": [] } });
        let compared = |root: Value, other: Value| {
            rule_after(root, &[call("Expr.eq", json!({ "other": other }))])
        };
        let clash = Some("categories-are-the-same");
        assert_eq!(compared(col_call(own), argument(one)), None, "{function}");
        assert_eq!(
            compared(col_call(own), argument(other)),
            clash,
            "{function}"
        );
        assert_eq!(
            compared(gathered(one), argument(other)),
            clash,
            "{function}"
        );
        assert_eq!(compared(gathered(one), column(own)), None, "{function}");
        let coalesced = function_of("polars.coalesce", column(own), argument(one));
        assert_eq!(rule_after(coalesced, &[]), None, "{function}");
        let coalesced = function_of("polars.coalesce", argument(other), argument(one));
        assert_eq!(rule_after(coalesced, &[]), clash, "{function}");
    }
}

/// Python Polars 2.2.0 plans an array of an `Enum` of the width of the value after `first`, and of
/// the width of the values that `arr.head` takes with `as_array`, where the tables measured arrays
/// at the width 2.
#[test]
fn an_array_of_categories_is_told_at_its_width() {
    for (method, width) in [
        (call("Expr.first", json!({})), 3),
        (
            call(
                "Expr.arr.head",
                json!({ "n": { "expression": {
                "root": call("polars.lit", json!({ "value": { "integer": 1 } })),
                "methods": [],
            } }, "as_array": { "boolean": true } }),
            ),
            1,
        ),
    ] {
        let walk = selected(col_call("wide"), vec![method.clone()]);
        assert_eq!(
            told_by(&walk, 1),
            Some(Dtype::Array(Box::new(enumeration()), width)),
            "{method}"
        );
    }
    // `concat_arr` of three values gives an array of three.
    let first = || json!({ "expression": { "root": col_call("e"), "methods": [call("Expr.first", json!({}))] } });
    let gathered = call(
        "polars.concat_arr",
        json!({ "exprs": first(), "more_exprs": many(vec![first(), first()]) }),
    );
    assert_eq!(
        told_by(&selected(gathered, Vec::new()), 0),
        Some(Dtype::Array(Box::new(enumeration()), 3))
    );
}

/// An offer is asked of a class alone, so it tells no categories: not those the tables were
/// measured on.
#[test]
fn an_offer_after_a_value_of_categories_tells_no_categories() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    for class in [
        Representative::Categorical,
        Representative::Enum,
        Representative::List(dageist_catalog::allowed::Inner::Enum),
    ] {
        let after = After::Value {
            dtype: class,
            result_length: ResultLength::FrameLength,
        };
        let verdict = allowed::offer(
            dageist_catalog::entry("Expr.drop_nulls").expect("the entry"),
            &InsertionPoint::new(Context::step(Outer::Select), after),
            &Chosen::default(),
            context.questions(),
        )
        .expect("the in-process engine answers");
        let result = verdict.allowance().and_then(Allowance::result);
        assert_eq!(result.and_then(ResultDtype::class), Some(class));
        assert_eq!(result.and_then(ResultDtype::dtype), None, "{class:?}");
    }
}
