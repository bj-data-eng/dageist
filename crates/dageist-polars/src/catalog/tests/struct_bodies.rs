//! `struct.eval`, `struct.with_fields` and `field`, built through the catalogue and executed on a
//! table of two rows. The expected values are written here by hand from what Python Polars 2.2.0
//! documents of them: `eval` gives a struct of its items in order, `with_fields` the fields of the
//! struct, each replaced by an item of its name, and then the other items, and each item reads the
//! fields as they came in.

use polars::prelude::{DataFrame, DataType, Expr, IntoColumn, IntoLazy, IntoSeries, col, df, lit};

use crate::catalog::{Argument, Arguments};

use super::build::{expression_arg, function, method, run};

/// The column `s`, a struct of `x` and `y`, and the column `n`.
fn table() -> DataFrame {
    let fields = df!("x" => [1_i64, 2], "y" => [3_i64, 4]).unwrap();
    let s = fields.into_struct("s".into()).into_series().into_column();
    let n = df!("n" => [10_i64, 20]).unwrap();
    DataFrame::new(2, vec![s, n.column("n").unwrap().clone()]).unwrap()
}

/// `field(names)`, as the catalogue builds it.
fn field(names: &[&str]) -> Expr {
    let names = names
        .iter()
        .map(|name| Argument::Field((*name).to_owned()))
        .collect();
    function(
        "polars.field",
        &Arguments::new().with("name", Argument::Many(names)),
    )
    .unwrap()
}

/// The names and the values of the fields of what `entry` gives of `s`, with the item `exprs` and
/// the item `named` under its name.
fn fields_of(entry: &str, exprs: Expr, named: (&str, Expr)) -> Vec<(String, Vec<Option<i64>>)> {
    let pair = (
        Argument::Columns(vec![named.0.to_owned()]),
        expression_arg(named.1),
    );
    let arguments = Arguments::new()
        .with("exprs", Argument::Many(vec![expression_arg(exprs)]))
        .with("named_exprs", Argument::Pairs(vec![pair]));
    let built = method(entry, col("s"), &arguments).unwrap();
    let frame = run(table().lazy().select([built.alias("out")]));
    let out = frame.column("out").unwrap().struct_().unwrap();
    out.fields_as_series()
        .iter()
        .map(|field| {
            let values = field.i64().unwrap().iter().collect();
            (field.name().to_string(), values)
        })
        .collect()
}

fn named(name: &str, values: [i64; 2]) -> (String, Vec<Option<i64>>) {
    (name.to_owned(), values.map(Some).to_vec())
}

#[test]
fn struct_eval_gives_the_items_in_order_and_with_fields_keeps_the_other_fields() {
    // `y` is `x + n`, 11 and 22, and `x` is the `y` that came in, 3 and 4.
    let exprs = || (field(&["x"]) + col("n")).alias("y");
    let renamed = || ("x", field(&["y"]));
    assert_eq!(
        fields_of("Expr.struct.eval", exprs(), renamed()),
        [named("y", [11, 22]), named("x", [3, 4])]
    );
    assert_eq!(
        fields_of("Expr.struct.with_fields", exprs(), renamed()),
        [named("x", [3, 4]), named("y", [11, 22])]
    );
    // A literal is broadcast to each struct, and `field` of several names gives each.
    assert_eq!(
        fields_of(
            "Expr.struct.eval",
            field(&["y", "x"]),
            ("z", lit(7_i64).cast(DataType::Int64))
        ),
        [named("y", [3, 4]), named("x", [1, 2]), named("z", [7, 7])]
    );
}
