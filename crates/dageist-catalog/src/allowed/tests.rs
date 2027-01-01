//! The committed tables as artifacts: how they read, that they are complete,
//! and the findings the first part of issue 44 reported.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::allowed::context::{Context, ContextPosition, Nested, Outer};
use crate::allowed::dtype::{Inner, Representative, ResultDtype};
use crate::allowed::pack;
use crate::allowed::packed::Packed;
use crate::allowed::rules::{
    forbids_end, forbids_update_fields, governing, rule_needs_boolean_end, rule_statement,
};
use crate::allowed::table::dtype_name;
use crate::allowed::table::{
    self, ContextLine, CountLine, DtypeLine, ExpressionEnd, OptionLine, Outcome, PACKED,
    ResultLength, Tables, measured_classes, option_receivers,
};
use crate::allowed::text_form::{self, Table};
use crate::{self as catalog, Applies, Kind, ParameterDefault};
use dageist_engine_contract::{
    Categories, DocumentDtype, Dtype, EnumCategories, Field, Rule, Stage, TimeZonePolicy,
};

/// The combinations of `table` that the committed files hold, each read by `parse`. A line that
/// names an entry or a parameter that the catalogue does not know, which the build script cannot
/// check, is reported here with its file and line, before the tables are loaded.
fn committed<T>(table: Table, parse: impl Fn(&str) -> Result<T, String>) -> Vec<(String, T)> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../api/catalogue");
    let files = text_form::read_folder(&folder).expect("the folder of the tables reads");
    let mut combinations = Vec::new();
    for held in text_form::combinations(&files).expect("the folder reads") {
        if held.table != table {
            continue;
        }
        let read = parse(&held.text).unwrap_or_else(|problem| {
            panic!("api/catalogue/{}, line {}: {problem}", held.file, held.line)
        });
        combinations.push((held.text, read));
    }
    assert!(
        !combinations.is_empty(),
        "{} has combinations",
        table.name()
    );
    combinations
}

/// The library reads each combination of the committed text, writes it back as it is and looks up
/// what the text says, and it holds no other combination.
#[test]
fn every_combination_of_the_committed_text_is_read_and_looked_up_as_it_is_written() {
    let dtypes = committed(Table::Dtypes, DtypeLine::parse);
    let contexts = committed(Table::Contexts, ContextLine::parse);
    let options = committed(Table::Options, OptionLine::parse);
    let counts = committed(Table::Counts, CountLine::parse);
    let tables = Tables::committed();

    for (text, line) in &dtypes {
        assert_eq!(&line.render(), text);
        let key = (line.entry, line.parameter, line.receiver, line.argument);
        assert_eq!(tables.dtypes.get(&key), Some(&line.outcome), "{text}");
    }
    assert_eq!(tables.dtypes.len(), dtypes.len());

    for (text, line) in &contexts {
        assert_eq!(&line.render(), text);
        let cell = tables
            .contexts
            .get(&(line.entry, line.form.clone(), line.context))
            .unwrap_or_else(|| panic!("{text}"));
        let outcome = match line.expression_end {
            ExpressionEnd::Continues => &cell.continues,
            ExpressionEnd::Ends => &cell.ends,
        };
        assert_eq!(
            (outcome, &cell.rules),
            (&line.outcome, &line.rules),
            "{text}"
        );
    }
    // A cell holds the two lines of an entry in a context.
    assert_eq!(
        tables.contexts.len() * ExpressionEnd::ALL.len(),
        contexts.len()
    );

    for (text, line) in &options {
        assert_eq!(&line.render(), text);
        let key = (line.entry, line.receiver, line.options.clone());
        assert_eq!(tables.options.get(&key), Some(&line.outcome), "{text}");
    }
    assert_eq!(tables.options.len(), options.len());

    for (text, line) in &counts {
        assert_eq!(&line.render(), text);
        let key = (line.context, line.result_length);
        assert_eq!(tables.counts.get(&key), Some(&line.outcome), "{text}");
    }
    assert_eq!(tables.counts.len(), counts.len());
}

/// The bounds of what the tables cost to keep, to carry and to load, which hold as the catalogue
/// grows. A bound that the tables reach calls for a smaller form, or for a decision to raise it.
#[test]
fn the_tables_are_within_their_budgets() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../api/catalogue");
    let files = text_form::read_folder(&folder).expect("the folder of the tables reads");
    let total: usize = files.values().map(String::len).sum();
    let (largest, length) = files
        .iter()
        .map(|(path, text)| (path, text.len()))
        .max_by_key(|&(_, length)| length)
        .expect("the folder has files");
    let packed = Packed::new(PACKED);
    let records = packed.dtype_blocks()
        + packed.context_blocks()
        + packed.option_groups()
        + packed.counts().count();
    for (what, held, bound) in [
        ("bytes of api/catalogue/", total, 6_000_000),
        (largest.as_str(), length, 250_000),
        ("bytes of the packed copy", PACKED.len(), 6_000_000),
        ("records read when the tables load", records, 10_000),
        ("distinct outcomes", packed.outcomes(), 60_000),
    ] {
        assert!(held <= bound, "{what}: {held}, over the budget of {bound}");
    }
}

#[test]
fn the_representative_dtypes_are_named_and_classed_consistently() {
    let names: BTreeSet<&str> = Representative::ALL
        .iter()
        .map(|dtype| dtype.name())
        .collect();
    assert_eq!(names.len(), Representative::ALL.len());
    for dtype in Representative::ALL {
        assert_eq!(Representative::from_name(dtype.name()), Some(dtype));
        let runtime = dtype.example_dtype();
        assert_eq!(Representative::of(&runtime), Some(dtype), "{dtype}");
        assert_eq!(dtype_name(&runtime), dtype.name());
    }
}

#[test]
fn the_contexts_are_nine_positions_and_each_with_four_inside_it() {
    let contexts = Context::all();
    assert_eq!(contexts.len(), 9 + 9 * 4);
    for context in &contexts {
        assert_eq!(Context::from_name(&context.name()).as_ref(), Some(context));
    }
    assert_eq!(
        Context::inside(Outer::Select, Nested::OrderBy).name(),
        "select > over.order_by"
    );
    for name in [
        "",
        "over.order_by",
        "select > ",
        "select > select",
        "select>over.order_by",
        "select > over.order_by > over.order_by",
    ] {
        assert_eq!(Context::from_name(name), None, "{name:?}");
    }
}

#[test]
fn every_outer_context_position_names_the_entry_and_parameter_that_hold_it() {
    for outer in Outer::ALL {
        let (entry, parameter) = outer.step_and_parameter();
        let host = catalog::entry(entry).unwrap_or_else(|| panic!("no entry {entry}"));
        assert!(
            host.parameters().iter().any(|p| p.name() == parameter),
            "{entry} {parameter}"
        );
        assert_eq!(
            ContextPosition::of_parameter(entry, parameter),
            Some(ContextPosition::Outer(outer))
        );
    }
    for nested in Nested::ALL {
        let (entry, parameter) = nested.step_and_parameter();
        let host = catalog::entry(entry).unwrap_or_else(|| panic!("no entry {entry}"));
        assert!(
            host.parameters().iter().any(|p| p.name() == parameter),
            "{entry} {parameter}"
        );
        assert_eq!(
            ContextPosition::of_parameter(entry, parameter),
            Some(ContextPosition::Nested(nested))
        );
    }
    // Only a join's `right_on` is evaluated against the other table.
    for outer in Outer::ALL {
        assert_eq!(
            outer.evaluated_against(),
            (outer == Outer::JoinRight).then_some("other")
        );
    }
}

/// Polars plans a frame's `quantile` as the quantile of each column in a select, so its `quantile`
/// is held where that of `Expr.quantile` is, in a select, and no other parameter of it is held.
#[test]
fn the_quantile_parameter_of_the_frame_quantile_is_in_a_select() {
    assert_eq!(
        ContextPosition::of_parameter("LazyFrame.quantile", "quantile"),
        Some(ContextPosition::Outer(Outer::Select))
    );
    assert_eq!(
        ContextPosition::of_parameter("LazyFrame.quantile", "interpolation"),
        None
    );
    for id in ["LazyFrame.std", "LazyFrame.var"] {
        assert_eq!(ContextPosition::of_parameter(id, "ddof"), None, "{id}");
    }
}

/// Python builds `shift` and `fill_null` as a select of the method of an expression over the
/// columns it picks, and Polars adds the keys of `unique` to the table as columns, so what these
/// steps are given as an expression stands in a select, and no other parameter of them is held.
#[test]
fn what_the_frame_fills_and_shifts_and_uniques_are_given_is_in_a_select() {
    for (id, parameter) in [
        ("LazyFrame.shift", "n"),
        ("LazyFrame.shift", "fill_value"),
        ("LazyFrame.fill_null", "value"),
        ("LazyFrame.unique", "subset"),
    ] {
        assert_eq!(
            ContextPosition::of_parameter(id, parameter),
            Some(ContextPosition::Outer(Outer::Select)),
            "{id} {parameter}"
        );
    }
    for (id, parameter) in [
        ("LazyFrame.fill_null", "strategy"),
        ("LazyFrame.fill_null", "limit"),
        ("LazyFrame.fill_null", "matches_supertype"),
        ("LazyFrame.unique", "keep"),
        ("LazyFrame.unique", "maintain_order"),
        ("LazyFrame.clear", "n"),
    ] {
        assert_eq!(
            ContextPosition::of_parameter(id, parameter),
            None,
            "{id} {parameter}"
        );
    }
}

#[test]
fn a_deeper_nesting_is_judged_by_its_outer_context_position_and_its_innermost_nested_one() {
    let positions = [
        ContextPosition::Outer(Outer::Select),
        ContextPosition::Nested(Nested::OrderBy),
        ContextPosition::Nested(Nested::ConditionPredicate),
    ];
    assert_eq!(
        Context::from_context_positions(&positions),
        Some(Context::inside(Outer::Select, Nested::ConditionPredicate))
    );
    // One nested position is the innermost.
    assert_eq!(
        Context::from_context_positions(&positions[..2]),
        Some(Context::inside(Outer::Select, Nested::OrderBy))
    );
    assert_eq!(
        Context::from_context_positions(&positions[..1]),
        Some(Context::step(Outer::Select))
    );
    assert_eq!(Context::from_context_positions(&positions[1..]), None);
    assert_eq!(Context::from_context_positions(&[]), None);
}

#[test]
fn only_a_joins_own_keys_are_contexts_that_hold_a_key() {
    let keys: Vec<Context> = Context::all()
        .into_iter()
        .filter(Context::is_join_key)
        .collect();
    assert_eq!(
        keys,
        vec![
            Context::step(Outer::JoinLeft),
            Context::step(Outer::JoinRight)
        ]
    );
}

#[test]
fn the_dtype_table_has_a_line_for_every_method_receiver_and_argument() {
    let mut expected = 0;
    // A root function has no receiver, so its lines are one set where a
    // method has one for each dtype.
    for entry in catalog::entries().iter().filter(|entry| {
        entry.applies() == Applies::Expression
            || (entry.applies() == Applies::Function
                && entry
                    .parameters()
                    .iter()
                    .any(|parameter| matches!(parameter.kind(), Kind::Expression(_))))
    }) {
        // A body is no operand, and has no lines of its own.
        let operand = |parameter: &&crate::Parameter| {
            parameter.body().is_none() && matches!(parameter.kind(), Kind::Expression(_))
        };
        let expressions = entry.parameters().iter().filter(operand).count();
        let must_be_given = entry
            .parameters()
            .iter()
            .filter(operand)
            .any(|parameter| parameter.is_needed());
        let n = measured_classes(entry.id().as_str()).len();
        // A function that coerces its expressions has a line for its first alone and one for each
        // pair of dtypes, the first as the receiver and the second as the argument.
        if table::coerces(entry.id().as_str()) {
            expected += n + n * n;
            continue;
        }
        let receivers = if entry.applies() == Applies::Expression {
            n
        } else {
            1
        };
        expected += receivers * (if must_be_given { 0 } else { 1 } + expressions * n);
    }
    assert_eq!(Tables::committed().dtypes.len(), expected);
}

#[test]
fn the_context_table_has_a_line_for_every_entry_that_is_not_a_step_in_every_context() {
    // An entry that stands as another has no lines of its own.
    let entries: Vec<_> = catalog::entries()
        .iter()
        .filter(|entry| entry.applies().stands_in_an_expression())
        .filter(|entry| table::stands_as(entry.id().as_str()) == entry.id().as_str())
        .collect();
    let tables = Tables::committed();
    // A method that takes an option in place of a parameter has a cell for each word of it, in
    // each context, besides the one for the method as it is.
    let forms: usize = entries
        .iter()
        .flat_map(|entry| entry.parameters())
        .filter(|parameter| parameter.in_place_of().is_some())
        .map(|parameter| match parameter.kind() {
            Kind::Choice(words) => words.len(),
            // A dtype given in place of a Boolean is not a form of its own: the plain cell stands
            // for it, as `reinterpret` is elementwise whatever it is given.
            Kind::Dtype => 0,
            // An expression given in place of an expression, as `sample`'s `fraction` is of its
            // `n`, is no form of its own either: both are counted, and the grids of the contexts
            // hold it.
            Kind::Expression(_) => 0,
            other => panic!("{other:?} is given in place of a parameter and is no choice"),
        })
        .sum::<usize>();
    assert_eq!(
        tables.contexts.len(),
        (entries.len() + forms) * Context::all().len()
    );
    for entry in entries {
        for context in Context::all() {
            let cell = tables
                .contexts
                .get(&(entry.id().as_str(), Vec::new(), context))
                .unwrap_or_else(|| panic!("{} in {context}", entry.id().as_str()));
            // The line names the rules that govern it, as the rules say.
            assert_eq!(
                cell.rules,
                governing(entry.id().as_str(), context),
                "{} in {context}",
                entry.id().as_str()
            );
        }
    }
}

/// One option of an entry, as the option table counts it.
struct OptionCount {
    /// How many words the table gives it.
    count: usize,
    /// Whether the call needs it, as a cast needs the dtype it gives.
    needed: bool,
    name: &'static str,
    /// The parameter it is given in place of.
    in_place_of: Option<&'static str>,
}

/// What each option of `entry` may be set to, by the words the table uses: how many, and whether
/// the call needs it, as a cast needs the dtype it gives. A dtype is one word for each class a
/// document can hold. A Boolean option that another option is given in place of has no `unset`
/// word.
fn option_values(entry: &catalog::Entry) -> Vec<OptionCount> {
    let classes = table::option_classes(entry.id().as_str())
        .iter()
        .filter(|class| DocumentDtype::new(class.example_dtype(), TimeZonePolicy::Validate).is_ok())
        .count();
    let stood_in_for = |name: &str| {
        entry
            .parameters()
            .iter()
            .any(|parameter| parameter.in_place_of() == Some(name))
    };
    entry
        .parameters()
        .iter()
        // The dtype a method casts values to is measured by the cast.
        .filter(|parameter| parameter.casts().is_empty())
        .filter(|parameter| !table::NOT_MEASURED.contains(&(entry.id().as_str(), parameter.name())))
        .filter_map(|parameter| {
            let (count, needed) = match parameter.kind() {
                Kind::Boolean => (
                    2 + usize::from(
                        parameter.default() == ParameterDefault::Python("None")
                            && !stood_in_for(parameter.name()),
                    ),
                    false,
                ),
                Kind::Choice(words) => (words.len(), false),
                Kind::Dtype => (classes, parameter.default() == ParameterDefault::Required),
                _ => return None,
            };
            Some(OptionCount {
                count,
                needed,
                name: parameter.name(),
                in_place_of: parameter.in_place_of(),
            })
        })
        .collect()
}

#[test]
fn the_option_table_covers_each_option_of_one_and_each_pair_of_values_of_more_on_each_dtype() {
    let mut expected = 0;
    for entry in catalog::entries().iter().filter(|entry| {
        matches!(entry.applies(), Applies::Expression | Applies::Frame)
            || (entry.applies() == Applies::Function
                && entry
                    .parameters()
                    .iter()
                    .any(|parameter| matches!(parameter.kind(), Kind::Expression(_))))
    }) {
        let values = option_values(entry);
        let sets = match values.as_slice() {
            [] => 0,
            // A call that needs a dtype has a line for each dtype alone and for each with each
            // value of another option that is not that option's default.
            _ if values.iter().any(|option| option.needed) => {
                let (needed, others): (Vec<_>, Vec<_>) =
                    values.iter().partition(|option| option.needed);
                let [dtypes] = needed.as_slice() else {
                    panic!("{} needs more than one option", entry.id().as_str())
                };
                dtypes.count * (1 + others.iter().map(|option| option.count - 1).sum::<usize>())
            }
            [only] => only.count,
            many => {
                // Every pair of options has a line for each pair of values, except a pair of which
                // one is given in place of the other, which is a line of its own for each value of
                // each, as Python takes one of the two.
                let related = |first: &OptionCount, second: &OptionCount| {
                    first.in_place_of == Some(second.name) || second.in_place_of == Some(first.name)
                };
                let mut sets = 0;
                for (at, first) in many.iter().enumerate() {
                    if many.iter().any(|other| related(first, other)) {
                        sets += first.count;
                    }
                    for second in &many[at + 1..] {
                        if !related(first, second) {
                            sets += first.count * second.count;
                        }
                    }
                }
                sets
            }
        };
        // A method is measured on each dtype that its options are measured after, a function on
        // each dtype of its subject, and a step on none.
        let receivers = match entry.applies() {
            Applies::Expression => option_receivers(entry.id().as_str()).len(),
            Applies::Function => measured_classes(entry.id().as_str()).len(),
            _ => 1,
        };
        expected += sets * receivers;
    }
    assert_eq!(Tables::committed().options.len(), expected);
}

#[test]
fn the_mistakes_schema_resolution_does_not_show_are_refused_at_execution() {
    // Issue 44 reported that Polars gives these a schema and fails only at execution.
    let tables = Tables::committed();
    let stage = |entry: &'static str, parameter, receiver, argument| match tables.dtypes.get(&(
        entry,
        parameter,
        Some(receiver),
        argument,
    )) {
        Some(Outcome::Refused(reason)) => Some(reason.stage),
        other => panic!("{entry} on {receiver:?}: {other:?}"),
    };
    let string = Representative::String;
    assert_eq!(
        stage("Expr.dt.date", None, string, None),
        Some(Stage::Execution)
    );
    assert_eq!(
        stage("Expr.cum_sum", None, string, None),
        Some(Stage::Execution)
    );
    assert_eq!(
        stage("Expr.dt.total_days", None, Representative::Int64, None),
        Some(Stage::Execution)
    );
    assert_eq!(
        stage(
            "Expr.eq",
            Some("other"),
            string,
            Some(Representative::Int64)
        ),
        Some(Stage::Execution)
    );
    // And there are a great many more: every line that is refused only at execution.
    let at_rows = tables
        .dtypes
        .values()
        .filter(
            |outcome| matches!(outcome, Outcome::Refused(reason) if reason.stage == Stage::Execution),
        )
        .count();
    assert!(at_rows > 1000, "{at_rows}");
}

#[test]
fn a_method_that_reduces_gives_a_scalar_and_one_that_runs_gives_many() {
    let tables = Tables::committed();
    let result_length = |entry: &'static str| match tables.dtypes.get(&(
        entry,
        None,
        Some(Representative::Int64),
        None,
    )) {
        Some(Outcome::Allowed(Some(produces))) => produces.result_length,
        other => panic!("{entry}: {other:?}"),
    };
    for reduces in [
        "Expr.sum",
        "Expr.min",
        "Expr.max",
        "Expr.len",
        "Expr.first",
        "Expr.last",
    ] {
        assert_eq!(result_length(reduces), ResultLength::Scalar, "{reduces}");
    }
    for runs in [
        "Expr.cum_sum",
        "Expr.cum_max",
        "Expr.cum_count",
        "Expr.is_null",
        "Expr.shift",
    ] {
        assert_eq!(result_length(runs), ResultLength::FrameLength, "{runs}");
    }
}

#[test]
fn the_named_rules_have_names_that_read_back() {
    for rule in Rule::ALL {
        assert_eq!(Rule::from_name(rule.name()), Some(rule));
        assert!(!rule_statement(rule).is_empty());
    }
}

#[test]
fn an_entry_may_be_in_a_context_where_it_may_not_end_an_expression() {
    let tables = Tables::committed();
    let cell = |entry: &'static str, context| {
        tables
            .contexts
            .get(&(entry, Vec::new(), context))
            .unwrap_or_else(|| panic!("{entry} in {context}"))
    };
    // A sum is no `Boolean`, so it does not end a filter's predicate, and
    // a test for a value that follows it does.
    let sum = cell("Expr.sum", Context::step(Outer::Filter));
    assert!(matches!(sum.continues, Outcome::Allowed(_)), "{sum:?}");
    assert!(matches!(sum.ends, Outcome::Refused(_)), "{sum:?}");
    // A window is refused as a join key whatever follows it.
    let window = cell("Expr.over", Context::step(Outer::JoinLeft));
    assert!(
        matches!(window.continues, Outcome::Refused(_)),
        "{window:?}"
    );
    assert!(matches!(window.ends, Outcome::Refused(_)), "{window:?}");
    // And in a pivot's aggregate, where the result is one value per group.
    let window = cell("Expr.over", Context::step(Outer::PivotAggregate));
    assert!(
        matches!(window.continues, Outcome::Refused(_)),
        "{window:?}"
    );
}

#[test]
fn a_table_that_lacks_one_of_the_two_lines_of_a_cell_does_not_read() {
    let lone = "= polars.col | - | - | select\n* | continues | - | allowed Int64 many\n";
    let error = refused_by_packing("contexts/polars.col.txt", lone);
    assert_eq!(
        error,
        "api/catalogue/contexts/polars.col.txt, line 2: polars.col in select lacks a line that \
         continues or ends"
    );
}

/// Why the build script refuses a folder of the one file `path`.
fn refused_by_packing(path: &str, text: &str) -> String {
    let lists = text_form::Lists::of_the_catalogue().render();
    let lists = (text_form::CLASSES_FILE.to_owned(), lists);
    pack::pack(&BTreeMap::from([lists, (path.to_owned(), text.to_owned())]))
        .expect_err(text)
        .to_string()
}

/// A build fails with the file and the line where the text does not read, which is where the
/// build script's error comes from.
#[test]
fn a_line_that_names_what_is_not_known_is_refused_with_its_file_and_line() {
    for (path, text, problem) in [
        (
            "dtypes/Expr.abs.txt",
            "= - | - | -\n- | - | allowed Object many\n",
            "\"Object\" is not a dtype the tables write",
        ),
        (
            "options/Expr.abs.txt",
            "= -\n- | a=true | refused rows: no\n- | a=true | allowed -\n",
            "another line holds this combination",
        ),
        (
            "options/Expr.abs.txt",
            "= -\n- | a | allowed -\n",
            "\"a\" is not name=value",
        ),
        (
            "contexts/Expr.abs.txt",
            "= Expr.abs | - | - | select\n* | both | no-such-rule | allowed -\n",
            "\"no-such-rule\" is not a rule",
        ),
        (
            "contexts/Expr.abs.txt",
            "= Expr.abs | Int9 | - | select\n* | both | - | allowed -\n",
            "\"Int9\" is not a representative dtype",
        ),
        (
            "counts.txt",
            "select | two | allowed -\n",
            "\"two\" is not a result length",
        ),
    ] {
        let error = refused_by_packing(path, text);
        assert!(
            error.starts_with(&format!("api/catalogue/{path}, line ")),
            "{error}"
        );
        assert!(error.contains(problem), "{error}");
    }
}

#[test]
fn the_digest_of_the_tables_changes_with_the_path_or_the_text_of_a_file() {
    let digest = |path: &str, text: &str| {
        pack::digest(&BTreeMap::from([(path.to_owned(), text.to_owned())]))
    };
    let held = digest("counts.txt", "select | one | allowed -\n");
    assert_eq!(held, digest("counts.txt", "select | one | allowed -\n"));
    assert_ne!(held, digest("counts.txt", "select | one | allowed - \n"));
    assert_ne!(held, digest("count.txt", "select | one | allowed -\n"));
}

#[test]
fn an_end_rule_about_a_dtype_does_not_refuse_what_it_does_not_know() {
    let predicate = Context::inside(Outer::Select, Nested::ConditionPredicate);
    let boolean = ResultDtype::of_class(Representative::Boolean);
    let integer = ResultDtype::of_class(Representative::Int64);
    // A dtype that is known to be something else breaks the rule, even one
    // that has no representative class.
    let list = ResultDtype::of_dtype(Dtype::List(Box::new(Dtype::List(Box::new(Dtype::Float64)))));
    assert_eq!(list.class(), None);
    for context in [
        predicate,
        Context::step(Outer::Filter),
        Context::inside(Outer::Filter, Nested::ConditionValue),
    ] {
        let rule = Rule::ALL
            .into_iter()
            .find(|rule| rule_needs_boolean_end(*rule, context))
            .expect("a rule about the Boolean");
        assert_eq!(
            forbids_end(context, Some(&integer), ResultLength::FrameLength, 0),
            Some(rule)
        );
        assert_eq!(
            forbids_end(context, Some(&list), ResultLength::FrameLength, 0),
            Some(rule)
        );
        assert_eq!(
            forbids_end(context, Some(&boolean), ResultLength::FrameLength, 0),
            None
        );
        // Not known: the root function of an expression takes the dtype of a column, and an
        // argument decides what some methods give.
        assert_eq!(
            forbids_end(context, None, ResultLength::FrameLength, 0),
            None
        );
    }
    // The rule about how many values is not about a dtype.
    let aggregate = Context::step(Outer::PivotAggregate);
    assert_eq!(
        forbids_end(aggregate, None, ResultLength::FrameLength, 0),
        Some(Rule::PivotAggregateGivesOneValue)
    );
    assert_eq!(forbids_end(aggregate, None, ResultLength::Scalar, 0), None);
}

#[test]
fn a_having_predicate_gives_a_scalar_for_each_group_that_polars_casts_to_a_boolean() {
    let having = Context::step(Outer::Having);
    let value = |name: &str| {
        ResultDtype::of_class(Representative::from_name(name).expect("a class of the tables"))
    };
    // Polars keeps a group by a numeric value as it does by a Boolean, and by null none.
    for kept in [
        "Boolean",
        "Int64",
        "UInt8",
        "Float64",
        "Null",
        "Decimal(10, 2)",
    ] {
        assert_eq!(
            forbids_end(having, Some(&value(kept)), ResultLength::Scalar, 0),
            None,
            "{kept}"
        );
    }
    // And refuses to cast the rest at execution.
    for refused in [
        "String",
        "Date",
        "List(Int64)",
        "Struct(x: Int64, y: String)",
    ] {
        assert_eq!(
            forbids_end(having, Some(&value(refused)), ResultLength::Scalar, 0),
            Some(Rule::HavingCastsToBoolean),
            "{refused}"
        );
    }
    // What is not known is not refused, but the values of a group are a list whatever dtype they
    // have.
    assert_eq!(forbids_end(having, None, ResultLength::Scalar, 0), None);
    for result_length in [ResultLength::FrameLength, ResultLength::Counted] {
        assert_eq!(
            forbids_end(having, Some(&value("Boolean")), result_length, 0),
            Some(Rule::HavingGivesOneValue)
        );
        assert_eq!(
            forbids_end(having, None, result_length, 0),
            Some(Rule::HavingGivesOneValue)
        );
    }
    // Beside another predicate, which Polars combines it with as a filter's are, only a Boolean
    // is kept.
    for refused in ["Int64", "Float64", "Null", "Decimal(10, 2)", "String"] {
        assert_eq!(
            forbids_end(having, Some(&value(refused)), ResultLength::Scalar, 1),
            Some(Rule::HavingCastsToBoolean),
            "{refused} beside another"
        );
    }
    assert_eq!(
        forbids_end(having, Some(&value("Boolean")), ResultLength::Scalar, 1),
        None
    );
    // An aggregate and a key stand in no such context: they end as a select's item does.
    for outer in [Outer::Aggregate, Outer::GroupKey] {
        let context = Context::step(outer);
        assert_eq!(
            forbids_end(
                context,
                Some(&value("String")),
                ResultLength::FrameLength,
                0
            ),
            None
        );
    }
}

#[test]
fn an_option_that_is_a_dtype_with_a_comma_in_its_name_does_not_end_the_option_it_is() {
    let written = [
        (
            "Expr.cast | Int64 | dtype=Datetime(us, UTC), strict=false | allowed Datetime(us, UTC) many",
            vec![("dtype", "Datetime(us, UTC)"), ("strict", "false")],
        ),
        (
            "Expr.cast | Int64 | dtype=Struct(x: Int64, y: String) | refused rows: no",
            vec![("dtype", "Struct(x: Int64, y: String)")],
        ),
        (
            "Expr.cast | Int64 | dtype=Array(Int64, 2), wrap_numerical=true | refused rows: no",
            vec![("dtype", "Array(Int64, 2)"), ("wrap_numerical", "true")],
        ),
    ];
    for (line, options) in written {
        let read = OptionLine::parse(line).expect("a line of the option table");
        let found: Vec<(&str, &str)> = read
            .options
            .iter()
            .map(|(name, word)| (*name, word.as_str()))
            .collect();
        assert_eq!(found, options, "{line}");
        assert_eq!(read.render(), line);
    }
}

#[test]
fn a_context_line_of_a_form_names_the_option_given_in_place_of_a_parameter_after_the_entry() {
    let line = "Expr.fill_null[strategy=forward] | join_left | continues | Int64 | - | \
                join-key-names-are-not-repeated,key-is-elementwise | refused schema: \
                all join key expressions must be elementwise.";
    let read = ContextLine::parse(line).expect("a line of the context table");
    assert_eq!(read.entry, "Expr.fill_null");
    assert_eq!(read.form, vec![("strategy", "forward".to_owned())]);
    assert_eq!(read.render(), line);
    // The method as it is has no form, and a form of an option the entry lacks is no line.
    let plain = line.replace("[strategy=forward]", "");
    assert_eq!(ContextLine::parse(&plain).expect("a line").form, Vec::new());
    assert!(ContextLine::parse(&line.replace("strategy", "stratagem")).is_err());
    assert!(ContextLine::parse(&line.replace("forward]", "forward")).is_err());
}

/// The variants of a list reached from `first` by `next`, which ends the chain
/// with `None`.
fn chain<T: Copy>(first: T, next: impl Fn(T) -> Option<T>) -> Vec<T> {
    /// More than any list here has, so a chain that loops fails and does not hang.
    const MOST: usize = 256;
    let mut walked = vec![first];
    while let Some(following) = next(walked[walked.len() - 1]) {
        assert!(walked.len() < MOST, "the chain does not end");
        walked.push(following);
    }
    walked
}

const fn next_outer(outer: Outer) -> Option<Outer> {
    match outer {
        Outer::Select => Some(Outer::Filter),
        Outer::Filter => Some(Outer::Sort),
        Outer::Sort => Some(Outer::JoinLeft),
        Outer::JoinLeft => Some(Outer::JoinRight),
        Outer::JoinRight => Some(Outer::PivotAggregate),
        Outer::PivotAggregate => Some(Outer::GroupKey),
        Outer::GroupKey => Some(Outer::Aggregate),
        Outer::Aggregate => Some(Outer::Having),
        Outer::Having => None,
    }
}

const fn next_nested(nested: Nested) -> Option<Nested> {
    match nested {
        Nested::PartitionBy => Some(Nested::OrderBy),
        Nested::OrderBy => Some(Nested::ConditionPredicate),
        Nested::ConditionPredicate => Some(Nested::ConditionValue),
        Nested::ConditionValue => None,
    }
}

const fn next_rule(rule: Rule) -> Option<Rule> {
    match rule {
        Rule::AliasIsNoJoinKey => Some(Rule::AlignSharedColumnsAreKeys),
        Rule::AlignSharedColumnsAreKeys => Some(Rule::AlignTakesACommonColumn),
        Rule::AlignTakesACommonColumn => Some(Rule::AggregatedBodyIsNoConstant),
        Rule::AggregatedBodyIsNoConstant => Some(Rule::AngleIsNotOfAStruct),
        Rule::AngleIsNotOfAStruct => Some(Rule::AppendWithoutUpcastMeetsOneDtype),
        Rule::AppendWithoutUpcastMeetsOneDtype => Some(Rule::ArrayCutIsOfAConstant),
        Rule::ArrayCutIsOfAConstant => Some(Rule::ArrayPlaceIsInTheWidth),
        Rule::ArrayPlaceIsInTheWidth => Some(Rule::ArrayCutKeepsItsDtype),
        Rule::ArrayCutKeepsItsDtype => Some(Rule::ArrayInterpolateKeepsItsDtype),
        Rule::ArrayInterpolateKeepsItsDtype => Some(Rule::ArraysMeetAtOneWidth),
        Rule::ArraysMeetAtOneWidth => Some(Rule::ArrayWidthIsALiteral),
        Rule::ArrayWidthIsALiteral => Some(Rule::ArgSortByNamesItsFirstKey),
        Rule::ArgSortByNamesItsFirstKey => Some(Rule::AsofByColumnIsNotNestedAlone),
        Rule::AsofByColumnIsNotNestedAlone => Some(Rule::AsofByColumnsShareADtype),
        Rule::AsofByColumnsShareADtype => Some(Rule::AsofByIsNotEmpty),
        Rule::AsofByIsNotEmpty => Some(Rule::AsofByNamesArePairedOnce),
        Rule::AsofByNamesArePairedOnce => Some(Rule::AsofKeyIsOrdered),
        Rule::AsofKeyIsOrdered => Some(Rule::AsofKeysArePaired),
        Rule::AsofKeysArePaired => Some(Rule::AsofNearestNeedsADistance),
        Rule::AsofNearestNeedsADistance => Some(Rule::AsofToleranceFitsTheKey),
        Rule::AsofToleranceFitsTheKey => Some(Rule::AsofToleranceIsADistance),
        Rule::AsofToleranceIsADistance => Some(Rule::AsofToleranceIsNotScaled),
        Rule::AsofToleranceIsNotScaled => Some(Rule::BinArgumentIsValid),
        Rule::BinArgumentIsValid => Some(Rule::BinBreaksAreValid),
        Rule::BinBreaksAreValid => Some(Rule::BinCountIsWithinBounds),
        Rule::BinCountIsWithinBounds => Some(Rule::BinCountTakesNumeric),
        Rule::BinCountTakesNumeric => Some(Rule::BinLabelsAreOneForEachBin),
        Rule::BinLabelsAreOneForEachBin => Some(Rule::BodyGivesOneColumn),
        Rule::BodyGivesOneColumn => Some(Rule::ArrayEvalBodyIsLengthPreserving),
        Rule::ArrayEvalBodyIsLengthPreserving => Some(Rule::BoundNeedsADtype),
        Rule::BoundNeedsADtype => Some(Rule::CatMethodTakesCategories),
        Rule::CatMethodTakesCategories => Some(Rule::CatToTakesCategories),
        Rule::CatToTakesCategories => Some(Rule::CatToTakesCodes),
        Rule::CatToTakesCodes => Some(Rule::ColumnInABodyMeetsTheRows),
        Rule::ColumnInABodyMeetsTheRows => Some(Rule::ColumnPlaceIsInTheTable),
        Rule::ColumnPlaceIsInTheTable => Some(Rule::CommentPrefixIsNotEmpty),
        Rule::CommentPrefixIsNotEmpty => Some(Rule::CompressionLevelFitsTheCompression),
        Rule::CompressionLevelFitsTheCompression => Some(Rule::ConcatArrMeetsOneDtype),
        Rule::ConcatArrMeetsOneDtype => Some(Rule::ConcatCastsToTheSupertype),
        Rule::ConcatCastsToTheSupertype => Some(Rule::ConcatDecimalsAreOneDtype),
        Rule::ConcatDecimalsAreOneDtype => Some(Rule::ConcatTakesNoStrict),
        Rule::ConcatTakesNoStrict => Some(Rule::ConditionPredicateIsBoolean),
        Rule::ConditionPredicateIsBoolean => Some(Rule::CsvByteIsOneByte),
        Rule::CsvByteIsOneByte => Some(Rule::CsvByteStandsApartFromValues),
        Rule::CsvByteStandsApartFromValues => Some(Rule::CsvColumnDtypeIsWritten),
        Rule::CsvColumnDtypeIsWritten => Some(Rule::CsvTableHasAColumn),
        Rule::CsvTableHasAColumn => Some(Rule::CsvWriterByteIsOneByte),
        Rule::CsvWriterByteIsOneByte => Some(Rule::CsvWriterQuoteCharDiffers),
        Rule::CsvWriterQuoteCharDiffers => Some(Rule::CumulativeEvalBodyIsScalar),
        Rule::CumulativeEvalBodyIsScalar => Some(Rule::CumulativeEvalBodyKeepsItsDtype),
        Rule::CumulativeEvalBodyKeepsItsDtype => {
            Some(Rule::CumulativeEvalBodyReadsNoColumnInAGroup)
        }
        Rule::CumulativeEvalBodyReadsNoColumnInAGroup => {
            Some(Rule::CumulativeEvalFollowsNoScalarInAGroup)
        }
        Rule::CumulativeEvalFollowsNoScalarInAGroup => {
            Some(Rule::CumulativeEvalMinSamplesIsUnsigned)
        }
        Rule::CumulativeEvalMinSamplesIsUnsigned => Some(Rule::CumulativeEvalWindowReadsNoColumn),
        Rule::CumulativeEvalWindowReadsNoColumn => Some(Rule::DataPageSizeIsUnsigned),
        Rule::DataPageSizeIsUnsigned => Some(Rule::DateDiffTakesDatesOrTimes),
        Rule::DateDiffTakesDatesOrTimes => Some(Rule::DecimalScaleIsInRange),
        Rule::DecimalScaleIsInRange => Some(Rule::DurationIsValid),
        Rule::DurationIsValid => Some(Rule::ElementDtypeIsImplemented),
        Rule::ElementDtypeIsImplemented => Some(Rule::ElementDtypeIsMeasured),
        Rule::ElementDtypeIsMeasured => Some(Rule::CastGivesTheNamedDtype),
        Rule::CastGivesTheNamedDtype => Some(Rule::DtypeOfEachValueIsRead),
        Rule::DtypeOfEachValueIsRead => Some(Rule::NestedStructsShareFields),
        Rule::NestedStructsShareFields => Some(Rule::ElementOnlyInABody),
        Rule::ElementOnlyInABody => Some(Rule::EwmDecayIsValid),
        Rule::EwmDecayIsValid => Some(Rule::ExcludeFollowsASelection),
        Rule::ExcludeFollowsASelection => Some(Rule::ExplodeTakesAColumn),
        Rule::ExplodeTakesAColumn => Some(Rule::ExplodeTakesListsAndArrays),
        Rule::ExplodeTakesListsAndArrays => Some(Rule::ExtensionFitsTheCompression),
        Rule::ExtensionFitsTheCompression => Some(Rule::ExternalCompressionLevelFitsTheCompression),
        Rule::ExternalCompressionLevelFitsTheCompression => Some(Rule::FieldIndexIsInTheStruct),
        Rule::FieldIndexIsInTheStruct => Some(Rule::FieldIsOfTheStruct),
        Rule::FieldIsOfTheStruct => Some(Rule::FieldNamesFitTheStruct),
        Rule::FieldNamesFitTheStruct => Some(Rule::FieldStandsInAStructBody),
        Rule::FieldStandsInAStructBody => Some(Rule::FieldStandsInNoElementBody),
        Rule::FieldStandsInNoElementBody => Some(Rule::FillNullLimitNeedsADirection),
        Rule::FillNullLimitNeedsADirection => Some(Rule::FillNullTakesAValueOrAStrategy),
        Rule::FillNullTakesAValueOrAStrategy => Some(Rule::FilterPredicateIsBoolean),
        Rule::FilterPredicateIsBoolean => Some(Rule::FirstSortedColumnIsInTheTable),
        Rule::FirstSortedColumnIsInTheTable => Some(Rule::FlatNumberIsNoList),
        Rule::FlatNumberIsNoList => Some(Rule::FloatPrecisionFits),
        Rule::FloatPrecisionFits => Some(Rule::FoldedFunctionIsNoJoinKey),
        Rule::FoldedFunctionIsNoJoinKey => Some(Rule::FormatPlacesAreTheArguments),
        Rule::FormatPlacesAreTheArguments => Some(Rule::GatherIndicesAreWholeNumbers),
        Rule::GatherIndicesAreWholeNumbers => Some(Rule::GroupKeysDependOnTheTable),
        Rule::GroupKeysDependOnTheTable => Some(Rule::GroupWindowReadsTheTable),
        Rule::GroupWindowReadsTheTable => Some(Rule::GroupedNamesAreDistinct),
        Rule::GroupedNamesAreDistinct => Some(Rule::HavingCastsToBoolean),
        Rule::HavingCastsToBoolean => Some(Rule::HavingGivesOneValue),
        Rule::HavingGivesOneValue => Some(Rule::HistBinsAreNoStringOrStruct),
        Rule::HistBinsAreNoStringOrStruct => Some(Rule::HistBinsIncrease),
        Rule::HistBinsIncrease => Some(Rule::HistTakesBinsOrABinCount),
        Rule::HistTakesBinsOrABinCount => Some(Rule::HolidaysAreAListOfDates),
        Rule::HolidaysAreAListOfDates => Some(Rule::IgnoredExtraColumnsAreTruncated),
        Rule::IgnoredExtraColumnsAreTruncated => Some(Rule::InferSchemaLengthIsBounded),
        Rule::InferSchemaLengthIsBounded => Some(Rule::InferSchemaLengthIsPositive),
        Rule::InferSchemaLengthIsPositive => Some(Rule::IntegerBaseIsInRange),
        Rule::IntegerBaseIsInRange => Some(Rule::IsInTakesAList),
        Rule::IsInTakesAList => Some(Rule::ItemTakesOneValue),
        Rule::ItemTakesOneValue => Some(Rule::JoinKeyNamesAreNotRepeated),
        Rule::JoinKeyNamesAreNotRepeated => Some(Rule::JoinWherePredicateIsElementwise),
        Rule::JoinWherePredicateIsElementwise => Some(Rule::JoinWherePredicateIsNoSelection),
        Rule::JoinWherePredicateIsNoSelection => Some(Rule::JoinWhereTakesAPredicate),
        Rule::JoinWhereTakesAPredicate => Some(Rule::JsonEncodeTakesNoBinary),
        Rule::JsonEncodeTakesNoBinary => Some(Rule::JsonLinesHoldNoBinary),
        Rule::JsonLinesHoldNoBinary => Some(Rule::JsonPathIsValid),
        Rule::JsonPathIsValid => Some(Rule::KeptOrderNeedsKeysOfTheRows),
        Rule::KeptOrderNeedsKeysOfTheRows => Some(Rule::KeyFlagsAreOneForEachKey),
        Rule::KeyFlagsAreOneForEachKey => Some(Rule::KeyIsElementwise),
        Rule::KeyIsElementwise => Some(Rule::KeyMatchesTheValues),
        Rule::KeyMatchesTheValues => Some(Rule::LineTerminatorEndsARow),
        Rule::LineTerminatorEndsARow => Some(Rule::ListFilterPredicateIsBoolean),
        Rule::ListFilterPredicateIsBoolean => Some(Rule::LiteralBesideValuesInAGroup),
        Rule::LiteralBesideValuesInAGroup => Some(Rule::LiteralStructInAGroupTakesLiterals),
        Rule::LiteralStructInAGroupTakesLiterals => Some(Rule::LookupListIsTyped),
        Rule::LookupListIsTyped => Some(Rule::MatchedColumnCastsToItsDtype),
        Rule::MatchedColumnCastsToItsDtype => Some(Rule::MetadataKeepsArrowSchema),
        Rule::MetadataKeepsArrowSchema => Some(Rule::MetadataKeysAreNamedOnce),
        Rule::MetadataKeysAreNamedOnce => Some(Rule::MomentIsNotShiftedInAnOpenNumber),
        Rule::MomentIsNotShiftedInAnOpenNumber => Some(Rule::MomentsShareAZone),
        Rule::MomentsShareAZone => Some(Rule::NameKeepNeedsAColumn),
        Rule::NameKeepNeedsAColumn => Some(Rule::NanosecondMomentIsHeld),
        Rule::NanosecondMomentIsHeld => Some(Rule::NanosecondMomentHasAYear),
        Rule::NanosecondMomentHasAYear => Some(Rule::NewColumnsAreNamedOnce),
        Rule::NewColumnsAreNamedOnce => Some(Rule::NewColumnsBesideSchemaNeedAHeader),
        Rule::NewColumnsBesideSchemaNeedAHeader => Some(Rule::NullValueNeedsNoQuotes),
        Rule::NullValueNeedsNoQuotes => Some(Rule::OneColumnIsNeeded),
        Rule::OneColumnIsNeeded => Some(Rule::OneOrZeroFitsTheDtype),
        Rule::OneOrZeroFitsTheDtype => Some(Rule::OpenNumberFloorDivisorBecomesNumeric),
        Rule::OpenNumberFloorDivisorBecomesNumeric => Some(Rule::OpenNumberIsNotReinterpreted),
        Rule::OpenNumberIsNotReinterpreted => Some(Rule::OverlappingIsNotLeftmost),
        Rule::OverlappingIsNotLeftmost => Some(Rule::ParameterTakesOneValue),
        Rule::ParameterTakesOneValue => Some(Rule::ParquetStructHasAField),
        Rule::ParquetStructHasAField => Some(Rule::PathDoesNotBeginWithATilde),
        Rule::PathDoesNotBeginWithATilde => Some(Rule::PathHasNoParentPart),
        Rule::PathHasNoParentPart => Some(Rule::PathIsNotAUrl),
        Rule::PathIsNotAUrl => Some(Rule::PathIsNotEmpty),
        Rule::PathIsNotEmpty => Some(Rule::PatternIsValid),
        Rule::PatternIsValid => Some(Rule::PivotAggregateGivesOneValue),
        Rule::PivotAggregateGivesOneValue => Some(Rule::PivotAggregateReadsNoColumn),
        Rule::PivotAggregateReadsNoColumn => Some(Rule::PlaceIsNotAStruct),
        Rule::PlaceIsNotAStruct => Some(Rule::QuoteCharDiffers),
        Rule::QuoteCharDiffers => Some(Rule::RangeIsValid),
        Rule::RangeIsValid => Some(Rule::ReaderReadsTheDtype),
        Rule::ReaderReadsTheDtype => Some(Rule::ReinterpretTakesSignedOrADtype),
        Rule::ReinterpretTakesSignedOrADtype => Some(Rule::RelativePathHasPlainParts),
        Rule::RelativePathHasPlainParts => Some(Rule::RelativePathNeedsAWorkspace),
        Rule::RelativePathNeedsAWorkspace => Some(Rule::ReplacementListMeetsThePatterns),
        Rule::ReplacementListMeetsThePatterns => Some(Rule::ReplacementListsHoldNoNull),
        Rule::ReplacementListsHoldNoNull => Some(Rule::ReplacementValuesMatchInNumber),
        Rule::ReplacementValuesMatchInNumber => Some(Rule::ReshapeDimensionsAreValid),
        Rule::ReshapeDimensionsAreValid => Some(Rule::RollingKeyMatchesTheValues),
        Rule::RollingKeyMatchesTheValues => Some(Rule::RollingMinSamplesFitsTheWindow),
        Rule::RollingMinSamplesFitsTheWindow => Some(Rule::RollingStandsInNoElementBody),
        Rule::RollingStandsInNoElementBody => Some(Rule::RollingValuesAreNotAStruct),
        Rule::RollingValuesAreNotAStruct => Some(Rule::RowCountIsUnsigned),
        Rule::RowCountIsUnsigned => Some(Rule::RowIndexNameIsNoLineColumn),
        Rule::RowIndexNameIsNoLineColumn => Some(Rule::RowIndexNameIsNoSchemaColumn),
        Rule::RowIndexNameIsNoSchemaColumn => Some(Rule::RowIndexOffsetFitsTheIndex),
        Rule::RowIndexOffsetFitsTheIndex => Some(Rule::SampleTakesNOrAFraction),
        Rule::SampleTakesNOrAFraction => Some(Rule::SchemaColumnsAreInTheTable),
        Rule::SchemaColumnsAreInTheTable => Some(Rule::SchemaColumnsAreNamedOnce),
        Rule::SchemaColumnsAreNamedOnce => Some(Rule::SchemaOverridesStandWithoutSchema),
        Rule::SchemaOverridesStandWithoutSchema => {
            Some(Rule::ScientificDecimalCommaNeedsAPrecision)
        }
        Rule::ScientificDecimalCommaNeedsAPrecision => Some(Rule::SeedIsUnsigned),
        Rule::SeedIsUnsigned => Some(Rule::ShiftFillMeetsTheShiftedDtype),
        Rule::ShiftFillMeetsTheShiftedDtype => Some(Rule::CategoriesAreTheSame),
        Rule::CategoriesAreTheSame => Some(Rule::EnumLiteralIsACategory),
        Rule::EnumLiteralIsACategory => Some(Rule::EnumFillTakesNoStringLiteral),
        Rule::EnumFillTakesNoStringLiteral => Some(Rule::SizeInRowsFitsTheIndex),
        Rule::SizeInRowsFitsTheIndex => Some(Rule::StrptimeDtypeIsATime),
        Rule::StrptimeDtypeIsATime => Some(Rule::StructArithmeticNeedsNumbers),
        Rule::StructArithmeticNeedsNumbers => {
            Some(Rule::StructBodyFollowsNoFieldOfOneValueInAGroup)
        }
        Rule::StructBodyFollowsNoFieldOfOneValueInAGroup => {
            Some(Rule::StructBodyKeepsItsDtypeOverNoGroup)
        }
        Rule::StructBodyKeepsItsDtypeOverNoGroup => Some(Rule::StructBodyMeetsTheRows),
        Rule::StructBodyMeetsTheRows => Some(Rule::StructIsFilledForwardOrBackward),
        Rule::StructIsFilledForwardOrBackward => Some(Rule::StructIsNoBoundOfALiteral),
        Rule::StructIsNoBoundOfALiteral => Some(Rule::StructKeyIsNotFilledWithANumber),
        Rule::StructKeyIsNotFilledWithANumber => Some(Rule::StructOfOneValueTakesOperatorsInAGroup),
        Rule::StructOfOneValueTakesOperatorsInAGroup => Some(Rule::TableColumnsAreInTheSchema),
        Rule::TableColumnsAreInTheSchema => Some(Rule::TemporalFormatNeedsNoQuotes),
        Rule::TemporalFormatNeedsNoQuotes => Some(Rule::TimeFormatIsReadable),
        Rule::TimeFormatIsReadable => Some(Rule::TimeRangeBoundIsNoStruct),
        Rule::TimeRangeBoundIsNoStruct => Some(Rule::TimeZoneIsValid),
        Rule::TimeZoneIsValid => Some(Rule::ToStructNamesAreDistinct),
        Rule::ToStructNamesAreDistinct => Some(Rule::TypedListElementsFitTheirDtype),
        Rule::TypedListElementsFitTheirDtype => Some(Rule::TypedListIsGivenAListDtype),
        Rule::TypedListIsGivenAListDtype => Some(Rule::TypedListMeetsOneDtype),
        Rule::TypedListMeetsOneDtype => Some(Rule::UniqueKeyIsNotABareValue),
        Rule::UniqueKeyIsNotABareValue => Some(Rule::UniqueKeysAreNotEmpty),
        Rule::UniqueKeysAreNotEmpty => Some(Rule::UnnestFieldsMeetNoColumn),
        Rule::UnnestFieldsMeetNoColumn => Some(Rule::UnnestTakesStructs),
        Rule::UnnestTakesStructs => Some(Rule::UnpivotNamesMeetNoColumn),
        Rule::UnpivotNamesMeetNoColumn => Some(Rule::UnpivotValuesShareADtype),
        Rule::UnpivotValuesShareADtype => Some(Rule::UpdateColumnsShareADtype),
        Rule::UpdateColumnsShareADtype => Some(Rule::UpdateKeyNamesAreNotRepeated),
        Rule::UpdateKeyNamesAreNotRepeated => Some(Rule::UpdateKeysArePaired),
        Rule::UpdateKeysArePaired => Some(Rule::ValuesMeetInCount),
        Rule::ValuesMeetInCount => Some(Rule::VerticalConcatColumnsMatch),
        Rule::VerticalConcatColumnsMatch => Some(Rule::WeekMaskHasABusinessDay),
        Rule::WeekMaskHasABusinessDay => Some(Rule::WeekMaskIsSevenFlags),
        Rule::WeekMaskIsSevenFlags => Some(Rule::WeekdayStartNeedsADate),
        Rule::WeekdayStartNeedsADate => Some(Rule::WindowInputIsNotCounted),
        Rule::WindowInputIsNotCounted => Some(Rule::WindowInputIsNotWidened),
        Rule::WindowInputIsNotWidened => Some(Rule::WindowIndexIsAColumn),
        Rule::WindowIndexIsAColumn => Some(Rule::WindowIndexIsADateOrInteger),
        Rule::WindowIndexIsADateOrInteger => Some(Rule::WindowKeyGivesEachRowAValue),
        Rule::WindowKeyGivesEachRowAValue => Some(Rule::WrittenNamesAreDistinct),
        Rule::WrittenNamesAreDistinct => Some(Rule::ZfillWidthFits),
        Rule::ZfillWidthFits => None,
    }
}

const fn next_stage(stage: Stage) -> Option<Stage> {
    match stage {
        Stage::SchemaResolution => Some(Stage::Execution),
        Stage::Execution => Some(Stage::EmptyExecution),
        Stage::EmptyExecution => None,
    }
}

const fn next_result_length(result_length: ResultLength) -> Option<ResultLength> {
    match result_length {
        ResultLength::Scalar => Some(ResultLength::FrameLength),
        ResultLength::FrameLength => Some(ResultLength::Counted),
        ResultLength::Counted => None,
    }
}

#[test]
fn the_context_position_lists_are_every_variant_in_order() {
    assert_eq!(chain(Outer::Select, next_outer), Outer::ALL);
    assert_eq!(chain(Nested::PartitionBy, next_nested), Nested::ALL);
    // The whole list of contexts is built from the two, so it holds each pair.
    assert_eq!(
        Context::all().len(),
        Outer::ALL.len() * (1 + Nested::ALL.len())
    );
}

#[test]
fn the_rule_list_is_every_variant_in_order() {
    assert_eq!(chain(Rule::AliasIsNoJoinKey, next_rule), Rule::ALL);
}

#[test]
fn the_stage_and_result_length_lists_are_every_variant_in_order() {
    assert_eq!(chain(Stage::SchemaResolution, next_stage), Stage::ALL);
    assert_eq!(
        chain(ResultLength::Scalar, next_result_length),
        ResultLength::ALL
    );
}

#[test]
fn the_stages_are_the_words_the_tables_use() {
    assert_eq!(Stage::ALL.map(Stage::name), ["schema", "rows", "empty"]);
}

/// What Python Polars 2.2.0 does of a template as `pl.format` builds the call: a placeholder for
/// each expression and a doubled brace is parsed, and a count that differs or an unmatched brace
/// is refused.
#[test]
fn a_template_is_a_placeholder_for_each_expression_and_no_other_brace() {
    use crate::allowed::rules::format_refusal;
    for (template, arguments) in [
        ("", 0),
        ("text", 0),
        ("{}", 1),
        ("{} and {}", 2),
        ("{{}}", 0),
        ("{{}} {}", 1),
        ("{{{}}}", 1),
        ("a}}b{{c", 0),
    ] {
        assert_eq!(
            format_refusal(template, arguments),
            None,
            "{template:?} of {arguments} expressions"
        );
    }
    for (template, arguments, said) in [
        (
            "{}{}",
            1,
            "`f_string` has 2 `{}` placeholders and `args` has 1 expressions",
        ),
        (
            "{}",
            2,
            "`f_string` has 1 `{}` placeholders and `args` has 2 expressions",
        ),
        (
            "{}",
            0,
            "`f_string` has 1 `{}` placeholders and `args` has 0 expressions",
        ),
        (
            "no placeholder",
            1,
            "`f_string` has 0 `{}` placeholders and `args` has 1 expressions",
        ),
        ("{", 0, "never closed"),
        ("a { b", 1, "never closed"),
        ("}", 0, "never opened"),
        ("{}}", 1, "never opened"),
        ("{0}", 1, "a placeholder other than `{}`"),
        ("{name}", 1, "a placeholder other than `{}`"),
        ("{:>5}", 1, "a placeholder other than `{}`"),
        ("{:}", 1, "a placeholder other than `{}`"),
        ("{0:>8}", 1, "a placeholder other than `{}`"),
        ("{ }", 1, "a placeholder other than `{}`"),
        ("{ 0}", 1, "a placeholder other than `{}`"),
        ("{a b}", 1, "a placeholder other than `{}`"),
    ] {
        let refused = format_refusal(template, arguments)
            .unwrap_or_else(|| panic!("{template:?} of {arguments} expressions is refused"));
        assert!(
            refused.contains(said),
            "{template:?} of {arguments} expressions: {refused}"
        );
        // A placeholder other than `{}` is named so, whether Polars runs it or refuses it as well,
        // and what Polars itself refuses in the template is named for what it is.
        assert_eq!(
            refused.contains("a placeholder other than `{}`"),
            said.contains("other than `{}`"),
            "{template:?} of {arguments} expressions: {refused}"
        );
    }
}

const SETS_OF_LISTS: [&str; 4] = [
    "Expr.list.set_union",
    "Expr.list.set_difference",
    "Expr.list.set_intersection",
    "Expr.list.set_symmetric_difference",
];

fn records(fields: &[(&str, Dtype)]) -> Dtype {
    use dageist_engine_contract::Field;
    Dtype::Struct(
        fields
            .iter()
            .map(|(name, dtype)| Field::new(*name, dtype.clone()))
            .collect(),
    )
}

fn list_of(element: Dtype) -> Dtype {
    Dtype::List(Box::new(element))
}

#[test]
fn a_set_of_lists_is_refused_the_structs_polars_makes_the_elements_of_both_of_and_panics_on() {
    use crate::allowed::rules::forbids_argument;

    // Polars probed, 2.2.0, a table with rows: the pairs of inner dtypes it panics on, in the
    // in-memory and the streaming engine, and on a table with no rows it takes them.
    let one = records(&[("x", Dtype::Int64)]);
    let one_of_string = records(&[("x", Dtype::String)]);
    let two = records(&[("x", Dtype::Int64), ("y", Dtype::String)]);
    let other_name = records(&[("z", Dtype::Int64)]);
    let panics = |first: Dtype, second: Dtype| {
        SETS_OF_LISTS.iter().all(|set| {
            matches!(
                forbids_argument(
                    set,
                    "other",
                    &list_of(first.clone()),
                    &list_of(second.clone())
                ),
                Some((Rule::ElementDtypeIsImplemented, _))
            )
        })
    };
    let passes = |first: Dtype, second: Dtype| {
        SETS_OF_LISTS.iter().all(|set| {
            forbids_argument(
                set,
                "other",
                &list_of(first.clone()),
                &list_of(second.clone()),
            )
            .is_none()
        })
    };
    // A numeric value beside a struct of one field, whatever the field, and either way round.
    assert!(panics(Dtype::Int64, one.clone()));
    assert!(panics(Dtype::Float32, one.clone()));
    assert!(panics(Dtype::UInt8, one_of_string.clone()));
    assert!(panics(one.clone(), Dtype::Int64));
    // A null beside any struct.
    assert!(panics(Dtype::Null, one.clone()));
    assert!(panics(Dtype::Null, two.clone()));
    assert!(panics(two.clone(), Dtype::Null));
    // Two structs of the same fields, of one or of two, in either order, and of other dtypes:
    // Polars merges them by their names (probed: {x, y} beside {y, x} panics as {x, y} beside
    // itself).
    let reordered = records(&[("y", Dtype::String), ("x", Dtype::Int64)]);
    let other_dtypes = records(&[("x", Dtype::Float32), ("y", Dtype::Int64)]);
    assert!(panics(one.clone(), one_of_string));
    assert!(panics(two.clone(), two.clone()));
    assert!(panics(two.clone(), reordered.clone()));
    assert!(panics(reordered, two.clone()));
    assert!(panics(two.clone(), other_dtypes));
    // A null beside nulls, lists and arrays, either way round: Polars has no kernel, at execution,
    // where these inner dtypes and a null are operands, and takes a null beside numeric values
    // and strings.
    for held in [
        Dtype::Null,
        list_of(Dtype::Int64),
        Dtype::Array(Box::new(Dtype::Int64), 2),
    ] {
        assert!(panics(Dtype::Null, held.clone()));
        assert!(panics(held, Dtype::Null));
    }
    assert!(passes(Dtype::Null, Dtype::Int64));
    assert!(passes(Dtype::String, Dtype::Null));
    assert!(passes(Dtype::Null, Dtype::Boolean));
    // A numeric value beside a struct of two fields is a refusal at execution, which Polars gives
    // as an error, and a string beside a struct is a string.
    assert!(passes(Dtype::Int64, two.clone()));
    assert!(passes(Dtype::String, one.clone()));
    assert!(passes(Dtype::String, two.clone()));
    // Structs of other fields have no supertype, which Polars refuses as an error, and nor do a
    // `Datetime`, a `Boolean` or a list beside a struct.
    assert!(passes(one.clone(), other_name));
    assert!(passes(one.clone(), two));
    assert!(passes(Dtype::Boolean, one.clone()));
    assert!(passes(Dtype::Date, one.clone()));
    assert!(passes(list_of(Dtype::Int64), one.clone()));
    // A column of the dtype Null is met as a list of nulls, beside every inner dtype that has no
    // kernel for a null.
    for (receiver, refused) in [
        (list_of(Dtype::Null), true),
        (list_of(one.clone()), true),
        (list_of(list_of(Dtype::Int64)), true),
        (list_of(Dtype::Int64), false),
    ] {
        assert_eq!(
            forbids_argument("Expr.list.set_union", "other", &receiver, &Dtype::Null).is_some(),
            refused,
            "{receiver:?}"
        );
    }
    // An array is no receiver of a set, which Polars refuses at schema resolution ("expected List
    // data type"), so it is no panic of the rule's.
    for receiver in [
        Dtype::Array(Box::new(Dtype::Null), 2),
        Dtype::Array(Box::new(one.clone()), 1),
    ] {
        assert!(
            forbids_argument(
                "Expr.list.set_union",
                "other",
                &receiver,
                &list_of(Dtype::Null)
            )
            .is_none(),
            "{receiver:?}"
        );
    }
    // An array is met as a list is, and no other method is asked.
    let array_of_one = Dtype::Array(Box::new(records(&[("x", Dtype::Int64)])), 1);
    assert!(
        forbids_argument(
            "Expr.list.set_union",
            "other",
            &list_of(Dtype::Int64),
            &array_of_one
        )
        .is_some()
    );
    assert!(
        forbids_argument(
            "Expr.list.concat",
            "other",
            &list_of(Dtype::Int64),
            &array_of_one
        )
        .is_none()
    );
}

#[test]
fn the_elements_of_a_set_of_lists_are_refused_what_the_rule_names_and_nothing_else() {
    use crate::allowed::rules::forbids_argument;

    let one = records(&[("x", Dtype::Int64)]);
    let two = records(&[("x", Dtype::Int64), ("y", Dtype::String)]);
    let integers = list_of(Dtype::Int64);
    for set in SETS_OF_LISTS {
        let refused = forbids_argument(set, "other", &integers, &list_of(one.clone()))
            .expect("an integer beside a struct of one field panics");
        assert_eq!(
            refused.0,
            Rule::ElementDtypeIsImplemented,
            "{set}: {refused:?}"
        );
        assert!(
            forbids_argument(set, "other", &integers, &list_of(two.clone())).is_none(),
            "{set}"
        );
        assert!(
            forbids_argument(set, "other", &list_of(Dtype::String), &list_of(one.clone()))
                .is_none(),
            "{set}"
        );
    }
    // No other method is refused by it.
    assert!(forbids_argument("Expr.list.concat", "other", &integers, &list_of(one)).is_none());
}

/// The supertype of `Binary`, `Categorical`, `Enum` or `Null` and another dtype in an unpivot's
/// values, which Polars 2.2.0 finds by `get_supertype` of the dtype found so far and the next one:
/// `Binary` with `String` is `Binary`, `Categorical` or `Enum` with `String` is `String`, a dtype
/// with `Null` is itself, and one with another dtype has no supertype.
#[test]
fn the_dtypes_an_unpivot_coerces_without_a_class_coerce_as_polars_finds() {
    use crate::allowed::rules::unpivot_string_supertype;
    let opaque = |name: &str| Dtype::Unclassified {
        name: name.to_owned(),
        display: name.to_lowercase(),
    };
    let of = |words: &[&str]| {
        Dtype::Enum(EnumCategories::listed_of(
            words.iter().map(|word| (*word).to_owned()).collect(),
        ))
    };
    let (binary, categorical, enumeration) = (
        Dtype::Binary,
        Dtype::Categorical(Categories::global()),
        of(&["a", "b"]),
    );
    let supertype = |held: &Dtype, next: &Dtype| unpivot_string_supertype(held, next);
    // Other categories of the same dtype, at the top and inside a list.
    let list = |dtype: &Dtype| Dtype::List(Box::new(dtype.clone()));
    for (first, second) in [
        (&enumeration, &of(&["b", "a"])),
        (&list(&enumeration), &list(&of(&["b", "a"]))),
    ] {
        let said = supertype(first, second).expect("the rule judges the pair");
        assert_eq!(
            said.expect_err("no dtype in common").0,
            Rule::UnpivotValuesShareADtype
        );
    }
    // The supertype of the dtype Null and any other dtype is that dtype, whichever comes first.
    for dtype in [&Dtype::Int64, &binary, &categorical, &enumeration] {
        assert_eq!(supertype(&Dtype::Null, dtype), Some(Ok(dtype.clone())));
        assert_eq!(supertype(dtype, &Dtype::Null), Some(Ok(dtype.clone())));
    }
    // `String` beside one of the three, whichever comes first.
    assert_eq!(supertype(&binary, &Dtype::String), Some(Ok(binary.clone())));
    assert_eq!(supertype(&Dtype::String, &binary), Some(Ok(binary.clone())));
    for kind in [&categorical, &enumeration] {
        assert_eq!(supertype(kind, &Dtype::String), Some(Ok(Dtype::String)));
        assert_eq!(supertype(&Dtype::String, kind), Some(Ok(Dtype::String)));
    }
    // The same dtype, and another of the three.
    for kind in [&binary, &categorical, &enumeration] {
        assert_eq!(supertype(kind, kind), Some(Ok(kind.clone())));
    }
    for (first, second) in [
        (&binary, &categorical),
        (&categorical, &binary),
        (&categorical, &enumeration),
        (&enumeration, &binary),
    ] {
        let said = supertype(first, second).expect("the rule judges the pair");
        assert_eq!(
            said.expect_err("no dtype in common").0,
            Rule::UnpivotValuesShareADtype
        );
    }
    // Another dtype, in either order, whatever it is.
    for other in [
        Dtype::Int64,
        Dtype::Boolean,
        Dtype::Date,
        Dtype::List(Box::new(Dtype::Int64)),
        Dtype::Struct(vec![]),
        // A list or an array of a dtype without a class, and a list of `Binary`.
        Dtype::List(Box::new(Dtype::List(Box::new(Dtype::Int64)))),
        Dtype::List(Box::new(Dtype::Struct(vec![]))),
        Dtype::Array(Box::new(Dtype::Array(Box::new(Dtype::Int64), 2)), 2),
        Dtype::List(Box::new(Dtype::Binary)),
    ] {
        for kind in [&binary, &categorical, &enumeration] {
            for (held, next) in [(kind, &other), (&other, kind)] {
                let said = supertype(held, next).expect("the rule judges the pair");
                let (rule, words) = said.expect_err("no dtype in common");
                assert_eq!(rule, Rule::UnpivotValuesShareADtype);
                assert_eq!(
                    words,
                    format!("failed to determine supertype of {held} and {next}")
                );
            }
        }
    }
    // The tables judge two dtypes none of which is one of the three, and the rule judges nothing of
    // a dtype the walk does not know.
    assert_eq!(supertype(&Dtype::Int64, &Dtype::Date), None);
    assert_eq!(supertype(&Dtype::String, &Dtype::String), None);
    assert_eq!(supertype(&binary, &opaque("Object")), None);
    assert_eq!(supertype(&opaque("Object"), &categorical), None);
}

/// Polars' `coalesce` takes a `Struct` of no field beside any `Struct`, at every depth of a
/// `Struct`, a `List` or an `Array`, and refuses two of other field names there.
#[test]
fn a_struct_of_no_field_takes_the_fields_of_the_other_at_every_depth() {
    let structure = |fields: Vec<(&str, Dtype)>| {
        Dtype::Struct(
            fields
                .into_iter()
                .map(|(name, dtype)| Field::new(name, dtype))
                .collect(),
        )
    };
    let empty = || structure(vec![]);
    let of = |name, dtype| structure(vec![(name, dtype)]);
    let z = || of("z", Dtype::Int64);
    let list = |dtype| Dtype::List(Box::new(dtype));
    let array = |dtype| Dtype::Array(Box::new(dtype), 2);
    for (one, other) in [
        (empty(), z()),
        (of("s", empty()), of("s", z())),
        (of("a", of("s", empty())), of("a", of("s", z()))),
        (of("l", list(empty())), of("l", list(z()))),
        (list(of("s", empty())), list(of("s", z()))),
        (array(of("s", empty())), array(of("s", z()))),
    ] {
        assert_eq!(forbids_update_fields(&one, &other), None, "{one} {other}");
        assert_eq!(forbids_update_fields(&other, &one), None, "{other} {one}");
    }
    for (one, other) in [
        (of("x", Dtype::Int64), z()),
        (of("s", of("x", Dtype::Int64)), of("s", z())),
        (list(of("s", of("x", Dtype::Int64))), list(of("s", z()))),
    ] {
        assert!(
            forbids_update_fields(&one, &other).is_some(),
            "{one} {other}"
        );
    }
}

/// A field of a class alone is written `?`, keeps its class, and is judged by the rules that read a
/// dtype as its class: what holds `Binary`, what a matched schema casts, and what has no supertype
/// with a `Binary`.
#[test]
fn a_field_of_a_class_alone_is_judged_by_its_class() {
    use crate::allowed::rules::{
        forbids_matched_dtype, forbids_receiver_with_options, holds_binary, string_supertype,
    };
    use crate::allowed::spelling::{class_of_unknown_dtype, unknown_dtype_of_class};

    let decimal = unknown_dtype_of_class(Representative::Decimal);
    let binaries = unknown_dtype_of_class(Representative::Array(Inner::Binary));
    let structure = |dtype: &Dtype| Dtype::Struct(vec![Field::new("a", dtype.clone())]);

    assert_eq!(
        class_of_unknown_dtype(&decimal),
        Some(Representative::Decimal)
    );
    assert_eq!(dtype_name(&structure(&decimal)), "Struct(a: ?)");
    assert_eq!(holds_binary(&structure(&decimal)), Some(false));
    assert_eq!(holds_binary(&structure(&binaries)), Some(true));
    let matched = structure(&Representative::Decimal.example_dtype());
    assert_eq!(
        forbids_matched_dtype("s", &structure(&decimal), &matched, false, false),
        None
    );
    assert!(
        string_supertype(Rule::ConcatCastsToTheSupertype, &Dtype::Binary, &decimal)
            .is_some_and(|found| found.is_err())
    );
    // Polars stores a `Datetime` as another dtype, which a linear `interpolate` of an array of
    // structs that hold one does not keep.
    let moments = unknown_dtype_of_class(Representative::Datetime);
    let array = Dtype::Array(Box::new(structure(&moments)), 2);
    assert_eq!(
        forbids_receiver_with_options("Expr.interpolate", &[], &array),
        Some(Rule::ArrayInterpolateKeepsItsDtype)
    );
}
