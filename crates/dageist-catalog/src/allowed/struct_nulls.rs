//! What a run asks of the rule `struct-arithmetic-needs-numbers`, of a step that the walk could
//! not tell, by the dtypes that Polars resolves: the clause on arithmetic of a `Struct` and a
//! null, and a `Struct` bound of `clip`.
//!
//! Beside a null, Polars plans the `Struct` and applies the operator to each field beside a null of
//! the field's dtype, at every depth of `Struct`s. The walk judges that clause by the fields it
//! follows, so both read the condition on a dtype from here.

use dageist_engine_contract::{Dtype, Field, Refusal, Rule};

use super::eligibility::rule_refusal_because;
use super::table::dtype_name;
use crate::Entry;

/// The precision of the `Decimal` that Polars' arithmetic of two gives.
const MOST_PRECISION: usize = 38;

/// The operator of the entry `id` that the clause covers, as its words write it.
#[must_use]
pub fn operator_beside_a_null(id: &str) -> Option<&'static str> {
    Some(match id {
        "Expr.add" => "+",
        "Expr.sub" => "-",
        "Expr.mul" => "*",
        "Expr.truediv" => "/",
        "Expr.floordiv" => "//",
        "Expr.truncdiv" => "trunc_div",
        "Expr.mod" => "%",
        _ => return None,
    })
}

/// Whether the operator of the entry `id` other than `/`, applied to a field of the dtype `dtype`,
/// which is no `Struct`, beside a null of that dtype, gives another dtype than Polars plans, or
/// panics.
#[must_use]
pub fn gives_another_dtype_beside_a_null(id: &str, dtype: &Dtype) -> bool {
    match dtype {
        Dtype::Boolean => id == "Expr.add",
        Dtype::Date | Dtype::Datetime(..) | Dtype::Time => id == "Expr.sub",
        Dtype::Decimal(precision, _) => *precision < MOST_PRECISION,
        Dtype::List(inner) => **inner == Dtype::Boolean,
        Dtype::Array(inner, _) => ends_in_a_boolean_or_a_null(inner),
        _ => false,
    }
}

/// Whether the values inside the `Array`s of `dtype`, which may be none, are `Boolean` or `Null`.
fn ends_in_a_boolean_or_a_null(dtype: &Dtype) -> bool {
    match dtype {
        Dtype::Array(inner, _) => ends_in_a_boolean_or_a_null(inner),
        other => matches!(other, Dtype::Boolean | Dtype::Null),
    }
}

/// Whether `dtype` is an integer, a float or a `Decimal`: `/` of a `Struct` whose fields are all
/// of these gives `Float64` on a table with no rows.
#[must_use]
pub fn is_a_number(dtype: &Dtype) -> bool {
    matches!(
        dtype,
        Dtype::Int8
            | Dtype::Int16
            | Dtype::Int32
            | Dtype::Int64
            | Dtype::Int128
            | Dtype::UInt8
            | Dtype::UInt16
            | Dtype::UInt32
            | Dtype::UInt64
            | Dtype::UInt128
            | Dtype::Float16
            | Dtype::Float32
            | Dtype::Float64
            | Dtype::Decimal(..)
    )
}

/// Refuses the call of `entry`, an operator that puts a null beside a `Struct` of the dtype
/// `held`, which Polars resolves in full, where the clause refuses a field of it.
///
/// # Errors
///
/// `struct-arithmetic-needs-numbers`, with the field.
pub fn rule_forbids_a_struct_beside_a_null(entry: &Entry, held: &Dtype) -> Result<(), Refusal> {
    let id = entry.id().as_str();
    let (Some(symbol), Dtype::Struct(fields)) = (operator_beside_a_null(id), held) else {
        return Ok(());
    };
    let said = if id == "Expr.truediv" {
        fields
            .iter()
            .all(|field| is_a_number(field.dtype()))
            .then(|| " of numeric fields".to_owned())
    } else {
        mistyped_field(id, fields).map(|(path, dtype)| format!(": (field: {path}, dtype: {dtype})"))
    };
    said.map_or(Ok(()), |said| {
        Err(rule_refusal_because(
            Rule::StructArithmeticNeedsNumbers,
            &format!("`{symbol}` of a null and a struct{said}"),
        ))
    })
}

/// Refuses the call of `entry`, `clip`, where the bound given for `parameter` is of the dtype
/// `held`, which Polars resolves, and that is a `Struct`. Polars panics on a `Struct` bound of a
/// numeric value where a row holds one.
///
/// # Errors
///
/// `struct-arithmetic-needs-numbers`, with the parameter and the dtype.
pub fn rule_forbids_a_struct_bound(
    entry: &Entry,
    parameter: &str,
    held: &Dtype,
) -> Result<(), Refusal> {
    if entry.id().as_str() != "Expr.clip" || !matches!(held, Dtype::Struct(_)) {
        return Ok(());
    }
    Err(rule_refusal_because(
        Rule::StructArithmeticNeedsNumbers,
        &format!("`{parameter}` `{}`", dtype_name(held)),
    ))
}

/// The first field of `fields`, or of a `Struct` inside them, whose dtype the operator `id` does
/// not keep beside a null, by its path and dtype.
fn mistyped_field(id: &str, fields: &[Field]) -> Option<(String, String)> {
    fields.iter().find_map(|field| match field.dtype() {
        Dtype::Struct(inner) => mistyped_field(id, inner)
            .map(|(path, dtype)| (format!("{}.{path}", field.name()), dtype)),
        dtype => gives_another_dtype_beside_a_null(id, dtype)
            .then(|| (field.name().to_owned(), dtype_name(dtype))),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(fields: &[(&str, Dtype)]) -> Dtype {
        Dtype::Struct(
            fields
                .iter()
                .map(|(name, dtype)| Field::new(*name, dtype.clone()))
                .collect(),
        )
    }

    fn refused(id: &str, dtype: &Dtype) -> Option<String> {
        let entry = crate::entry(id).expect("an entry");
        rule_forbids_a_struct_beside_a_null(entry, dtype)
            .err()
            .map(|refusal| refusal.reason().to_owned())
    }

    #[test]
    fn a_field_that_an_operator_does_not_keep_beside_a_null_is_refused() {
        let array = |inner| Dtype::Array(Box::new(inner), 1);
        let nested = held(&[("a", held(&[("b", array(array(Dtype::Boolean)))]))]);
        for id in [
            "Expr.add",
            "Expr.sub",
            "Expr.mul",
            "Expr.floordiv",
            "Expr.mod",
        ] {
            let said = refused(id, &nested).expect(id);
            assert!(
                said.contains("(field: a.b, dtype: Array(Array(Boolean, 1), 1))"),
                "{said}"
            );
        }
        assert_eq!(
            refused("Expr.add", &held(&[("a", array(Dtype::Int64))])),
            None
        );
        assert!(refused("Expr.add", &held(&[("d", Dtype::Decimal(10, 2))])).is_some());
        assert_eq!(
            refused("Expr.add", &held(&[("d", Dtype::Decimal(38, 2))])),
            None
        );
        assert_eq!(refused("Expr.sub", &held(&[("f", Dtype::Boolean)])), None);
        assert_eq!(refused("Expr.pow", &nested), None);
        assert_eq!(refused("Expr.add", &Dtype::Boolean), None);
    }

    #[test]
    fn a_struct_is_no_bound_of_clip() {
        let clip = crate::entry("Expr.clip").expect("an entry");
        let add = crate::entry("Expr.add").expect("an entry");
        let bound = held(&[("a", Dtype::Int64)]);
        let said = rule_forbids_a_struct_bound(clip, "lower_bound", &bound)
            .expect_err("a struct bound")
            .reason()
            .to_owned();
        assert!(said.contains("`lower_bound` `Struct"), "{said}");
        assert!(rule_forbids_a_struct_bound(clip, "upper_bound", &Dtype::Int64).is_ok());
        assert!(rule_forbids_a_struct_bound(add, "other", &bound).is_ok());
    }

    #[test]
    fn a_division_takes_no_struct_of_numbers_alone() {
        let numbers = held(&[("a", Dtype::Int64), ("b", Dtype::Decimal(38, 2))]);
        let said = refused("Expr.truediv", &numbers).expect("a struct of numbers");
        assert!(said.contains("of numeric fields"), "{said}");
        assert_eq!(
            refused(
                "Expr.truediv",
                &held(&[("a", Dtype::Int64), ("b", Dtype::Boolean)])
            ),
            None
        );
    }
}
