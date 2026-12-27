//! What the values of a condition have in common.

use super::Valued;
use crate::allowed::Fields;
use dageist_catalog::allowed::{LiteralWithoutDtype, Representative};

/// Whether the values of a condition that are arrays are not all of one width that is known: Polars
/// gives a list for them, where the tables, which write one width, give an array.
pub(super) fn arrays_of_other_widths(values: &[Valued], widths: &[Option<usize>]) -> bool {
    let arrays: Vec<Option<usize>> = values
        .iter()
        .zip(widths)
        .filter(|((class, _), _)| matches!(class, Some(Representative::Array(_))))
        .map(|(_, width)| *width)
        .collect();
    arrays.len() > 1
        && !arrays
            .iter()
            .all(|width| width.is_some() && *width == arrays[0])
}

/// The widths of the values of a condition that are arrays, as a clause names them: `widths 2 and
/// 3`, a width that is not known said so.
pub(super) fn array_widths(values: &[Valued], widths: &[Option<usize>]) -> String {
    let named: Vec<String> = values
        .iter()
        .zip(widths)
        .filter(|((class, _), _)| matches!(class, Some(Representative::Array(_))))
        .map(|(_, width)| width.map_or_else(|| "not known".to_owned(), |width| width.to_string()))
        .collect();
    match named.split_last() {
        Some((last, rest)) if !rest.is_empty() => {
            format!("widths {} and {last}", rest.join(", "))
        }
        _ => format!("widths {}", named.join(", ")),
    }
}

/// Whether the values of a condition that are structs are not all of one set of fields that is
/// known.
pub(super) fn structs_of_other_fields(values: &[Valued], structs: &[Option<Fields>]) -> bool {
    let held: Vec<&Option<Fields>> = values
        .iter()
        .zip(structs)
        .filter(|((class, _), _)| *class == Some(Representative::Struct))
        .map(|(_, fields)| fields)
        .collect();
    held.len() > 1
        && !held
            .iter()
            .all(|fields| fields.is_some() && **fields == *held[0])
}

/// The class every value of a condition has, when they have the same one. A
/// numeric literal without an explicit dtype adapts to the values beside it
/// that have a dtype, as Polars gives it: an integer to integers and floats it
/// fits, and a float only to floats. Such literals alone, or beside nulls, have
/// the dtype of the literal that Polars gives for them all, which
/// [`literal_of_all`] says.
/// A condition of values of different dtypes has the supertype, which the
/// tables do not give.
pub(super) fn unify(values: &[Valued]) -> Option<Representative> {
    if let Some(literal) = literal_of_all(values) {
        return Some(literal.alone());
    }
    let classes: Option<Vec<(Representative, Option<LiteralWithoutDtype>)>> = values
        .iter()
        .map(|(class, literal)| class.map(|class| (class, *literal)))
        .collect();
    let classes = classes?;
    let (first, _) = *classes.iter().find(|(_, literal)| literal.is_none())?;
    let same = |(class, literal): &(Representative, Option<LiteralWithoutDtype>)| match literal {
        None => *class == first,
        Some(literal) => literal.fits(first),
    };
    classes.iter().all(same).then_some(first)
}

/// The numeric literal without an explicit dtype that the values of a condition are together, where
/// each of `values` is one or a null: the supertype of them all.
pub(super) fn literal_of_all(values: &[Valued]) -> Option<LiteralWithoutDtype> {
    values
        .iter()
        .filter(|(class, _)| *class != Some(Representative::Null))
        .map(|(_, literal)| *literal)
        .collect::<Option<Vec<_>>>()?
        .into_iter()
        .reduce(LiteralWithoutDtype::joined)
}
