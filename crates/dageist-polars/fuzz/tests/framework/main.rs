//! The contracts of the parts the grids are built of: every class, context, parameter and literal
//! edge is on its axis or named as left out, and the judge sorts a few cells whose outcome Polars'
//! documented behaviour settles.

dageist_polars::declare_polars_allocator!();

mod panics;

use dageist_catalog::allowed::{Context, Representative};
use dageist_catalog::{Applies, Kind, Role};
use dageist_engine_contract::EngineError;
use dageist_fuzz::grid::{Choices, Kind as _, Outcome as _};
use dageist_polars_fuzz::axes::{self, Effect};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{call, column_then, expression_from, integer_literal, many, then};
use dageist_polars_fuzz::files::{Contents, Folder};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Outcome, Question};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::parity;
use dageist_polars_fuzz::polars_example_dtype;
use dageist_polars_fuzz::world::{World, arrays_of_nested_values, dtypes_without_a_class};
use polars::prelude::DataFrame;
use serde_json::json;
use std::path::{Path, PathBuf};

/// Whether `label` is on `axis` or named as left out of it.
fn accounted<V>(axis: &Choices<V>, label: &str) -> bool {
    axis.get(label).is_some() || axis.left_out().iter().any(|left| left.label == label)
}

#[test]
fn every_class_and_every_dtype_without_one_has_a_column_or_is_named_as_left_out() {
    let world = World::get();
    let columns = world.columns("column");
    for class in Representative::ALL {
        assert!(
            accounted(&columns, class.name()),
            "{class} is not accounted for"
        );
    }
    for (label, _) in dtypes_without_a_class() {
        assert!(accounted(&columns, &label), "{label} is not accounted for");
    }
    for left in columns.left_out() {
        assert!(
            !left.reason.is_empty(),
            "{} is left out with no reason",
            left.label
        );
    }
    // The scalar classes are what every rule meets; none of them may be left out.
    for class in Representative::MEASURED {
        if !class.is_nested() {
            assert!(columns.get(class.name()).is_some(), "{class} has no column");
        }
    }
}

#[test]
fn the_axis_of_classes_holds_one_column_of_each_class_of_its_dtype() {
    let world = World::get();
    let classes = world.classes("class");
    for (label, column) in classes.iter() {
        let class = column.class.expect("a class");
        assert_eq!(class.name(), label);
        assert_eq!(polars_example_dtype(class), column.dtype, "{label}");
        assert_eq!(
            world
                .frame()
                .column(&column.name)
                .expect("the column")
                .dtype(),
            &column.dtype
        );
    }
    assert!(
        classes.len() >= Representative::MEASURED.len() - 1,
        "{}",
        classes.len()
    );
}

#[test]
fn the_table_a_join_takes_holds_every_column_under_its_other_name() {
    let world = World::get();
    for (_, column) in world.columns("column").iter() {
        let other = world
            .other()
            .column(&column.other_name())
            .unwrap_or_else(|_| panic!("{} has no column on the other side", column.label));
        assert_eq!(other.dtype(), &column.dtype);
    }
}

#[test]
fn the_edges_of_every_integer_class_are_written_as_integers_or_as_strings() {
    let integers = literals::edge_integers();
    let strings = literals::edge_strings();
    for class in literals::integer_classes() {
        let (lowest, highest) = literals::integer_bounds(class).expect("bounds");
        let edges = literals::integer_edges_of(class);
        assert_eq!(edges[1], lowest.to_string());
        assert_eq!(edges[2], highest.to_string());
        for edge in edges {
            let written = edge
                .parse::<i64>()
                .map_or_else(|_| Written::String(edge.clone()), Written::Integer);
            let axis = if matches!(written, Written::Integer(_)) {
                &integers
            } else {
                &strings
            };
            assert!(
                axis.get(&written.label()).is_some(),
                "the edge {edge} of {class} is not written"
            );
        }
    }
    assert_eq!(
        literals::integer_edges_of(Representative::UInt8),
        ["-1", "0", "255", "256"]
    );
    assert_eq!(
        literals::integer_edges_of(Representative::Int128)[0],
        "-170141183460469231731687303715884105729"
    );
    // One beyond the highest `UInt128` holds is beyond any string of an integer the walk reads.
    assert!(
        strings
            .get("\"170141183460469231731687303715884105728\"")
            .is_some()
    );
}

#[test]
fn the_edges_of_every_class_of_floats_are_written_and_what_json_cannot_hold_is_left_out() {
    let floats = literals::edge_floats();
    for class in literals::float_classes() {
        let (largest, bits) = literals::float_bounds(class).expect("bounds");
        assert!(
            floats.get(&Written::Float(largest).label()).is_some(),
            "{class}"
        );
        let limit = (1_i64 << bits) as f64;
        assert!(
            floats.get(&Written::Float(limit).label()).is_some(),
            "{class}"
        );
    }
    assert!(floats.get("-0.0").is_some());
    let left: Vec<&str> = floats
        .left_out()
        .iter()
        .map(|left| left.label.as_str())
        .collect();
    assert_eq!(left, ["NaN", "inf", "-inf"]);
}

#[test]
fn every_scalar_class_is_a_dtype_a_literal_is_given_or_is_named_as_left_out() {
    let words = literals::dtype_words();
    assert_eq!(words.get("none"), Some(&None));
    for class in Representative::MEASURED {
        assert!(accounted(&words, class.name()), "{class}");
    }
    for class in [
        Representative::Int8,
        Representative::UInt128,
        Representative::Float16,
        Representative::String,
        Representative::Boolean,
    ] {
        assert!(
            words.get(class.name()).is_some(),
            "{class} is a dtype of a literal"
        );
    }
}

#[test]
fn every_context_the_tables_measure_is_on_the_axis_or_named_as_left_out() {
    let axis = contexts::contexts("context");
    for context in Context::all() {
        assert!(accounted(&axis, &context.name()), "{context}");
    }
    assert!(axis.len() >= 30, "{}", axis.len());
}

#[test]
fn an_integer_column_is_allowed_in_every_context_that_takes_a_value() {
    // `n` is an integer column with a repeat: Polars takes it as a value, a key and a sort key; a
    // filter, a having and a condition's predicate need a Boolean, and refuse it, a condition's
    // predicate only at execution.
    let question = Question::any_refusal().at(Depth::Execution);
    for (label, context) in contexts::contexts("context").iter() {
        let case = contexts::at(
            *context,
            dageist_polars_fuzz::doc::column("n"),
            World::get().of(&[]),
        );
        let judged = question.judge(case);
        assert!(
            matches!(judged.outcome(), Outcome::BothAllow | Outcome::BothRefuse),
            "{label}: {}",
            judged.outcome().said()
        );
    }
}

#[test]
fn the_judge_sorts_a_cell_both_allow_both_refuse_and_unbuildable_as_polars_says() {
    let question = Question::any_refusal();
    let abs_of = |label: &str| {
        let column = World::get().column(label);
        Case::of_step(
            "LazyFrame.select",
            json!({ "exprs": many(vec![column_then(&column.name, vec![call("Expr.abs", json!({}))])]) }),
            World::get().of(&[label]),
            Connections::new(),
        )
    };
    // Polars takes the absolute value of an integer, and has no absolute value of a string.
    assert_eq!(
        question.judge(abs_of("Int64")).outcome(),
        &Outcome::BothAllow
    );
    assert_eq!(
        question.judge(abs_of("String")).outcome(),
        &Outcome::BothRefuse
    );
    assert_eq!(
        question.judge(Err("no case".to_owned())).outcome(),
        &Outcome::Unbuildable("no case".to_owned())
    );
}

/// A grid of one cell, whose step takes the absolute value of an integer column.
fn one_cell_grid() -> dageist_fuzz::grid::Grid<()> {
    dageist_fuzz::grid::Grid::<()>::new("framework-one-cell")
}

#[test]
fn an_item_the_walk_gives_no_expression_is_held_to_what_polars_resolves_for_it() {
    let nothing = || {
        expression_from(
            call("polars.nth", json!({ "indices": many(Vec::new()) })),
            vec![],
        )
    };
    let number = |name: &str| column_then(name, vec![]);
    let table = || World::get().of(&["Int64"]);
    let select = |item| {
        Case::of_step(
            "LazyFrame.select",
            json!({ "exprs": many(vec![item]) }),
            table(),
            Connections::new(),
        )
    };
    // A column plus what picks no column gives no expression, which Polars resolves as no column:
    // the walk cannot tell the item, and where the question holds it to Polars the two agree.
    let none = || {
        expression_from(
            call("polars.col", json!({ "name": { "columns": ["n"] } })),
            vec![call("Expr.add", json!({ "other": nothing() }))],
        )
    };
    let asked = Question::any_refusal().with_names().cannot_tell(|_| true);
    assert!(matches!(
        asked.judge(select(none())).outcome(),
        Outcome::CannotTellPolarsAllows { .. }
    ));
    assert_eq!(
        asked.holding_none().judge(select(none())).outcome(),
        &Outcome::BothAllow
    );
    // The keys of a window's order that leave one out and stand: the walk gives the window no
    // expression and Polars resolves a column, so the cell is one the walk cannot tell, held or
    // not.
    let window = expression_from(
        call("polars.col", json!({ "name": { "columns": ["n"] } })),
        vec![
            call("Expr.cum_sum", json!({})),
            call(
                "Expr.over",
                json!({ "order_by": many(vec![nothing(), number("m")]) }),
            ),
        ],
    );
    assert!(matches!(
        asked.holding_none().judge(select(window)).outcome(),
        Outcome::CannotTellPolarsAllows { .. }
    ));
}

#[test]
fn a_panic_of_polars_where_the_walk_cannot_tell_is_no_agreement() {
    // The walk has no class of an array of lists, so it cannot tell what a call gives of it.
    // Polars 2.2.0 has no `nearest` interpolation of an array and panics on one that holds a null.
    let (_, values) = arrays_of_nested_values()
        .into_iter()
        .find(|(label, _)| label == "Array(List(Int64), 1)")
        .expect("the arrays of lists of integers");
    let name = values.name().to_string();
    let table = DataFrame::new(values.len(), vec![values.into()]).expect("a column");
    let nearest = call(
        "Expr.interpolate",
        json!({ "method": { "choice": "nearest" } }),
    );
    let case = Case::of_step(
        "LazyFrame.select",
        json!({ "exprs": many(vec![column_then(&name, vec![nearest])]) }),
        table,
        Connections::new(),
    );
    let question = Question::any_refusal()
        .at(Depth::Execution)
        .cannot_tell(|_| true);
    let judged = question.judge(case);
    let kind = judged.outcome().kind();
    assert!(!kind.is_agreed(), "{}", kind.words());
}

#[test]
fn the_other_names_of_a_step_are_held_where_an_item_gives_no_expression_and_polars_resolves_none() {
    let nothing = || {
        expression_from(
            call("polars.nth", json!({ "indices": many(Vec::new()) })),
            vec![],
        )
    };
    let asked = Question::any_refusal().with_names().cannot_tell(|_| true);
    // A filter of a predicate given what picks no column and a Boolean column leaves the first out:
    // the walk gives it no names, Polars resolves no column for it, and the cell agrees once the
    // question holds it.
    let boolean = World::get().column("Boolean");
    let filtered = || {
        Case::of_step(
            "LazyFrame.filter",
            json!({ "predicates": many(vec![
                column_then(&boolean.name, vec![call("Expr.fill_null", json!({ "value": nothing() }))]),
                column_then(&boolean.name, vec![]),
            ]) }),
            World::get().of(&["Boolean"]),
            Connections::new(),
        )
    };
    assert!(matches!(
        asked.judge(filtered()).outcome(),
        Outcome::CannotTellPolarsAllows { .. }
    ));
    assert_eq!(
        asked.holding_none().judge(filtered()).outcome(),
        &Outcome::BothAllow
    );
    // A select of two items, the first of which gives no expression: the names of the second are
    // held, and with the walk as it is none of them is wrong, so the step agrees.
    let two = Case::of_step(
        "LazyFrame.select",
        json!({ "exprs": many(vec![
            expression_from(
                call("polars.col", json!({ "name": { "columns": ["n"] } })),
                vec![call("Expr.add", json!({ "other": nothing() }))],
            ),
            column_then("m", vec![]),
        ]) }),
        World::get().of(&["Int64"]),
        Connections::new(),
    );
    assert_eq!(
        asked.holding_none().judge(two).outcome(),
        &Outcome::BothAllow
    );
}

#[test]
fn a_built_cell_is_given_to_the_worker_the_run_asks_for_and_the_tally_says_what_became_of_it() {
    let question = Question::any_refusal().at(Depth::Execution);
    let case = || {
        let column = World::get().column("Int64");
        Case::of_step(
            "LazyFrame.select",
            json!({ "exprs": many(vec![column_then(&column.name, vec![call("Expr.abs", json!({}))])]) }),
            World::get().of(&["Int64"]),
            Connections::new(),
        )
    };
    let verdicts = one_cell_grid().judge(|()| question.judge(case()));
    // The run asks for the worker with DAGEIST_GRID_WORKER. Where it does, the worker judges the
    // cell and finds it as the in-process engine does; where it does not, the tally says that
    // worker parity was skipped, and never that nothing was said.
    let asked = std::env::var_os(parity::WORKER_VARIABLE).is_some();
    let expected = if asked {
        parity::JUDGED
    } else {
        parity::NOT_ASKED
    };
    assert_eq!(
        verdicts.second_judge().iter().collect::<Vec<_>>(),
        [(&expected, &1)]
    );
    assert_eq!(
        verdicts.count(dageist_polars_fuzz::judge::Kind::BothAllow),
        1
    );
    // A cell that cannot be built is not given to the worker, with the run's variable or without.
    let verdicts = one_cell_grid().judge(|()| question.judge(Err("no case".to_owned())));
    assert!(verdicts.second_judge().is_empty());
}

#[test]
fn every_parameter_the_walk_reads_by_its_role_and_its_siblings_are_on_the_axis_of_literals() {
    let axis = axes::literal_parameters("parameter");
    for entry in dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies() == Applies::Expression)
    {
        let reads = entry.parameters().iter().any(|parameter| {
            matches!(parameter.kind(), Kind::Expression(_)) && parameter.role() != Role::Plain
        });
        for parameter in entry.parameters() {
            if !matches!(parameter.kind(), Kind::Expression(_)) {
                continue;
            }
            let label = format!("{}({})", entry.id().as_str(), parameter.name());
            // The methods of lists and arrays are left out, with the reason named: their receiver
            // is neither numeric nor a string.
            if reads && !axes::takes_only_nested(entry) {
                assert!(axis.get(&label).is_some(), "{label} is not on the axis");
            } else {
                assert!(accounted(&axis, &label), "{label} is not accounted for");
            }
        }
    }
    for label in [
        "Expr.add(other)",
        "Expr.clip(upper_bound)",
        "Expr.replace_strict(new)",
        "Expr.replace_strict(default)",
        "Expr.str.pad_start(length)",
    ] {
        assert!(axis.get(label).is_some(), "{label}");
    }
}

#[test]
fn every_needed_parameter_of_a_method_is_given_a_value_but_those_of_a_kind_no_grid_writes() {
    let column = World::get().column("Int64");
    for entry in dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies() == Applies::Expression)
    {
        for parameter in entry
            .parameters()
            .iter()
            .filter(|parameter| parameter.is_needed())
        {
            let filled = axes::filler(entry, parameter, Some(column));
            match parameter.kind() {
                Kind::Table | Kind::Path | Kind::Pairs(..) => assert!(filled.is_err()),
                _ => assert!(
                    filled.is_ok(),
                    "{}({})",
                    entry.id().as_str(),
                    parameter.name()
                ),
            }
        }
    }
}

#[test]
fn a_method_whose_argument_has_a_form_of_its_own_is_given_one_that_it_takes() {
    // Each of these takes a form that no value of the parameter's kind has: a dtype that is no
    // dtype of the column, a count or a list of numbers, a list of labels or `False`. Polars 2.2.0
    // and the walk take each call with a value of that form.
    let cases: [(&str, &[&str]); 5] = [
        ("Expr.bin.reinterpret", &["Binary"]),
        ("Expr.cat.to", &["Int64", "Float64", "Boolean", "Date"]),
        ("Expr.bin_intervals", &["Int64", "Float64", "String"]),
        ("Expr.bin_quantiles", &["Int64", "Float64"]),
        ("Expr.bin_ranks", &["Int64", "String"]),
    ];
    let question = Question::any_refusal().at(Depth::Execution);
    for (id, labels) in cases {
        let entry = dageist_catalog::entry(id).expect("an entry");
        for label in labels {
            let column = World::get().column(label);
            let called = axes::call_of(entry, Some(column)).expect("a call");
            let case = Case::of_step(
                "LazyFrame.select",
                json!({ "exprs": many(vec![column_then(&column.name, vec![called])]) }),
                World::get().of(&[label]),
                Connections::new(),
            );
            let judged = question.judge(case);
            assert_eq!(
                judged.outcome(),
                &Outcome::BothAllow,
                "{id} of {label}: {}",
                judged.outcome().said()
            );
        }
    }
}

#[test]
fn what_a_call_does_after_a_class_is_what_the_tables_say_polars_does() {
    // The absolute value of an integer is one, for each row; its sum is a scalar of its dtype for
    // an `Int64`; a test for a null is a Boolean for each row; a string has no sum.
    let entry = |id: &str| dageist_catalog::entry(id).expect("an entry");
    assert_eq!(
        axes::effect(entry("Expr.abs"), Representative::Int64),
        Effect::Keeps
    );
    assert_eq!(
        axes::effect(entry("Expr.sum"), Representative::Int64),
        Effect::Aggregates
    );
    assert_eq!(
        axes::effect(entry("Expr.is_null"), Representative::Int64),
        Effect::Changes
    );
    assert_eq!(
        axes::effect(entry("Expr.sum"), Representative::String),
        Effect::Refused
    );
    let keeps = axes::calls_that(
        "call",
        Effect::Keeps,
        &[Representative::Int64, Representative::Float64],
    );
    assert!(keeps.get("Expr.abs").is_some());
    assert!(keeps.get("Expr.sum").is_none());
    assert!(keeps.left_out().iter().any(|left| left.label == "Expr.sum"));
    // A shift keeps the dtype and the number of the values it follows.
    assert!(keeps.get("Expr.shift").is_some());
    for entry in dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies() == Applies::Expression)
    {
        assert!(
            accounted(&keeps, entry.id().as_str()),
            "{}",
            entry.id().as_str()
        );
    }
}

/// What introduces the expression a message of Polars names.
const HEADER: &str = "\n\nThis error occurred in the following expression:\n";

#[test]
fn counted_failure_preserves_physical_column_identity_and_diagnostic_boundaries() {
    let backend =
        |context, message| EngineError::with_backend(context, std::io::Error::other(message));
    let make = |first, second, third, reason, trailing| {
        format!(
            "{reason}{HEADER}\tcol(\"_POLARS_TMP_PHYS_{first}\").replace([col(\"_POLARS_TMP_PHYS_{second}\"), col(\"_POLARS_TMP_PHYS_{third}\")])\n{trailing}"
        )
    };
    let native = make(12, 19, 12, "duplicate old values", "context stack");
    let worker = make(4, 42, 4, "duplicate old values", "context stack");
    let expected = parity::counted_failure(&backend("counting", native));
    assert_eq!(
        expected,
        parity::counted_failure(&backend("counting", worker.clone()))
    );
    for changed in [
        make(4, 42, 73, "duplicate old values", "context stack"),
        make(4, 42, 4, "different failure", "context stack"),
        make(4, 42, 4, "duplicate old values", "different context stack"),
        worker.replace(
            "col(\"_POLARS_TMP_PHYS_42\")",
            "col(\"_POLARS_TMP_PHYS_42x\")",
        ),
        worker.replace(
            "col(\"_POLARS_TMP_PHYS_42\")",
            "literal_col(\"_POLARS_TMP_PHYS_42\")",
        ),
        worker.replace(".replace(", ".replace_strict("),
    ] {
        assert_ne!(
            expected,
            parity::counted_failure(&backend("counting", changed))
        );
    }
    assert_ne!(
        expected,
        parity::counted_failure(&backend("collecting", worker.clone()))
    );
    assert_ne!(
        expected,
        parity::counted_failure(&EngineError::request("counting", worker))
    );

    // The column of the reason and the columns of each expression are numbered by one count, so
    // that a column named twice keeps its number; a name that is more than a column's is left as it
    // was.
    let message = "series '_POLARS_TMP_PHYS_9' is not '_POLARS_TMP_PHYS_12' or '_POLARS_TMP_PHYS_9x'\n\n\
                   in col(\"_POLARS_TMP_PHYS_12\") and col(\"_POLARS_TMP_PHYS_9\")";
    assert_eq!(
        parity::normalize_physical_expression(message).unwrap(),
        "series '_POLARS_TMP_PHYS_0' is not '_POLARS_TMP_PHYS_1' or '_POLARS_TMP_PHYS_9x'\n\n\
         in col(\"_POLARS_TMP_PHYS_1\") and col(\"_POLARS_TMP_PHYS_0\")"
    );
    assert!(parity::normalize_physical_expression("no column of Polars' own").is_none());
}

#[test]
fn a_plan_printed_over_a_frame_and_over_a_scan_of_one_table_is_one_failure() {
    let plan = |leaf: &str| {
        format!(
            "datatypes of join keys don't match\n\nResolved plan until failure:\n\n\t---> FAILED HERE \
             RESOLVING 'join' <---\n WITH_COLUMNS:\n [col(\"a\").abs()] \n{leaf}\n\nThis error \
             occurred with the following context stack:\n\t[0] 'join'\n"
        )
    };
    let frame = plan("  DF [\"a\", \"b\"]; PROJECT */2 COLUMNS");
    let scan = plan(
        "  Parquet SCAN [/tmp/one/table-3.parquet]\n  PROJECT */2 COLUMNS\n  ESTIMATED ROWS: 4",
    );
    assert_ne!(frame, scan);
    assert_eq!(
        parity::normalize_plan_leaf(&frame),
        parity::normalize_plan_leaf(&scan)
    );
    // What is above and below the table is kept, so that a change of the step is still a change.
    let other = scan.replace("abs()", "ceil()");
    assert_ne!(
        parity::normalize_plan_leaf(&frame),
        parity::normalize_plan_leaf(&other)
    );
    assert!(parity::normalize_plan_leaf("a message that prints no plan").is_none());
}

#[test]
fn a_change_in_what_projection_pushdown_selects_is_not_masked_by_the_plan_leaf() {
    let plan = |leaf: &str| {
        format!(
            "datatypes of join keys don't match\n\nResolved plan until failure:\n\n\t---> FAILED HERE \
             RESOLVING 'join' <---\n WITH_COLUMNS:\n [col(\"a\").abs()] \n{leaf}\n\nThis error \
             occurred with the following context stack:\n\t[0] 'join'\n"
        )
    };
    let frame = plan("  DF [\"a\", \"b\"]; PROJECT */2 COLUMNS");
    let scan = |projection: &str| {
        plan(&format!(
            "  Parquet SCAN [/tmp/one/table-3.parquet]\n  PROJECT {projection} COLUMNS\n  ESTIMATED ROWS: 4"
        ))
    };
    // The scan and the frame of one table give the same projection, where the frame prints it on
    // the line of the table.
    assert_eq!(
        parity::normalize_plan_leaf(&frame),
        parity::normalize_plan_leaf(&scan("*/2"))
    );
    // A scan that selects fewer columns than the frame is another failure of the same step.
    assert_ne!(
        parity::normalize_plan_leaf(&frame),
        parity::normalize_plan_leaf(&scan("1/2"))
    );
    assert_ne!(
        parity::normalize_plan_leaf(&scan("2/3")),
        parity::normalize_plan_leaf(&scan("1/3"))
    );
}

#[test]
fn the_values_a_failing_cast_names_are_not_part_of_the_failure() {
    let failure = |values: &str| {
        format!(
            "conversion from `struct[2]` to `struct[2]` failed in column 'c' for 1 out of 3 \
             values: [{values}]\n\nThis error occurred in the following expression:\n\tcol(\"c\").strict_cast(Int64)\n"
        )
    };
    // Which of the offending values Polars names is the one a thread met first.
    assert_eq!(
        parity::normalize_offending_values(&failure("{3,\"c\"}")),
        parity::normalize_offending_values(&failure("{1,\"a\"}"))
    );
    // What it says of how many failed, in which column and to what, is the failure.
    let other = failure("{3,\"c\"}").replace("1 out of 3", "2 out of 3");
    assert_ne!(
        parity::normalize_offending_values(&failure("{3,\"c\"}")),
        parity::normalize_offending_values(&other)
    );
    assert!(parity::normalize_offending_values("a message that names no values").is_none());
}

/// A document that makes Polars panic at execution over a `Date` column. An integer at the edge of
/// 32 bits is a day count past the dates a date holds, and Polars panics when it makes the date to
/// show. The in-process engine meets the panic on a thread of Polars' own, and the worker answers
/// it, "Polars panicked", and finishes.
fn a_cell_that_panics_polars() -> Result<Case, String> {
    let column = World::get().column("Date");
    Case::of_step(
        "LazyFrame.select",
        json!({ "exprs": many(vec![column_then(
            &column.name,
            vec![call("Expr.clip", json!({ "lower_bound": integer_literal(2_147_483_647) }))],
        )]) }),
        World::get().of(&["Date"]),
        Connections::new(),
    )
}

/// A step that makes Polars panic whatever the values are: `interpolate` with `nearest` of a null
/// `Boolean` literal, which reads no value of the table and of which Polars has no kernel (a Polars
/// bug, #292). The walk allows it. In the streaming engine, which Polars picks for this query,
/// Polars raises the panic on a thread of its own, catches it there and raises it again on the
/// thread that asked.
fn a_step_that_panics_polars() -> Result<Case, String> {
    let null = literals::null_of(Representative::Boolean).expect("a null of `Boolean`");
    Case::of_step(
        "LazyFrame.select",
        json!({ "exprs": many(vec![then(
            null.expression(),
            vec![call("Expr.interpolate", json!({ "method": { "choice": "nearest" } }))],
        )]) }),
        World::get().of(&["Boolean"]),
        Connections::new(),
    )
}

#[test]
fn a_panic_polars_catches_on_a_thread_of_its_own_is_the_outcome_polars_panicked_in_process() {
    let judged = Question::any_refusal()
        .at(Depth::Execution)
        .judge(a_step_that_panics_polars());
    let outcome = judged.outcome();
    assert_eq!(outcome.kind().words(), "Polars panicked", "{outcome:?}");
    assert!(
        outcome.said().contains("not implemented for Boolean"),
        "the words say what Polars panicked on: {}",
        outcome.said()
    );
}

/// Needs `DAGEIST_GRID_WORKER`: the built worker, which this test has finish and the run starts
/// again. It is ignored, so that a run that names no worker does not pass it without running it;
/// run it with `--ignored`.
#[test]
#[ignore = "needs DAGEIST_GRID_WORKER"]
fn a_cell_that_panics_polars_in_the_worker_is_answered_as_a_panic_and_the_next_cell_is_served() {
    assert!(
        std::env::var_os(parity::WORKER_VARIABLE).is_some(),
        "{} must name the built worker",
        parity::WORKER_VARIABLE
    );
    let ended = parity::second_judge(
        &a_cell_that_panics_polars().expect("a cell"),
        Depth::Execution,
        false,
    );
    // The worker answers that Polars panicked, with where, and the cell is no agreement. The
    // in-process engine met the same panic, so it is the outcome the cell has there.
    match &ended.differs {
        Some(parity::Difference::Panicked(words)) => assert!(
            words.contains("vendor/polars/") && words.contains("temporal_conversions.rs"),
            "{words}"
        ),
        other => panic!("the worker answered that Polars panicked: {other:?}"),
    }
    assert_eq!(ended.words, parity::PANICKED_IN_WORKER);
    assert!(ended.restarted);
    // The worker is replaced, and answers the cell after it.
    let next = parity::second_judge(&one_cell("Int64"), Depth::Execution, false);
    assert!(next.differs.is_none(), "{}", next.words);
    assert_eq!(next.words, parity::JUDGED);
}

fn one_cell(label: &str) -> Case {
    let column = World::get().column(label);
    Case::of_step(
        "LazyFrame.select",
        json!({ "exprs": many(vec![column_then(&column.name, vec![call("Expr.abs", json!({}))])]) }),
        World::get().of(&[label]),
        Connections::new(),
    )
    .expect("a cell")
}

#[test]
fn a_dtype_the_walk_leaves_open_agrees_with_what_polars_resolves_only_where_it_is_open() {
    use dageist_polars_fuzz::judge::agrees_where_open;
    assert!(agrees_where_open("Int64", "Int64"));
    assert!(!agrees_where_open("Int64", "Int32"));
    assert!(agrees_where_open("List(?)", "List(Datetime(μs, UTC))"));
    assert!(agrees_where_open("List(?)", "List(Array(Int64, 2))"));
    // Where the claim is open the resolved dtype must still be what the rest of the claim says.
    assert!(!agrees_where_open("List(?)", "Int64"));
    assert!(!agrees_where_open("List(?)", "Array(Int64, 2)"));
    assert!(!agrees_where_open("List(?)", "List()"));
    assert!(agrees_where_open("Array(?, 2)", "Array(Date, 2)"));
    assert!(!agrees_where_open("Array(?, 2)", "Array(Date, 3)"));
    assert!(agrees_where_open(
        "Struct(x: ?, y: ?)",
        "Struct(x: Int64, y: String)"
    ));
    assert!(!agrees_where_open("Struct(x: ?, y: ?)", "Struct(x: Int64)"));
}

#[test]
fn the_dtype_the_walk_claims_for_the_end_of_an_expression_is_held_to_what_polars_resolves() {
    use dageist_polars_fuzz::judge::exact_end_dtype_difference;
    let case = |label: &str, calls: Vec<serde_json::Value>| {
        let column = World::get().column(label);
        Case::of_step(
            "LazyFrame.select",
            json!({ "exprs": many(vec![column_then(&column.name, calls)]) }),
            World::get().of(&[label]),
            Connections::new(),
        )
        .expect("a cell")
    };
    // The absolute value of an integer is the dtype the walk claims and Polars resolves.
    assert_eq!(
        exact_end_dtype_difference(&case("Int64", vec![call("Expr.abs", json!({}))])),
        None
    );
    // A list joined to itself: the walk claims a list of an inner dtype whose parts it does not
    // follow, which Polars resolves as a list of `Datetime`, as the claim is open there and only
    // there.
    let name = World::get().column("List(Datetime(us))").name.clone();
    let datetimes = case(
        "List(Datetime(us))",
        vec![call(
            "Expr.list.concat",
            json!({ "other": many(vec![column_then(&name, Vec::new())]) }),
        )],
    );
    assert_eq!(exact_end_dtype_difference(&datetimes), None);
}

#[test]
fn the_dtype_the_walk_claims_for_a_root_alone_is_held_to_what_polars_resolves_after_it() {
    use dageist_catalog::allowed::dtype_name;
    use dageist_engine_contract::Location;
    use dageist_polars_fuzz::ask::{Said, Traced};
    use dageist_polars_fuzz::judge::{
        end_dtype_difference, exact_end_dtype_difference, resolved_end,
    };
    use polars::prelude::{DataType, TimeUnit};
    // A root that no method follows, the row index: the walk claims `UInt32`, and Polars
    // resolves it.
    let index = Case::of_step(
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression_from(call("polars.row_index", json!({})), Vec::new())]) }),
        World::get().of(&["Int64"]),
        Connections::new(),
    )
    .expect("a cell");
    assert_eq!(exact_end_dtype_difference(&index), None);
    // What Polars resolves for such an expression is what it has after its root, and after
    // the last method where one follows, and the claim is held to that through the function the
    // entry calls.
    let dtype = |dtype: DataType| {
        let neutral = dageist_polars::polars_types::from_polars_dtype(&dtype);
        Said::Dtype(dtype, dtype_name(&neutral), None)
    };
    let microseconds = dtype(DataType::Datetime(TimeUnit::Microseconds, None));
    let nanoseconds = dtype(DataType::Datetime(TimeUnit::Nanoseconds, None));
    let mut trace = Traced {
        location: Location::of_step(0, None),
        root: nanoseconds.clone(),
        methods: Vec::new(),
        root_output_names: None,
        method_output_names: Vec::new(),
        from_element: false,
    };
    // A root alone: the example of the class is not what Polars resolves, and the dtype in
    // full is.
    assert_eq!(
        end_dtype_difference("Datetime(us)", &trace).as_deref(),
        Some("the walk gives Datetime(us), Polars resolves Datetime(ns)")
    );
    assert_eq!(end_dtype_difference("Datetime(ns)", &trace), None);
    // The same claim after a method is held to the method, not to the root.
    trace.methods.push(microseconds);
    assert_eq!(end_dtype_difference("Datetime(us)", &trace), None);
    assert_eq!(
        end_dtype_difference("Datetime(ns)", &trace).as_deref(),
        Some("the walk gives Datetime(ns), Polars resolves Datetime(us)")
    );
    assert_eq!(resolved_end(&trace), &trace.methods[0]);
}

#[test]
fn a_dtype_the_walk_claims_that_polars_does_not_resolve_is_a_difference_in_words() {
    use dageist_polars_fuzz::judge::exact_dtype_difference;
    assert_eq!(exact_dtype_difference("Int64", "Int64"), None);
    assert_eq!(
        exact_dtype_difference("Int64", "Int32").as_deref(),
        Some("the walk gives Int64, Polars resolves Int32")
    );
    // The unit, the zone, the width and the part of a nested dtype are held, where the claim is not
    // open: only a `?` is open.
    for (claimed, planned) in [
        ("Datetime(\u{3bc}s, UTC)", "Datetime(ns, UTC)"),
        ("Datetime(\u{3bc}s, UTC)", "Datetime(\u{3bc}s)"),
        ("Array(Int64, 2)", "Array(Int64, 3)"),
        ("List(Int64)", "List(Float64)"),
        ("List(?)", "Int64"),
    ] {
        assert_eq!(
            exact_dtype_difference(claimed, planned),
            Some(format!(
                "the walk gives {claimed}, Polars resolves {planned}"
            )),
            "{claimed} against {planned}"
        );
    }
    assert_eq!(exact_dtype_difference("List(?)", "List(Date)"), None);
}

#[test]
fn a_grid_reads_a_file_only_inside_the_folder_of_its_run() {
    let folder = Folder::new(Path::new(env!("CARGO_TARGET_TMPDIR")), "files-guard")
        .expect("a folder of this run");
    let inside = folder
        .write("data/a.parquet", &Contents::Rows.parquet())
        .expect("a file inside");
    for held in [
        inside,
        folder.path().join("data/../data/a.parquet"),
        folder.path().join("data//missing.parquet"),
    ] {
        assert!(folder.holds(&held), "{}", held.display());
    }
    for outside in [
        folder.path().join(".."),
        folder.path().join("data/../../a.parquet"),
        folder.path().parent().expect("a parent").join("other"),
        PathBuf::from("data/a.parquet"),
        PathBuf::from("~/a.parquet"),
        PathBuf::from("/dev/null"),
        PathBuf::new(),
    ] {
        assert!(!folder.holds(&outside), "{}", outside.display());
    }
    assert!(folder.write("../a.parquet", b"").is_err());
}
