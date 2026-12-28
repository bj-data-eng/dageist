//! The literals a document can write, and the values at the edges of the dtypes that a rule which
//! reads a literal is crossed with. The edges are worked out from each class's bounds and
//! precision, so a class the tables gain brings its edges with it.

use dageist_catalog::allowed::Representative;
use dageist_engine_contract::DocumentDtype;
use dageist_fuzz::grid::{Choices, Scale};
use serde_json::{Value, json};

use crate::doc;

/// A value a literal is written as, which is one value type of the document's: an integer, a float,
/// a string, a Boolean or a null.
#[derive(Debug, Clone, PartialEq)]
pub enum Written {
    Integer(i64),
    Float(f64),
    String(String),
    Boolean(bool),
    Null,
}

impl Written {
    /// The value as a document writes an argument.
    #[must_use]
    pub fn json(&self) -> Value {
        match self {
            Self::Integer(number) => json!({ "integer": number }),
            Self::Float(number) => json!({ "float": number }),
            Self::String(string) => json!({ "string": string }),
            Self::Boolean(boolean) => json!({ "boolean": boolean }),
            Self::Null => json!({ "boolean": null }),
        }
    }

    /// The value for a label: `1.5`, `"-1"`, `true` or `null`, the value type kept apart by its
    /// writing, so an integral float is `300.0`.
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::Integer(number) => number.to_string(),
            Self::Float(number) => format!("{number:?}"),
            Self::String(string) => format!("{string:?}"),
            Self::Boolean(boolean) => boolean.to_string(),
            Self::Null => "null".to_owned(),
        }
    }

    /// Whether the value is numeric, or a string that parses into a float, and is at least `limit`.
    #[must_use]
    pub fn is_at_least(&self, limit: f64) -> bool {
        match self {
            Self::Integer(number) => (*number as f64) >= limit,
            Self::Float(number) => *number >= limit,
            Self::String(string) => string
                .trim()
                .parse::<f64>()
                .is_ok_and(|number| number >= limit),
            Self::Boolean(_) | Self::Null => false,
        }
    }

    /// The call `polars.lit` of the value, given the dtype `word` where it is one.
    #[must_use]
    pub fn call(&self, word: Option<&str>) -> Value {
        let mut arguments = json!({ "value": self.json() });
        if let Some(word) = word {
            arguments["dtype"] = doc::dtype(word);
        }
        doc::call("polars.lit", arguments)
    }

    /// The expression argument that is the literal.
    #[must_use]
    pub fn expression(&self, word: Option<&str>) -> Value {
        doc::expression_from(self.call(word), Vec::new())
    }

    /// The label of the literal of the value given the dtype `word`.
    #[must_use]
    pub fn label_as(&self, word: Option<&str>) -> String {
        word.map_or_else(
            || self.label(),
            |word| format!("{} as {word}", self.label()),
        )
    }
}

/// The literal a cell writes: its value, and the dtype it is given where it has one.
#[derive(Debug, Clone, Default)]
pub struct Literal {
    pub value: Option<Written>,
    pub word: Option<String>,
}

impl Literal {
    /// The call `polars.lit` of what the cell chose.
    ///
    /// # Panics
    ///
    /// When no value is chosen.
    #[must_use]
    pub fn call(&self) -> Value {
        self.written().call(self.word.as_deref())
    }

    /// The expression argument that is the literal.
    ///
    /// # Panics
    ///
    /// When no value is chosen.
    #[must_use]
    pub fn expression(&self) -> Value {
        self.written().expression(self.word.as_deref())
    }

    /// The value chosen.
    ///
    /// # Panics
    ///
    /// When no value is chosen.
    #[must_use]
    pub fn written(&self) -> &Written {
        self.value.as_ref().expect("a value is chosen")
    }
}

/// One value of `class` as the editor writes a literal of it: an integer of the classes that are
/// counted, a float of the floats, each given the class's dtype, a string given `Binary`,
/// `Categorical` or `Enum`, a string and a Boolean as they are written, and a null given the dtype
/// `Null`. `None` for a nested class
/// or a `Struct`, which the editor writes no literal of, or a class whose dtype a document cannot
/// write.
#[must_use]
pub fn one_of(class: Representative) -> Option<Literal> {
    if class.is_nested() || class == Representative::Struct {
        return None;
    }
    let word = || {
        DocumentDtype::new(class.example_dtype(), crate::asked_policy())
            .ok()
            .map(|dtype| dtype.to_string())
    };
    let (value, word) = match class {
        Representative::Float16 | Representative::Float32 | Representative::Float64 => {
            (Written::Float(1.0), Some(word()?))
        }
        Representative::String => (Written::String("1".to_owned()), None),
        // A document writes no literal of bytes: a string given the dtype `Binary` is one.
        Representative::Binary => (Written::String("1".to_owned()), Some(word()?)),
        // A value of a `Categorical` or an `Enum` is a string given the dtype.
        Representative::Categorical | Representative::Enum => {
            (Written::String("1".to_owned()), Some(word()?))
        }
        Representative::Boolean => (Written::Boolean(true), None),
        Representative::Null => (Written::Null, Some(word()?)),
        _ => (Written::Integer(1), Some(word()?)),
    };
    Some(Literal {
        value: Some(value),
        word,
    })
}

/// A null given the dtype of `class`, where a document can write one.
#[must_use]
pub fn null_of(class: Representative) -> Option<Literal> {
    if class.is_nested() || class == Representative::Struct {
        return None;
    }
    Some(Literal {
        value: Some(Written::Null),
        word: Some(
            DocumentDtype::new(class.example_dtype(), crate::asked_policy())
                .ok()?
                .to_string(),
        ),
    })
}

/// The classes Polars gives a numeric literal without an explicit dtype where it stands alone:
/// `Int32` for an integer it holds, `Int64` for one beyond it, and `Float64` for a float.
pub const FALLBACKS: [Representative; 3] = [
    Representative::Int32,
    Representative::Int64,
    Representative::Float64,
];

/// The class Polars gives `number`, a literal without an explicit dtype, where it stands alone, or
/// `None` for a value that is not numeric.
#[must_use]
pub fn falls_back_to(number: &Written) -> Option<Representative> {
    match number {
        Written::Integer(value) if i32::try_from(*value).is_ok() => Some(Representative::Int32),
        Written::Integer(_) => Some(Representative::Int64),
        Written::Float(_) => Some(Representative::Float64),
        _ => None,
    }
}

/// The lowest and the highest value of an integer class, and `None` for another class.
#[must_use]
pub const fn integer_bounds(class: Representative) -> Option<(i128, u128)> {
    Some(match class {
        Representative::Int8 => (i8::MIN as i128, i8::MAX as u128),
        Representative::Int16 => (i16::MIN as i128, i16::MAX as u128),
        Representative::Int32 => (i32::MIN as i128, i32::MAX as u128),
        Representative::Int64 => (i64::MIN as i128, i64::MAX as u128),
        Representative::Int128 => (i128::MIN, i128::MAX as u128),
        Representative::UInt8 => (0, u8::MAX as u128),
        Representative::UInt16 => (0, u16::MAX as u128),
        Representative::UInt32 => (0, u32::MAX as u128),
        Representative::UInt64 => (0, u64::MAX as u128),
        Representative::UInt128 => (0, u128::MAX),
        _ => return None,
    })
}

/// The decimal string of `text`, an integer written in decimal, and one more than its magnitude,
/// which no integer width limits.
fn one_more(text: &str) -> String {
    let mut digits: Vec<u8> = text.bytes().rev().map(|digit| digit - b'0').collect();
    let mut carry = true;
    for digit in &mut digits {
        if !carry {
            break;
        }
        *digit += 1;
        carry = *digit == 10;
        if carry {
            *digit = 0;
        }
    }
    if carry {
        digits.push(1);
    }
    digits
        .iter()
        .rev()
        .map(|digit| char::from(b'0' + digit))
        .collect()
}

/// The edges of an integer class as the decimal string of each: its lowest and highest value, and
/// one beyond each.
#[must_use]
pub fn integer_edges_of(class: Representative) -> Vec<String> {
    let Some((lowest, highest)) = integer_bounds(class) else {
        return Vec::new();
    };
    let below = if lowest == 0 {
        "-1".to_owned()
    } else {
        format!("-{}", one_more(&lowest.unsigned_abs().to_string()))
    };
    vec![
        below,
        lowest.to_string(),
        highest.to_string(),
        one_more(&highest.to_string()),
    ]
}

/// The largest finite value of a class of floats, and the number of bits of its significand, with
/// the one it does not store; `None` for another class.
#[must_use]
pub const fn float_bounds(class: Representative) -> Option<(f64, u32)> {
    match class {
        Representative::Float16 => Some((65_504.0, 11)),
        Representative::Float32 => Some((f32::MAX as f64, f32::MANTISSA_DIGITS)),
        Representative::Float64 => Some((f64::MAX, f64::MANTISSA_DIGITS)),
        _ => None,
    }
}

/// The integer classes.
pub fn integer_classes() -> impl Iterator<Item = Representative> {
    Representative::MEASURED
        .into_iter()
        .filter(|class| integer_bounds(*class).is_some())
}

/// The classes of floats.
pub fn float_classes() -> impl Iterator<Item = Representative> {
    Representative::MEASURED
        .into_iter()
        .filter(|class| float_bounds(*class).is_some())
}

/// The edges of every integer class, as the decimal string of each.
fn integer_edges() -> Vec<String> {
    integer_classes().flat_map(integer_edges_of).collect()
}

/// The limits below which every integer is a float of each class exactly, `2^bits`, and the
/// integers beside them.
fn exact_limits() -> Vec<i128> {
    let mut numbers = Vec::new();
    for class in float_classes() {
        let (_, bits) = float_bounds(class).expect("a class of floats");
        let limit = 1_i128 << bits;
        numbers.extend([limit - 1, limit, limit + 1, -limit]);
    }
    numbers
}

/// The integers a document writes that sit at an edge: the edges of every integer class that an
/// `i64` holds, the limits of exactness of the floats and the integers beside them, and the small
/// integers every rule meets. An edge no `i64` holds is a string of [`edge_strings`].
#[must_use]
pub fn edge_integers() -> Choices<Written> {
    let mut numbers: Vec<i64> = vec![-1, 0, 1, 2, 127, 128, 255, 256, 300, 70_000];
    numbers.extend(
        integer_edges()
            .iter()
            .filter_map(|edge| edge.parse::<i64>().ok())
            .chain(
                exact_limits()
                    .into_iter()
                    .filter_map(|number| i64::try_from(number).ok()),
            ),
    );
    numbers.sort_unstable();
    numbers.dedup();
    Choices::of(
        "value",
        numbers.into_iter().map(|number| {
            let written = Written::Integer(number);
            (written.label(), written)
        }),
    )
}

/// The group of an integer a quick run keeps one of: its sign and the smallest integer class that
/// holds it.
#[must_use]
pub fn sign_and_dtype_of_integer(number: i64) -> (i64, &'static str) {
    let classes = [
        ("Int8", i64::from(i8::MIN), i64::from(i8::MAX)),
        ("UInt8", 0, i64::from(u8::MAX)),
        ("Int16", i64::from(i16::MIN), i64::from(i16::MAX)),
        ("UInt16", 0, i64::from(u16::MAX)),
        ("Int32", i64::from(i32::MIN), i64::from(i32::MAX)),
        ("UInt32", 0, i64::from(u32::MAX)),
    ];
    let class = classes
        .iter()
        .find(|(_, lowest, highest)| (*lowest..=*highest).contains(&number))
        .map_or("Int64", |(class, _, _)| class);
    (number.signum(), class)
}

/// The floats a document writes at an edge: zero and negative zero, integral floats, floats that
/// round up or down to an integer, the edges of every integer class as floats, the limits of
/// exactness of every class of floats and the floats beside them, the largest finite value of each
/// class of floats and a float beyond it, and the smallest floats above zero. NaN and the
/// infinities are left out: a document writes a float as JSON, which holds neither.
#[must_use]
pub fn edge_floats() -> Choices<Written> {
    let mut numbers: Vec<f64> = vec![
        0.0,
        -0.0,
        1.0,
        -1.0,
        0.5,
        1.5,
        -1.5,
        2.5,
        0.999_999_9,
        100.0,
        300.0,
        f64::MIN_POSITIVE,
        5e-324,
        f64::from(f32::MIN_POSITIVE),
    ];
    for edge in integer_edges() {
        numbers.push(edge.parse::<f64>().expect("an integer reads as a float"));
    }
    for limit in exact_limits() {
        numbers.push(limit as f64);
        numbers.push(limit as f64 + 0.5);
    }
    for class in float_classes() {
        let (largest, _) = float_bounds(class).expect("a class of floats");
        numbers.push(largest);
        numbers.push(-largest);
        if largest < f64::MAX {
            // Halfway to the next power of two rounds to the infinity of the class.
            numbers.push(largest * 1.000_5);
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut axis = Choices::new("value");
    for number in numbers {
        let written = Written::Float(number);
        if seen.insert(written.label()) {
            axis = axis.with(written.label(), written);
        }
    }
    axis.leave_out(
        "NaN",
        "a document writes a float as JSON, which holds no NaN",
    )
    .leave_out(
        "inf",
        "a document writes a float as JSON, which holds no infinity",
    )
    .leave_out(
        "-inf",
        "a document writes a float as JSON, which holds no infinity",
    )
}

/// The strings a rule that reads a string may meet: the edges of every integer class as strings,
/// those no `i64` holds among them, numeric strings that are not integers, and words that are not
/// numeric or are a value of another dtype.
#[must_use]
pub fn edge_strings() -> Choices<Written> {
    let mut strings: Vec<String> = [
        "",
        "1d",
        "abc",
        "0",
        "-0",
        "1",
        "-1",
        "1.5",
        "300",
        "1e3",
        " 1",
        "true",
        "NaN",
        "inf",
        "-inf",
        "100000000",
        "9007199254740993",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    strings.extend(integer_edges());
    let mut seen = std::collections::BTreeSet::new();
    let mut axis = Choices::new("value");
    for string in strings {
        let written = Written::String(string);
        if seen.insert(written.label()) {
            axis = axis.with(written.label(), written);
        }
    }
    axis
}

/// The Booleans and the null.
#[must_use]
pub fn booleans_and_null() -> Choices<Written> {
    Choices::of(
        "value",
        [
            Written::Boolean(true),
            Written::Boolean(false),
            Written::Null,
        ]
        .into_iter()
        .map(|written| (written.label(), written)),
    )
}

/// Every value of every value type a literal is written as, at its edges.
#[must_use]
pub fn every_value() -> Choices<Written> {
    edge_integers()
        .and(edge_floats())
        .and(edge_strings())
        .and(booleans_and_null())
}

/// Every value of [`every_value`] at the run's [`Scale`]: a quick run keeps one value in `every` of
/// each value type, the first of each among them, so that no value type is skipped.
#[must_use]
pub fn values_of_run(every: usize) -> Choices<Written> {
    of_run(every_value(), every)
}

/// The values of `values` at the run's [`Scale`]: a quick run keeps one value in `every` of each
/// value type, the first of each among them, so that no value type is skipped.
#[must_use]
pub fn of_run(values: Choices<Written>, every: usize) -> Choices<Written> {
    let seen = std::cell::RefCell::new(std::collections::BTreeMap::<&str, usize>::new());
    values.one_of_each(
        Scale::of_run(),
        &format!("one value in every {every} of each value type"),
        |_, written| {
            let kind = match written {
                Written::Integer(_) => "an integer",
                Written::Float(_) => "a float",
                Written::String(_) => "a string",
                Written::Boolean(_) => "a Boolean",
                Written::Null => "a null",
            };
            let mut seen = seen.borrow_mut();
            let at = seen.entry(kind).or_default();
            let index = *at;
            *at += 1;
            (kind, index / every.max(1))
        },
    )
}

/// Every word of [`dtype_words`] at the run's [`Scale`]: a quick run keeps `none` and one of each
/// dtype group, each temporal class its own.
#[must_use]
pub fn dtype_words_of_run() -> Choices<Option<String>> {
    words_of_run(dtype_words())
}

/// The dtype words of `words` at the run's [`Scale`]: a quick run keeps `none` and one of each
/// dtype group, as [`dtype_group_of_run`](crate::axes::dtype_group_of_run) says.
#[must_use]
pub fn words_of_run(words: Choices<Option<String>>) -> Choices<Option<String>> {
    words.one_of_each(
        Scale::of_run(),
        "dtype group of class, each Datetime class its own",
        |label, _| Representative::from_name(label).map_or("none", crate::axes::dtype_group_of_run),
    )
}

/// The words of the dtypes a literal can be given in a document, each a scalar class whose dtype
/// the document can write, after `none`, a literal given no dtype. A class whose dtype the document
/// cannot write, and a nested one, which the editor has no literal for, are left out.
#[must_use]
pub fn dtype_words() -> Choices<Option<String>> {
    let mut axis = Choices::new("dtype").with("none", None);
    for class in Representative::MEASURED {
        if class.is_nested() || class == Representative::Struct {
            axis = axis.leave_out(
                class.name(),
                "the editor reads a literal of a scalar dtype only",
            );
            continue;
        }
        match DocumentDtype::new(class.example_dtype(), crate::asked_policy()) {
            Ok(word) => axis = axis.with(class.name(), Some(word.to_string())),
            Err(error) => {
                axis = axis.leave_out(
                    class.name(),
                    format!("a document holds no dtype word for it: {error}"),
                );
            }
        }
    }
    axis
}
