//! This file holds the `Known` lines that one cause makes in the grids of several files.

use dageist_fuzz::grid::{Known, Pattern};
use dageist_polars_fuzz::judge::Kind;

/// What the walk says where the tables recorded that Polars refuses a cast, or a comparison of a
/// length of time with text, on a column of values.
pub(super) const REFUSED_WITH_VALUES: [&str; 3] = [
    "cannot cast",
    "casting from ",
    "could not evaluate '>=' comparison",
];

/// The cells of `pattern`, whose value is a null, or a column of a table with no value, which the
/// walk refuses in the words of [`REFUSED_WITH_VALUES`].
pub(super) fn no_value_to_cast(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        pattern,
        "a null, and a column of a table with no row or of nulls alone, holds no value to cast or \
         to compare, so that Polars takes the call, where the tables measured it on a column of \
         values and recorded a refusal (#228)",
    )
    .saying_one_of(&REFUSED_WITH_VALUES)
}

/// The cells of `pattern`, which give `cat.to` a `String`.
pub(super) fn a_string_is_no_code(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        pattern,
        "Polars takes a `String` as codes, so that a string that is no number becomes a null with \
         no error, and the rule refuses a `String` whatever it holds: stricter by design (a Polars \
         bug candidate, #834)",
    )
    .saying("rule cat-to-takes-codes")
}

/// What Polars says of a number beside a category.
pub(super) const A_NUMBER_BESIDE_A_CATEGORY: [&str; 7] = [
    "cannot compare categorical with",
    "cannot compare enum with",
    "failed to determine supertype of cat and",
    "failed to determine supertype of enum and",
    "'[cat, dyn ",
    "'[enum, dyn ",
    "to cat is not supported",
];

/// The cells of `pattern`, in which the grid gives a number without an explicit dtype beside a
/// category.
pub(super) fn a_number_beside_a_category(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        pattern,
        "Polars compares, replaces and combines no category with a number that is written without \
         an explicit dtype, and the walk does not refuse the number beside it (#227)",
    )
    .saying_one_of(&A_NUMBER_BESIDE_A_CATEGORY)
}
