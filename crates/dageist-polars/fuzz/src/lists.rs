//! The list literals a document writes: `polars.lit` of a list of values, which is a scalar of the
//! dtype `List(T)`, and the axes the grids of them are built from.
//!
//! A list literal is made of the elements the editor writes, the value types of [`ElementDtype`], each a
//! literal the framework gives ([`literals::one_of`]). The sequences of value types are every order
//! of them, since Python infers the dtype of a list from the first element that is not null and
//! from what follows it, and the first is not the last. The values at the edges of every class are
//! the single elements of [`of_each_value`], which a dtype that the value does not fit refuses at
//! execution.
//!
//! What the axes leave out, they say: lists of lists, which a document does not hold.

use dageist_catalog::allowed::Representative;
use dageist_engine_contract::DocumentDtype;
use dageist_fuzz::grid::{Choices, Scale};
use serde_json::{Value, json};

use crate::doc;
use crate::literals::{self, Written};

/// The value type of an element a list literal holds: one of the value types a document writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ElementDtype {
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

impl ElementDtype {
    /// Every value type of an element, in the order the axes list them.
    pub const ALL: [Self; 5] = [
        Self::Integer,
        Self::Float,
        Self::String,
        Self::Boolean,
        Self::Null,
    ];

    /// The class the framework gives the value type a literal of.
    const fn class(self) -> Representative {
        match self {
            Self::Integer => Representative::Int64,
            Self::Float => Representative::Float64,
            Self::String => Representative::String,
            Self::Boolean => Representative::Boolean,
            Self::Null => Representative::Null,
        }
    }

    /// One element of the value type, as the framework writes a literal of its class.
    ///
    /// # Panics
    ///
    /// When the framework has no literal of the class.
    #[must_use]
    pub fn written(self) -> Written {
        literals::one_of(self.class())
            .expect("a literal of the class")
            .written()
            .clone()
    }
}

/// A list literal: the elements it holds, in order.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Listed {
    items: Vec<Written>,
}

impl Listed {
    /// The list of `items`.
    #[must_use]
    pub const fn of(items: Vec<Written>) -> Self {
        Self { items }
    }

    /// The elements, in order.
    #[must_use]
    pub fn items(&self) -> &[Written] {
        &self.items
    }

    /// The value type of each element, in order.
    #[must_use]
    pub fn element_dtypes(&self) -> Vec<ElementDtype> {
        self.items
            .iter()
            .map(|item| match item {
                Written::Integer(_) => ElementDtype::Integer,
                Written::Float(_) => ElementDtype::Float,
                Written::String(_) => ElementDtype::String,
                Written::Boolean(_) => ElementDtype::Boolean,
                Written::Null => ElementDtype::Null,
            })
            .collect()
    }

    /// The list as a document writes an argument.
    #[must_use]
    pub fn json(&self) -> Value {
        json!({ "list": self.items.iter().map(Written::json).collect::<Vec<_>>() })
    }

    /// The list for a label, with the value type of each element kept apart by its writing.
    #[must_use]
    pub fn label(&self) -> String {
        format!(
            "[{}]",
            self.items
                .iter()
                .map(Written::label)
                .collect::<Vec<_>>()
                .join(", ")
        )
    }

    /// The call `polars.lit` of the list, given the dtype `word` where it is one.
    #[must_use]
    pub fn call(&self, word: Option<&str>) -> Value {
        let mut arguments = json!({ "value": self.json() });
        if let Some(word) = word {
            arguments["dtype"] = doc::dtype(word);
        }
        doc::call("polars.lit", arguments)
    }

    /// The expression argument that is the list.
    #[must_use]
    pub fn expression(&self, word: Option<&str>) -> Value {
        doc::expression_from(self.call(word), Vec::new())
    }

    /// The label of the list given the dtype `word`.
    #[must_use]
    pub fn label_as(&self, word: Option<&str>) -> String {
        word.map_or_else(
            || self.label(),
            |word| format!("{} as {word}", self.label()),
        )
    }
}

/// Every sequence of value types of an element, of no element to `longest`.
fn every_sequence(longest: usize) -> Vec<Vec<ElementDtype>> {
    let mut all: Vec<Vec<ElementDtype>> = vec![Vec::new()];
    let mut last = all.clone();
    for _ in 0..longest {
        let mut next = Vec::new();
        for element_dtypes in &last {
            for element_dtype in ElementDtype::ALL {
                let mut longer = element_dtypes.clone();
                longer.push(element_dtype);
                next.push(longer);
            }
        }
        all.extend(next.clone());
        last = next;
    }
    all
}

/// Every list of value types of an element, of no element to `longest`.
#[must_use]
pub fn sequences(longest: usize) -> Choices<Listed> {
    let mut axis = Choices::new("elements");
    for element_dtypes in every_sequence(longest) {
        let list = Listed::of(
            element_dtypes
                .iter()
                .map(|element_dtype| element_dtype.written())
                .collect(),
        );
        axis = axis.with(list.label(), list);
    }
    axis.leave_out(
        "a list of lists",
        "a document holds a list literal, one deep: the elements it writes are numbers, \
         strings, flags and nulls",
    )
}

/// The longest sequence a quick run keeps whole: Python infers the dtype of a list from the first
/// element that is not null, from each that follows it and from whether a null stands among them,
/// so a list of three holds every order of two value types beside a null, and a longer one adds no
/// order.
pub const QUICK_LONGEST: usize = 3;

/// Every sequence of value types of an element to `longest`, which a quick run keeps to
/// [`QUICK_LONGEST`] elements, with the first of the longer ones.
#[must_use]
pub fn sequences_of_run(longest: usize) -> Choices<Listed> {
    sequences(longest).one_of_each(
        Scale::of_run(),
        "sequence of at most three element dtypes, and the first of the longer ones",
        |_, list| {
            let element_dtypes = list.element_dtypes();
            if element_dtypes.len() <= QUICK_LONGEST {
                (false, element_dtypes)
            } else {
                (true, Vec::new())
            }
        },
    )
}

/// The lists of one element for each value at the edges of the classes, and the empty list: a value
/// that a dtype given to the list does not hold is refused at execution.
#[must_use]
pub fn of_each_value() -> Choices<Listed> {
    let mut axis = Choices::new("elements").with("[]", Listed::of(Vec::new()));
    for (label, written) in literals::values_of_run(4).iter() {
        let list = Listed::of(vec![written.clone()]);
        axis = axis.with(format!("[{label}]"), list);
    }
    axis
}

/// The list of one element of `class`, and the dtype word that makes it a list of the class, where
/// a document writes the dtype of the class: the element is the literal the framework gives the
/// class, a `Date` and a `Time` as the string they are parsed from.
#[must_use]
pub fn one_of_class(class: Representative) -> Option<(Listed, String)> {
    if class.is_nested() || class == Representative::Struct {
        return None;
    }
    let word = DocumentDtype::new(class.example_dtype(), crate::asked_policy()).ok()?;
    let element = match class {
        Representative::Date => Written::String("2020-01-06".to_owned()),
        Representative::Time => Written::String("01:02:03".to_owned()),
        _ => literals::one_of(class)?.written().clone(),
    };
    Some((Listed::of(vec![element]), format!("List({word})")))
}

/// The strings a `Datetime`, a `Date` or a `Time` is parsed from, and one that none of them is
/// parsed from.
#[must_use]
pub fn temporal_strings() -> Choices<Listed> {
    Choices::of(
        "elements",
        [
            "2020-01-06",
            "2020-01-06T01:02:03",
            "2020-01-06T01:02:03+02:00",
            "2020-01-06T01:02:03Z",
            "01:02:03",
            "1d",
            "not a datetime",
        ]
        .into_iter()
        .map(|string| {
            let list = Listed::of(vec![Written::String(string.to_owned())]);
            (list.label(), list)
        }),
    )
}

/// The dtypes a list is given: `none`, a list of each scalar dtype a document writes, each scalar
/// dtype itself, which Python refuses for a list, and a list of lists.
#[must_use]
pub fn dtype_words() -> Choices<Option<String>> {
    let mut axis = Choices::new("dtype").with("none", None);
    for (label, word) in literals::dtype_words().iter() {
        if let Some(word) = word {
            axis = axis
                .with(format!("List({label})"), Some(format!("List({word})")))
                .with(format!("{label} itself"), Some(word.clone()));
        }
    }
    axis.with("List(List(Int64))", Some("List(List(Int64))".to_owned()))
        .leave_out(
            "Array(…)",
            "a document holds no dtype of an array, so a list cannot be given one",
        )
}

/// The dtypes of [`dtype_words`] at the run's [`Scale`]: a quick run keeps `none`, and of the
/// dtypes of a list and of the scalar ones themselves one of each dtype group, each temporal class
/// its own.
#[must_use]
pub fn dtype_words_of_run() -> Choices<Option<String>> {
    dtype_words().one_of_each(
        Scale::of_run(),
        "dtype group of the class of the element dtype, each Datetime class its own, as a list and as itself",
        |label, _| {
            let (itself, inner) = label
                .strip_suffix(" itself")
                .map_or((false, label), |inner| (true, inner));
            let inner = inner
                .strip_prefix("List(")
                .and_then(|inner| inner.strip_suffix(')'))
                .unwrap_or(inner);
            (
                itself,
                Representative::from_name(inner).map_or("none", crate::axes::dtype_group_of_run),
                label == "List(List(Int64))",
            )
        },
    )
}
