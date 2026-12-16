//! What a list or an array that a call gathers is of, at every depth: the unit, the zone and the
//! precision of the elements of the lists and the arrays that are gathered, which the class of a
//! dtype does not say.

use super::{FullAt, Operand, Walker};
use dageist_catalog::allowed::ResultDtype;
use dageist_engine_contract::{Dtype, TimeUnit};

/// How coarse a unit is: the coarser a unit, the fewer of its ticks make a second.
const fn coarseness(unit: TimeUnit) -> u8 {
    match unit {
        TimeUnit::Milliseconds => 0,
        TimeUnit::Microseconds => 1,
        TimeUnit::Nanoseconds => 2,
    }
}

fn coarser(first: TimeUnit, second: TimeUnit) -> TimeUnit {
    if coarseness(first) <= coarseness(second) {
        first
    } else {
        second
    }
}

/// Whether a dtype has a unit, a zone or a precision at some depth, which the class of it does not
/// say.
pub(super) fn has_a_part(dtype: &Dtype) -> bool {
    match dtype {
        Dtype::Datetime(..) | Dtype::Duration(_) | Dtype::Decimal(..) => true,
        Dtype::List(element) | Dtype::Array(element, _) => has_a_part(element),
        _ => false,
    }
}

/// Whether two elements differ in the unit of a `Datetime`, at the depth it stands: the elements of
/// two arrays of `Datetime` values, and the `Datetime` values in the lists that two arrays hold,
/// which the class of a dtype leaves open. The other parts that a dtype has, the `Duration` values,
/// the decimals, the zones and the arrays in arrays, are in arrays and lists that the tables do not
/// measure or give no class, which the rule `element-dtype-is-measured` refuses or the walk says it
/// cannot tell (#237) before this is asked.
fn differ_in_a_unit(first: &Dtype, second: &Dtype) -> bool {
    match (first, second) {
        (Dtype::Datetime(one, _), Dtype::Datetime(other, _)) => one != other,
        (Dtype::List(one), Dtype::List(other)) => differ_in_a_unit(one, other),
        _ => false,
    }
}

/// The supertype Polars finds for two elements, where they are of one dtype but for a unit: the
/// coarser unit of two `Datetime` values or two `Duration` values, at every depth of the lists and
/// the arrays of them.
fn met(first: &Dtype, second: &Dtype) -> Option<Dtype> {
    match (first, second) {
        (Dtype::Datetime(one, first_zone), Dtype::Datetime(other, second_zone))
            if first_zone == second_zone =>
        {
            Some(Dtype::Datetime(coarser(*one, *other), first_zone.clone()))
        }
        (Dtype::Duration(one), Dtype::Duration(other)) => {
            Some(Dtype::Duration(coarser(*one, *other)))
        }
        // The supertype of a date and a naive `Datetime` is that `Datetime`, in its own unit.
        (Dtype::Date, Dtype::Datetime(unit, None)) | (Dtype::Datetime(unit, None), Dtype::Date) => {
            Some(Dtype::Datetime(*unit, None))
        }
        // Arrays of two widths are no one dtype: the width of the first stands here, and the walk
        // says that what the call gives is not known.
        (Dtype::Array(one, width), Dtype::Array(other, _)) => {
            Some(Dtype::Array(Box::new(met(one, other)?), *width))
        }
        _ => None,
    }
}

/// What a value is when it is gathered into an array: the element of an array, which `concat_arr`
/// extends, and any other value as it is.
fn element_of_an_array(dtype: &Dtype) -> &Dtype {
    match dtype {
        Dtype::Array(element, _) => element,
        other => other,
    }
}

/// What a value is when it is gathered into a list: the element of a list, which `concat_list`
/// extends, and any other value, an array included, as it is.
fn element_of_a_list(dtype: &Dtype) -> &Dtype {
    match dtype {
        Dtype::List(element) => element,
        other => other,
    }
}

impl Walker<'_> {
    /// Holds a dtype in full, once.
    pub(super) fn hold_full(&mut self, dtype: Dtype) -> FullAt {
        let at = self
            .fulls
            .iter()
            .position(|held| *held == dtype)
            .unwrap_or_else(|| {
                self.fulls.push(dtype);
                self.fulls.len() - 1
            });
        FullAt(at)
    }

    /// The dtypes in full of `arguments`, where every one of them is known.
    fn fulls_of(&self, arguments: &[(String, Operand)]) -> Option<Vec<&Dtype>> {
        arguments
            .iter()
            .map(|(_, operand)| operand.full.map(|at| &self.fulls[at.0]))
            .collect()
    }

    /// Whether two of the values an array gathers are `Datetime` values of two units, once the
    /// arrays among them are read as what they hold, which Polars refuses as it refuses two dtypes
    /// that differ.
    pub(super) fn gathers_other_parts(&self, arguments: &[(String, Operand)]) -> bool {
        let known: Vec<&Dtype> = arguments
            .iter()
            .filter_map(|(_, operand)| operand.full.map(|at| &self.fulls[at.0]))
            .map(element_of_an_array)
            .collect();
        known.iter().enumerate().any(|(at, first)| {
            known[at + 1..]
                .iter()
                .any(|second| differ_in_a_unit(first, second))
        })
    }

    /// What a call that gathers the values of `arguments` into a list or an array gives, where the
    /// dtype of every one is known in full: a list of their supertype, and an array as wide
    /// as all of them together of the dtype they all are.
    pub(super) fn gathered_dtype(
        &self,
        function: &str,
        arguments: &[(String, Operand)],
    ) -> Option<ResultDtype> {
        let fulls = self.fulls_of(arguments)?;
        match function {
            "polars.concat_list" => {
                let mut elements = fulls.iter().map(|dtype| element_of_a_list(dtype));
                let first = elements.next()?.clone();
                let element = elements.try_fold(first, |held, next| met(&held, next))?;
                Some(ResultDtype::of_dtype(Dtype::List(Box::new(element))))
            }
            "polars.concat_arr" => {
                let mut elements = fulls.iter().map(|dtype| element_of_an_array(dtype));
                let first = elements.next()?;
                let width = fulls
                    .iter()
                    .map(|dtype| match dtype {
                        Dtype::Array(_, width) => *width,
                        _ => 1,
                    })
                    .sum();
                Some(ResultDtype::of_dtype(Dtype::Array(
                    Box::new(first.clone()),
                    width,
                )))
            }
            _ => None,
        }
    }
}
