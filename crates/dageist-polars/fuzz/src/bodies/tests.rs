use std::collections::BTreeSet;

use dageist_catalog::{Counting, entries, entry};
use polars::prelude::df;
use serde_json::{Value, json};

use super::*;
use crate::doc::{boolean, column, columns, integer, integer_literal, many};

/// The entries that [`growth`] names, each with arguments under which it makes a column or a list
/// longer, or gives no count.
fn named_by_growth() -> Vec<(&'static str, Value)> {
    let several = json!({ "name": columns(&["a", "b"]) });
    let both = json!({ "columns": columns(&["a", "b"]) });
    let followed = json!({ "other": column("a") });
    let side_by_side = json!({ "exprs": column("a"), "more_exprs": many(vec![column("b")]) });
    let sampled = json!({ "n": integer_literal(10), "with_replacement": boolean(true) });
    let upward = json!({ "start": integer_literal(0), "end": integer_literal(10) });
    let mut named = vec![
        ("Expr.repeat_by", json!({ "by": integer_literal(10) })),
        (
            "polars.lit",
            json!({ "value": { "list": [integer(1), integer(2)] } }),
        ),
        ("polars.col", several),
        ("polars.all", json!({})),
        ("polars.exclude", json!({})),
        ("polars.nth", json!({})),
        ("polars.first", both.clone()),
        ("polars.last", both),
        ("Expr.hist", json!({ "bin_count": integer(10) })),
        ("Expr.reshape", json!({})),
        ("Expr.extend_constant", json!({ "n": integer_literal(9) })),
        ("Expr.sample", sampled.clone()),
        ("Expr.list.sample", sampled),
        ("Expr.explode", json!({})),
        ("Expr.list.explode", json!({})),
        ("Expr.arr.explode", json!({})),
        ("Expr.append", followed.clone()),
        ("Expr.list.concat", followed.clone()),
        ("Expr.list.set_symmetric_difference", followed.clone()),
        ("Expr.list.set_union", followed),
        ("polars.concat_arr", side_by_side.clone()),
        ("polars.concat_list", side_by_side.clone()),
        ("polars.list", side_by_side),
        ("polars.int_range", upward.clone()),
        ("polars.int_ranges", upward),
    ];
    // A range or a repeat of one value given nothing is one that cannot be counted, and so is each
    // of what makes a list from a string or a binary.
    for entry in [
        "Expr.bin.find_many",
        "Expr.str.extract_all",
        "Expr.str.extract_many",
        "Expr.str.find_many",
        "Expr.str.json_decode",
        "Expr.str.split",
        "polars.date_range",
        "polars.date_ranges",
        "polars.datetime_range",
        "polars.datetime_ranges",
        "polars.linear_space",
        "polars.linear_spaces",
        "polars.ones",
        "polars.repeat",
        "polars.time_range",
        "polars.time_ranges",
        "polars.zeros",
    ] {
        named.push((entry, json!({})));
    }
    named
}

/// The entries that make no column and no list longer than what they read holds, by why. The
/// growth of their arguments is counted with their own.
const NOTHING_LONGER: [(&str, &[&str]); 6] = [
    (
        "gives as many values, in each list too, as it and its arguments hold",
        &[
            "Expr.add",
            "Expr.arr.reverse",
            "Expr.arr.shift",
            "Expr.arr.sort",
            "Expr.arr.to_list",
            "Expr.clip",
            "Expr.cum_max",
            "Expr.cum_min",
            "Expr.diff",
            "Expr.dt.add_business_days",
            "Expr.dt.replace",
            "Expr.fill_nan",
            "Expr.fill_null",
            "Expr.floordiv",
            "Expr.list.diff",
            "Expr.list.reverse",
            "Expr.list.shift",
            "Expr.list.sort",
            "Expr.list.to_array",
            "Expr.mod",
            "Expr.mul",
            "Expr.pct_change",
            "Expr.replace",
            "Expr.replace_strict",
            "Expr.reverse",
            "Expr.shift",
            "Expr.sub",
            "Expr.to_physical",
            "Expr.truediv",
            "Expr.truncdiv",
            "polars.arctan2",
            "polars.coalesce",
            "polars.max_horizontal",
            "polars.min_horizontal",
            "polars.sum_horizontal",
        ],
    ),
    (
        "keeps some of what it is given",
        &[
            "Expr.approx_quantile",
            "Expr.arg_true",
            "Expr.arg_unique",
            "Expr.arr.get",
            "Expr.arr.head",
            "Expr.arr.slice",
            "Expr.arr.tail",
            "Expr.arr.unique",
            "Expr.bottom_k",
            "Expr.bottom_k_by",
            "Expr.filter",
            "Expr.gather_every",
            "Expr.head",
            "Expr.limit",
            "Expr.list.drop_nulls",
            "Expr.list.gather_every",
            "Expr.list.get",
            "Expr.list.head",
            "Expr.list.set_difference",
            "Expr.list.set_intersection",
            "Expr.list.slice",
            "Expr.list.tail",
            "Expr.list.unique",
            "Expr.mode",
            "Expr.rle",
            "Expr.slice",
            "Expr.tail",
            "Expr.top_k",
            "Expr.top_k_by",
            "Expr.unique",
            "Expr.unique_counts",
            "Expr.value_counts",
            "polars.arg_where",
        ],
    ),
    (
        "gives one value for each index or element that its argument holds",
        &["Expr.gather", "Expr.list.gather", "Expr.search_sorted"],
    ),
    (
        "puts the values of a group, a window or the column in one list, no more than the column \
         holds",
        &["Expr.implode", "Expr.rolling"],
    ),
    (
        "gives of each sub-list or sub-array what its body gives of it, which the calls in the body \
         make, or some of its values",
        &[
            "Expr.arr.agg",
            "Expr.arr.eval",
            "Expr.list.agg",
            "Expr.list.eval",
            "Expr.list.filter",
        ],
    ),
    (
        "gives strings or binaries, whose characters and bytes are no values",
        &[
            "Expr.arr.join",
            "Expr.bin.head",
            "Expr.bin.slice",
            "Expr.bin.tail",
            "Expr.list.join",
            "Expr.str.head",
            "Expr.str.pad_end",
            "Expr.str.pad_start",
            "Expr.str.replace",
            "Expr.str.replace_all",
            "Expr.str.replace_many",
            "Expr.str.slice",
            "Expr.str.tail",
            "Expr.str.zfill",
        ],
    ),
];

/// Whether the committed tables of the dtypes say that `entry` can give a list or an array: a
/// result that is one, or that is the dtype of an input of a row that takes one.
fn gives_a_list(entry: &str) -> bool {
    let tables = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../api/catalogue/dtypes");
    let listed = |text: &str| text.contains("List(") || text.contains("Array(");
    std::fs::read_to_string(format!("{tables}/{entry}.txt")).is_ok_and(|text| {
        text.lines()
            .filter_map(|line| line.rsplit_once("| allowed"))
            .any(|(inputs, result)| listed(result) || (result.contains('{') && listed(inputs)))
    })
}

fn listed_as_nothing_longer() -> BTreeSet<&'static str> {
    NOTHING_LONGER
        .iter()
        .flat_map(|(_, entries)| entries.iter().copied())
        .collect()
}

#[test]
fn each_entry_that_can_give_a_count_or_a_list_is_decided_on() {
    let named: BTreeSet<&str> = named_by_growth().iter().map(|(entry, _)| *entry).collect();
    let nothing = listed_as_nothing_longer();
    assert!(named.is_disjoint(&nothing));
    for name in named.union(&nothing) {
        assert!(entry(name).is_some(), "{name} is not catalogued");
    }
    // The tables are read: `implode` gives a list.
    assert!(gives_a_list("Expr.implode"));
    let undecided: Vec<&str> = entries()
        .iter()
        .filter(|entry| {
            let dropping = [("null_behavior", "drop")];
            Counting::of(entry, &[]).is_some()
                || Counting::of(entry, &dropping).is_some()
                || gives_a_list(entry.id().as_str())
        })
        .map(|entry| entry.id().as_str())
        .filter(|name| !named.contains(name) && !nothing.contains(name))
        .collect();
    assert!(
        undecided.is_empty(),
        "name each in `growth`, or list why it makes nothing longer: {undecided:?}"
    );
}

#[test]
fn growth_names_the_entries_that_are_said_to_be_named_and_no_other_of_those_listed() {
    let table = df!("a" => [1_i64, 2, 3], "b" => [1_i64, 2, 3]).expect("a table");
    let frames = [&table];
    let tables = Tables::of(&frames, &[]);
    for (entry, arguments) in named_by_growth() {
        assert_ne!(growth(entry, &arguments, &tables), Some(1), "{entry}");
    }
    for entry in listed_as_nothing_longer() {
        assert_eq!(growth(entry, &json!({}), &tables), Some(1), "{entry}");
    }
}
