//! What the categories of a `Categorical` and an `Enum` decide of a call, which the tables do not
//! say: they were measured on one set of categories of each class, with the values of a column.

use dageist_engine_contract::{Dtype, EnumCategories, Rule};

use super::dtype::categorical_of;
use crate::{Entry, Role};

/// The first two `Categorical` or `Enum` dtypes of other categories that `one` and `other` hold at
/// one place: inside a `List` or an `Array` of either, or in a field of one name of two `Struct`s.
fn clashing<'a>(one: &'a Dtype, other: &'a Dtype) -> Option<(&'a Dtype, &'a Dtype)> {
    let found = match (one, other) {
        (Dtype::Struct(one), Dtype::Struct(other)) => {
            return one.iter().find_map(|field| {
                let held = other.iter().find(|held| held.name() == field.name())?;
                clashing(field.dtype(), held.dtype())
            });
        }
        (Dtype::List(one) | Dtype::Array(one, _), _) => return clashing(one, other),
        (_, Dtype::List(other) | Dtype::Array(other, _)) => return clashing(one, other),
        (Dtype::Categorical(first), Dtype::Categorical(second)) => first != second,
        (Dtype::Enum(first), Dtype::Enum(second)) => first != second,
        (Dtype::Categorical(_), Dtype::Enum(_)) | (Dtype::Enum(_), Dtype::Categorical(_)) => true,
        _ => false,
    };
    found.then_some((one, other))
}

/// Whether `one` and `other` hold `Categorical` or `Enum` dtypes of other categories at one place:
/// inside a `List` or an `Array` of either, or in a field of one name of two `Struct`s. Polars
/// finds no supertype of them and compares no value of one with a value of the other.
#[must_use]
pub fn categories_clash(one: &Dtype, other: &Dtype) -> bool {
    clashing(one, other).is_some()
}

/// The first of `dtypes`, taken in the order in which Polars puts them in one dtype, whose
/// categories clash with those of the supertype of the ones before it, with its place and the rule
/// that refuses it. Polars finds the supertype of one value after another, and that of a
/// `Categorical` or an `Enum` and a `String` is a `String`, which holds no categories.
#[must_use]
pub fn clash_in_order<'a>(
    dtypes: impl IntoIterator<Item = &'a Dtype>,
) -> Option<(usize, (Rule, String))> {
    let mut dtypes = dtypes.into_iter().enumerate();
    let (_, mut held) = dtypes.next()?;
    for (at, next) in dtypes {
        if let Some(clash) = clash_of(held, next) {
            return Some((at, clash));
        }
        // What the next value gives the supertype of: a `String` in place of categories, and
        // anything in place of nulls.
        if *held == Dtype::Null
            || (*next != Dtype::Null
                && categorical_of(held).is_some()
                && categorical_of(next).is_none())
        {
            held = next;
        }
    }
    None
}

/// The words of the clash of the two dtypes `one` and `other`, which the rule
/// `categories-are-the-same` says.
#[must_use]
pub fn clash_of(one: &Dtype, other: &Dtype) -> Option<(Rule, String)> {
    let (one, other) = clashing(one, other)?;
    Some((Rule::CategoriesAreTheSame, difference_words(one, other)))
}

/// What differs of two `Categorical` or `Enum` dtypes, as a refusal says it: each by what tells it
/// apart, and what differs where both are named the same.
fn difference_words(one: &Dtype, other: &Dtype) -> String {
    let (said, also) = (categories_words(one), categories_words(other));
    if said != also {
        return format!("{said} and {also}");
    }
    match (one, other) {
        (Dtype::Enum(one), Dtype::Enum(other)) => {
            let sorted = |categories: &EnumCategories| {
                let mut listed = categories.listed()?.to_vec();
                listed.sort_unstable();
                Some(listed)
            };
            let differ = match (sorted(one), sorted(other)) {
                (Some(one), Some(other)) if one == other => "the same categories in another order",
                (Some(_), Some(_)) => "other categories",
                _ => "other categories or the same in another order",
            };
            format!("two `Enum`s of {} categories, of {differ}", one.count())
        }
        _ => format!("{said} and {also} of another namespace or physical dtype"),
    }
}

/// The `Categorical` or `Enum` `dtype` as a refusal names it, by what tells it apart.
fn categories_words(dtype: &Dtype) -> String {
    match dtype {
        Dtype::Categorical(categories) if categories.is_global() => "`Categorical`".to_owned(),
        Dtype::Categorical(categories) => {
            format!("`Categorical` of the categories `{}`", categories.name())
        }
        Dtype::Enum(categories) => format!(
            "`Enum` of {}",
            match categories.walked() {
                Some(listed) if listed.len() <= 3 => format!("`{listed:?}`"),
                _ => format!("{} categories", categories.count()),
            }
        ),
        other => format!("`{other}`"),
    }
}

/// Whether Polars puts the values of the parameter `parameter` of `entry` in one dtype with the
/// values the call follows, compares them with those, or looks one up in the other, so that it
/// needs their categories to be the same.
///
/// `replace` and `replace_strict` cast `old`, and `replace` casts `new`, to the dtype of the value
/// they follow, and `extend_constant` casts its value: what they take of them is a matter of the
/// values, not of the categories. `replace_strict` gives the dtype of `new` and `default`, which
/// [`combines_among_themselves`] holds to each other.
#[must_use]
pub fn combines_with_the_receiver(entry: &Entry, parameter: &str) -> bool {
    match (entry.id().as_str(), parameter) {
        ("Expr.replace" | "Expr.replace_strict" | "Expr.extend_constant", _) => false,
        ("Expr.is_in", "other") | ("Expr.search_sorted", "element") => true,
        _ => entry.parameters().iter().any(|held| {
            held.name() == parameter
                && matches!(
                    held.role(),
                    Role::Operand
                        | Role::Filler
                        | Role::Element
                        | Role::Member
                        | Role::Peer
                        | Role::Divisor
                        | Role::RoundedDivisor
                        | Role::Exponent
                        | Role::Base
                        | Role::Bound
                )
        }),
    }
}

/// Whether Polars puts the expressions of the root function `entry` in one dtype with each other,
/// so that it needs their categories to be the same. `concat_str` and `format` cast each to
/// `String`, and `struct` keeps each as a field.
#[must_use]
pub fn combines_among_themselves(entry: &str) -> bool {
    // A correlation and a covariance put their two expressions in one dtype, and a sum and a mean
    // of the values of each row theirs, which the tables refuse of categorical values but for
    // `corr` with `method="spearman"`; a `Struct` of them is refused for its fields.
    matches!(
        entry,
        "polars.corr" | "polars.cov" | "polars.sum_horizontal" | "polars.mean_horizontal"
    ) || gives_the_dtype_of_its_values(entry)
}

/// Whether the root function `entry` gives a value of the supertype of its expressions, or a list
/// or an array of it, so that the categories of what it gives are those of its expressions.
#[must_use]
pub fn gives_the_dtype_of_its_values(entry: &str) -> bool {
    matches!(
        entry,
        "polars.coalesce"
            | "polars.concat_arr"
            | "polars.concat_list"
            | "polars.list"
            | "polars.max_horizontal"
            | "polars.min_horizontal"
    )
}

/// The parameters of the method `entry` whose values Polars puts in one dtype with the value the
/// method follows and gives in its place, so that the categories of what it gives are theirs where
/// that value holds none, as a column of the dtype `Null` does. Every other method that gives a
/// `Categorical` or an `Enum` gives the categories of the value it follows, but for those that are
/// given the dtype they give, those that read a field of a `Struct`, and `replace_strict`, which
/// gives the supertype of `new` and `default`.
#[must_use]
pub fn gives_the_values_of(entry: &str) -> &'static [&'static str] {
    match entry {
        "Expr.fill_nan" | "Expr.fill_null" => &["value"],
        "Expr.shift" => &["fill_value"],
        "Expr.append" | "Expr.list.concat" => &["other"],
        _ => &[],
    }
}

/// Whether Polars casts a string literal in the parameter `parameter` of `entry`, or that the
/// method follows, to the `Enum` beside it, so that it needs to be one of its categories.
/// `==`, `!=` and `is_in` compare any string, and `fill_null` and `coalesce` take no string
/// literal at all, as [`fills_with_a_string`] says.
#[must_use]
pub fn casts_a_literal_to_the_enum(entry: &str, parameter: &str) -> bool {
    matches!(
        (entry, parameter),
        ("Expr.lt" | "Expr.le" | "Expr.gt" | "Expr.ge", "other")
            | ("Expr.is_between", "lower_bound" | "upper_bound")
            | ("Expr.replace", "old" | "new")
            | ("Expr.replace_strict", "old")
            | ("Expr.index_of", "element")
            | ("Expr.shift", "fill_value")
            | ("Expr.extend_constant", "value")
            | (
                "Expr.list.set_union" | "Expr.list.set_symmetric_difference",
                "other"
            )
    )
}

/// Whether the parameter `parameter` of `entry` fills the values the call leaves or finds, where
/// Polars plans another dtype than the `Enum` it gives of a string literal: `fill_null` and
/// `coalesce`, and `shift` of a `List` or an `Array` of an `Enum` filled with a list of strings,
/// which `shift_of_a_list` says it is.
#[must_use]
pub fn fills_with_a_string(entry: &str, parameter: &str, shift_of_a_list: bool) -> bool {
    matches!(
        (entry, parameter),
        ("Expr.fill_null", "value") | ("polars.coalesce", _)
    ) || (shift_of_a_list && entry == "Expr.shift" && parameter == "fill_value")
}

/// The rule that forbids the string literal that holds the strings `written` beside an `Enum` of
/// the categories `categories`, where one of them is no category. `None` where the walk carries no
/// categories to read it by.
#[must_use]
pub fn forbids_no_category(
    categories: &EnumCategories,
    written: &[String],
) -> Option<(Rule, String)> {
    let listed = categories.walked()?;
    let held = written.iter().find(|string| !listed.contains(string))?;
    Some((
        Rule::EnumLiteralIsACategory,
        format!("`{held:?}` is not a category of the `Enum`"),
    ))
}

#[cfg(test)]
mod tests {
    use super::super::dtype::holds_categories;
    use super::{categories_clash, clash_of, forbids_no_category};
    use dageist_engine_contract::{
        CategoricalPhysical, Categories, Dtype, EnumCategories, Field, Rule,
    };

    fn enumeration(words: &[&str]) -> Dtype {
        Dtype::Enum(EnumCategories::listed_of(
            words.iter().map(|word| (*word).to_owned()).collect(),
        ))
    }

    #[test]
    fn two_dtypes_clash_where_their_categories_differ_at_one_place() {
        let global = Dtype::Categorical(Categories::global());
        let named = Dtype::Categorical(Categories::new("n", "", CategoricalPhysical::UInt32));
        let one = enumeration(&["a", "b"]);
        let reversed = enumeration(&["b", "a"]);
        let list = |dtype: &Dtype| Dtype::List(Box::new(dtype.clone()));
        let held = |dtype: &Dtype| Dtype::Struct(vec![Field::new("x", dtype.clone())]);
        for (one, other) in [
            (&one, &reversed),
            (&global, &named),
            (&global, &one),
            (&list(&one), &list(&reversed)),
            (&list(&one), &reversed),
            (&held(&one), &held(&reversed)),
        ] {
            assert!(categories_clash(one, other), "{one:?} and {other:?}");
            assert!(categories_clash(other, one), "{other:?} and {one:?}");
        }
        for (one, other) in [
            (&one, &one),
            (&global, &global),
            (&global, &Dtype::String),
            (&one, &Dtype::Int64),
            (&list(&one), &list(&Dtype::String)),
            (&held(&one), &held(&one)),
        ] {
            assert!(!categories_clash(one, other), "{one:?} and {other:?}");
        }
    }

    #[test]
    fn a_struct_holds_the_categories_of_its_fields() {
        let held = Dtype::Struct(vec![
            Field::new("x", Dtype::Int64),
            Field::new("y", Dtype::List(Box::new(enumeration(&["a"])))),
        ]);
        assert!(holds_categories(&held));
        assert!(!holds_categories(&Dtype::Struct(vec![Field::new(
            "x",
            Dtype::String
        )])));
    }

    #[test]
    fn a_clash_says_what_differs_of_two_dtypes_of_one_name() {
        let said = |one: &Dtype, other: &Dtype| clash_of(one, other).map(|(_, said)| said);
        let four = enumeration(&["a", "b", "c", "d"]);
        assert_eq!(
            said(&four, &enumeration(&["d", "c", "b", "a"])),
            Some("two `Enum`s of 4 categories, of the same categories in another order".to_owned())
        );
        assert_eq!(
            said(&four, &enumeration(&["a", "b", "c", "e"])),
            Some("two `Enum`s of 4 categories, of other categories".to_owned())
        );
        let named = |physical| Dtype::Categorical(Categories::new("n", "", physical));
        assert_eq!(
            said(
                &named(CategoricalPhysical::UInt8),
                &named(CategoricalPhysical::UInt32)
            ),
            Some(
                "`Categorical` of the categories `n` and `Categorical` of the categories `n` \
                 of another namespace or physical dtype"
                    .to_owned()
            )
        );
    }

    #[test]
    fn a_literal_outside_the_categories_is_refused_where_the_walk_carries_them() {
        let categories = EnumCategories::listed_of(vec!["a".to_owned()]);
        let written = |words: &[&str]| words.iter().map(|word| (*word).to_owned()).collect();
        let held: Vec<String> = written(&["a"]);
        assert_eq!(forbids_no_category(&categories, &held), None);
        let other: Vec<String> = written(&["a", "b"]);
        assert_eq!(
            forbids_no_category(&categories, &other).map(|(rule, _)| rule),
            Some(Rule::EnumLiteralIsACategory)
        );
        let unlisted = EnumCategories::unlisted(2, [0; 32]);
        assert_eq!(forbids_no_category(&unlisted, &other), None);
    }
}
