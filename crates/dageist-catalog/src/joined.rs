//! The columns of the two tables that a predicate of `join_where` reads.

use std::collections::HashSet;

/// The columns of the table that `join_where` crosses `first` and `second` into, which each of its
/// predicates reads: the columns of `first`, then those of `second`, each of the latter under its
/// name with `suffix` after it where `first` has that name. Each column keeps the value `T` it is
/// given, such as its dtype.
///
/// `None` where two columns take one name, which Polars refuses at schema resolution with a
/// `DuplicateError`.
pub fn columns_of_both<T>(
    first: impl IntoIterator<Item = (String, T)>,
    second: impl IntoIterator<Item = (String, T)>,
    suffix: &str,
) -> Option<Vec<(String, T)>> {
    let mut columns: Vec<(String, T)> = first.into_iter().collect();
    let of_first: HashSet<String> = columns.iter().map(|(name, _)| name.clone()).collect();
    let mut taken = of_first.clone();
    for (name, held) in second {
        let name = if of_first.contains(&name) {
            format!("{name}{suffix}")
        } else {
            name
        };
        if !taken.insert(name.clone()) {
            return None;
        }
        columns.push((name, held));
    }
    Some(columns)
}
