//! What the values of a condition have in common.

use super::Valued;
use super::categories::Written;
use crate::allowed::Fields;
use dageist_catalog::allowed::{
    Inner, LiteralWithoutDtype, Representative, categorical_of, clash_of, forbids_no_category,
};
use dageist_engine_contract::{Dtype, Rule};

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

/// Whether both are known and the walk shows them to be the same.
pub(super) fn are_shown_as(first: &Option<Fields>, second: &Option<Fields>) -> bool {
    matches!((first, second), (Some(first), Some(second)) if first.are_shown_as(second))
}

/// Whether the values of a condition that are structs, or lists or arrays of structs, are not all
/// of one set of fields that is known.
pub(super) fn structs_of_other_fields(values: &[Valued], structs: &[Option<Fields>]) -> bool {
    let held: Vec<&Option<Fields>> = values
        .iter()
        .zip(structs)
        .filter(|((class, _), _)| class.is_some_and(Representative::holds_a_struct))
        .map(|(_, fields)| fields)
        .collect();
    held.len() > 1 && !held.iter().all(|fields| are_shown_as(held[0], fields))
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

/// One value of a condition that holds categories or a string literal, as
/// [`fold_categories`] reads it.
pub(super) struct Branch<'a> {
    pub(super) class: Option<Representative>,
    pub(super) categories: Option<&'a Dtype>,
    /// Where the value is a string literal, its strings where the document writes them.
    pub(super) literal: Option<&'a Written>,
}

/// What a condition gives: its class, `None` where the walk does not know it, and the categories it
/// holds; or the rule that refuses it, with what it says of the two values.
pub(super) type Gives = Result<(Option<Representative>, Option<Dtype>), (Rule, String)>;

/// What a condition of the values of `branches` gives, where one of them holds categories: its
/// class, `None` where the walk does not know it, and the categories it holds. `None` where no
/// value holds categories, which the classes alone say.
///
/// Polars reads a condition of several values as one of the first value and the condition of the
/// rest, and one that ends without `otherwise` as one of its last value and a null. It casts a
/// string literal to the `Categorical` or `Enum` beside it, but a condition of two literals, or of
/// a literal and a null, gives a `String` that is no literal.
///
/// # Errors
///
/// The rule that refuses the condition: two values of categories that clash, or a string literal
/// that is no category of the `Enum` it is cast to.
pub(super) fn fold_categories(branches: &[Branch<'_>], has_otherwise: bool) -> Option<Gives> {
    if branches.iter().all(|branch| branch.categories.is_none()) {
        return None;
    }
    let mut values = branches.iter().rev().map(|branch| Side {
        class: branch.class,
        categories: branch.categories,
        literal: branch.literal,
    });
    let mut held = if has_otherwise {
        values.next()?
    } else {
        Side::NULL
    };
    for value in values {
        held = match join(value, held) {
            Ok(joined) => joined,
            Err(refused) => return Some(Err(refused)),
        };
    }
    Some(Ok((held.class, held.categories.cloned())))
}

#[derive(Clone, Copy)]
struct Side<'a> {
    class: Option<Representative>,
    categories: Option<&'a Dtype>,
    literal: Option<&'a Written>,
}

impl Side<'_> {
    const NULL: Self = Self {
        class: Some(Representative::Null),
        categories: None,
        literal: None,
    };
}

/// Whether a value of `class` is a `String`, or a list or an array of strings, nested as a
/// categorical value of `other` is.
pub(super) fn is_string_like(class: Option<Representative>, other: Option<Representative>) -> bool {
    matches!(
        (class, other),
        (
            Some(Representative::String),
            Some(Representative::Categorical | Representative::Enum)
        ) | (
            Some(Representative::List(Inner::String)),
            Some(Representative::List(Inner::Categorical | Inner::Enum))
        ) | (
            Some(Representative::Array(Inner::String)),
            Some(Representative::Array(Inner::Categorical | Inner::Enum))
        )
    )
}

fn join<'a>(first: Side<'a>, second: Side<'a>) -> Result<Side<'a>, (Rule, String)> {
    let same = |one: Side<'a>, other: Side<'a>| {
        if one.class == other.class {
            one.class
        } else {
            None
        }
    };
    if let (Some(one), Some(other)) = (first.categories, second.categories) {
        return match clash_of(one, other) {
            Some(clash) => Err(clash),
            None => Ok(Side {
                class: same(first, second),
                categories: Some(one),
                literal: None,
            }),
        };
    }
    for (held, other) in [(first, second), (second, first)] {
        let Some(categories) = held.categories else {
            continue;
        };
        // Polars casts a literal to the categorical beside it where the two are nested alike.
        if let Some(written) = other
            .literal
            .filter(|_| is_string_like(other.class, held.class))
        {
            if let (Some(Dtype::Enum(listed)), Some(written)) =
                (categorical_of(categories), written)
                && let Some(refused) = forbids_no_category(listed, written)
            {
                return Err(refused);
            }
            return Ok(Side {
                class: held.class,
                categories: Some(categories),
                literal: None,
            });
        }
        return Ok(if other.class == Some(Representative::Null) {
            Side {
                literal: None,
                ..held
            }
        } else {
            Side {
                class: is_string_like(other.class, held.class)
                    .then_some(other.class)
                    .flatten(),
                categories: None,
                literal: None,
            }
        });
    }
    let class = match (first.class, second.class) {
        (Some(Representative::Null), other) | (other, Some(Representative::Null)) => other,
        _ => same(first, second),
    };
    Ok(Side {
        class,
        categories: None,
        literal: None,
    })
}
