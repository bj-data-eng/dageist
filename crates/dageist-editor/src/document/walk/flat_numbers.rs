//! A numeric literal without an explicit dtype where Polars takes a list or an array of another
//! expression.

use super::{Cur, Operand, Walker};
use dageist_catalog::Entry;
use dageist_catalog::allowed::Representative;

impl Walker<'_> {
    /// The parameter among `arguments` given an integer or float literal without an explicit dtype
    /// where `entry` takes a `List` or an `Array` there, as the clause of the refusal, or `None`
    /// where the call is none of those: `indices` of `list.gather` is a `List` of integers, `other`
    /// of `arr.dot` is an `Array`, and `list.concat` joins an `Array` only to a value with a
    /// supertype with it, which such a literal lacks. Polars refuses these at schema resolution,
    /// whether the table has rows or not; the tables, measured with the dtypes of the values, do
    /// not cover a literal without an explicit dtype.
    pub(super) fn flat_number_refused(
        &self,
        entry: &Entry,
        cur: &Cur,
        follows_a_dynamic_literal: bool,
        arguments: &[(String, Operand)],
    ) -> Option<String> {
        // A numeric literal that `list.concat` follows is joined to an array as little as one it is
        // given.
        if entry.id().as_str() == "Expr.list.concat"
            && follows_a_dynamic_literal
            && arguments.iter().any(|(name, operand)| {
                name == "other" && matches!(operand.dtype, Some(Representative::Array(_)))
            })
        {
            return Some("`other` `Array`".to_owned());
        }
        let parameter = match entry.id().as_str() {
            "Expr.list.gather" => "indices",
            "Expr.arr.dot" => "other",
            "Expr.list.concat"
                if matches!(
                    cur,
                    Cur::Value {
                        dtype: Some(Representative::Array(_)),
                        ..
                    }
                ) =>
            {
                "other"
            }
            _ => return None,
        };
        arguments
            .iter()
            .any(|(name, operand)| name == parameter && operand.dynamic)
            .then(|| format!("`{parameter}`"))
    }
}
