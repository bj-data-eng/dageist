//! What a parameter holds when it is not given, what it is first set to, and what a
//! new step is given, against Python Polars' own signatures.
//!
//! The expectations are written from the signatures in
//! `vendor/polars/py-polars/src/polars/lazyframe/frame.py` and the first word of each
//! choice's `Literal`: `join(how="inner", suffix="_right", validate="m:m",
//! nulls_equal=False, coalesce=None, maintain_order=None, allow_parallel=True)`,
//! `sort(descending=False)`, and the other `how` words in the order Python lists them.

use crate::catalog::{
    self, Setting, StepFrame, default_setting, start_setting, starts_left_out, step_entry,
};
use dageist_catalog::Entry;
use dageist_engine_contract::{Dtype, Field, Schema, TimeUnit};

fn entry(id: &str) -> &'static Entry {
    dageist_catalog::entry(id).unwrap_or_else(|| panic!("the catalogue has {id}"))
}

fn parameter(entry_id: &str, name: &str) -> &'static dageist_catalog::Parameter {
    entry(entry_id)
        .parameters()
        .iter()
        .find(|parameter| parameter.name() == name)
        .unwrap_or_else(|| panic!("{entry_id} has {name}"))
}

/// The default of `week_mask`: Monday to Friday are business days.
fn working_week() -> Setting {
    Setting::List(
        [true, true, true, true, true, false, false]
            .map(Setting::Boolean)
            .to_vec(),
    )
}

fn word(text: &str) -> Setting {
    Setting::Word(text.to_owned())
}

#[test]
fn a_parameter_holds_when_it_is_not_given_what_polars_gives_it() {
    let cases = [
        // A Boolean, a choice's word, a string and an integer, as Python's signatures write them.
        (
            "LazyFrame.sort",
            "descending",
            Some(Setting::Boolean(false)),
        ),
        (
            "LazyFrame.join",
            "allow_parallel",
            Some(Setting::Boolean(true)),
        ),
        ("LazyFrame.join", "how", Some(word("inner"))),
        ("LazyFrame.join", "validate", Some(word("m:m"))),
        (
            "LazyFrame.join",
            "suffix",
            Some(Setting::String("_right".to_owned())),
        ),
        ("Expr.shift", "n", Some(Setting::Integer(1))),
        // Polars decides where the default is `None`; the others are not given a value or are
        // empty.
        ("LazyFrame.join", "coalesce", None),
        ("LazyFrame.join", "maintain_order", None),
        ("LazyFrame.join", "left_on", None),
        ("LazyFrame.join", "other", None),
        ("LazyFrame.select", "exprs", None),
        ("LazyFrame.rename", "mapping", None),
        // `head(n=5)`, `with_row_index(name='index', offset=0)` and `drop(*columns, strict=True)`.
        ("LazyFrame.head", "n", Some(Setting::Integer(5))),
        ("LazyFrame.limit", "n", Some(Setting::Integer(5))),
        ("LazyFrame.tail", "n", Some(Setting::Integer(5))),
        (
            "LazyFrame.with_row_index",
            "name",
            Some(Setting::String("index".to_owned())),
        ),
        (
            "LazyFrame.with_row_index",
            "offset",
            Some(Setting::Integer(0)),
        ),
        ("LazyFrame.drop", "strict", Some(Setting::Boolean(true))),
        // `slice(offset, length=None)`, `fill_nan(value)` and `drop_nulls(subset=None)`.
        ("LazyFrame.slice", "offset", None),
        ("LazyFrame.slice", "length", None),
        ("LazyFrame.gather_every", "n", None),
        (
            "LazyFrame.gather_every",
            "offset",
            Some(Setting::Integer(0)),
        ),
        ("LazyFrame.fill_nan", "value", None),
        ("LazyFrame.drop_nulls", "subset", None),
        // `is_business_day(week_mask=(True, True, True, True, True, False, False))`.
        ("Expr.dt.is_business_day", "week_mask", Some(working_week())),
    ];
    for (entry_id, name, expected) in cases {
        assert_eq!(
            default_setting(parameter(entry_id, name)),
            expected,
            "{entry_id} {name}"
        );
    }
}

#[test]
fn a_parameter_that_is_added_is_set_to_a_value_that_differs_from_its_default_except_a_week_mask() {
    let cases = [
        // No other week is the likely one, so a week mask is set to its default, written in full.
        ("Expr.dt.is_business_day", "week_mask", working_week()),
        // A Boolean parameter is set to the opposite of its default, and `true` where Polars
        // decides.
        ("LazyFrame.sort", "descending", Setting::Boolean(true)),
        ("LazyFrame.join", "allow_parallel", Setting::Boolean(false)),
        ("LazyFrame.join", "coalesce", Setting::Boolean(true)),
        // A choice is set to the first word that is not the default: `inner` is, and
        // `m:m`, `auto`; where the default is `None`, every word differs.
        ("LazyFrame.join", "how", word("left")),
        ("LazyFrame.join", "validate", word("m:1")),
        ("LazyFrame.join", "build_side", word("prefer_left")),
        ("LazyFrame.join", "maintain_order", word("none")),
        // A list begins with one item to be given, and pairs with no entry.
        (
            "LazyFrame.join",
            "left_on",
            Setting::List(vec![Setting::ToGive]),
        ),
        (
            "LazyFrame.select",
            "exprs",
            Setting::List(vec![Setting::ToGive]),
        ),
        ("LazyFrame.rename", "mapping", Setting::Pairs(Vec::new())),
        // Anything else is still to be given.
        ("LazyFrame.join", "suffix", Setting::ToGive),
        ("Expr.shift", "n", Setting::ToGive),
        ("LazyFrame.join", "other", Setting::ToGive),
        // `drop` takes a list of columns, and its `strict` is set to the opposite of its default.
        ("LazyFrame.drop", "columns", unset_list()),
        ("LazyFrame.drop", "strict", Setting::Boolean(false)),
        ("LazyFrame.slice", "offset", Setting::ToGive),
        ("LazyFrame.fill_nan", "value", Setting::ToGive),
    ];
    for (entry_id, name, expected) in cases {
        assert_eq!(
            start_setting(parameter(entry_id, name)),
            expected,
            "{entry_id} {name}"
        );
    }
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

/// What the step `id` is added with on `columns`, with `tables` connected, by parameter.
fn started(id: &str, columns: &[&str], tables: &[&str]) -> Vec<(&'static str, Setting)> {
    let (columns, tables) = (names(columns), names(tables));
    step_entry(
        entry(id),
        &StepFrame {
            schema: None,
            columns: &columns,
            tables: &tables,
        },
    )
    .unwrap_or_else(|| panic!("{id} is a step"))
    .arguments()
    .to_vec()
}

fn unset_list() -> Setting {
    Setting::List(vec![Setting::ToGive])
}

#[test]
fn a_new_step_is_added_with_what_it_cannot_be_built_without_still_to_be_given() {
    assert_eq!(
        started("LazyFrame.sort", &["a", "b"], &[]),
        [("by", unset_list())]
    );
    // A filter is added with a comparison for equality, `Expr.eq`, of a column and a value that
    // are both still to be given.
    assert_eq!(
        started("LazyFrame.filter", &["a"], &[]),
        [(
            "predicates",
            Setting::List(vec![Setting::Comparison {
                entry: "Expr.eq",
                column: Box::new(Setting::ToGive),
                other: Box::new(Setting::ToGive),
            }])
        )]
    );
    // A remove is added as a filter is, with the rows it takes out to be given the same way.
    assert_eq!(
        started("LazyFrame.remove", &["a"], &[]),
        started("LazyFrame.filter", &["a"], &[])
    );
    assert_eq!(
        started("LazyFrame.rename", &["a"], &[]),
        [("mapping", Setting::Pairs(Vec::new()))]
    );
    // The indices of a gather are still to be given.
    assert_eq!(
        started("LazyFrame.gather", &["a"], &[]),
        [("indices", Setting::ToGive)]
    );
    // The two steps that evaluate their expressions one after another are added as the steps
    // they follow are.
    assert_eq!(
        started("LazyFrame.with_columns_seq", &["a"], &[]),
        started("LazyFrame.with_columns", &["a"], &[])
    );
    assert_eq!(
        started("LazyFrame.select_seq", &["a", "b"], &[]),
        started("LazyFrame.select", &["a", "b"], &[])
    );
    assert_eq!(
        started("LazyFrame.with_columns", &["a"], &[]),
        [(
            "named_exprs",
            Setting::Pairs(vec![(
                Setting::String("new_column".to_owned()),
                Setting::ToGive
            )])
        )]
    );
}

#[test]
fn a_step_that_subsets_or_numbers_a_table_is_added_with_only_what_it_cannot_do_without() {
    // Each of these is complete as Polars executes it with no argument given: five rows, every
    // column of the table looked at, the rows as they are, a count from zero.
    for id in [
        "LazyFrame.drop_nans",
        "LazyFrame.drop_nulls",
        "LazyFrame.first",
        "LazyFrame.head",
        "LazyFrame.interpolate",
        "LazyFrame.last",
        "LazyFrame.limit",
        "LazyFrame.reverse",
        "LazyFrame.tail",
        "LazyFrame.with_row_index",
    ] {
        assert_eq!(started(id, &["a", "b"], &[]), [], "{id}");
    }
    // A slice needs its `offset`, `drop` a column to drop and `fill_nan` the value it fills with.
    assert_eq!(
        started("LazyFrame.slice", &["a"], &[]),
        [("offset", Setting::ToGive)]
    );
    assert_eq!(
        started("LazyFrame.drop", &["a"], &[]),
        [("columns", unset_list())]
    );
    assert_eq!(
        started("LazyFrame.fill_nan", &["a"], &[]),
        [("value", Setting::ToGive)]
    );
    assert_eq!(
        started("LazyFrame.gather_every", &["a"], &[]),
        [("n", Setting::ToGive)]
    );
}

#[test]
fn a_new_select_keeps_every_column_in_the_order_of_the_frame() {
    assert_eq!(
        started(
            "LazyFrame.select",
            &["document_id", "owner", "timestamp"],
            &[]
        ),
        [(
            "exprs",
            Setting::List(vec![
                Setting::Column("document_id".to_owned()),
                Setting::Column("owner".to_owned()),
                Setting::Column("timestamp".to_owned()),
            ])
        )]
    );
    // A frame with no column keeps no column.
    assert_eq!(
        started("LazyFrame.select", &[], &[]),
        [("exprs", Setting::List(Vec::new()))]
    );
}

#[test]
fn a_new_join_takes_the_first_table_and_keeps_the_rows_that_have_no_match() {
    assert_eq!(
        started("LazyFrame.join", &["a"], &["step_names", "step_sla"]),
        [
            ("other", word("step_names")),
            ("left_on", unset_list()),
            ("right_on", unset_list()),
            // Polars' default is `inner`; the first other word of its `how` is `left`.
            ("how", word("left")),
        ]
    );
    // With no table connected, which table is still to be given.
    assert_eq!(
        started("LazyFrame.join", &["a"], &[])[0],
        ("other", Setting::ToGive)
    );
}

#[test]
fn a_new_pivot_takes_the_first_table_for_its_columns_and_the_first_value_of_each_cell() {
    assert_eq!(
        started("LazyFrame.pivot", &["a"], &["step_names"]),
        [
            ("on", Setting::ToGive),
            ("on_columns", word("step_names")),
            ("index", Setting::ToGive),
            ("values", Setting::ToGive),
            ("aggregate_function", Setting::Element("first")),
        ]
    );
    assert_eq!(
        started("LazyFrame.pivot", &["a"], &[])[1],
        ("on_columns", Setting::ToGive)
    );
}

#[test]
fn the_comparison_a_filter_is_added_with_is_an_entry_that_takes_what_it_is_compared_with() {
    let eq = entry("Expr.eq");
    assert!(
        eq.parameters()
            .iter()
            .any(|parameter| parameter.name() == "other")
    );
}

#[test]
fn the_word_a_join_is_added_with_is_a_word_of_how_that_differs_from_its_default() {
    let how = parameter("LazyFrame.join", "how");
    let default = default_setting(how);
    let dageist_catalog::Kind::Choice(words) = how.kind() else {
        panic!("how is a choice");
    };
    let started = started("LazyFrame.join", &["a"], &["t"]);
    let Some((_, Setting::Word(word))) = started.iter().find(|(name, _)| *name == "how") else {
        panic!("a join starts with how");
    };
    assert!(words.contains(&word.as_str()));
    assert_ne!(default, Some(Setting::Word(word.clone())));
}

#[test]
fn a_new_concat_and_union_take_the_first_connected_table_or_none_and_fill_what_is_missing() {
    for id in ["polars.concat", "polars.union"] {
        for (tables, items) in [
            (
                &["lookup", "other"][..],
                vec![Setting::Word("lookup".to_owned())],
            ),
            (&[][..], Vec::new()),
        ] {
            assert_eq!(
                started(id, &["a"], tables),
                [
                    ("items", Setting::List(items)),
                    ("how", Setting::Word("diagonal_relaxed".to_owned())),
                ],
                "{id} {tables:?}"
            );
        }
    }
}

#[test]
fn every_step_of_the_catalogue_can_be_added() {
    // A `StepEntry` that cannot be built, such as one for a parameter the entry lacks, is not
    // given: the steps the catalogue has must each be given one.
    let columns = names(&["a"]);
    let tables = names(&["t"]);
    let frame = StepFrame {
        schema: None,
        columns: &columns,
        tables: &tables,
    };
    for id in [
        "LazyFrame.drop",
        "LazyFrame.drop_nans",
        "LazyFrame.drop_nulls",
        "LazyFrame.fill_nan",
        "LazyFrame.filter",
        "LazyFrame.first",
        "LazyFrame.gather",
        "LazyFrame.gather_every",
        "LazyFrame.head",
        "LazyFrame.join",
        "LazyFrame.last",
        "LazyFrame.limit",
        "LazyFrame.match_to_schema",
        "LazyFrame.merge_sorted",
        "LazyFrame.pivot",
        "LazyFrame.remove",
        "LazyFrame.rename",
        "LazyFrame.reverse",
        "LazyFrame.select",
        "LazyFrame.select_seq",
        "LazyFrame.set_sorted",
        "LazyFrame.slice",
        "LazyFrame.sort",
        "LazyFrame.tail",
        "LazyFrame.update",
        "LazyFrame.with_columns",
        "LazyFrame.with_columns_seq",
        "LazyFrame.with_row_index",
    ] {
        assert!(step_entry(entry(id), &frame).is_some(), "{id} has no start");
    }
}

#[test]
fn what_is_not_a_step_cannot_be_added_as_one() {
    let frame = StepFrame {
        schema: None,
        columns: &[],
        tables: &[],
    };
    for id in ["Expr.shift", "polars.col", "When.then"] {
        assert_eq!(step_entry(entry(id), &frame), None, "{id}");
    }
}

#[test]
fn a_new_group_by_is_added_with_the_call_that_finishes_it_and_every_group_by_call_can_be_added() {
    let columns = names(&["a", "b"]);
    let frame = StepFrame {
        schema: None,
        columns: &columns,
        tables: &[],
    };
    let entry = dageist_catalog::entry("LazyFrame.group_by").expect("an entry");
    let added = step_entry(entry, &frame).expect("a step that starts");
    // One key still to be given, and an aggregation of one new column still to be given.
    assert_eq!(
        added.arguments(),
        [("by", Setting::List(vec![Setting::ToGive]))]
    );
    let [finishing] = added.methods() else {
        panic!("one call that finishes the grouping")
    };
    assert_eq!(finishing.entry(), "LazyGroupBy.agg");
    assert_eq!(
        finishing.arguments(),
        [(
            "named_aggs",
            Setting::Pairs(vec![(
                Setting::String("new_column".to_owned()),
                Setting::ToGive
            )])
        )]
    );
    // Any other step that does not group is added with no call after its own.
    for other in dageist_catalog::entries() {
        if other.kind() != dageist_catalog::EntryKind::Grouping
            && let Some(added) = step_entry(other, &frame)
        {
            assert!(added.methods().is_empty(), "{}", other.id().as_str());
        }
    }
    // Every call of a group by is added with parameters it has, and no other entry has a
    // `MethodStart`.
    for entry in dageist_catalog::entries() {
        let started = catalog::start_method(entry);
        assert_eq!(
            started.is_some(),
            entry.applies() == dageist_catalog::Applies::Grouped,
            "{}",
            entry.id().as_str()
        );
        for (name, _) in started.iter().flat_map(|started| started.arguments()) {
            assert!(
                entry
                    .parameters()
                    .iter()
                    .any(|parameter| parameter.name() == *name),
                "{} has no parameter {name}",
                entry.id().as_str()
            );
        }
    }
    // A quantile is added with the median, as it cannot be built without a `quantile` to take.
    let quantile =
        catalog::start_method(dageist_catalog::entry("LazyGroupBy.quantile").expect("an entry"))
            .expect("a call that starts");
    assert_eq!(quantile.arguments(), [("quantile", Setting::Float(0.5))]);
}

#[test]
fn a_new_group_by_dynamic_is_added_with_its_index_and_every_to_be_given_and_an_aggregation() {
    let columns = names(&["a", "b"]);
    let frame = StepFrame {
        schema: None,
        columns: &columns,
        tables: &[],
    };
    let entry = dageist_catalog::entry("LazyFrame.group_by_dynamic").expect("an entry");
    let added = step_entry(entry, &frame).expect("a step that starts");
    assert_eq!(
        added.arguments(),
        [
            ("index_column", Setting::ToGive),
            ("every", Setting::ToGive)
        ]
    );
    let [finishing] = added.methods() else {
        panic!("one call that finishes the grouping")
    };
    assert_eq!(finishing.entry(), "LazyGroupBy.agg");
}

#[test]
fn a_new_rolling_is_added_with_its_index_and_period_to_be_given_and_an_aggregation() {
    let columns = names(&["a", "b"]);
    let frame = StepFrame {
        schema: None,
        columns: &columns,
        tables: &[],
    };
    let entry = dageist_catalog::entry("LazyFrame.rolling").expect("an entry");
    let added = step_entry(entry, &frame).expect("a step that starts");
    assert_eq!(
        added.arguments(),
        [
            ("index_column", Setting::ToGive),
            ("period", Setting::ToGive)
        ]
    );
    let [finishing] = added.methods() else {
        panic!("one call that finishes the grouping")
    };
    assert_eq!(finishing.entry(), "LazyGroupBy.agg");
}

#[test]
fn every_argument_a_new_step_is_added_with_is_a_parameter_of_its_entry() {
    let columns = names(&["a", "b"]);
    let tables = names(&["t"]);
    let frame = StepFrame {
        schema: None,
        columns: &columns,
        tables: &tables,
    };
    let steps: Vec<_> = dageist_catalog::entries()
        .iter()
        .filter_map(|entry| step_entry(entry, &frame).map(|added| (entry, added)))
        .collect();
    // The fifty-six steps of the catalogue.
    assert_eq!(steps.len(), 56);
    for (entry, added) in steps {
        for (name, _) in added.arguments() {
            assert!(
                entry
                    .parameters()
                    .iter()
                    .any(|parameter| parameter.name() == *name),
                "{} has no parameter {name}",
                entry.id().as_str()
            );
        }
        // The method the pivot's cells hold is an entry that stands in an expression.
        if let Some(Setting::Element(method)) = added.argument("aggregate_function") {
            assert!(dageist_catalog::entry(&format!("Expr.{method}")).is_some());
        }
    }
}

#[test]
fn a_method_is_added_without_a_first_expression_a_step_need_not_give_and_python_leaves_to_none() {
    // `strip_chars(characters=None)` and its two sides: Python leaves them out, and the method is
    // complete as it is added.
    for (id, name) in [
        ("Expr.str.strip_chars", "characters"),
        ("Expr.str.strip_chars_start", "characters"),
        ("Expr.str.strip_chars_end", "characters"),
    ] {
        assert!(starts_left_out(parameter(id, name)), "{id} {name}");
    }
}

#[test]
fn a_parameter_that_must_be_given_or_has_a_value_by_default_is_not_left_out_when_it_is_added() {
    for (id, name, why) in [
        // Python requires it.
        ("Expr.str.head", "n", "required"),
        ("Expr.add", "other", "required"),
        // A step always gives one of the bounds and a fill's value.
        ("Expr.clip", "lower_bound", "needed"),
        ("Expr.fill_null", "value", "needed"),
        // It has a value by default, which the method is added with.
        ("Expr.shift", "n", "a default of 1"),
        // It is a Boolean, a choice or a numeric value, not an expression.
        ("Expr.is_between", "closed", "a choice"),
        ("Expr.round", "decimals", "an integer"),
        // `over` needs a key or an order, and the key is the one still to be given.
        (
            "Expr.over",
            "partition_by",
            "a list with no key in it is no window",
        ),
        // It is a list that Python leaves empty, which is not `None`.
        ("Expr.and_", "others", "an empty list"),
        // A pattern is entered as a string literal, and a method that searches for one has no
        // pattern until it is.
        (
            "Expr.str.contains",
            "pattern",
            "required, and no expression",
        ),
        ("Expr.str.extract", "pattern", "required, and no expression"),
        ("Expr.str.replace", "value", "required"),
    ] {
        assert!(!starts_left_out(parameter(id, name)), "{id} {name}: {why}");
    }
}

#[test]
fn the_first_parameter_a_method_is_added_without_is_named_by_the_allowed_module() {
    use crate::allowed::left_out_at_start;
    assert_eq!(
        left_out_at_start(entry("Expr.str.strip_chars")),
        Some("characters")
    );
    // `over` is added with a key still to be given: it has no window without a key or an order.
    assert_eq!(left_out_at_start(entry("Expr.over")), None);
    // A later parameter that is optional is an option, which is given once it is added.
    assert_eq!(left_out_at_start(entry("Expr.shift")), None);
    assert_eq!(left_out_at_start(entry("Expr.str.slice")), None);
    assert_eq!(left_out_at_start(entry("Expr.str.to_uppercase")), None);
    // A method whose first parameter is a pattern is added without one given: it is to be entered.
    assert_eq!(left_out_at_start(entry("Expr.str.contains")), None);
    assert_eq!(left_out_at_start(entry("Expr.str.extract_groups")), None);
    assert_eq!(
        start_setting(parameter("Expr.str.contains", "pattern")),
        Setting::ToGive
    );
}

#[test]
fn a_new_match_to_schema_is_added_with_the_columns_and_dtypes_of_its_table() {
    let columns = names(&["a", "b", "c"]);
    let table = Schema::try_from_columns(vec![
        Field::new("a", Dtype::Int64),
        Field::new("b", Dtype::Struct(vec![Field::new("x", Dtype::Int64)])),
        Field::new(
            "c",
            Dtype::Datetime(TimeUnit::Milliseconds, Some("Europe/Berlin".to_owned())),
        ),
    ])
    .expect("names that differ");
    let entry = entry("LazyFrame.match_to_schema");
    let added = |schema: Option<&Schema>| {
        step_entry(
            entry,
            &StepFrame {
                columns: &columns,
                schema,
                tables: &[],
            },
        )
        .expect("a step that starts")
    };
    let pair = |name: &str, dtype: &str| {
        (
            Setting::Word(name.to_owned()),
            Setting::Word(dtype.to_owned()),
        )
    };
    // A column of a `Struct`, which a step document has no word for, is left out.
    assert_eq!(
        added(Some(&table)).arguments(),
        [(
            "schema",
            Setting::Pairs(vec![
                pair("a", "Int64"),
                pair("c", "Datetime(time_unit='ms', time_zone='Europe/Berlin')"),
            ])
        )]
    );
    assert_eq!(
        added(None).arguments(),
        [("schema", Setting::Pairs(Vec::new()))]
    );
    assert!(catalog::starts_from_the_schema("LazyFrame.match_to_schema"));
    assert!(!catalog::starts_from_the_schema("LazyFrame.cast"));
}
