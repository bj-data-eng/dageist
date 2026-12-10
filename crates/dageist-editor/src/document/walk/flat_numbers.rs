//! A number typed without a dtype where Polars takes a list or an array of another expression.

use super::{Cur, Operand, Walker};
use dageist_catalog::Entry;
use dageist_catalog::allowed::Representative;

impl Walker<'_> {
    /// What Polars says of a number typed without a dtype among `arguments`, where `entry` takes a
    /// list or an array of another expression and the number is given in its place, in its words, or
    /// none where the call is none of those: the places `list.gather` takes are a list of whole
    /// numbers, the other array of `arr.dot` is an array, and `list.concat` joins a number to an array
    /// only as a value of a supertype with it, which a number typed without a dtype has none of.
    /// Polars refuses these when it works out the schema, whatever the rows; the tables, measured with
    /// the dtypes of the values, say nothing of a number that has none.
    pub(super) fn flat_number_refused(
        &self,
        entry: &Entry,
        cur: &Cur,
        follows_a_number: bool,
        arguments: &[(String, Operand)],
    ) -> Option<String> {
        // A number that `list.concat` follows is joined to an array as little as one it is given.
        if entry.id().as_str() == "Expr.list.concat"
            && follows_a_number
            && arguments.iter().any(|(name, operand)| {
                name == "other" && matches!(operand.dtype, Some(Representative::Array(_)))
            })
        {
            return Some(
                "Expr.list.concat joins an array only to a value that has a supertype with it, \
                 not a number typed without a dtype"
                    .to_owned(),
            );
        }
        let (parameter, wanted) = match entry.id().as_str() {
            "Expr.list.gather" => ("indices", "a list of whole numbers for the places"),
            "Expr.arr.dot" => ("other", "an array to multiply by"),
            "Expr.list.concat"
                if matches!(
                    cur,
                    Cur::Value {
                        dtype: Some(Representative::Array(_)),
                        ..
                    }
                ) =>
            {
                ("other", "a value that has a supertype with the array")
            }
            _ => return None,
        };
        arguments
            .iter()
            .any(|(name, operand)| name == parameter && operand.open)
            .then(|| {
                format!(
                    "{} takes {wanted}, not a number typed without a dtype",
                    entry.id().as_str()
                )
            })
    }
}
