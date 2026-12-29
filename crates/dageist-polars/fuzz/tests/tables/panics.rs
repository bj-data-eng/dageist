//! Combinations of lists and arrays that Polars panics on, and the rule that refuses each that it
//! names before Polars is asked.
//!
//! `arr.min` and `arr.max` of an array of anything but integers and floats, `reverse` of such an
//! array, and `list.mean` of a list of `Float16` panic at execution, on a thread of Polars' own,
//! which can leave its streaming executor broken for the queries after it (#102). A named rule
//! refuses each of these before the tables or a document ask Polars, so that none is run.
//!
//! The panics that a rule refuses were found by a probe that is not a table: each combination is
//! run here in a process of its own, so that a panic that stalls the next query ends with that
//! process. The committed tables hold the panics of `count_matches` given a `Categorical` or an
//! `Enum` element, which no rule refuses (#292).
//!
//! The five methods of the `cat` namespace that read the strings of the categories panic on a
//! receiver of another dtype, and `cat.to` panics on a `Struct`: their rules refuse each before
//! Polars is asked, and each is probed here the same way. The rule of `cat.to` refuses a `String`
//! too, which Polars takes.

use dageist_polars::polars_types::polars_example_dtype;

use super::local::offer;

use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::Command;

use polars::prelude::{DataType, Expr, IntoLazy, col};

use dageist_catalog::allowed::Representative;
use dageist_catalog::allowed::table::{Outcome, Tables};
use dageist_catalog::allowed::{Context, Outer, ResultLength, forbids_receiver, rule_statement};
use dageist_editor::allowed::{After, Chosen, InsertionPoint, Verdict};
use dageist_engine_contract::RefusalSource;
use dageist_engine_contract::Rule;

use super::sample::Frames;

/// Set in the process that probes, to the method and the class it is to run, as `method|class`.
const PROBE: &str = "DAGEIST_PANIC_PROBE";

/// The method of Polars that an entry stands for, built by its own API and not the catalogue's.
fn polars_call(entry: &str) -> Expr {
    let a = col("a");
    match entry {
        "Expr.arr.min" => a.arr().min(),
        "Expr.arr.max" => a.arr().max(),
        "Expr.list.mean" => a.list().mean(),
        "Expr.reverse" => a.reverse(),
        "Expr.cat.ends_with" => a.cat().ends_with("a".to_owned()),
        "Expr.cat.len_bytes" => a.cat().len_bytes(),
        "Expr.cat.len_chars" => a.cat().len_chars(),
        "Expr.cat.slice" => a.cat().slice(0, None),
        "Expr.cat.starts_with" => a.cat().starts_with("a".to_owned()),
        "Expr.cat.to" => a
            .cat()
            .to(polars_example_dtype(Representative::Enum), false),
        other => panic!("{other} is no method that the probe knows"),
    }
}

/// The combinations a rule is to refuse, found by the probe below: every one that the rule names.
fn panicking() -> Vec<(&'static str, Representative)> {
    let mut found = Vec::new();
    for class in Representative::ALL {
        let numeric = |inner: dageist_catalog::allowed::Inner| {
            let dtype = polars_example_dtype(inner.class());
            dtype.is_integer() || dtype.is_float()
        };
        match class {
            Representative::Array(inner) if !numeric(inner) => {
                found.extend([
                    ("Expr.arr.min", class),
                    ("Expr.arr.max", class),
                    ("Expr.reverse", class),
                ]);
            }
            Representative::List(dageist_catalog::allowed::Inner::Float16) => {
                found.push(("Expr.list.mean", class));
            }
            _ => {}
        }
    }
    found
}

/// The methods of the `cat` namespace that panic on a receiver that is no `Categorical` and no
/// `Enum`.
const CAT_STRING_METHODS: [&str; 5] = [
    "Expr.cat.ends_with",
    "Expr.cat.len_bytes",
    "Expr.cat.len_chars",
    "Expr.cat.slice",
    "Expr.cat.starts_with",
];

/// The combinations of the `cat` namespace that the probe runs: each method that reads strings on
/// a receiver of each kind of another dtype, and `to` on a `Struct`, each with its rule.
fn category_panicking() -> Vec<(&'static str, Representative, Rule)> {
    use dageist_catalog::allowed::Inner;
    let receivers = [
        Representative::String,
        Representative::Binary,
        Representative::Boolean,
        Representative::Int64,
        Representative::Null,
        Representative::List(Inner::Categorical),
        Representative::Struct,
    ];
    let mut found: Vec<_> = CAT_STRING_METHODS
        .into_iter()
        .flat_map(|entry| receivers.map(|class| (entry, class, Rule::CatMethodTakesCategories)))
        .collect();
    found.push(("Expr.cat.to", Representative::Struct, Rule::CatToTakesCodes));
    found
}

/// Runs the probe named by `PROBE`: it exits 0 if Polars panicked, 1 if it ran, 2 if it refused.
/// It does nothing without it.
#[test]
fn probe_a_combination_that_polars_panics_on() {
    let Ok(wanted) = std::env::var(PROBE) else {
        return;
    };
    let (entry, class) = wanted.split_once('|').expect("a method and a class");
    let class = Representative::from_name(class).expect("a class");
    let _session = dageist_polars::PolarsSession::start();
    let frames = Frames::new(class, class, &DataType::Int64);
    let call = polars_call(entry);
    let ran = catch_unwind(AssertUnwindSafe(|| {
        frames
            .rows
            .clone()
            .lazy()
            .select([call.alias("out")])
            .collect()
    }));
    std::process::exit(match ran {
        Err(_) => 0,
        Ok(Ok(_)) => 1,
        Ok(Err(_)) => 2,
    });
}

#[test]
fn polars_panics_at_execution_on_each_combination_the_rule_names() {
    let mut not_panicking = Vec::new();
    let categories = category_panicking()
        .into_iter()
        .map(|(entry, class, _)| (entry, class));
    for (entry, class) in panicking().into_iter().chain(categories) {
        let status = Command::new(std::env::current_exe().expect("the test program"))
            .args([
                "--exact",
                "allowed::tests::panics::probe_a_combination_that_polars_panics_on",
                "--test-threads=1",
            ])
            .env(PROBE, format!("{entry}|{}", class.name()))
            .env("POLARS_MAX_THREADS", "1")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .expect("the test program runs");
        if status.code() != Some(0) {
            not_panicking.push(format!("{entry} on {class}: exit {:?}", status.code()));
        }
    }
    assert!(
        not_panicking.is_empty(),
        "Polars does not panic on {} combinations the rule names: {not_panicking:?}",
        not_panicking.len()
    );
}

fn verdict(entry: &str, class: Representative) -> Verdict {
    let entry = dageist_catalog::entry(entry).unwrap_or_else(|| panic!("no entry {entry}"));
    offer(
        entry,
        &InsertionPoint::new(
            Context::step(Outer::Select),
            After::Value {
                dtype: class,
                result_length: ResultLength::FrameLength,
            },
        ),
        &Chosen::default(),
    )
}

#[test]
fn a_rule_refuses_each_combination_it_names_with_its_statement_alone() {
    for (entry, class) in panicking() {
        let verdict = verdict(entry, class);
        let refusal = verdict
            .refusal()
            .unwrap_or_else(|| panic!("{entry} on {class} is refused: {verdict:?}"));
        assert!(
            matches!(
                refusal.source(),
                RefusalSource::Rule(Rule::ElementDtypeIsImplemented)
            ),
            "{entry} on {class} is refused by a rule: {refusal}"
        );
        // The statement is fixed for the rule; the case line shows the method and the receiver's
        // dtype, so the refusal adds no clause.
        assert_eq!(
            refusal.reason(),
            rule_statement(Rule::ElementDtypeIsImplemented),
            "{entry} on {class} is refused with the statement of its rule"
        );
        assert_eq!(
            forbids_receiver(entry, &class.example_dtype()),
            Some(Rule::ElementDtypeIsImplemented),
            "{entry} on {class} is the rule's"
        );
    }
}

#[test]
fn a_rule_refuses_each_cat_method_on_every_dtype_of_another_kind() {
    for (entry, class, rule) in category_panicking() {
        assert_eq!(
            forbids_receiver(entry, &class.example_dtype()),
            Some(rule),
            "{entry} on {class}"
        );
    }
    assert_eq!(
        forbids_receiver("Expr.cat.to", &Representative::String.example_dtype()),
        Some(Rule::CatToTakesCodes)
    );
    for class in Representative::ALL {
        let categorical = matches!(class, Representative::Categorical | Representative::Enum);
        for entry in CAT_STRING_METHODS {
            let by_the_rule = matches!(
                verdict(entry, class),
                Verdict::Refused(refusal) if matches!(
                    refusal.source(),
                    RefusalSource::Rule(Rule::CatMethodTakesCategories)
                )
            );
            assert_eq!(by_the_rule, !categorical, "{entry} on {class}");
        }
    }
}

#[test]
fn a_rule_refuses_no_combination_it_does_not_name_and_only_count_matches_panics_in_the_tables() {
    let named = panicking();
    for class in Representative::ALL
        .into_iter()
        .filter(|class| class.is_nested())
    {
        for entry in [
            "Expr.arr.min",
            "Expr.arr.max",
            "Expr.list.mean",
            "Expr.reverse",
        ] {
            let by_a_rule = matches!(
                verdict(entry, class),
                Verdict::Refused(refusal) if matches!(
                    refusal.source(),
                    RefusalSource::Rule(Rule::ElementDtypeIsImplemented)
                )
            );
            assert_eq!(
                by_a_rule,
                named.contains(&(entry, class)),
                "{entry} on {class}"
            );
        }
    }
    // The tables never run a combination the rule refuses. The panics among their lines for the
    // methods of the `list` and `arr` namespaces are those of `count_matches` given a
    // `Categorical` or an `Enum` element. Polars is meant to take that call and panics on its rows
    // (a bug candidate, #292), so no rule refuses it: the tables hold it as refused, as they hold
    // `extend_constant` of both dtypes.
    let mut panics = BTreeSet::new();
    for ((entry, _, receiver, argument), outcome) in
        Tables::committed()
            .dtypes
            .iter()
            .filter(|((entry, ..), _)| {
                entry.starts_with("Expr.list.") || entry.starts_with("Expr.arr.")
            })
    {
        let Outcome::Refused(reason) = outcome else {
            continue;
        };
        if reason.text.starts_with("Polars panicked") {
            assert!(
                reason.text.contains("can not get dtype of"),
                "{entry} on {receiver:?} given {argument:?} is another panic: {}",
                reason.text
            );
            panics.insert((
                entry.to_string(),
                receiver.map(Representative::name),
                argument.map(Representative::name),
            ));
        }
    }
    let mut counted = BTreeSet::new();
    for class in Representative::ALL {
        let entry = match class {
            Representative::List(_) => "Expr.list.count_matches",
            Representative::Array(_) => "Expr.arr.count_matches",
            _ => continue,
        };
        for element in [Representative::Categorical, Representative::Enum] {
            counted.insert((entry.to_owned(), Some(class.name()), Some(element.name())));
        }
    }
    assert_eq!(panics, counted);
}

// The sets of two lists that panic, each in a process of its own and in each engine: a list of
// integers or of strings and one of structs, the lists of structs beside one another, a null beside
// a struct, a list or an array, which Polars has no kernel for and the rule
// `element-dtype-is-implemented` refuses as it refuses a list of `Boolean` ("not yet supported in
// list 'set' operations"); and a null beside the lists of a group, a window or a select, which
// Polars means to accept and panics on as a bug (#292), where no rule refuses it and the grid
// `list-set-nulls` names the cells.

/// Set in the process that probes a set of two lists, to the method, the combination and the
/// engine, as `method|combination|engine`.
const SET_PROBE: &str = "DAGEIST_PANIC_SET_PROBE";

/// The four sets of two lists.
const SETS: [&str; 4] = [
    "Expr.list.set_union",
    "Expr.list.set_difference",
    "Expr.list.set_intersection",
    "Expr.list.set_symmetric_difference",
];

/// The engines a combination is run in, by the name the probe is given: Polars' default, which runs
/// its streaming engine where it can, its in-memory engine, and its streaming engine.
const ENGINES: [(&str, polars::prelude::Engine); 3] = [
    ("auto", polars::prelude::Engine::Auto),
    ("in-memory", polars::prelude::Engine::InMemory),
    ("streaming", polars::prelude::Engine::Streaming),
];

/// What a combination is: the dtypes of the elements of the two lists that the rule reads, and
/// where the probe runs them. `panics` is whether Polars panics on it in each of `ENGINES`, which
/// the probe checks in a process of its own for each; the rule that names the elements must refuse
/// exactly the pairs that panic. A null beside the lists is no pair: Polars means to accept it, and
/// its panic is a Polars bug candidate that no rule refuses (#292).
struct Combination {
    name: &'static str,
    /// The elements of the receiver and of the other list, where the combination is two lists.
    elements: Option<(
        dageist_engine_contract::Dtype,
        dageist_engine_contract::Dtype,
    )>,
    /// The context in which a null stands beside a list of integers, at execution.
    null_in: Option<&'static str>,
    panics: [bool; 3],
}

fn one_field(name: &str, dtype: dageist_engine_contract::Dtype) -> dageist_engine_contract::Dtype {
    dageist_engine_contract::Dtype::Struct(vec![dageist_engine_contract::Field::new(name, dtype)])
}

fn two_fields(first: &str, second: &str) -> dageist_engine_contract::Dtype {
    use dageist_engine_contract::{Dtype, Field};
    Dtype::Struct(vec![
        Field::new(first, Dtype::Int64),
        Field::new(second, Dtype::String),
    ])
}

fn combinations() -> Vec<Combination> {
    use dageist_engine_contract::{Dtype, Field};
    let pair = |name, first, second, panics| Combination {
        name,
        elements: Some((first, second)),
        null_in: None,
        panics: [panics; 3],
    };
    // A null Polars panics on in each engine, in a context or after a call that decides it.
    let null_in = |name, context, panics| Combination {
        name,
        elements: None,
        null_in: Some(context),
        panics: [panics; 3],
    };
    let reordered = Dtype::Struct(vec![
        Field::new("y", Dtype::String),
        Field::new("x", Dtype::Int64),
    ]);
    let other_dtypes = Dtype::Struct(vec![
        Field::new("x", Dtype::Float32),
        Field::new("y", Dtype::Int64),
    ]);
    vec![
        pair(
            "integers-beside-a-struct-of-one-field",
            Dtype::Int64,
            one_field("x", Dtype::Int64),
            true,
        ),
        pair(
            "a-struct-of-one-field-beside-integers",
            one_field("x", Dtype::Int64),
            Dtype::Int64,
            true,
        ),
        pair(
            "integers-beside-a-struct-of-another-field-name",
            Dtype::Int64,
            one_field("y", Dtype::Int64),
            true,
        ),
        pair(
            "integers-beside-a-struct-of-two-fields",
            Dtype::Int64,
            two_fields("x", "y"),
            false,
        ),
        pair(
            "string-beside-a-struct-of-two-fields",
            Dtype::String,
            two_fields("x", "y"),
            false,
        ),
        pair(
            "string-beside-a-struct-of-one-field",
            Dtype::String,
            one_field("x", Dtype::String),
            false,
        ),
        pair(
            "booleans-beside-a-struct-of-one-field",
            Dtype::Boolean,
            one_field("x", Dtype::Boolean),
            false,
        ),
        pair(
            "structs-of-the-same-fields",
            two_fields("x", "y"),
            two_fields("x", "y"),
            true,
        ),
        pair(
            "structs-of-the-same-fields-in-another-order",
            two_fields("x", "y"),
            reordered,
            true,
        ),
        pair(
            "structs-of-the-same-names-of-other-dtypes",
            two_fields("x", "y"),
            other_dtypes,
            true,
        ),
        pair(
            "structs-of-one-field-of-other-dtypes",
            one_field("x", Dtype::Int64),
            one_field("x", Dtype::String),
            true,
        ),
        pair(
            "structs-of-other-names",
            two_fields("x", "y"),
            two_fields("a", "b"),
            false,
        ),
        pair(
            "a-struct-of-one-field-beside-a-struct-of-two",
            one_field("x", Dtype::Int64),
            two_fields("x", "y"),
            false,
        ),
        pair(
            "nulls-beside-a-struct-of-one-field",
            Dtype::Null,
            one_field("x", Dtype::Int64),
            true,
        ),
        pair(
            "nulls-beside-a-struct-of-two-fields",
            Dtype::Null,
            two_fields("x", "y"),
            true,
        ),
        pair(
            "a-struct-of-two-fields-beside-nulls",
            two_fields("x", "y"),
            Dtype::Null,
            true,
        ),
        pair("nulls-beside-nulls", Dtype::Null, Dtype::Null, true),
        pair(
            "nulls-beside-lists",
            Dtype::Null,
            Dtype::List(Box::new(Dtype::Int64)),
            true,
        ),
        pair(
            "lists-beside-nulls",
            Dtype::List(Box::new(Dtype::Int64)),
            Dtype::Null,
            true,
        ),
        pair(
            "nulls-beside-arrays",
            Dtype::Null,
            Dtype::Array(Box::new(Dtype::Int64), 2),
            true,
        ),
        pair(
            "arrays-beside-nulls",
            Dtype::Array(Box::new(Dtype::Int64), 2),
            Dtype::Null,
            true,
        ),
        pair("nulls-beside-integers", Dtype::Null, Dtype::Int64, false),
        pair("string-beside-nulls", Dtype::String, Dtype::Null, false),
        // The kernel names the element it has no code for in one place: a list of `Boolean` is
        // refused with an error ("boolean type not yet supported in list 'set' operations"), which
        // shows that an element the kernel lacks is meant to be refused, and the structs and the
        // nulls above, which fall to the `not implemented for dtype` panic of the macro that picks
        // the code, are the same refusal reached as a panic.
        pair(
            "booleans-beside-booleans",
            Dtype::Boolean,
            Dtype::Boolean,
            false,
        ),
        null_in("a-null-beside-the-lists-of-a-group", "group", true),
        null_in("a-null-beside-the-lists-of-a-window", "window", true),
        null_in(
            "a-null-beside-the-lists-of-a-window-ordered-by-it",
            "order",
            true,
        ),
        null_in(
            "a-null-receiver-beside-the-lists-of-a-group",
            "receiver-group",
            true,
        ),
        null_in(
            "a-null-beside-the-lists-of-a-select-imploded",
            "select-implode",
            true,
        ),
        // A null that the default engine takes in a select, and its in-memory engine does not.
        Combination {
            name: "a-null-beside-the-lists-of-a-select",
            elements: None,
            null_in: Some("select"),
            panics: [false, true, false],
        },
        // A null that a condition of a scalar gives, and one that a call keeps, panic as the null
        // does; a condition on a column gives a null for each row, which Polars takes as it takes
        // a list.
        null_in(
            "a-condition-on-a-literal-of-nulls-beside-the-lists-of-a-group",
            "group-literal-condition",
            true,
        ),
        null_in(
            "a-null-that-shift-keeps-beside-the-lists-of-a-group",
            "group-shift",
            true,
        ),
        null_in(
            "a-condition-on-a-column-of-nulls-beside-the-lists-of-a-group",
            "group-column-condition",
            false,
        ),
        null_in("a-list-in-a-group", "list-in-group", false),
    ]
}

/// The polars dtype of a dtype of the contract.
fn polars_dtype(dtype: &dageist_engine_contract::Dtype) -> DataType {
    dageist_polars::polars_types::try_to_polars_dtype(dtype).expect("a dtype Polars has")
}

/// One value of the dtype `dtype`, as the probe fills a list with.
fn scalar(dtype: &dageist_engine_contract::Dtype) -> polars::prelude::AnyValue<'static> {
    use dageist_engine_contract::Dtype;
    use polars::prelude::{AnyValue, Series};
    let of = |value: AnyValue<'static>, inner: &Dtype| {
        Series::from_any_values_and_dtype("".into(), &[value], &polars_dtype(inner), true)
            .expect("a series of a scalar")
    };
    match dtype {
        Dtype::Int64 => AnyValue::Int64(1),
        Dtype::Float32 => AnyValue::Float32(1.0),
        Dtype::Boolean => AnyValue::Boolean(true),
        Dtype::String => AnyValue::StringOwned("x".into()),
        Dtype::Null => AnyValue::Null,
        Dtype::List(inner) => AnyValue::List(of(scalar(inner), inner)),
        Dtype::Array(inner, width) => AnyValue::Array(
            Series::from_any_values_and_dtype(
                "".into(),
                &vec![scalar(inner); *width],
                &polars_dtype(inner),
                true,
            )
            .expect("a series of the width"),
            *width,
        ),
        Dtype::Struct(fields) => AnyValue::StructOwned(Box::new((
            fields.iter().map(|field| scalar(field.dtype())).collect(),
            fields
                .iter()
                .map(|field| {
                    polars::prelude::Field::new(field.name().into(), polars_dtype(field.dtype()))
                })
                .collect(),
        ))),
        other => panic!("{other:?} is no element the probe knows"),
    }
}

/// A column named `name` of `rows` lists of one element of the dtype `element`.
fn lists_of(
    name: &str,
    element: &dageist_engine_contract::Dtype,
    rows: usize,
) -> polars::prelude::Series {
    use polars::prelude::{AnyValue, Series};
    let held = Series::from_any_values_and_dtype(
        "".into(),
        &[scalar(element)],
        &polars_dtype(element),
        true,
    )
    .expect("a list of one element");
    Series::from_any_values_and_dtype(
        name.into(),
        &vec![AnyValue::List(held); rows],
        &DataType::List(Box::new(polars_dtype(element))),
        true,
    )
    .expect("a column of lists")
}

/// Runs the probe named by `SET_PROBE`: it exits 0 if Polars panicked, 1 if it ran, 2 if it
/// refused. It does nothing without it.
#[test]
fn probe_a_set_of_two_lists_that_polars_panics_on() {
    use polars::prelude::{Series, WindowMapping, lit};
    let Ok(wanted) = std::env::var(SET_PROBE) else {
        return;
    };
    let mut parts = wanted.split('|');
    let (method, name, engine) = (
        parts.next().expect("a method"),
        parts.next().expect("a combination"),
        parts.next().expect("an engine"),
    );
    let engine = ENGINES
        .iter()
        .find(|(known, _)| *known == engine)
        .expect("an engine")
        .1;
    let combination = combinations()
        .into_iter()
        .find(|combination| combination.name == name)
        .expect("a combination");
    let _session = dageist_polars::PolarsSession::start();
    let frames = Frames::new(
        Representative::Int64,
        Representative::Int64,
        &DataType::Int64,
    );
    let set = |receiver: Expr, other: Expr| match method {
        "Expr.list.set_union" => receiver.list().union(other),
        "Expr.list.set_difference" => receiver.list().set_difference(other),
        "Expr.list.set_intersection" => receiver.list().set_intersection(other),
        "Expr.list.set_symmetric_difference" => receiver.list().set_symmetric_difference(other),
        other => panic!("{other} is no set the probe knows"),
    };
    // Columns of lists of one element each, of the dtypes the combination names.
    let numbers = || col("l");
    // As Python Polars writes `lit(None, dtype=List(Int64))`: the null literal, cast to the dtype.
    let null = || lit(polars::prelude::NULL).cast(DataType::List(Box::new(DataType::Int64)));
    let mut table = frames.rows.clone();
    let rows = table.height();
    let (first, second) = combination.elements.clone().unwrap_or((
        dageist_engine_contract::Dtype::Int64,
        dageist_engine_contract::Dtype::Int64,
    ));
    // A column of lists of integers that are not alike, as a table holds them, where the other
    // operand is a null. Where both operands are lists of elements, each list holds one element.
    let numbers_held = {
        use polars::prelude::{AnyValue, NamedFrom};
        let lists: Vec<AnyValue> = [vec![1_i64, 2], vec![3], vec![2]]
            .iter()
            .cycle()
            .take(rows)
            .map(|held| AnyValue::List(Series::new("".into(), held.as_slice())))
            .collect();
        Series::from_any_values_and_dtype(
            "l".into(),
            &lists,
            &DataType::List(Box::new(DataType::Int64)),
            true,
        )
        .expect("a column of lists")
    };
    let l = if combination.elements.is_some() {
        lists_of("l", &first, rows)
    } else {
        numbers_held
    };
    table.with_column(l.into()).expect("a column of the rows");
    table
        .with_column(lists_of("o", &second, rows).into())
        .expect("a column of the rows");
    let lazy = table.lazy();
    let ran = catch_unwind(AssertUnwindSafe(|| {
        if combination.elements.is_some() {
            return lazy
                .select([set(col("l"), col("o")).alias("out")])
                .collect_with_engine(engine)
                .map(|_| ());
        }
        match combination.null_in.expect("a context") {
            "group" => lazy
                .group_by([col("g")])
                .agg([set(numbers(), null()).alias("out")])
                .collect_with_engine(engine)
                .map(|_| ()),
            "window" => lazy
                .select([set(numbers(), null())
                    .over_with_options(Some([col("g")]), None, WindowMapping::GroupsToRows)
                    .expect("a window")
                    .alias("out")])
                .collect_with_engine(engine)
                .map(|_| ()),
            "order" => lazy
                .select([col("k")
                    .over_with_options(
                        None::<[Expr; 1]>,
                        Some(([set(numbers(), null())], Default::default())),
                        WindowMapping::GroupsToRows,
                    )
                    .expect("a window")
                    .alias("out")])
                .collect_with_engine(engine)
                .map(|_| ()),
            "receiver-group" => lazy
                .group_by([col("g")])
                .agg([set(null(), numbers()).alias("out")])
                .collect_with_engine(engine)
                .map(|_| ()),
            "select-implode" => lazy
                .select([set(numbers(), null()).implode(true).alias("out")])
                .collect_with_engine(engine)
                .map(|_| ()),
            "select" => lazy
                .select([set(numbers(), null()).alias("out")])
                .collect_with_engine(engine)
                .map(|_| ()),
            "group-literal-condition" => lazy
                .group_by([col("g")])
                .agg([set(
                    numbers(),
                    polars::prelude::when(lit(true))
                        .then(null())
                        .otherwise(null()),
                )
                .alias("out")])
                .collect_with_engine(engine)
                .map(|_| ()),
            "group-column-condition" => lazy
                .group_by([col("g")])
                .agg([set(
                    numbers(),
                    polars::prelude::when(col("k").gt(lit(0)))
                        .then(null())
                        .otherwise(null()),
                )
                .alias("out")])
                .collect_with_engine(engine)
                .map(|_| ()),
            "group-shift" => lazy
                .group_by([col("g")])
                .agg([set(numbers(), null().shift(lit(1))).alias("out")])
                .collect_with_engine(engine)
                .map(|_| ()),
            "list-in-group" => lazy
                .group_by([col("g")])
                .agg([set(numbers(), numbers()).alias("out")])
                .collect_with_engine(engine)
                .map(|_| ()),
            other => panic!("{other} is no context the probe knows"),
        }
    }));
    std::process::exit(match ran {
        Err(_) => 0,
        Ok(Ok(_)) => 1,
        Ok(Err(_)) => 2,
    });
}

#[test]
fn polars_panics_on_each_set_of_two_lists_the_rule_names_and_on_the_nulls_it_means_to_accept() {
    let mut wrong = Vec::new();
    for combination in combinations() {
        for method in SETS {
            for (at, (engine, _)) in ENGINES.iter().enumerate() {
                let status = Command::new(std::env::current_exe().expect("the test program"))
                    .args([
                        "--exact",
                        "allowed::tests::panics::probe_a_set_of_two_lists_that_polars_panics_on",
                        "--test-threads=1",
                    ])
                    .env(SET_PROBE, format!("{method}|{}|{engine}", combination.name))
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status()
                    .expect("the test program runs");
                let panicked = status.code() == Some(0);
                if panicked != combination.panics[at] {
                    wrong.push(format!(
                        "{method} on {} in {engine}: Polars {} (exit {:?})",
                        combination.name,
                        if panicked { "panics" } else { "does not panic" },
                        status.code()
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
fn the_rule_refuses_the_sets_of_two_lists_polars_panics_on_for_want_of_a_kernel() {
    for combination in combinations() {
        // A null beside the lists of a group, a window or a select is a Polars bug the walk allows.
        let Some((first, second)) = &combination.elements else {
            continue;
        };
        for method in SETS {
            // The elements that Polars has no kernel for, refused where they panic and nowhere
            // else, which they do in every engine alike.
            let receiver = dageist_engine_contract::Dtype::List(Box::new(first.clone()));
            let other = dageist_engine_contract::Dtype::List(Box::new(second.clone()));
            assert!(
                combination
                    .panics
                    .iter()
                    .all(|panics| *panics == combination.panics[0]),
                "{}: the pair panics in one engine and not another",
                combination.name
            );
            assert_eq!(
                dageist_catalog::allowed::forbids_argument(method, "other", &receiver, &other)
                    .is_some(),
                combination.panics[0],
                "{method} on {}",
                combination.name
            );
        }
    }
}
