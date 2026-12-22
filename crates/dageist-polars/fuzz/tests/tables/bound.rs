//! The values of the columns that stand for an argument, which bound the count that a sample of
//! the tables asks Polars to draw.

use polars::prelude::{DataType, Series};

use dageist_catalog::allowed::Representative;

use super::sample::{Frames, series};

/// The largest value a column holds, read as a float, and the most elements any list or array of
/// it holds: a column that does not cast to a float holds no numeric value, a list or an array is
/// read by its elements and a struct by its fields.
fn largest_of(series: &Series) -> (f64, usize) {
    use polars::chunked_array::cast::CastOptions;
    use polars::prelude::{AnyValue, ChunkAgg};

    let (mut most, mut elements) = (f64::NEG_INFINITY, 0_usize);
    match series.dtype() {
        DataType::List(_) | DataType::Array(..) => {
            for value in series.iter() {
                if let AnyValue::List(inner) | AnyValue::Array(inner, _) = value {
                    elements = elements.max(inner.len());
                    let (inside, deeper) = largest_of(&inner);
                    most = most.max(inside);
                    elements = elements.max(deeper);
                }
            }
        }
        DataType::Struct(_) => {
            for field in series.struct_().expect("a struct").fields_as_series() {
                let (inside, deeper) = largest_of(&field);
                most = most.max(inside);
                elements = elements.max(deeper);
            }
        }
        _ => {
            if let Ok(floats) = series.cast_with_options(&DataType::Float64, CastOptions::NonStrict)
                && let Some(largest) = floats.f64().expect("floats").max()
            {
                most = largest;
            }
        }
    }
    (most, elements)
}

/// The values of the columns that stand for an argument, as the size of a sample: the tables give
/// a sample the column `b` as `n` or `fraction` where the parameter takes a column, and the literal
/// 1 of a dtype where it reads a scalar, and a sample with replacement draws all its values at
/// once. None of them may make a count above what the grids ask of Polars, which this holds before
/// any sample is catalogued and each time a column of the tables changes. It reads no function of
/// the world of the grids: the tables have a world of their own.
#[test]
fn the_columns_that_stand_for_an_argument_hold_no_value_above_4() {
    for class in Representative::ALL {
        let mut columns = vec![series(class, "b")];
        let frames = Frames::new(class, class, &DataType::Int64);
        for table in [
            &frames.rows,
            &frames.empty,
            &frames.other_rows,
            &frames.other_empty,
        ] {
            columns.extend(
                table
                    .columns()
                    .iter()
                    .map(|column| column.as_materialized_series().clone()),
            );
        }
        for column in &columns {
            let (most, elements) = largest_of(column);
            assert!(
                most <= 4.0,
                "{class}: the column {} holds {most}, a count past 4",
                column.name()
            );
            assert!(
                elements <= 4,
                "{class}: the column {} holds a list of {elements} elements",
                column.name()
            );
        }
    }
    for parameter in ["n", "fraction"] {
        assert!(
            super::generate::SCALAR_ONLY.contains(&("Expr.sample", parameter)),
            "the {parameter} of Expr.sample reads a scalar, and the table gives it the literal 1 \
             of a dtype"
        );
    }
}
