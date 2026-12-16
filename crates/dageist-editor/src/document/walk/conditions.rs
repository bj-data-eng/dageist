//! What the values of a condition have in common.

use super::Valued;
use crate::allowed::Fields;
use dageist_catalog::allowed::{Loose, Representative};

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

/// The widths of the values of a condition that are arrays, as a clause names them: `widths 2 and 3`,
/// a width that is not known said so.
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

/// Whether the values of a condition that are structs are not all of one set of fields that is known.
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
/// number typed without a dtype adapts to the values beside it that are typed,
/// as Polars gives it: a whole number to whole numbers and numbers with a
/// fraction it fits, and a number with a fraction only to numbers with a
/// fraction. Among such numbers alone it has no class. A condition of values
/// of different dtypes has the supertype, which the tables do not give.
pub(super) fn unify(values: &[Valued]) -> Option<Representative> {
    let classes: Option<Vec<(Representative, Option<Loose>)>> = values
        .iter()
        .map(|(class, loose)| class.map(|class| (class, *loose)))
        .collect();
    let classes = classes?;
    let first_strict = classes
        .iter()
        .find(|(_, loose)| loose.is_none())
        .map(|(class, _)| *class);
    // Numbers typed without a dtype alone have none to give: Polars cannot resolve them where
    // it runs, in a sort key, for one.
    let first = first_strict?;
    let same = |(class, loose): &(Representative, Option<Loose>)| match loose {
        None => *class == first,
        Some(number) => number.fits(first),
    };
    classes.iter().all(same).then_some(first)
}
