//! The steps that put several tables together, built through the catalogue. The expected values
//! are what Python Polars 2.2.0 gives of `pl.concat` and `pl.union` of the same tables, derived by
//! hand.

use polars::prelude::{
    DataFrame, DataType, DslPlan, Engine, IntoLazy, LazyFrame, MaintainOrderJoin, df,
};

use crate::catalog::{Argument, Arguments};

use super::build::{boolean, choice, integers, many, run, schema, step};

/// Two rows of an integer `k` and a string `v`.
fn first() -> LazyFrame {
    df!("k" => [1_i64, 2], "v" => ["a", "b"])
        .expect("a table")
        .lazy()
}

/// One more row of the same columns.
fn second() -> LazyFrame {
    df!("k" => [3_i64], "v" => ["c"]).expect("a table").lazy()
}

fn tables(others: Vec<LazyFrame>) -> Argument {
    many(others.into_iter().map(Argument::Table).collect())
}

/// `concat` of [`first`] and `others`, with `how`.
fn concatenated(others: Vec<LazyFrame>, how: &str) -> LazyFrame {
    let arguments = Arguments::new()
        .with("items", tables(others))
        .with("how", choice(how));
    step("polars.concat", first(), &arguments).expect("a concat")
}

fn strings(frame: &DataFrame, name: &str) -> Vec<Option<String>> {
    frame
        .column(name)
        .expect("a column")
        .str()
        .expect("strings")
        .iter()
        .map(|value| value.map(str::to_owned))
        .collect()
}

fn floats(frame: &DataFrame, name: &str) -> Vec<Option<f64>> {
    frame
        .column(name)
        .expect("a column")
        .f64()
        .expect("floats")
        .iter()
        .collect()
}

fn some(values: &[&str]) -> Vec<Option<String>> {
    values
        .iter()
        .map(|value| Some((*value).to_owned()))
        .collect()
}

fn column_names(frame: &DataFrame) -> Vec<String> {
    frame
        .get_column_names()
        .into_iter()
        .map(ToString::to_string)
        .collect()
}

#[test]
fn the_vertical_forms_put_the_rows_of_the_tables_below_the_table_of_the_step_in_order() {
    // `pl.concat([lf, b, lf])`: the rows of each table in the order of the list.
    let result = run(concatenated(vec![second(), first()], "vertical"));
    assert_eq!(integers(&result, "k"), [1, 2, 3, 1, 2].map(Some));
    assert_eq!(strings(&result, "v"), some(&["a", "b", "c", "a", "b"]));
    // `vertical_relaxed` casts the two dtypes of `k` to their supertype, `Float64`.
    let half = df!("k" => [2.5_f64], "v" => ["h"]).expect("a table").lazy();
    let result = run(concatenated(vec![half], "vertical_relaxed"));
    assert_eq!(floats(&result, "k"), [1.0, 2.0, 2.5].map(Some));
}

#[test]
fn the_diagonal_forms_match_columns_by_name_and_give_null_for_a_column_a_table_lacks() {
    // `pl.concat([lf, pl.LazyFrame({"x": [7], "v": ["d"]})], how="diagonal")`: the columns of the
    // first table and then `x`.
    let other = df!("x" => [7_i64], "v" => ["d"]).expect("a table").lazy();
    let result = run(concatenated(vec![other], "diagonal"));
    assert_eq!(column_names(&result), ["k", "v", "x"]);
    assert_eq!(integers(&result, "k"), [Some(1), Some(2), None]);
    assert_eq!(strings(&result, "v"), some(&["a", "b", "d"]));
    assert_eq!(integers(&result, "x"), [None, None, Some(7)]);
    // `diagonal_relaxed` also casts `k` to `Float64`.
    let other = df!("x" => [1.5_f64], "k" => [0.5_f64])
        .expect("a table")
        .lazy();
    let result = run(concatenated(vec![other], "diagonal_relaxed"));
    assert_eq!(floats(&result, "k"), [1.0, 2.0, 0.5].map(Some));
    assert_eq!(
        strings(&result, "v"),
        [Some("a".to_owned()), Some("b".to_owned()), None]
    );
}

#[test]
fn a_diagonal_concat_drops_a_table_of_no_columns_with_its_rows() {
    // `pl.concat([a, pl.DataFrame(height=3).lazy()], how="diagonal")` is the two rows of `a`, and
    // two tables of no column keep their rows, 3 and 3.
    let none = || DataFrame::empty_with_height(3).lazy();
    let put_together = |table: LazyFrame, other: LazyFrame, how: &str| {
        let arguments = Arguments::new()
            .with("items", tables(vec![other]))
            .with("how", choice(how));
        run(step("polars.concat", table, &arguments).expect("a concat"))
    };
    for how in ["diagonal", "diagonal_relaxed"] {
        for (table, other) in [(first(), none()), (none(), first())] {
            let result = put_together(table, other, how);
            assert_eq!(integers(&result, "k"), [1, 2].map(Some), "{how}");
        }
        let result = put_together(none(), none(), how);
        assert_eq!((result.height(), result.width()), (6, 0), "{how}");
    }
}

#[test]
fn the_horizontal_forms_put_the_columns_side_by_side() {
    // `pl.concat([lf, pl.LazyFrame({"x": [10, 20]})], how="horizontal")`.
    let other = df!("x" => [10_i64, 20]).expect("a table").lazy();
    let result = run(concatenated(vec![other], "horizontal"));
    assert_eq!(column_names(&result), ["k", "v", "x"]);
    assert_eq!(integers(&result, "x"), [10, 20].map(Some));
    // A table of one row: `horizontal` refuses the other height when it runs, and
    // `horizontal_extend` pads it with a null.
    let short = || df!("x" => [10_i64]).expect("a table").lazy();
    assert!(concatenated(vec![short()], "horizontal").collect().is_err());
    let result = run(concatenated(vec![short()], "horizontal_extend"));
    assert_eq!(integers(&result, "x"), [Some(10), None]);
}

#[test]
fn one_table_is_given_back_whatever_the_options() {
    // Python returns a list of one table as it is, before it reads `how` or `strict`.
    let arguments = Arguments::new()
        .with("items", tables(Vec::new()))
        .with("how", choice("horizontal"))
        .with("strict", boolean(false));
    let result = run(step("polars.concat", first(), &arguments).expect("the table"));
    assert_eq!(integers(&result, "k"), [1, 2].map(Some));
    assert_eq!(schema(first()), schema(result.lazy()));
}

#[test]
fn a_concat_and_a_union_given_no_how_put_the_rows_below_and_take_one_schema() {
    // `pl.concat([lf, other])` and `pl.union([lf, other])` are `vertical`: the rows of `other`
    // below those of `lf`. Python refuses a `k` of another dtype at schema resolution, and
    // other names when it collects the rows.
    for entry in ["polars.concat", "polars.union"] {
        let built = |other: LazyFrame| {
            let arguments = Arguments::new().with("items", tables(vec![other]));
            step(entry, first(), &arguments).expect("a step")
        };
        let mut rows = integers(&run(built(second())), "k");
        rows.sort_unstable();
        assert_eq!(rows, [1, 2, 3].map(Some), "{entry}");
        let floats = df!("k" => [0.5_f64], "v" => ["c"]).expect("a table").lazy();
        assert!(built(floats).collect_schema().is_err(), "{entry}");
        let renamed = df!("x" => [3_i64], "y" => ["c"]).expect("a table").lazy();
        assert!(built(renamed).collect().is_err(), "{entry}");
    }
}

#[test]
fn strict_is_read_as_python_reads_it_of_a_horizontal_form() {
    let other = || df!("x" => [10_i64, 20]).expect("a table").lazy();
    let built = |how: &str, strict: bool| {
        let arguments = Arguments::new()
            .with("items", tables(vec![other()]))
            .with("how", choice(how))
            .with("strict", boolean(strict));
        step("polars.concat", first(), &arguments)
    };
    // Python refuses `strict=False` for `horizontal`, and any `strict` for `horizontal_extend`.
    assert!(built("horizontal", false).is_err());
    assert!(built("horizontal_extend", true).is_err());
    assert!(built("horizontal_extend", false).is_err());
    assert_eq!(
        integers(&run(built("horizontal", true).expect("a warning")), "x"),
        [10, 20].map(Some)
    );
}

/// The frame `lazy` collected by Polars' in-memory engine, which keeps the chunks of a union.
fn in_memory(lazy: LazyFrame) -> DataFrame {
    crate::startup::ensure();
    lazy.collect_with_engine(Engine::InMemory)
        .expect("rows")
        .unwrap_single()
}

#[test]
fn rechunk_and_parallel_are_given_to_polars() {
    let built = |rechunk: bool, parallel: bool, how: &str| {
        let arguments = Arguments::new()
            .with("items", tables(vec![second()]))
            .with("how", choice(how))
            .with("rechunk", boolean(rechunk))
            .with("parallel", boolean(parallel));
        step("polars.concat", first(), &arguments).expect("a concat")
    };
    let chunks = |frame: &DataFrame| {
        frame
            .column("k")
            .expect("a column")
            .as_materialized_series()
            .n_chunks()
    };
    assert_eq!(chunks(&in_memory(built(true, true, "vertical"))), 1);
    assert_eq!(chunks(&in_memory(built(false, true, "vertical"))), 2);
    // `parallel` changes no value: the plan holds it, with the order kept.
    for parallel in [true, false] {
        for how in [
            "vertical",
            "vertical_relaxed",
            "diagonal",
            "diagonal_relaxed",
        ] {
            let DslPlan::Union { args, .. } = built(false, parallel, how).logical_plan else {
                panic!("a union");
            };
            assert_eq!(args.parallel, parallel, "{how}");
            assert!(args.maintain_order, "{how}");
            assert_eq!(args.to_supertypes, how.ends_with("relaxed"), "{how}");
            assert_eq!(args.diagonal, how.starts_with("diagonal"), "{how}");
        }
        for how in ["horizontal", "horizontal_extend"] {
            let DslPlan::HConcat { options, .. } = built(false, parallel, how).logical_plan else {
                panic!("a horizontal concat");
            };
            assert_eq!(options.parallel, parallel, "{how}");
            assert_eq!(options.strict, how == "horizontal", "{how}");
        }
    }
}

#[test]
fn the_supertype_of_a_column_is_the_one_polars_finds_of_all_the_tables() {
    // `Int8`, `Int64` and `UInt64` meet in `Int128`, whichever order they are in.
    let one = |dtype: DataType| {
        df!("k" => [1_i64])
            .expect("a table")
            .lazy()
            .with_columns([polars::prelude::col("k").cast(dtype)])
    };
    let arguments = Arguments::new()
        .with(
            "items",
            tables(vec![one(DataType::Int64), one(DataType::UInt64)]),
        )
        .with("how", choice("vertical_relaxed"));
    let built = step("polars.concat", one(DataType::Int8), &arguments).expect("a concat");
    assert_eq!(schema(built).get("k"), Some(&DataType::Int128));
}

#[test]
fn a_concat_that_polars_cannot_resolve_leaves_its_tables_usable() {
    // Each table has had its schema read, as the table a step is given has: Polars keeps what it
    // read with the plan, and a `concat` shares what the first table keeps, which a schema
    // resolution that fails leaves unusable.
    let resolved = |mut table: LazyFrame| {
        schema(table.clone());
        table.collect_schema().expect("a schema");
        table
    };
    for how in [
        "vertical",
        "vertical_relaxed",
        "horizontal",
        "horizontal_extend",
    ] {
        let table = resolved(first());
        // Another width for the vertical forms, and the column names a second time for the
        // horizontal ones.
        let other = resolved(df!("k" => [1_i64]).expect("a table").lazy());
        let arguments = Arguments::new()
            .with("items", tables(vec![other.clone()]))
            .with("how", choice(how));
        let failed = step("polars.concat", table.clone(), &arguments).expect("a concat");
        assert!(failed.clone().collect_schema().is_err(), "{how}");
        // The next schema read is what fails on a table that was left unusable: a collect alone
        // resolves the plan again, and succeeds once.
        assert_eq!(schema(table.clone()).len(), 2, "{how}");
        assert_eq!(integers(&run(table), "k"), [1, 2].map(Some), "{how}");
        assert_eq!(schema(other.clone()).len(), 1, "{how}");
        assert_eq!(integers(&run(other), "k"), [Some(1)], "{how}");
    }
}

/// A table of the key `k` and a column `name` of its values.
fn keyed(name: &str, keys: &[i64], values: &[i64]) -> LazyFrame {
    df!("k" => keys, name => values).expect("a table").lazy()
}

/// The columns of an aligned `concat` of `tables`, the first of which is the table of the step.
fn aligned_columns(tables_of: &[LazyFrame], how: &str) -> Vec<(String, Vec<Option<i64>>)> {
    let arguments = Arguments::new()
        .with("items", tables(tables_of[1..].to_vec()))
        .with("how", choice(how));
    let built = step("polars.concat", tables_of[0].clone(), &arguments).expect("aligned");
    let result = run(built);
    column_names(&result)
        .into_iter()
        .map(|name| {
            let values = integers(&result, &name);
            (name, values)
        })
        .collect()
}

#[test]
fn the_align_forms_join_the_tables_by_the_columns_every_table_has() {
    // The example of Python's docstring of `concat`: tables of the key `id`, here `k`, with a
    // column each, aligned by it and sorted by it.
    let tables_of = [
        keyed("x", &[1, 2], &[3, 4]),
        keyed("y", &[2, 3], &[5, 6]),
        keyed("z", &[3, 1], &[8, 7]),
    ];
    let columns = |expected: [(&str, &[Option<i64>]); 4]| {
        expected
            .into_iter()
            .map(|(name, values)| (name.to_owned(), values.to_vec()))
            .collect::<Vec<_>>()
    };
    let full = columns([
        ("k", &[Some(1), Some(2), Some(3)]),
        ("x", &[Some(3), Some(4), None]),
        ("y", &[None, Some(5), Some(6)]),
        ("z", &[Some(7), None, Some(8)]),
    ]);
    assert_eq!(aligned_columns(&tables_of, "align"), full);
    assert_eq!(aligned_columns(&tables_of, "align_full"), full);
    assert_eq!(
        aligned_columns(&tables_of, "align_left"),
        columns([
            ("k", &[Some(1), Some(2)]),
            ("x", &[Some(3), Some(4)]),
            ("y", &[None, Some(5)]),
            ("z", &[Some(7), None]),
        ])
    );
    assert_eq!(
        aligned_columns(&tables_of, "align_right"),
        columns([
            ("k", &[Some(1), Some(3)]),
            ("x", &[None, None]),
            ("y", &[None, Some(6)]),
            ("z", &[Some(7), Some(8)]),
        ])
    );
    assert_eq!(
        aligned_columns(&tables_of, "align_inner"),
        columns([("k", &[]), ("x", &[]), ("y", &[]), ("z", &[])])
    );
}

#[test]
fn align_full_and_inner_join_in_a_balanced_tree_and_sort_by_every_common_column() {
    // Five tables of the keys `k` and `l`: the balanced tree joins the first three and then the
    // last two. Each table holds every pair of keys, so that the rows are sorted by `k` and then
    // by `l`, with each column of its own table.
    let table = |name: &str, base: i64| {
        df!(
            "k" => [2_i64, 1, 1],
            "l" => [1_i64, 2, 1],
            name => [base, base + 1, base + 2],
        )
        .expect("a table")
        .lazy()
    };
    let tables_of: Vec<LazyFrame> = ["a", "b", "c", "d", "e"]
        .iter()
        .zip([10_i64, 20, 30, 40, 50])
        .map(|(name, base)| table(name, base))
        .collect();
    for how in ["align", "align_inner", "align_left", "align_right"] {
        let result = aligned_columns(&tables_of, how);
        assert_eq!(result[0].1, [1, 1, 2].map(Some), "{how}");
        assert_eq!(result[1].1, [1, 2, 1].map(Some), "{how}");
        assert_eq!(result[2], ("a".to_owned(), [12, 11, 10].map(Some).to_vec()));
        assert_eq!(result[6], ("e".to_owned(), [52, 51, 50].map(Some).to_vec()));
    }
}

#[test]
fn an_align_of_tables_with_no_column_in_common_is_refused_as_python_refuses_it() {
    let arguments = Arguments::new()
        .with(
            "items",
            tables(vec![df!("x" => [1_i64]).expect("a table").lazy()]),
        )
        .with("how", choice("align"));
    let refused = step("polars.concat", first(), &arguments);
    let Err(error) = refused else {
        panic!("no common column")
    };
    assert!(
        error
            .to_string()
            .contains("requires at least one common column"),
        "{error}"
    );
}

/// How the joins of `plan` pair its tables, as brackets: a table is `t`.
fn pairing(plan: &DslPlan) -> String {
    match plan {
        DslPlan::Join {
            input_left,
            input_right,
            ..
        } => format!("({}{})", pairing(input_left), pairing(input_right)),
        DslPlan::Select { input, .. } | DslPlan::Sort { input, .. } => pairing(input),
        _ => "t".to_owned(),
    }
}

#[test]
fn the_joins_of_an_align_are_paired_as_python_pairs_them() {
    // `reduce_balanced` of four tables pairs the first two and the last two, and of five the
    // first three, two and then one, and the last two. `left` and `right` take one after another.
    let paired = |count: usize, how: &str| {
        let others = (1..count).map(|_| second()).collect();
        pairing(&concatenated(others, how).logical_plan)
    };
    for how in ["align", "align_full", "align_inner"] {
        assert_eq!(paired(4, how), "((tt)(tt))", "{how}");
        assert_eq!(paired(5, how), "(((tt)t)(tt))", "{how}");
    }
    for how in ["align_left", "align_right"] {
        assert_eq!(paired(4, how), "(((tt)t)t)", "{how}");
    }
}

/// The step `polars.union` of [`first`] and `others`, with `how`.
fn united(others: Vec<LazyFrame>, how: &str) -> LazyFrame {
    let arguments = Arguments::new()
        .with("items", tables(others))
        .with("how", choice(how));
    step("polars.union", first(), &arguments).expect("a union")
}

/// The rows of `frame` in the order of the strings of `v`, for a `union` keeps no order.
fn by_v(frame: LazyFrame) -> DataFrame {
    run(frame.sort_by_exprs([polars::prelude::col("v")], Default::default()))
}

#[test]
fn a_union_puts_the_tables_together_as_concat_does_in_no_order() {
    // The rows of `pl.union` of the same tables, sorted by `v`.
    let result = by_v(united(vec![second()], "vertical"));
    assert_eq!(integers(&result, "k"), [1, 2, 3].map(Some));
    assert_eq!(strings(&result, "v"), some(&["a", "b", "c"]));
    let other = df!("x" => [7_i64], "v" => ["d"]).expect("a table").lazy();
    let result = by_v(united(vec![other], "diagonal"));
    assert_eq!(column_names(&result), ["k", "v", "x"]);
    assert_eq!(integers(&result, "x"), [None, None, Some(7)]);
    let half = df!("k" => [2.5_f64], "v" => ["h"]).expect("a table").lazy();
    let result = by_v(united(vec![half], "diagonal_relaxed"));
    assert_eq!(floats(&result, "k"), [1.0, 2.0, 2.5].map(Some));
    let other = df!("x" => [10_i64]).expect("a table").lazy();
    let result = by_v(united(vec![other], "horizontal_extend"));
    assert_eq!(integers(&result, "x"), [Some(10), None]);
    let keys = df!("k" => [2_i64, 3], "w" => [20_i64, 30])
        .expect("a table")
        .lazy();
    let result = by_v(united(vec![keys], "align_inner"));
    assert_eq!(integers(&result, "k"), [Some(2)]);
    assert_eq!(integers(&result, "w"), [Some(20)]);
}

#[test]
fn a_union_asks_polars_for_no_order_and_computes_the_tables_in_parallel() {
    for how in [
        "vertical",
        "vertical_relaxed",
        "diagonal",
        "diagonal_relaxed",
    ] {
        let DslPlan::Union { args, .. } = united(vec![second()], how).logical_plan else {
            panic!("a union");
        };
        assert!(!args.maintain_order, "{how}");
        assert!(args.parallel, "{how}");
        assert!(!args.rechunk, "{how}");
    }
    for how in ["horizontal", "horizontal_extend"] {
        let DslPlan::HConcat { options, .. } = united(vec![second()], how).logical_plan else {
            panic!("a horizontal concat");
        };
        assert!(options.parallel, "{how}");
    }
    // An alignment asks its joins and its sort for no order, where `concat` asks for one.
    let keys = || {
        df!("k" => [2_i64], "w" => [20_i64])
            .expect("a table")
            .lazy()
    };
    for (built, ordered) in [
        (united(vec![keys()], "align"), false),
        (concatenated(vec![keys()], "align"), true),
    ] {
        let DslPlan::Select { input, .. } = built.logical_plan else {
            panic!("a select");
        };
        let DslPlan::Sort {
            input,
            sort_options,
            ..
        } = input.as_ref()
        else {
            panic!("a sort");
        };
        assert_eq!(sort_options.maintain_order, ordered);
        let DslPlan::Join { options, .. } = input.as_ref() else {
            panic!("a join");
        };
        assert_eq!(
            options.args.maintain_order,
            if ordered {
                MaintainOrderJoin::RightLeft
            } else {
                MaintainOrderJoin::None
            }
        );
    }
}
