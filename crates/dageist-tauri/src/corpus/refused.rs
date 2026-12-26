//! The documents the engine refuses: each cause a step can be refused for, and each refusal the
//! tables give a call in a context and after a value that an expression can be brought to.

use dageist_catalog::Applies;
use dageist_catalog::allowed::{Context, Outer, Representative, ResultLength};
use dageist_editor::allowed::{After, InsertionPoint, Literal};
use dageist_editor::document::{Document, Step};
use dageist_editor::document::{checked_expression, column_root, literal_expression};
use dageist_engine_contract::{
    Call, DocumentDtype, Location, NamedArgument, RefusalSource, Root, Segment, StepId,
    TimeZonePolicy, Value,
};

use super::Case;
use super::documents::{
    CorpusRoot, call, column, filled, hole, host_in, one_step, with_method, with_root,
};
use super::expressions::Planner;
use super::grid::Cell;
use super::source::{OTHER, column_of, right_column_of};

/// The documents of the causes that no call gives at its insertion point: a table that is not
/// connected, an input that is no value or list, a step with something still to be picked, one that
/// Polars accepts at schema resolution and fails on at execution, and the step that follows each
/// step that is refused or fails.
pub(super) fn cause_cases() -> Vec<Case> {
    let integer = column_of(Representative::Int64);
    let unknown_table = one_step(
        "LazyFrame.join",
        vec![
            ("other", Value::Table("missing".to_owned())),
            ("left_on", Value::List(vec![column(&integer)])),
            ("right_on", Value::List(vec![column(&integer)])),
        ],
    );
    // The connected table is no value or list, so it cannot be the root of an expression.
    let unknown_input = one_step(
        "LazyFrame.select",
        vec![(
            "exprs",
            Value::List(vec![Value::Expression(
                checked_expression(Root::Input(OTHER.to_owned()), vec![]).expect("an expression"),
            )]),
        )],
    );
    // Polars accepts an integer raised to a negative power at schema resolution, and fails on it at
    // execution, for it takes the exponent as an unsigned integer: no table says so, and the steps
    // after it are not counted. A step that takes every 0th row is refused by a rule and is no such
    // step.
    let negative_one = checked_expression(
        Root::Call(call("polars.lit", vec![("value", Value::Integer(-1))])),
        vec![],
    )
    .expect("a literal");
    let raised = checked_expression(
        Root::Call(call(
            "polars.col",
            vec![("name", Value::Columns(vec![integer.clone()]))],
        )),
        vec![call(
            "Expr.pow",
            vec![("exponent", Value::Expression(negative_one))],
        )],
    )
    .expect("an expression");
    let failed_on_the_rows = one_step(
        "LazyFrame.select",
        vec![("exprs", Value::List(vec![Value::Expression(raised)]))],
    );
    let mut after_failure = failed_on_the_rows.steps().to_vec();
    after_failure.extend(one_step("LazyFrame.head", vec![]).steps().to_vec());
    let after_failure = Document::new(after_failure).expect("two steps");
    let still_to_pick = one_step(
        "LazyFrame.select",
        vec![("exprs", Value::List(vec![hole()]))],
    );
    // A step is not run after one that was refused.
    let mut steps = unknown_table.steps().to_vec();
    steps.extend(one_step("LazyFrame.head", vec![]).steps().to_vec());
    let not_run = Document::new(steps).expect("two steps");
    let mut cases = vec![
        Case {
            name: "a table that is not connected".to_owned(),
            document: unknown_table,
        },
        Case {
            name: "a step after one that was refused".to_owned(),
            document: not_run,
        },
        Case {
            name: "an input that is a table".to_owned(),
            document: unknown_input,
        },
        Case {
            name: "a step Polars accepts and cannot run on the rows".to_owned(),
            document: failed_on_the_rows,
        },
        Case {
            name: "a step after one that failed on the rows".to_owned(),
            document: after_failure,
        },
        Case {
            name: "a step with something still to be picked".to_owned(),
            document: still_to_pick,
        },
        Case {
            name: "a field of a struct at an index past its end".to_owned(),
            document: selected(
                call(
                    "polars.col",
                    vec![(
                        "name",
                        Value::Columns(vec![column_of(Representative::Struct)]),
                    )],
                ),
                vec![call(
                    "Expr.struct.__getitem__",
                    vec![("item", Value::Integer(9))],
                )],
            ),
        },
    ];
    cases.extend(list_literal_cases());
    cases.extend(week_mask_cases());
    cases.extend(key_cases());
    cases.extend(unique_cases());
    cases.extend(reshape_cases());
    cases.extend(claim_cases());
    cases.extend(item_cases());
    cases.extend(update_cases());
    cases.extend(join_where_cases());
    cases.extend(concat_cases());
    cases.extend(match_cases());
    cases.extend(asof_cases());
    cases.extend(holidays_cases());
    cases
}

/// A document of one `select` of the expression `root`, followed by the methods `methods`.
fn selected(root: Call, methods: Vec<Call>) -> Document {
    let expression = checked_expression(Root::Call(root), methods).expect("an expression");
    one_step(
        "LazyFrame.select",
        vec![("exprs", Value::List(vec![Value::Expression(expression)]))],
    )
}

/// The documents of a list literal, one that Python's `Series` constructor accepts and those it
/// refuses whatever the values: elements with no supertype, an inner dtype given as the dtype of
/// the list, and elements the dtype given does not hold. The engine's own tables say none of them:
/// no call is refused at its insertion point for the list, so the refusal is made by hand.
fn list_literal_cases() -> Vec<Case> {
    let lit = |items: Vec<Value>, dtype: Option<&str>| {
        let mut given = vec![NamedArgument::new("value", Value::List(items))];
        if let Some(word) = dtype {
            let dtype = DocumentDtype::parse(word, TimeZonePolicy::Validate).expect("a dtype");
            given.push(NamedArgument::new("dtype", Value::Dtype(dtype)));
        }
        selected(Call::from_parts("polars.lit", given), vec![])
    };
    vec![
        Case {
            name: "a list literal of integers, given a dtype that is not an inner dtype".to_owned(),
            document: lit(
                vec![Value::Integer(1), Value::Integer(2), Value::Integer(3)],
                Some("List(Int8)"),
            ),
        },
        Case {
            name: "a list literal of an integer and a string".to_owned(),
            document: lit(vec![Value::Integer(1), Value::String("a".to_owned())], None),
        },
        Case {
            name: "a list literal given an inner dtype as its dtype".to_owned(),
            document: lit(vec![Value::Integer(1)], Some("Int64")),
        },
        Case {
            name: "a list literal of a float given an integer inner dtype".to_owned(),
            document: lit(vec![Value::Float(1.5)], Some("List(Int8)")),
        },
    ]
}

/// The document of a week mask of seven days that are all `False`, which Polars refuses at
/// execution, on a table with rows or with none, and which no call gives at its insertion point,
/// for the tables measure the mask at its default.
fn week_mask_cases() -> Vec<Case> {
    let date = column_of(Representative::Date);
    let root = call("polars.col", vec![("name", Value::Columns(vec![date]))]);
    let all_off = Call::from_parts(
        "Expr.dt.is_business_day",
        vec![NamedArgument::new(
            "week_mask",
            Value::List(vec![Value::Boolean(Some(false)); 7]),
        )],
    );
    vec![Case {
        name: "a week mask of seven days that are all off".to_owned(),
        document: selected(root, vec![all_off]),
    }]
}

/// The documents of keys and Boolean parameters that Python refuses before it asks Polars. No call
/// gives them at its insertion point: the tables measure the Boolean parameters at their default
/// and a ranking by one key.
fn key_cases() -> Vec<Case> {
    let integer = column_of(Representative::Int64);
    let key = || {
        Value::Expression(
            checked_expression(
                Root::Call(call(
                    "polars.col",
                    vec![("name", Value::Columns(vec![integer.clone()]))],
                )),
                vec![],
            )
            .expect("an expression"),
        )
    };
    let booleans = |items: &[bool]| {
        Value::List(
            items
                .iter()
                .map(|boolean| Value::Boolean(Some(*boolean)))
                .collect(),
        )
    };
    let ranked = |named_arguments: Vec<NamedArgument>| {
        selected(
            call(
                "polars.col",
                vec![("name", Value::Columns(vec![integer.clone()]))],
            ),
            vec![Call::from_parts("Expr.top_k_by", named_arguments)],
        )
    };
    vec![
        Case {
            name: "a ranking given two Boolean parameters for one key".to_owned(),
            document: ranked(vec![
                NamedArgument::new("by", Value::List(vec![key()])),
                NamedArgument::new("reverse", booleans(&[true, false])),
            ]),
        },
        Case {
            name: "a step that keeps the rows of the highest keys given two Boolean parameters for one key"
                .to_owned(),
            document: one_step(
                "LazyFrame.top_k",
                vec![
                    ("k", Value::Integer(1)),
                    ("by", Value::List(vec![key()])),
                    ("reverse", booleans(&[true, false])),
                ],
            ),
        },
    ]
}

/// The documents of a unique and a fill that Python refuses before it asks Polars, or Polars
/// refuses at execution, whatever they are: a unique given a list of no key and one
/// given a key that is an integer literal alone, a fill given a value and a strategy, neither, and
/// a limit beside a value, and a shift of a `Struct` filled with an integer literal. No call gives
/// them where it stands: the tables measure a step by its options and not by the keys, the value or
/// the fill it is given.
fn unique_cases() -> Vec<Case> {
    let integer_literal = || {
        Value::Expression(
            checked_expression(
                Root::Call(call("polars.lit", vec![("value", Value::Integer(1))])),
                vec![],
            )
            .expect("an integer literal"),
        )
    };
    let struct_column = column_of(Representative::Struct);
    let shifted = Call::from_parts(
        "Expr.shift",
        vec![NamedArgument::new("fill_value", integer_literal())],
    );
    vec![
        Case {
            name: "a step that keeps each different row once given a list of no key".to_owned(),
            document: one_step("LazyFrame.unique", vec![("subset", Value::List(vec![]))]),
        },
        Case {
            name: "a step that keeps each different row once given an integer literal as its key"
                .to_owned(),
            document: one_step(
                "LazyFrame.unique",
                vec![("subset", Value::List(vec![integer_literal()]))],
            ),
        },
        Case {
            name: "a step that fills the nulls given a value and a strategy".to_owned(),
            document: one_step(
                "LazyFrame.fill_null",
                vec![
                    ("value", integer_literal()),
                    ("strategy", Value::Choice("forward".to_owned())),
                ],
            ),
        },
        Case {
            name: "a step that fills the nulls given neither a value nor a strategy".to_owned(),
            document: one_step(
                "LazyFrame.fill_null",
                vec![("matches_supertype", Value::Boolean(Some(true)))],
            ),
        },
        Case {
            name: "a step that fills the nulls given a limit beside a value".to_owned(),
            document: one_step(
                "LazyFrame.fill_null",
                vec![("value", integer_literal()), ("limit", Value::Integer(1))],
            ),
        },
        Case {
            name: "a sample given a count and a fraction".to_owned(),
            document: selected(
                call(
                    "polars.col",
                    vec![(
                        "name",
                        Value::Columns(vec![column_of(Representative::Int64)]),
                    )],
                ),
                vec![Call::from_parts(
                    "Expr.sample",
                    vec![
                        NamedArgument::new("n", integer_literal()),
                        NamedArgument::new(
                            "fraction",
                            Value::Expression(
                                checked_expression(
                                    Root::Call(call(
                                        "polars.lit",
                                        vec![("value", Value::Float(0.5))],
                                    )),
                                    vec![],
                                )
                                .expect("an integer literal"),
                            ),
                        ),
                    ],
                )],
            ),
        },
        Case {
            name: "a `Struct` shifted with an integer literal as its fill".to_owned(),
            document: selected(
                call(
                    "polars.col",
                    vec![("name", Value::Columns(vec![struct_column]))],
                ),
                vec![shifted],
            ),
        },
    ]
}

/// The documents of the steps that turn the elements of a list into rows, the fields of a struct
/// into columns and columns into rows, that Polars refuses at schema resolution or execution
/// whatever the rows: an explode of no column and of a column that is no list or array, an unnest
/// of a column that is no struct and of a struct whose field meets the name of a column the step
/// keeps, and an unpivot that names a column of the table, and a gather whose indices are a string
/// column. No call gives them at its insertion point: the tables measure no step by the columns it
/// names.
fn reshape_cases() -> Vec<Case> {
    let integer = column_of(Representative::Int64);
    let struct_column = column_of(Representative::Struct);
    // A column that is the name of the first field of the struct, which the unnest of the struct
    // makes a second time.
    let beside = Step::new(
        StepId::new("beside").expect("an identifier"),
        call(
            "LazyFrame.with_columns",
            vec![(
                "named_exprs",
                Value::Pairs(vec![(
                    Value::Columns(vec!["x".to_owned()]),
                    column(&integer),
                )]),
            )],
        ),
    )
    .expect("a step of a lazy frame");
    let unnested = Step::new(
        StepId::new("unnest").expect("an identifier"),
        call(
            "LazyFrame.unnest",
            vec![("columns", Value::Columns(vec![struct_column.clone()]))],
        ),
    )
    .expect("a step of a lazy frame");
    vec![
        Case {
            name: "a step that explodes columns given no column".to_owned(),
            document: one_step(
                "LazyFrame.explode",
                vec![("columns", Value::Columns(Vec::new()))],
            ),
        },
        Case {
            name: "a step that explodes a column given an integer literal".to_owned(),
            document: one_step(
                "LazyFrame.explode",
                vec![("columns", Value::Columns(vec![integer.clone()]))],
            ),
        },
        Case {
            name: "a step that takes the rows at indices given a string column as the indices"
                .to_owned(),
            document: one_step(
                "LazyFrame.gather",
                vec![("indices", column(&column_of(Representative::String)))],
            ),
        },
        Case {
            name: "a step that unnests a column given an integer column".to_owned(),
            document: one_step(
                "LazyFrame.unnest",
                vec![("columns", Value::Columns(vec![integer.clone()]))],
            ),
        },
        Case {
            name: "a step that unnests a `Struct` column beside a column of the name of a field"
                .to_owned(),
            document: Document::new(vec![beside, unnested]).expect("two steps"),
        },
        Case {
            name: "a step that turns columns into rows given a name that is a column of the table"
                .to_owned(),
            document: one_step(
                "LazyFrame.unpivot",
                vec![
                    ("on", Value::Columns(vec![integer.clone()])),
                    ("variable_name", Value::String(integer)),
                ],
            ),
        },
    ]
}

/// The document of a claim of an order by a first column that the table lacks, which Polars refuses
/// at execution and no call gives at its insertion point: the tables measure no step by the columns
/// it names.
fn claim_cases() -> Vec<Case> {
    vec![Case {
        name: "a step that marks as sorted a column that the table lacks".to_owned(),
        document: one_step(
            "LazyFrame.set_sorted",
            vec![("column", Value::Columns(vec!["missing".to_owned()]))],
        ),
    }]
}

/// The document of `item` after the first 0 values of a column, a count that the walk knows is not
/// one, which no call gives at its insertion point: the tables measure `item` on one value.
fn item_cases() -> Vec<Case> {
    let integer = column_of(Representative::Int64);
    let zero = checked_expression(
        Root::Call(call("polars.lit", vec![("value", Value::Integer(0))])),
        vec![],
    )
    .expect("a literal");
    let none = call("Expr.head", vec![("n", Value::Expression(zero))]);
    let root = call("polars.col", vec![("name", Value::Columns(vec![integer]))]);
    vec![Case {
        name: "an item of the first 0 values of a column".to_owned(),
        document: selected(root, vec![none, call("Expr.item", vec![])]),
    }]
}

/// The documents of the keys an `update` does not take, which Python refuses or ignores and no
/// call gives at its insertion point: the tables measure no step by its keys.
fn update_cases() -> Vec<Case> {
    let key = Value::List(vec![Value::Columns(vec![column_of(Representative::Int64)])]);
    let update = |keys: Vec<(&str, Value)>| {
        let mut given = vec![("other", Value::Table(OTHER.to_owned()))];
        given.extend(keys);
        one_step("LazyFrame.update", given)
    };
    let twice = Value::List(vec![
        Value::Columns(vec![column_of(Representative::Int64)]),
        Value::Columns(vec![column_of(Representative::Int64)]),
    ]);
    vec![
        Case {
            name: "an update given `on` beside `left_on`".to_owned(),
            document: update(vec![("on", key.clone()), ("left_on", key)]),
        },
        Case {
            name: "an update given a key twice".to_owned(),
            document: update(vec![("on", twice)]),
        },
    ]
}

/// The documents of the tables a `concat` does not put together, each refused by a rule that the
/// step, not a context, holds: other column names in `vertical`, two decimals of one column, a
/// column that does not cast to its supertype, `strict`, and in an align form no column in every
/// table and a column of two tables that the third lacks.
fn concat_cases() -> Vec<Case> {
    let expression = |name: &str, methods: Vec<Call>| {
        let root = call(
            "polars.col",
            vec![("name", Value::Columns(vec![name.to_owned()]))],
        );
        Value::Expression(checked_expression(Root::Call(root), methods).expect("an expression"))
    };
    // A step that makes the columns `given` of the table of the steps.
    let made = |given: Vec<(String, Value)>| {
        let pairs = given
            .into_iter()
            .map(|(name, value)| (Value::Columns(vec![name]), value))
            .collect();
        Step::new(
            StepId::new("made").expect("an identifier"),
            call(
                "LazyFrame.select",
                vec![("named_exprs", Value::Pairs(pairs))],
            ),
        )
        .expect("a step of a lazy frame")
    };
    // The `concat` of the table of the step before it with `others` times the other table.
    let concat = |others: usize, how: &str, strict: Option<bool>| {
        let items = vec![Value::Table(OTHER.to_owned()); others];
        let mut arguments = vec![
            ("items", Value::List(items)),
            ("how", Value::Choice(how.to_owned())),
        ];
        if let Some(strict) = strict {
            arguments.push(("strict", Value::Boolean(Some(strict))));
        }
        Step::new(
            StepId::new("concat").expect("an identifier"),
            call("polars.concat", arguments),
        )
        .expect("a step of a lazy frame")
    };
    let case = |name: &str, steps: Vec<Step>| Case {
        name: name.to_owned(),
        document: Document::new(steps).expect("steps"),
    };
    let integer = column_of(Representative::Int64);
    let float = column_of(Representative::Float64);
    let decimal = column_of(Representative::Decimal);
    let duration = column_of(Representative::Duration);
    let right_integer = right_column_of(Representative::Int64);
    let right_float = right_column_of(Representative::Float64);
    let integers = || made(vec![(integer.clone(), expression(&integer, vec![]))]);
    // A step after those of `made` that keeps the first of its columns alone, so that the other
    // table holds a column the step's table lacks.
    let kept = |name: &str| {
        Step::new(
            StepId::new("kept").expect("an identifier"),
            call(
                "LazyFrame.select",
                vec![("exprs", Value::List(vec![expression(name, vec![])]))],
            ),
        )
        .expect("a step of a lazy frame")
    };
    vec![
        case(
            "a vertical concat of tables of other columns",
            vec![integers(), concat(1, "vertical", None)],
        ),
        // The sum of a `Decimal` column has another precision than the column of the other table.
        case(
            "a diagonal concat of two decimals of one column",
            vec![
                made(vec![(
                    right_column_of(Representative::Decimal),
                    expression(&decimal, vec![call("Expr.sum", vec![])]),
                )]),
                concat(1, "diagonal", None),
            ],
        ),
        case(
            "a relaxed concat of a duration and a string of one column",
            vec![
                made(vec![(
                    right_column_of(Representative::String),
                    expression(&duration, vec![]),
                )]),
                concat(1, "diagonal_relaxed", None),
            ],
        ),
        case(
            "a concat given strict",
            vec![integers(), concat(1, "horizontal", Some(true))],
        ),
        case(
            "an align of tables with no column in common",
            vec![integers(), concat(1, "align", None)],
        ),
        case(
            "an align of a column of two tables that the third lacks",
            vec![
                made(vec![
                    (right_integer.clone(), expression(&integer, vec![])),
                    (right_float, expression(&float, vec![])),
                ]),
                kept(&right_integer),
                concat(2, "align", None),
            ],
        ),
    ]
}

/// The documents of the predicates a `join_where` does not take, each refused by a rule that the
/// step, not a context, holds: none at all, a selection of columns, and one that is not
/// elementwise.
fn join_where_cases() -> Vec<Case> {
    let right = right_column_of(Representative::Int64);
    let predicate = |root: Call, methods: Vec<Call>| {
        Value::Expression(checked_expression(Root::Call(root), methods).expect("an expression"))
    };
    let joined = |predicates: Vec<Value>| {
        one_step(
            "LazyFrame.join_where",
            vec![
                ("other", Value::Table(OTHER.to_owned())),
                ("predicates", Value::List(predicates)),
            ],
        )
    };
    let greatest = predicate(
        call(
            "polars.col",
            vec![(
                "name",
                Value::Columns(vec![column_of(Representative::Int64)]),
            )],
        ),
        vec![
            call("Expr.max", vec![]),
            call("Expr.gt", vec![("other", column(&right))]),
        ],
    );
    let first = predicate(
        call("polars.first", vec![]),
        vec![call("Expr.lt", vec![("other", column(&right))])],
    );
    vec![
        Case {
            name: "a join_where of no predicate".to_owned(),
            document: joined(vec![]),
        },
        Case {
            name: "a predicate of join_where that selects a column".to_owned(),
            document: joined(vec![first]),
        },
        Case {
            name: "a predicate of join_where that is not elementwise".to_owned(),
            document: joined(vec![greatest]),
        },
    ]
}

/// The documents of the schemas a `match_to_schema` does not take of its table, which no call
/// gives at its insertion point: the tables measure no step by its schema.
fn match_cases() -> Vec<Case> {
    let pair = |name: String, word: &str| {
        let dtype = DocumentDtype::parse(word, TimeZonePolicy::Validate).expect("a dtype");
        (Value::Columns(vec![name]), Value::Dtype(dtype))
    };
    let matched = |pairs: Vec<(Value, Value)>| {
        let given = vec![
            ("schema", Value::Pairs(pairs)),
            ("extra_columns", Value::Choice("ignore".to_owned())),
        ];
        one_step("LazyFrame.match_to_schema", given)
    };
    let integers = column_of(Representative::Int64);
    // A step before reads a second column, so that the table holds one the schema can lack.
    let column = |class| {
        let name = Value::Columns(vec![column_of(class)]);
        let root = call("polars.col", vec![("name", name)]);
        Value::Expression(checked_expression(Root::Call(root), Vec::new()).expect("an expression"))
    };
    let both = Step::new(
        StepId::new("select").expect("an identifier"),
        call(
            "LazyFrame.select",
            vec![(
                "exprs",
                Value::List(vec![
                    column(Representative::Int64),
                    column(Representative::String),
                ]),
            )],
        ),
    )
    .expect("a step of a lazy frame");
    let lacking = Step::new(
        StepId::new("match").expect("an identifier"),
        call(
            "LazyFrame.match_to_schema",
            vec![(
                "schema",
                Value::Pairs(vec![pair(integers.clone(), "Int64")]),
            )],
        ),
    )
    .expect("a step of a lazy frame");
    vec![
        Case {
            name: "a match to a schema that casts an integer column to strings".to_owned(),
            document: matched(vec![pair(integers.clone(), "String")]),
        },
        Case {
            name: "a match to a schema of a column that the table lacks".to_owned(),
            document: matched(vec![pair("missing".to_owned(), "Int64")]),
        },
        Case {
            name: "a match to a schema that lacks a column of the table".to_owned(),
            document: Document::new(vec![both, lacking]).expect("two steps"),
        },
    ]
}

/// The documents of the keys, the `tolerance`, the `strategy` and the `by` columns that
/// `join_asof` does not take, which no call gives at its insertion point: the tables measure no
/// step by its keys.
fn asof_cases() -> Vec<Case> {
    let column = |name: String| {
        let root = call("polars.col", vec![("name", Value::Columns(vec![name]))]);
        Value::Expression(checked_expression(Root::Call(root), Vec::new()).expect("an expression"))
    };
    let names = |names: &[String]| {
        Value::List(
            names
                .iter()
                .map(|name| Value::Columns(vec![name.clone()]))
                .collect(),
        )
    };
    // The step of the two keys of the class given of each table, and `given`.
    let keyed = |class: Representative, given: Vec<(&'static str, Value)>| {
        let mut arguments = vec![
            ("other", Value::Table(OTHER.to_owned())),
            ("left_on", column(column_of(class))),
            ("right_on", column(right_column_of(class))),
        ];
        arguments.extend(given);
        one_step("LazyFrame.join_asof", arguments)
    };
    let on_integers = |given| keyed(Representative::Int64, given);
    let text = |word: &str| Value::Choice(word.to_owned());
    let integer = column_of(Representative::Int64);
    let paired = |left: &[Representative], right: &[Representative]| {
        let left: Vec<String> = left.iter().map(|class| column_of(*class)).collect();
        let right: Vec<String> = right.iter().map(|class| right_column_of(*class)).collect();
        on_integers(vec![("by_left", names(&left)), ("by_right", names(&right))])
    };
    let case = |name: &str, document| Case {
        name: name.to_owned(),
        document,
    };
    vec![
        case(
            "an asof join given `on` beside `left_on`",
            keyed(Representative::Int64, vec![("on", column(integer.clone()))]),
        ),
        case(
            "an asof join by a `Struct` key",
            keyed(Representative::Struct, Vec::new()),
        ),
        case(
            "an asof join of the nearest `String` key",
            keyed(Representative::String, vec![("strategy", text("nearest"))]),
        ),
        case(
            "an asof join within a negative tolerance",
            on_integers(vec![("tolerance", Value::Integer(-1))]),
        ),
        case(
            "an asof join of a `String` key within a tolerance",
            keyed(
                Representative::String,
                vec![("tolerance", Value::Integer(1))],
            ),
        ),
        case(
            "an asof join of a `Decimal` key within a tolerance",
            keyed(
                Representative::Decimal,
                vec![("tolerance", Value::Integer(1))],
            ),
        ),
        case(
            "an asof join by no `by` column",
            on_integers(vec![("by", Value::List(Vec::new()))]),
        ),
        case(
            "an asof join by one `Struct` column",
            paired(&[Representative::Struct], &[Representative::Struct]),
        ),
        case(
            "an asof join by a column paired with two names",
            paired(
                &[Representative::Int64, Representative::Int64],
                &[Representative::Int64, Representative::String],
            ),
        ),
        case(
            "an asof join by columns of two dtypes",
            paired(&[Representative::Int64], &[Representative::Date]),
        ),
    ]
}

/// The document of holidays that are a date and not a list of dates, which Polars refuses at schema
/// resolution and which no call gives at its insertion point, for the tables measure the holidays
/// at their default.
fn holidays_cases() -> Vec<Case> {
    let date = column_of(Representative::Date);
    let root = call(
        "polars.col",
        vec![("name", Value::Columns(vec![date.clone()]))],
    );
    let holidays = checked_expression(
        Root::Call(call(
            "polars.col",
            vec![("name", Value::Columns(vec![date]))],
        )),
        vec![],
    )
    .expect("an expression");
    let given = Call::from_parts(
        "Expr.dt.is_business_day",
        vec![NamedArgument::new("holidays", Value::Expression(holidays))],
    );
    vec![Case {
        name: "holidays that are a date and not a list of dates".to_owned(),
        document: selected(root, vec![given]),
    }]
}

/// How many contexts and classes a refusal is tried in before it is given up.
const TRIES: usize = 12;

/// The documents of the refusals the tables give a call: the first context and class, in the order
/// of the grid, that an expression can be brought to and where the walk gives the call the same
/// refusal, for each rule and each stage of Polars that refuses one.
pub(super) fn call_cases(planner: &mut Planner<'_>) -> Vec<Case> {
    let grid = planner.grid;
    let mut sources: Vec<RefusalSource> = Vec::new();
    let mut found: Vec<(RefusalSource, usize, Representative, ResultLength, usize)> = Vec::new();
    let mut tried: Vec<usize> = Vec::new();
    for context in 0..grid.contexts.len() {
        for class in Representative::ALL {
            for result_length in ResultLength::ALL {
                let after = grid.after_at(After::Value {
                    dtype: class,
                    result_length,
                });
                for (number, entry) in grid.entries.iter().enumerate() {
                    if entry.applies() != Applies::Expression {
                        continue;
                    }
                    let Cell::Refused(source) = grid.cell(context, after, number) else {
                        continue;
                    };
                    if matches!(source, RefusalSource::Structure) {
                        continue;
                    }
                    if !sources.contains(&source) {
                        sources.push(source);
                        tried.push(0);
                    }
                    let at = sources
                        .iter()
                        .position(|held| *held == source)
                        .expect("noted");
                    if tried[at] < TRIES {
                        tried[at] += 1;
                        found.push((source, context, class, result_length, number));
                    }
                }
            }
        }
    }
    let mut cases = Vec::new();
    let mut done: Vec<RefusalSource> = Vec::new();
    for (source, context, class, result_length, number) in found {
        if done.contains(&source) {
            continue;
        }
        if !planner.reach(context).contains_key(&(class, result_length)) {
            continue;
        }
        let found_context = grid.contexts[context];
        let id = grid.entries[number].id().as_str();
        let plan = planner.reach(context)[&(class, result_length)].clone();
        let (document, at) = planner.expression_from(found_context, &plan);
        let document = with_method(
            &document,
            &at,
            plan.methods.len(),
            id,
            &InsertionPoint::new(
                found_context,
                After::Value {
                    dtype: class,
                    result_length,
                },
            ),
            class,
        );
        let document = super::documents::filled(&document);
        if !refused_the_same(&document, plan.methods.len() + 1, source) {
            continue;
        }
        done.push(source);
        cases.push(Case {
            name: format!(
                "{id} refused by {} after {} {} in {}",
                words(source),
                class.name(),
                result_length.name(),
                found_context.name()
            ),
            document,
        });
    }
    cases.extend(root_cases(planner, &mut done));
    cases
}

/// The documents of the refusals the tables give a root function: the first
/// context, in the order of the grid, where the walk gives the function the same refusal, for each
/// source not held yet.
fn root_cases(planner: &Planner<'_>, done: &mut Vec<RefusalSource>) -> Vec<Case> {
    let grid = planner.grid;
    let root = grid.after_at(After::Root);
    let mut cases = Vec::new();
    for context in 0..grid.contexts.len() {
        for (number, entry) in grid.entries.iter().enumerate() {
            if !matches!(entry.applies(), Applies::Function | Applies::Condition) {
                continue;
            }
            let Cell::Refused(source) = grid.cell(context, root, number) else {
                continue;
            };
            if done.contains(&source) || matches!(source, RefusalSource::Structure) {
                continue;
            }
            let id = entry.id().as_str();
            let found = grid.contexts[context];
            let hosted = host_in(found, Representative::Int64);
            let document = filled(&with_root(
                &hosted.document,
                &hosted.at,
                &CorpusRoot::Function(id),
            ));
            if !refused_the_same(&document, 0, source) {
                continue;
            }
            done.push(source);
            cases.push(Case {
                name: format!(
                    "{id} refused by {} at the root in {}",
                    words(source),
                    found.name()
                ),
                document,
            });
        }
    }
    cases
}

/// What a source of a refusal is called in a name.
fn words(source: RefusalSource) -> String {
    match source {
        RefusalSource::Polars(stage) => format!("polars at the {} stage", stage.name()),
        RefusalSource::Rule(rule) => format!("the rule {}", rule.name()),
        RefusalSource::Structure => "the shape of the expression".to_owned(),
    }
}

/// Whether the walk gives the call numbered `index` of the longest expression of `document` the
/// refusal `source`.
fn refused_the_same(document: &Document, index: usize, source: RefusalSource) -> bool {
    let reported = super::source::report(document);
    let Some(step) = reported.steps().first() else {
        return false;
    };
    step.walk()
        .expressions()
        .iter()
        .max_by_key(|walked| walked.calls().len())
        .and_then(|walked| walked.calls().get(index))
        .and_then(dageist_editor::document::WalkedCall::verdict)
        .and_then(dageist_editor::allowed::Verdict::refusal)
        .is_some_and(|refusal| refusal.source() == source)
}

/// A method of a select that the tables allow, given arguments that a rule of the walk, not of the
/// offers at its insertion point, refuses: the expression brought to a value of `class` and
/// `shape`, then `id`, with each of `arguments` set on it. It gives the document, the expression's
/// location and how many methods the expression has.
fn method_expression(
    planner: &mut Planner<'_>,
    class: Representative,
    result_length: ResultLength,
    id: &str,
    arguments: Vec<(&str, Value)>,
) -> (Document, Location, usize) {
    let grid = planner.grid;
    let context = grid.context_at(Context::step(Outer::Select));
    let plan = planner.reach(context)[&(class, result_length)].clone();
    let (document, at) = planner.expression_from(grid.contexts[context], &plan);
    let mut document = with_method(
        &document,
        &at,
        plan.methods.len(),
        id,
        &InsertionPoint::new(
            grid.contexts[context],
            After::Value {
                dtype: class,
                result_length,
            },
        ),
        class,
    );
    for (parameter, value) in arguments {
        document = document
            .set_argument(
                &at.clone()
                    .then(Segment::Method(plan.methods.len()))
                    .then(Segment::Parameter(parameter.to_owned())),
                value,
            )
            .unwrap_or_else(|error| panic!("{id} is not given {parameter}: {error}"));
    }
    (filled(&document), at, plan.methods.len() + 1)
}

/// The document of [`method_expression`].
fn method_given(
    planner: &mut Planner<'_>,
    class: Representative,
    result_length: ResultLength,
    id: &str,
    arguments: Vec<(&str, Value)>,
) -> Document {
    method_expression(planner, class, result_length, id, arguments).0
}

/// The expression of a literal.
fn literal_value(literal: &Literal) -> Value {
    Value::Expression(literal_expression(literal).expect("a literal"))
}

/// The documents refused by a rule that the walk applies to what a call is given or to the keys of
/// a join, which the offers do not give a call at its insertion point: a pattern, a duration and a
/// time zone that are not valid, a range that cannot be made, a string padded with zeros to a width
/// the engine does not hold, a key that is no elementwise, two pairs of keys named alike, a window
/// given a count of values, and a value looked up in a column of its own dtype.
pub(super) fn rule_cases(planner: &mut Planner<'_>) -> Vec<Case> {
    let integer = column_of(Representative::Int64);
    let string = |words: &str| literal_value(&Literal::String(words.to_owned()));
    let mut cases = vec![
        Case {
            name: "a pattern that is no regular expression".to_owned(),
            document: method_given(
                planner,
                Representative::String,
                ResultLength::FrameLength,
                "Expr.str.contains",
                vec![("pattern", Value::Pattern("(".to_owned()))],
            ),
        },
        Case {
            name: "a duration that is no duration".to_owned(),
            document: method_given(
                planner,
                Representative::Datetime,
                ResultLength::FrameLength,
                "Expr.dt.truncate",
                vec![("every", string("1x"))],
            ),
        },
        Case {
            name: "a time zone that is no time zone".to_owned(),
            document: method_given(
                planner,
                Representative::Datetime,
                ResultLength::FrameLength,
                "Expr.dt.convert_time_zone",
                vec![("time_zone", Value::TimeZone(Some("Not/AZone".to_owned())))],
            ),
        },
        Case {
            name: "a window given a count of values".to_owned(),
            document: method_given(
                planner,
                Representative::Int64,
                ResultLength::Counted,
                "Expr.over",
                vec![(
                    "partition_by",
                    Value::List(vec![column(&column_of(Representative::Int64))]),
                )],
            ),
        },
    ];

    // Edges of a histogram that are strings, which Polars panics on where they read as no numeric
    // value, and a list of edges that does not increase.
    for (name, bins) in [
        (
            "a histogram of edges that are strings",
            column(&column_of(Representative::String)),
        ),
        (
            "a histogram of edges that do not increase",
            Value::List(vec![Value::Float(2.5), Value::Integer(1)]),
        ),
    ] {
        cases.push(Case {
            name: name.to_owned(),
            document: method_given(
                planner,
                Representative::Int64,
                ResultLength::FrameLength,
                "Expr.hist",
                vec![("bins", bins)],
            ),
        });
    }

    // A column looked up in a column of its own dtype, which Polars deprecates: the values that
    // `is_in` looks up in are a list, or a collection imploded.
    cases.push(Case {
        name: "a value looked up in a column of its own dtype".to_owned(),
        document: method_given(
            planner,
            Representative::Int64,
            ResultLength::FrameLength,
            "Expr.is_in",
            vec![("other", column(&integer))],
        ),
    });

    // A replacement of one old value by many new ones, which the rule asks to be as many as the
    // old.
    cases.push(Case {
        name: "a replacement of one value by many".to_owned(),
        document: method_given(
            planner,
            Representative::Int64,
            ResultLength::FrameLength,
            "Expr.replace",
            vec![
                ("old", literal_value(&Literal::Integer(1))),
                ("new", column(&integer)),
            ],
        ),
    });

    // A `Datetime` of one time zone beside one of another: a column of a zone, moved to another,
    // compared with the column of the first.
    let (moved, at, methods) = method_expression(
        planner,
        Representative::DatetimeZoned,
        ResultLength::FrameLength,
        "Expr.dt.convert_time_zone",
        vec![("time_zone", Value::TimeZone(Some("Asia/Tokyo".to_owned())))],
    );
    let grid = planner.grid;
    let select = grid.contexts[grid.context_at(Context::step(Outer::Select))];
    let zoned = with_method(
        &moved,
        &at,
        methods,
        "Expr.eq",
        &InsertionPoint::new(
            select,
            After::Value {
                dtype: Representative::DatetimeZoned,
                result_length: ResultLength::FrameLength,
            },
        ),
        Representative::DatetimeZoned,
    );
    let zoned = zoned
        .set_argument(
            &at.then(Segment::Method(methods))
                .then(Segment::Parameter("other".to_owned())),
            column(&column_of(Representative::DatetimeZoned)),
        )
        .expect("a column is compared with");
    cases.push(Case {
        name: "two `Datetime` columns of different time zones".to_owned(),
        document: filled(&zoned),
    });

    // A range with a step of zero cannot be made.
    let hosted = host_in(Context::step(Outer::Select), Representative::Int64);
    let range = with_root(
        &hosted.document,
        &hosted.at,
        &CorpusRoot::Function("polars.int_range"),
    );
    let range = range
        .set_argument(
            &hosted
                .at
                .clone()
                .then(Segment::Root)
                .then(Segment::Parameter("step".to_owned())),
            Value::Integer(0),
        )
        .expect("a step is given");
    cases.push(Case {
        name: "a range with a step of zero".to_owned(),
        document: filled(&range),
    });

    // A string padded with zeros to more characters than Polars writes, which it panics on.
    cases.push(Case {
        name: "a string padded with zeros to a length the engine does not hold".to_owned(),
        document: method_given(
            planner,
            Representative::String,
            ResultLength::FrameLength,
            "Expr.str.zfill",
            vec![("length", literal_value(&Literal::Integer(65_536)))],
        ),
    });

    // A key that holds an aggregate beside a column is not elementwise.
    let hosted = host_in(Context::step(Outer::JoinLeft), Representative::Int64);
    let sum = checked_expression(
        column_root(integer.clone()).expect("a column"),
        vec![call("Expr.sum", vec![])],
    )
    .expect("an expression");
    let key = checked_expression(
        column_root(integer.clone()).expect("a column"),
        vec![call("Expr.add", vec![("other", Value::Expression(sum))])],
    )
    .expect("an expression");
    cases.push(Case {
        name: "a join key that holds an aggregate beside a column".to_owned(),
        document: hosted
            .document
            .set_argument(&hosted.at, Value::Expression(key))
            .map(|document| filled(&document))
            .expect("a key is given"),
    });

    // A step that groups by a column and gives the count of its rows the name of that column gives
    // two columns of one name.
    let named = |json: &str| {
        Document::read(json, TimeZonePolicy::Validate)
            .unwrap_or_else(|error| panic!("a document of the corpus: {error}"))
    };
    let key = |name: &str| {
        format!(
            r#"{{"entry":"LazyFrame.group_by","arguments":{{"by":{{"list":[{{"expression":{{"root":{{"entry":"polars.col","arguments":{{"name":{{"columns":["{name}"]}}}}}},"methods":[]}}}}]}}}}}}"#
        )
    };
    let step = |call: &str, then: &str| {
        format!(r#"{{"version":1,"steps":[{{"id":"group_by","call":{call},"methods":[{then}]}}]}}"#)
    };
    let having = |predicate: &str| {
        format!(
            r#"{{"entry":"LazyGroupBy.having","arguments":{{"predicates":{{"list":[{predicate}]}}}}}}"#
        )
    };
    let column_json = |name: &str, then: &str| {
        format!(
            r#"{{"expression":{{"root":{{"entry":"polars.col","arguments":{{"name":{{"columns":["{name}"]}}}}}},"methods":[{then}]}}}}"#
        )
    };
    let len =
        format!(r#"{{"entry":"LazyGroupBy.len","arguments":{{"name":{{"string":"{integer}"}}}}}}"#);
    cases.push(Case {
        name: "a group by that gives two columns of one name".to_owned(),
        document: named(&step(&key(&integer), &len)),
    });
    // The values of a group are not a scalar to keep the group by.
    let boolean = column_of(Representative::Boolean);
    let finishing = r#"{"entry":"LazyGroupBy.len","arguments":{}}"#;
    cases.push(Case {
        name: "a having that gives the values of each group".to_owned(),
        document: named(&step(
            &key(&integer),
            &format!("{},{finishing}", having(&column_json(&boolean, ""))),
        )),
    });
    // A string is no value Polars casts to a Boolean to keep a group.
    let first = r#"{"entry":"Expr.first","arguments":{}}"#;
    cases.push(Case {
        name: "a having that gives a string".to_owned(),
        document: named(&step(
            &key(&integer),
            &format!(
                "{},{finishing}",
                having(&column_json(&column_of(Representative::String), first))
            ),
        )),
    });

    // Where the order of the groups is kept, a key that takes some of the values is no key of the
    // rows.
    let head = r#"{"entry":"Expr.head","arguments":{"n":{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"integer":2}}},"methods":[]}}}}"#;
    let ordered = format!(
        r#"{{"entry":"LazyFrame.group_by","arguments":{{"by":{{"list":[{}]}},"maintain_order":{{"boolean":true}}}}}}"#,
        column_json(&integer, head)
    );
    cases.push(Case {
        name: "a group by that keeps its order and a key that takes the first values".to_owned(),
        document: named(&step(&ordered, finishing)),
    });

    // A window grouping is refused an index that is no column, one of another dtype and a key
    // beside the index of one value.
    let rolling = |index: &str, keys: &str| {
        format!(
            r#"{{"entry":"LazyFrame.rolling","arguments":{{"index_column":{{"columns":["{index}"]}},"period":{{"duration":"2i"}}{keys}}}}}"#
        )
    };
    let one = r#"{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"integer":1}}},"methods":[]}}"#;
    for (name, call) in [
        ("a rolling over a pattern", rolling("*", "")),
        (
            "a rolling over a column of strings",
            rolling(&column_of(Representative::String), ""),
        ),
        (
            "a rolling with a key of one value",
            rolling(&integer, &format!(r#","group_by":{{"list":[{one}]}}"#)),
        ),
        (
            "a group by of time windows starting on a weekday over integers",
            format!(
                r#"{{"entry":"LazyFrame.group_by_dynamic","arguments":{{"index_column":{{"columns":["{integer}"]}},"every":{{"duration":"2i"}},"start_by":{{"choice":"monday"}}}}}}"#
            ),
        ),
    ] {
        cases.push(Case {
            name: name.to_owned(),
            document: named(&step(&call, finishing)),
        });
    }

    // Two keys of each side that read the same columns pair the same two names twice.
    let right = right_column_of(Representative::Int64);
    cases.push(Case {
        name: "a join with two pairs of keys named alike".to_owned(),
        document: one_step(
            "LazyFrame.join",
            vec![
                ("other", Value::Table(OTHER.to_owned())),
                (
                    "left_on",
                    Value::List(vec![column(&integer), column(&integer)]),
                ),
                (
                    "right_on",
                    Value::List(vec![column(&right), column(&right)]),
                ),
            ],
        ),
    });
    cases
}
