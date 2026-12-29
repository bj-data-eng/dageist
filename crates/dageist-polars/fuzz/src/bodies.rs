//! Where each call of a document stands among the bodies of lists and arrays, and how often it
//! runs there, which the guards of a size multiply by. A body is an expression that a call
//! evaluates over the elements of a value, as `list.eval` does.
//!
//! # The rule
//!
//! A body runs once for each sub-list or for each element, and the guards do not know which, so
//! each run is counted as the larger. One evaluation of the call that holds a body runs it at most
//! as [`BodyKind`] says, of the most values that a column or a list of its receiver holds, and the
//! runs of a body in a body multiply.
//!
//! That most is that of the tables and connected lists, which the guards count already, times the
//! growth of the receiver:
//! what the calls in it make a column or a list longer by, all multiplied, those in a body of the
//! receiver included. A range, a repeat, a list literal, `repeat_by`, `extend_constant`, a sample
//! with replacement, a `hist`, a `reshape` with a zero dimension, a call that puts columns or lists
//! after one another and an explode make something longer ([`growth`]). A split, a `find_many` and
//! a `json_decode` make a list from a string or a binary, whose elements no guard counts, as none
//! counts a size that the guards cannot read. Behind such a receiver the runs are not known, and
//! each guard holds back the call that it counts there.
//!
//! The aggregate of a `pivot` is a body too, which runs once for each group. The guards count
//! those runs with the windows ([`range_size::evaluations`]), so it multiplies nothing here.
//!
//! The guards read the names of the calls in the text of a document, so the rule holds before the
//! entries of the bodies are in the catalogue.

use polars::prelude::DataType;
use serde_json::Value;

use crate::range_size::{self, Tables};
use crate::{repeat_size, shape_size};

/// The entry whose aggregate is a body over the values of each group.
const PIVOT: &str = "LazyFrame.pivot";

/// The parameter of [`PIVOT`] that is the body.
const AGGREGATE: &str = "aggregate_function";

/// The calls that put the columns or the lists they are given after one another, or side by side
/// in one array. A method puts what it follows before them.
const COMBINED_METHODS: [&str; 4] = [
    "Expr.append",
    "Expr.list.concat",
    "Expr.list.set_symmetric_difference",
    "Expr.list.set_union",
];
const COMBINED_FUNCTIONS: [&str; 3] = ["polars.concat_arr", "polars.concat_list", "polars.list"];

/// The calls that make a list from a string or a binary.
const MADE_OF_STRINGS: [&str; 6] = [
    "Expr.bin.find_many",
    "Expr.str.extract_all",
    "Expr.str.extract_many",
    "Expr.str.find_many",
    "Expr.str.json_decode",
    "Expr.str.split",
];

/// The kind of a body, which says how often one evaluation of the call that holds it runs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BodyKind {
    /// Over the elements of each sub-list.
    List,
    /// Over the elements of each sub-array, which has its width of them in a null row too.
    Array,
    /// Over each prefix of the values.
    Cumulative,
}

impl BodyKind {
    /// The kind of the body that the call `entry` evaluates, where it evaluates one over the
    /// elements of a value.
    pub(crate) fn of(entry: &str) -> Option<Self> {
        match entry {
            "Expr.list.agg" | "Expr.list.eval" | "Expr.list.filter" => Some(Self::List),
            "Expr.arr.agg" | "Expr.arr.eval" => Some(Self::Array),
            "Expr.cumulative_eval" => Some(Self::Cumulative),
            _ => None,
        }
    }

    /// The most times one evaluation of the call runs its body, or an element in it, where its
    /// receiver holds at most `values` values and an array at most `width` elements.
    fn runs(self, values: u128, width: u128) -> u128 {
        match self {
            Self::List => values,
            Self::Array => values.max(width),
            // The prefixes of `n` values hold `n (n + 1) / 2` together.
            Self::Cumulative => values.saturating_mul(values.saturating_add(1)) / 2,
        }
    }
}

/// How often a call runs, where the receiver of each body around it can be counted.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Runs {
    /// The most values that a column or a list holds where the call stands.
    pub(crate) values: u128,
    /// The most times the bodies around the call run it for one evaluation of the call outside
    /// them: 1 outside a body.
    pub(crate) times: u128,
}

impl Runs {
    /// The most values of the two, and the most times.
    pub(crate) fn most(self, other: Self) -> Self {
        Self {
            values: self.values.max(other.values),
            times: self.times.max(other.times),
        }
    }
}

/// A call of a document and where it stands.
#[derive(Debug)]
pub(crate) struct Placed<'a> {
    pub(crate) entry: &'a str,
    pub(crate) arguments: &'a Value,
    /// Whether it stands in a body of a list, an array or a cumulative evaluation.
    pub(crate) in_a_body: bool,
    /// Whether it stands in the aggregate of a `pivot`.
    pub(crate) in_an_aggregate_of_a_pivot: bool,
    /// `None` where a receiver around it holds what the guards cannot count.
    pub(crate) runs: Option<Runs>,
}

impl Placed<'_> {
    /// The tables of the size of a call where it stands: in a body, a column or a list can hold
    /// more than the tables do, which `len()` reads there.
    pub(crate) fn tables<'t>(&self, tables: Tables<'t>) -> Tables<'t> {
        match self.runs {
            Some(runs) if self.in_a_body => tables.widened(runs.values),
            _ => tables,
        }
    }
}

#[derive(Clone, Copy)]
struct Around {
    in_a_body: bool,
    in_an_aggregate_of_a_pivot: bool,
    runs: Option<Runs>,
}

struct Walk<'a, 't> {
    tables: Tables<'t>,
    /// The widest array of the tables and of what the document makes, or 1.
    widest: u128,
    found: Vec<Placed<'a>>,
}

/// The product of two growths, where both are known.
fn times(first: Option<u128>, second: Option<u128>) -> Option<u128> {
    Some(first?.saturating_mul(second?))
}

impl<'a> Walk<'a, '_> {
    /// Records the calls of `value`, which stands `around`, and gives the growth of the calls in it
    /// together.
    fn value(&mut self, value: &'a Value, around: Around) -> Option<u128> {
        match value {
            Value::Object(map) => {
                match (
                    map.get("root"),
                    map.get("methods").and_then(Value::as_array),
                ) {
                    (Some(root), Some(methods)) => self.expression(root, methods, around),
                    _ => match map.get("entry").and_then(Value::as_str) {
                        Some(entry) => {
                            let arguments = map.get("arguments").unwrap_or(&Value::Null);
                            self.call(entry, arguments, around)
                        }
                        None => self.together(map.values().map(|item| (item, around))),
                    },
                }
            }
            Value::Array(items) => self.together(items.iter().map(|item| (item, around))),
            _ => Some(1),
        }
    }

    /// The growth of the calls of `values` together, each of which stands as it says. Every value
    /// is walked, so that the calls after one that cannot be counted are recorded too.
    fn together(&mut self, values: impl IntoIterator<Item = (&'a Value, Around)>) -> Option<u128> {
        let mut growth = Some(1);
        for (value, around) in values {
            growth = times(growth, self.value(value, around));
        }
        growth
    }

    /// An expression of `root` and `methods`, where a method that holds a body reads as its
    /// receiver the root and every method before it.
    fn expression(
        &mut self,
        root: &'a Value,
        methods: &'a [Value],
        around: Around,
    ) -> Option<u128> {
        let mut growth = self.value(root, around);
        for method in methods {
            let entry = method.get("entry").and_then(Value::as_str);
            let made = match entry.and_then(|entry| Some((entry, BodyKind::of(entry)?))) {
                Some((entry, kind)) => {
                    let arguments = method.get("arguments").unwrap_or(&Value::Null);
                    self.record(entry, arguments, around);
                    let runs = around.runs.zip(growth).map(|(runs, growth)| {
                        let values = runs.values.saturating_mul(growth);
                        let width = self.widest.saturating_mul(growth);
                        Runs {
                            values,
                            times: runs.times.saturating_mul(kind.runs(values, width)),
                        }
                    });
                    let inside = Around {
                        in_a_body: true,
                        runs,
                        ..around
                    };
                    self.value(arguments, inside)
                }
                None => self.value(method, around),
            };
            growth = times(growth, made);
        }
        growth
    }

    fn record(&mut self, entry: &'a str, arguments: &'a Value, around: Around) {
        self.found.push(Placed {
            entry,
            arguments,
            in_a_body: around.in_a_body,
            in_an_aggregate_of_a_pivot: around.in_an_aggregate_of_a_pivot,
            runs: around.runs,
        });
    }

    fn call(&mut self, entry: &'a str, arguments: &'a Value, around: Around) -> Option<u128> {
        self.record(entry, arguments, around);
        let made = match arguments {
            Value::Object(given) if entry == PIVOT => {
                self.together(given.iter().map(|(name, argument)| {
                    let mut inside = around;
                    inside.in_an_aggregate_of_a_pivot |= name == AGGREGATE;
                    (argument, inside)
                }))
            }
            _ => self.value(arguments, around),
        };
        let tables = match around.runs {
            Some(runs) if around.in_a_body => self.tables.widened(runs.values),
            _ => self.tables,
        };
        times(made, growth(entry, arguments, &tables))
    }
}

/// The number of expressions that `arguments` give, each alone or in a list.
fn inputs(arguments: &Value) -> u128 {
    let Some(given) = arguments.as_object() else {
        return 0;
    };
    given
        .values()
        .map(|argument| match argument.get("list") {
            Some(Value::Array(items)) => items.len() as u128,
            _ => u128::from(argument.get("expression").is_some()),
        })
        .sum()
}

/// The elements of the list that `polars.lit` given `arguments` holds, or 1.
fn literal_elements(arguments: &Value) -> u128 {
    arguments
        .get("value")
        .and_then(|value| value.get("list"))
        .and_then(Value::as_array)
        .map_or(1, |items| items.len() as u128)
}

/// The most times longer than what it is given the call `entry` given `arguments` can make a column
/// or a list, on `tables`: 1 where it makes none longer, and `None` where the guards cannot count
/// it.
fn growth(entry: &str, arguments: &Value, tables: &Tables<'_>) -> Option<u128> {
    let count = |name: &str| range_size::count(arguments.get(name)?, tables);
    let made = match entry {
        "Expr.repeat_by" => repeat_size::count_of(arguments, tables)?,
        "polars.lit" => literal_elements(arguments),
        // The bins of a `hist` and the rows that a `reshape` makes of no value are what no table
        // holds. Bins between edges that are an expression are no more than the values.
        "Expr.hist" => shape_size::binned(arguments)?,
        "Expr.reshape" => shape_size::reshaped(arguments)?,
        "Expr.extend_constant" => count("n")?.saturating_add(1),
        "Expr.sample" | "Expr.list.sample" if crate::sample::replaces(arguments) => {
            match (arguments.get("n"), arguments.get("fraction")) {
                (None, None) => 1,
                (Some(_), _) => count("n")?,
                (None, Some(_)) => count("fraction")?,
            }
        }
        "Expr.arr.explode" | "Expr.explode" | "Expr.list.explode" => tables.elements,
        _ if MADE_OF_STRINGS.contains(&entry) => return None,
        _ if COMBINED_METHODS.contains(&entry) => inputs(arguments).saturating_add(1),
        _ if COMBINED_FUNCTIONS.contains(&entry) => inputs(arguments),
        _ if range_size::makes_values(entry) => range_size::values_made(entry, arguments, tables)?,
        _ => 1,
    };
    Some(made.max(1))
}

/// The widest array of `dtype`, at every depth, or 1.
fn width_of(dtype: &DataType) -> u128 {
    match dtype {
        DataType::Array(inner, width) => (*width as u128).max(width_of(inner)),
        DataType::List(inner) => width_of(inner),
        DataType::Struct(fields) => fields
            .iter()
            .map(|field| width_of(field.dtype()))
            .max()
            .unwrap_or(1),
        _ => 1,
    }
}

/// The widest array that `value` makes: the width of `list.to_array`.
fn widest_in(value: &Value) -> u128 {
    match value {
        Value::Array(items) => items.iter().map(widest_in).max().unwrap_or(1),
        Value::Object(map) => {
            let to_array = map.get("entry").and_then(Value::as_str) == Some("Expr.list.to_array");
            let width = map
                .get("arguments")
                .filter(|_| to_array)
                .and_then(|arguments| arguments.get("width")?.get("integer")?.as_u64())
                .map_or(1, u128::from);
            map.values().map(widest_in).fold(width, u128::max)
        }
        _ => 1,
    }
}

/// Every call of the fragments `read` of a document, and where each stands on `tables`.
pub(crate) fn placed<'a>(read: &'a [Value], tables: Tables<'_>) -> Vec<Placed<'a>> {
    let widest = tables
        .frames
        .iter()
        .flat_map(|table| table.columns())
        .map(|column| width_of(column.dtype()))
        .chain(read.iter().map(widest_in))
        .max()
        .unwrap_or(1);
    let mut walk = Walk {
        tables,
        widest,
        found: Vec::new(),
    };
    let around = Around {
        in_a_body: false,
        in_an_aggregate_of_a_pivot: false,
        runs: Some(Runs {
            values: tables.elements,
            times: 1,
        }),
    };
    for parsed in read {
        walk.value(parsed, around);
    }
    walk.found
}

/// Whether a call of the fragments `read` of which `is` holds stands as `stands` says, whatever
/// the tables are.
pub(crate) fn any_stands(
    read: &[Value],
    is: impl Fn(&str) -> bool,
    stands: fn(&Placed<'_>) -> bool,
) -> bool {
    placed(read, Tables::of(&[], &[]))
        .iter()
        .any(|call| is(call.entry) && stands(call))
}

/// The call among `calls` that is given `arguments`, by where they are in the text read.
pub(crate) fn of<'p, 'a>(calls: &'p [Placed<'a>], arguments: &Value) -> Option<&'p Placed<'a>> {
    calls
        .iter()
        .find(|call| std::ptr::eq(call.arguments, arguments))
}
