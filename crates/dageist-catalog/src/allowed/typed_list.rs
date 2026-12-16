//! The dtype of a list typed in, as Python makes it: `polars.lit` of a list is one value of the dtype
//! `List(T)`, which Python's constructor of a series gives by the elements, or takes as the dtype
//! given, and refuses what it cannot read as one.

use dageist_engine_contract::{Dtype, Rule};

use crate::KindName;

use super::table::dtype_name;

/// A kind of element a list typed in holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListElement {
    /// A whole number.
    Whole,
    /// A number with a fraction.
    Float,
    /// A text.
    Text,
    /// A flag.
    Flag,
    /// A null.
    Null,
}

/// A kind of element that is not a null, which is what every rule below compares: a null is read
/// as a value of any dtype and is never a kind that is refused or that types a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Solid {
    Whole,
    Float,
    Text,
    Flag,
}

impl ListElement {
    /// The kind of the element, or none where it is a null.
    const fn solid(self) -> Option<Solid> {
        match self {
            Self::Whole => Some(Solid::Whole),
            Self::Float => Some(Solid::Float),
            Self::Text => Some(Solid::Text),
            Self::Flag => Some(Solid::Flag),
            Self::Null => None,
        }
    }
}

/// The kinds of the elements that are not null.
fn solids(elements: &[ListElement]) -> Vec<Solid> {
    elements
        .iter()
        .filter_map(|element| element.solid())
        .collect()
}

impl Solid {
    /// The dtype Python reads the element as.
    const fn dtype(self) -> Dtype {
        match self {
            Self::Whole => Dtype::Int64,
            Self::Float => Dtype::Float64,
            Self::Text => Dtype::String,
            Self::Flag => Dtype::Boolean,
        }
    }

    /// What the element is, as the words of a refusal say it.
    const fn name(self) -> &'static str {
        match self {
            Self::Whole => KindName::Integer,
            Self::Float => KindName::Float,
            Self::Text => KindName::String,
            Self::Flag => KindName::Boolean,
        }
        .name()
    }

    /// Whether Python's constructor reads the element as a value of `dtype`, which it refuses
    /// whatever the value where it is no value of the dtype's kind: a number with a fraction is
    /// no whole number, a text is no number or flag, a whole number or a flag is no text.
    /// A value of the kind the dtype reads, such as a whole number too wide for it or a text that
    /// is no date, is for the value to say.
    fn fits(self, dtype: &Dtype) -> bool {
        let is_number = |dtype: &Dtype| {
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
        let is_moment = |dtype: &Dtype| {
            matches!(
                dtype,
                Dtype::Date | Dtype::Datetime(..) | Dtype::Time | Dtype::Duration(_)
            )
        };
        // Python makes every element a null where the elements are of nothing, and reads no
        // element but a null as a list, an array or a struct.
        if matches!(dtype, Dtype::Null) {
            return true;
        }
        if matches!(dtype, Dtype::List(_) | Dtype::Array(..) | Dtype::Struct(_)) {
            return false;
        }
        match self {
            Self::Whole => is_number(dtype) || is_moment(dtype),
            Self::Float => is_float(dtype),
            // A text given to a length of time is a null to Python, which the engine refuses.
            Self::Text => {
                matches!(
                    dtype,
                    Dtype::String | Dtype::Date | Dtype::Datetime(..) | Dtype::Time
                )
            }
            Self::Flag => is_number(dtype) || is_moment(dtype) || matches!(dtype, Dtype::Boolean),
        }
    }
}

/// The dtype of the elements, where Python's constructor types them without one: the first element
/// that is not null types the list, and a later whole number or flag is read as a number with a
/// fraction, a flag as a whole number; a null beside elements of another kind makes the dtype the
/// widest of them and refuses what is not it.
fn typed_by_elements(elements: &[ListElement]) -> Result<Dtype, String> {
    use Solid::{Flag, Float, Text, Whole};
    let kinds = solids(elements);
    let Some(first) = kinds.first().copied() else {
        return Ok(Dtype::Null);
    };
    let has_null = kinds.len() != elements.len();
    let widest = if has_null {
        if kinds.contains(&Text) {
            Text
        } else if kinds.contains(&Float) {
            Float
        } else if kinds.contains(&Whole) {
            Whole
        } else {
            first
        }
    } else {
        first
    };
    let reads = |kind: Solid| match widest {
        Float => matches!(kind, Float | Whole | Flag),
        Whole => matches!(kind, Whole | Flag),
        Flag => kind == Flag,
        Text => kind == Text,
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

/// The first element that Python's constructor refuses beside the others where the dtype is a date,
/// a moment or a time of day: it reads the elements as the texts it parses or as the whole numbers
/// it counts, never as both.
fn mixed_moments(elements: &[ListElement], dtype: &Dtype) -> Option<Solid> {
    if !matches!(dtype, Dtype::Date | Dtype::Datetime(..) | Dtype::Time) {
        return None;
    }
    let kinds = solids(elements);
    let text = *kinds.first()? == Solid::Text;
    kinds
        .into_iter()
        .find(|kind| (*kind == Solid::Text) != text)
}

/// The refusal of an element no value of which a list of `inner` reads, in Python's words where it
/// says them and in the engine's own where it does not: a date, a moment, a time of day or a length
/// of time is refused a number with a fraction or a mix of texts and numbers in other words, and
/// Python reads a text given to a length of time as a null, which the engine refuses.
fn unfit(inner: &Dtype, kind: Solid) -> String {
    if matches!(inner, Dtype::Duration(_)) && kind == Solid::Text {
        return format!(
            "{} given as an element of `List(Duration)`",
            Solid::Text.name()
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

/// The dtype of a list of `elements` typed in, given the dtype `given` where it is, or the rule that
/// refuses it and Python's words for what is the matter: the elements Python cannot read as one
/// dtype, a dtype of one value given to a list, and an element no value of which is read as the
/// dtype's element.
///
/// # Errors
///
/// The rule that holds the list refused, and what Python says of it.
pub fn typed_list_dtype(
    elements: &[ListElement],
    given: Option<&Dtype>,
) -> Result<Dtype, (Rule, String)> {
    let Some(given) = given else {
        return typed_by_elements(elements)
            .map(|element| Dtype::List(Box::new(element)))
            .map_err(|said| (Rule::TypedListMeetsOneDtype, said));
    };
    match given {
        // A list given nothing is the null of it, which Python makes.
        Dtype::Null => Ok(Dtype::Null),
        Dtype::List(inner) => match solids(elements)
            .into_iter()
            .find(|kind| !kind.fits(inner))
            .or_else(|| mixed_moments(elements, inner))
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
