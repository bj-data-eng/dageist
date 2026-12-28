//! The dtype of a list literal, as Python makes it: `polars.lit` of a list is a scalar of the
//! dtype `List(T)`, which Python's `Series` constructor infers from the elements, or takes as the
//! dtype given, and refuses what it cannot take as one.

use dageist_engine_contract::{Dtype, Rule};

use crate::KindName;

use super::table::dtype_name;

/// What an element of a list literal is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListElement {
    /// An integer.
    Integer,
    /// A float.
    Float,
    /// A string.
    String,
    /// A Boolean.
    Boolean,
    /// A null.
    Null,
}

/// An element that is not a null, which is what every rule below compares: a null is taken as a
/// value of any dtype and is never an element that is refused or that types a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NonNullElement {
    Integer,
    Float,
    String,
    Boolean,
}

impl ListElement {
    /// What the element is, or `None` where it is a null.
    const fn non_null(self) -> Option<NonNullElement> {
        match self {
            Self::Integer => Some(NonNullElement::Integer),
            Self::Float => Some(NonNullElement::Float),
            Self::String => Some(NonNullElement::String),
            Self::Boolean => Some(NonNullElement::Boolean),
            Self::Null => None,
        }
    }
}

/// The elements that are not null, by what they are.
fn non_null_elements(elements: &[ListElement]) -> Vec<NonNullElement> {
    elements
        .iter()
        .filter_map(|element| element.non_null())
        .collect()
}

impl NonNullElement {
    /// The dtype Python infers for the element.
    const fn dtype(self) -> Dtype {
        match self {
            Self::Integer => Dtype::Int64,
            Self::Float => Dtype::Float64,
            Self::String => Dtype::String,
            Self::Boolean => Dtype::Boolean,
        }
    }

    /// What the element is, as the words of a refusal say it.
    const fn name(self) -> &'static str {
        match self {
            Self::Integer => KindName::Integer,
            Self::Float => KindName::Float,
            Self::String => KindName::String,
            Self::Boolean => KindName::Boolean,
        }
        .name()
    }

    /// Whether Python's constructor accepts the element as a value of `dtype`, which it refuses
    /// whatever the value where the element is not of the dtype's family: a float is no integer, a
    /// string is no numeric value or Boolean, an integer or a Boolean is no string. A value of the
    /// family the dtype accepts, such as an integer too wide for it or a string that is no date, is
    /// for the value to say.
    fn fits(self, dtype: &Dtype) -> bool {
        let is_integer_or_float = |dtype: &Dtype| {
            matches!(
                dtype,
                Dtype::Int8
                    | Dtype::Int16
                    | Dtype::Int32
                    | Dtype::Int64
                    | Dtype::Int128
                    | Dtype::UInt8
                    | Dtype::UInt16
                    | Dtype::UInt32
                    | Dtype::UInt64
                    | Dtype::UInt128
                    | Dtype::Float16
                    | Dtype::Float32
                    | Dtype::Float64
            )
        };
        let is_float =
            |dtype: &Dtype| matches!(dtype, Dtype::Float16 | Dtype::Float32 | Dtype::Float64);
        let is_temporal = |dtype: &Dtype| {
            matches!(
                dtype,
                Dtype::Date | Dtype::Datetime(..) | Dtype::Time | Dtype::Duration(_)
            )
        };
        // Python makes every element a null where the dtype is `Null`, and accepts no element but
        // a null as a list, an array or a struct.
        if matches!(dtype, Dtype::Null) {
            return true;
        }
        if matches!(dtype, Dtype::List(_) | Dtype::Array(..) | Dtype::Struct(_)) {
            return false;
        }
        match self {
            Self::Integer => is_integer_or_float(dtype) || is_temporal(dtype),
            Self::Float => is_float(dtype),
            // A string given for a `Duration` is a null to Python, which the engine refuses. A
            // string given for a `Categorical` or an `Enum` is a category of it.
            Self::String => {
                matches!(
                    dtype,
                    Dtype::String
                        | Dtype::Date
                        | Dtype::Datetime(..)
                        | Dtype::Time
                        | Dtype::Categorical(_)
                        | Dtype::Enum(_)
                )
            }
            Self::Boolean => {
                is_integer_or_float(dtype) || is_temporal(dtype) || matches!(dtype, Dtype::Boolean)
            }
        }
    }
}

/// The inner dtype of the list, where Python's constructor infers it without one given: the first
/// element that is not null types the list, and a later integer or Boolean is accepted as a float,
/// a Boolean as an integer; a null beside elements of other dtypes makes the dtype the widest of
/// them and refuses what is not it.
fn dtype_inferred_from_elements(elements: &[ListElement]) -> Result<Dtype, String> {
    use NonNullElement::{Boolean, Float, Integer, String};
    let kinds = non_null_elements(elements);
    let Some(first) = kinds.first().copied() else {
        return Ok(Dtype::Null);
    };
    let has_null = kinds.len() != elements.len();
    let widest = if has_null {
        if kinds.contains(&String) {
            String
        } else if kinds.contains(&Float) {
            Float
        } else if kinds.contains(&Integer) {
            Integer
        } else {
            first
        }
    } else {
        first
    };
    let reads = |kind: NonNullElement| match widest {
        Float => matches!(kind, Float | Integer | Boolean),
        Integer => matches!(kind, Integer | Boolean),
        Boolean => kind == Boolean,
        String => kind == String,
    };
    let unread = if has_null {
        kinds.iter().find(|kind| **kind != widest)
    } else {
        kinds.iter().find(|kind| !reads(**kind))
    };
    match unread {
        None => Ok(widest.dtype()),
        Some(kind) => Err(format!(
            "unexpected value while building Series of type {}; found value of type {}",
            dtype_name(&widest.dtype()),
            dtype_name(&kind.dtype()),
        )),
    }
}

/// The first element that Python's constructor refuses beside the others where the dtype is `Date`,
/// `Datetime` or `Time`: it takes the elements as the strings it parses or as the integers it
/// counts, never as both.
fn mixed_temporal_elements(elements: &[ListElement], dtype: &Dtype) -> Option<NonNullElement> {
    if !matches!(dtype, Dtype::Date | Dtype::Datetime(..) | Dtype::Time) {
        return None;
    }
    let kinds = non_null_elements(elements);
    let is_string = *kinds.first()? == NonNullElement::String;
    kinds
        .into_iter()
        .find(|kind| (*kind == NonNullElement::String) != is_string)
}

/// The refusal of an element no value of which a list of `inner` accepts, in Python's words where
/// it says them and in the engine's own where it does not: `Date`, `Datetime`, `Time` or `Duration`
/// is refused a float or a mix of strings and integers in other words, and Python takes a string
/// given for a `Duration` as a null, which the engine refuses.
fn unfit(inner: &Dtype, kind: NonNullElement) -> String {
    if matches!(inner, Dtype::Duration(_)) && kind == NonNullElement::String {
        return format!(
            "{} given as an element of `List(Duration)`",
            NonNullElement::String.name()
        );
    }
    if matches!(
        inner,
        Dtype::Date | Dtype::Datetime(..) | Dtype::Time | Dtype::Duration(_)
    ) {
        return format!(
            "{} given as an element of `List({})`",
            kind.name(),
            dtype_name(inner)
        );
    }
    format!(
        "unexpected value while building Series of type {}; found value of type {}",
        dtype_name(inner),
        dtype_name(&kind.dtype()),
    )
}

/// The dtype of a list literal of `elements`, given the dtype `given` where it is, or the rule that
/// refuses it and Python's words for what is the matter: the elements Python cannot infer one dtype
/// for, a scalar dtype given to a list, and an element no value of which the inner dtype accepts.
///
/// # Errors
///
/// The rule that holds the list refused, and what Python says of it.
pub fn list_literal_dtype(
    elements: &[ListElement],
    given: Option<&Dtype>,
) -> Result<Dtype, (Rule, String)> {
    let Some(given) = given else {
        return dtype_inferred_from_elements(elements)
            .map(|element| Dtype::List(Box::new(element)))
            .map_err(|said| (Rule::TypedListMeetsOneDtype, said));
    };
    match given {
        // A list given the dtype `Null` is the null of it, which Python makes.
        Dtype::Null => Ok(Dtype::Null),
        Dtype::List(inner) => match non_null_elements(elements)
            .into_iter()
            .find(|kind| !kind.fits(inner))
            .or_else(|| mixed_temporal_elements(elements, inner))
        {
            None => Ok(given.clone()),
            Some(kind) => Err((Rule::TypedListElementsFitTheirDtype, unfit(inner, kind))),
        },
        other => Err((
            Rule::TypedListIsGivenAListDtype,
            format!(
                "unexpected value while building Series of type {}; found value of type List",
                dtype_name(other),
            ),
        )),
    }
}
