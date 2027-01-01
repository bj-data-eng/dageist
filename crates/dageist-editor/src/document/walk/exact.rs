//! The dtype in full that the walk follows exactly, its time unit, time zone, precision and width
//! included. A field that a call makes of a value takes its dtype from it, and otherwise has the
//! class alone, but for the categories that the walk knows and the width of an `Array` that it
//! knows. It starts at a root that
//! gives it by itself and goes through the calls that are named here. Every other root has none,
//! and after every other call there is none. The dtypes that the walk carries for its other
//! judgements, and the parts it follows beside a class, are no source of it.

use super::Walker;
use super::bodies::is_known_in_full;
use super::selection::{Picked, picked};
use super::structs::{
    cast_dtype, changes_the_name_only, gives_the_dtype_it_follows, in_the_unit_named,
};
use super::time::made_dtype;
use dageist_catalog::Body;
use dageist_catalog::allowed::{Representative, unknown_dtype_of_class};
use dageist_engine_contract::{Call, Dtype, Root, Value};

impl Walker<'_> {
    /// The dtype of `root`, the root of an expression whose leading `exclude` calls are
    /// `excludes`, where the root gives it by itself: the element of a body of a value followed
    /// exactly, the column of the table that a selection takes alone, a field of a `Struct`
    /// whose dtype the walk holds in full, a literal of the dtype it is given, and what a function
    /// makes of the dtype its arguments name.
    pub(super) fn exact_of_root(&self, root: &Root, excludes: usize) -> Option<Dtype> {
        let Root::Call(root) = root else {
            return None;
        };
        // In the aggregate of a `pivot`, `element()` is a value of a column and stands in no body
        // over elements.
        if root.entry_id() == "polars.element" || self.is_the_element_in_a_body(root, excludes) {
            return self.element.as_ref()?.exact.clone();
        }
        match root.entry_id() {
            // `first` and `last` of names give a value of the column, and `all` of names takes a
            // `Boolean` column alone, which it gives.
            "polars.col" | "polars.all" | "polars.exclude" | "polars.first" | "polars.last"
            | "polars.nth" => {
                let Some(Picked::Columns(names)) = picked(root, self.against()) else {
                    return None;
                };
                let [name] = names.as_slice() else {
                    return None;
                };
                self.read_against()?.get(name).cloned()
            }
            "polars.field" => self.field_dtype(root).cloned(),
            "polars.lit" => match root.argument("dtype") {
                Some(Value::Dtype(dtype)) => Some(dtype.as_dtype().clone()),
                _ => None,
            },
            _ => made_dtype(root, self.questions.time_zone_policy()),
        }
        .filter(is_known_in_full)
    }
}

/// The dtype after `method` of a value of the dtype `followed`: the one a cast names, whatever it
/// follows; the one followed, through a call that changes the name only or gives some of its
/// values; a `List` of it after `implode`; and it in the unit that `dt.cast_time_unit` names.
/// `None` after every other call.
pub(super) fn exact_after(method: &Call, followed: Option<Dtype>) -> Option<Dtype> {
    let after = match cast_dtype(method) {
        Some(named) => Some(named.clone()),
        None => followed.and_then(|followed| {
            if changes_the_name_only(method) || gives_the_dtype_it_follows(method.entry_id()) {
                Some(followed)
            } else if method.entry_id() == "Expr.implode" {
                Some(Dtype::List(Box::new(followed)))
            } else if method.entry_id() == "Expr.dt.cast_time_unit" {
                in_the_unit_named(method, followed)
            } else {
                None
            }
        }),
    };
    after.filter(is_known_in_full)
}

/// The dtype of the element of a body over `body`, of a value of the dtype `followed`.
pub(super) fn exact_of_the_elements(body: Body, followed: Option<&Dtype>) -> Option<Dtype> {
    match (body, followed?) {
        (Body::ListElements, Dtype::List(element))
        | (Body::ArrayElements, Dtype::Array(element, _)) => Some((**element).clone()),
        (Body::PrefixElements, dtype) => Some(dtype.clone()),
        _ => None,
    }
}

/// `dtype`, which the walk does not follow exactly, as a field is written with it: where its class
/// stands for more than one time unit, time zone or precision, as its class alone. Categories are
/// those that the walk knows, and stay.
pub(super) fn of_the_class_alone(dtype: Dtype) -> Dtype {
    match Representative::of(&dtype) {
        Some(class) if class.holds_a_part_the_class_does_not_say() && !class.holds_categories() => {
            unknown_dtype_of_class(class)
        }
        _ => dtype,
    }
}
