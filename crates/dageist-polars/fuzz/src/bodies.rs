//! Where each call of a document stands among the bodies of lists and arrays, and how often it
//! runs there, which the guards of a size multiply by. A body is an expression that a call
//! evaluates over the elements of a value, as `list.eval` does.
//!
//! # The rule
//!
//! A body runs once for each sub-list or sub-array, or for each element, and the guards do not know
//! which, so each run is counted as the larger. One evaluation of the call that holds a body runs
//! it at most as [`BodyKind`] says, of the most values that a column or a list of its receiver
//! holds, and the runs of a body in a body multiply.
//!
//! That most is that of the tables and connected lists, which the guards count already, times the
//! growth of the receiver: what the calls in it make a column or a list longer by, all multiplied,
//! those in a body of the receiver included. These calls make something longer ([`growth`]): a
//! range, a repeat, a list literal, `repeat_by`, `extend_constant`, a root that reads several
//! columns, a sample with replacement, a `hist`, a `reshape` with a zero dimension, a call that
//! puts columns or lists after one another and an explode. The guards cannot count a split, a
//! `find_many` or a `json_decode`, which make a list from a string or a binary; a `reshape` with
//! no zero dimension, which takes the values of lists and arrays at every depth; or a size that
//! they cannot read. Behind such a receiver the runs are not known, and each guard holds back the
//! call that it counts there.
//!
//! `struct.unnest`, and `struct.field` of anything but one name, make as many columns as the dtype
//! has fields, which the guards do not read, and Polars evaluates the rest of their expression once
//! for each column. So a guard holds back each call that it counts in a body in such an expression.
//! A call outside a body there is not held, for that would hold the cells of grids that are asked,
//! such as those of the fields of what `hist` gives. Its count can be too low: beside
//! `struct.unnest` it is counted as beside one column, and beside `struct.field` of several names
//! the guards that use [`range_size::evaluations`] count it once for each column of the tables,
//! whatever the number of fields.
//!
//! An array is as wide as the columns of the tables and `list.to_array` make it: a document writes
//! no `Array` dtype.
//!
//! The items of `struct.eval` and `struct.with_fields` are bodies over the fields of the struct.
//! Polars evaluates each item once for each evaluation of the call and builds all of it before it
//! checks its length, so an item is counted as a call in a body that runs once. A column or a list
//! there holds at most what the tables and the receiver of the call hold, which `len()` reads as
//! the larger of the rows and the struct. `field` gives the values of that field where the call
//! follows one column by its name or a subset of it, and is otherwise what the guards cannot read.
//!
//! The aggregate of a `pivot` is a body too, over the values of each group, and it multiplies
//! nothing here. The guards of the ranges, of `repeat_by`, of the shapes and of `extend_constant`
//! count its groups with the windows ([`range_size::evaluations`]). The guards of the samples and
//! of the windows count none: the groups of a column are a partition of its rows, and a sample
//! draws none for a group of no row.
//!
//! The guards read the names of the calls in the text of a document, so the rule holds before the
//! entries of the bodies are in the catalogue.

use dageist_catalog::Body;
use polars::prelude::DataType;
use serde_json::Value;

use crate::range_size::{self, Tables};
use crate::sample::reads_one_column;
use crate::{repeat_size, shape_size};

/// The calls whose items are bodies over the fields of the struct that they follow.
pub(crate) const STRUCT_BODIES: [&str; 2] = ["Expr.struct.eval", "Expr.struct.with_fields"];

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
        match dageist_catalog::entry(entry) {
            // A catalogued call says what its body is evaluated over. The aggregate of a `pivot`
            // is evaluated over the values of its groups, which this count takes with the windows.
            Some(entry) => match entry.body_parameter()?.1 {
                Body::ListElements => Some(Self::List),
                Body::ArrayElements => Some(Self::Array),
                Body::PrefixElements => Some(Self::Cumulative),
                Body::GroupValues | Body::StructFields => None,
            },
            None => None,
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
    /// `None` where a receiver around it holds what the guards cannot count, or where it stands in
    /// a body of an expression that reads fields of a struct that they do not read.
    pub(crate) runs: Option<Runs>,
    /// The most times the body of a call that holds one runs, or an element in it, for one
    /// evaluation of the calls outside every body around it, which is the elements that a
    /// `cumulative_eval` reads. `None` where the call holds no body, or where the runs are not
    /// known.
    pub(crate) body_runs: Option<u128>,
    /// The column of lists or arrays whose elements `element()` stands for, in the body that it
    /// stands in directly, where that body follows one column by its name.
    element: Option<&'a str>,
    /// The column of structs whose fields `field` reads, in an item of a body of the struct, where
    /// that body follows one column by its name.
    fields: Option<&'a str>,
}

impl<'a> Placed<'a> {
    /// The tables of the size of a call where it stands: in a body, a column or a list can hold
    /// more than the tables do, which `len()` reads there.
    pub(crate) fn tables<'t>(&self, mut tables: Tables<'t>) -> Tables<'t>
    where
        'a: 't,
    {
        tables.element = self.element;
        tables.fields = self.fields;
        match self.runs {
            Some(runs) if self.in_a_body => tables.widened(runs.values),
            _ => tables,
        }
    }
}

/// The one column that the root `root` of an expression reads by its name, where each of the
/// methods `before` keeps some of its values: the column of lists or arrays that `element()`
/// stands for in a body of the elements of what follows them, or the column of structs whose
/// fields `field` reads in a body of its fields.
fn column_read<'a>(root: &'a Value, before: &[Value]) -> Option<&'a str> {
    let arguments = root.get("arguments")?;
    let kept = before.iter().all(|method| {
        method
            .get("entry")
            .and_then(Value::as_str)
            .is_some_and(|entry| range_size::SUBSETS.contains(&entry))
    });
    (root.get("entry")?.as_str()? == "polars.col" && reads_one_column(arguments) && kept)
        .then(|| arguments.get("name")?.get("columns")?.get(0)?.as_str())
        .flatten()
}

#[derive(Clone, Copy)]
struct Around<'a> {
    in_a_body: bool,
    in_an_aggregate_of_a_pivot: bool,
    /// Whether it stands in an expression that reads fields which the guards do not read.
    beside_unread_fields: bool,
    runs: Option<Runs>,
    element: Option<&'a str>,
    fields: Option<&'a str>,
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

impl<'a: 't, 't> Walk<'a, 't> {
    /// Records the calls of `value`, which stands `around`, and gives the growth of the calls in it
    /// together.
    fn value(&mut self, value: &'a Value, around: Around<'a>) -> Option<u128> {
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
    fn together(
        &mut self,
        values: impl IntoIterator<Item = (&'a Value, Around<'a>)>,
    ) -> Option<u128> {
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
        mut around: Around<'a>,
    ) -> Option<u128> {
        around.beside_unread_fields |= std::iter::once(root)
            .chain(methods)
            .any(reads_unread_fields);
        let mut growth = self.value(root, around);
        for (at, method) in methods.iter().enumerate() {
            let entry = method.get("entry").and_then(Value::as_str);
            let made = match entry.and_then(|entry| Some((entry, BodyKind::of(entry)?))) {
                Some((entry, kind)) => {
                    let arguments = method.get("arguments").unwrap_or(&Value::Null);
                    let runs = around.runs.zip(growth).map(|(runs, growth)| {
                        let values = runs.values.saturating_mul(growth);
                        let width = self.widest.saturating_mul(growth);
                        Runs {
                            values,
                            times: runs.times.saturating_mul(kind.runs(values, width)),
                        }
                    });
                    self.record(entry, arguments, around, runs.map(|runs| runs.times));
                    let inside = Around {
                        in_a_body: true,
                        runs,
                        element: column_read(root, &methods[..at])
                            .filter(|_| matches!(kind, BodyKind::List | BodyKind::Array)),
                        fields: None,
                        ..around
                    };
                    self.value(arguments, inside)
                }
                None if entry.is_some_and(|entry| STRUCT_BODIES.contains(&entry)) => {
                    let arguments = method.get("arguments").unwrap_or(&Value::Null);
                    self.record(entry.unwrap_or_default(), arguments, around, None);
                    let inside = Around {
                        in_a_body: true,
                        runs: around.runs.zip(growth).map(|(runs, growth)| Runs {
                            values: runs.values.saturating_mul(growth),
                            times: runs.times,
                        }),
                        fields: column_read(root, &methods[..at]),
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

    fn record(
        &mut self,
        entry: &'a str,
        arguments: &'a Value,
        around: Around<'a>,
        body_runs: Option<u128>,
    ) {
        let unread = around.in_a_body && around.beside_unread_fields;
        self.found.push(Placed {
            entry,
            arguments,
            in_a_body: around.in_a_body,
            in_an_aggregate_of_a_pivot: around.in_an_aggregate_of_a_pivot,
            runs: around.runs.filter(|_| !unread),
            body_runs: body_runs.filter(|_| !unread),
            element: around.element,
            fields: around.fields,
        });
    }

    fn call(&mut self, entry: &'a str, arguments: &'a Value, around: Around<'a>) -> Option<u128> {
        self.record(entry, arguments, around, None);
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
        let mut tables = match around.runs {
            Some(runs) if around.in_a_body => self.tables.widened(runs.values),
            _ => self.tables,
        };
        tables.element = around.element;
        tables.fields = around.fields;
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

/// Each list of names of columns that `value` gives.
pub(crate) fn lists_of_names<'a>(value: &'a Value, found: &mut Vec<&'a [Value]>) {
    match value {
        Value::Object(map) => match map.get("columns") {
            Some(Value::Array(names)) => found.push(names),
            _ => map.values().for_each(|item| lists_of_names(item, found)),
        },
        Value::Array(items) => items.iter().for_each(|item| lists_of_names(item, found)),
        _ => {}
    }
}

/// Whether the columns that `arguments` name are not one column by its name, where they name any.
pub(crate) fn names_several(arguments: &Value) -> bool {
    let mut lists = Vec::new();
    lists_of_names(arguments, &mut lists);
    let names: Vec<&str> = lists
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    names.len() > 1 || names.iter().any(|name| is_a_pattern(name))
}

/// Whether `value` holds a call that makes as many columns as a dtype has fields, which the guards
/// do not read: `struct.unnest`, `struct.field` of anything but one name, or `field` of several
/// names. Polars evaluates each
/// call beside it in one expression once for each of them.
pub(crate) fn reads_unread_fields(value: &Value) -> bool {
    let mut found = Vec::new();
    range_size::calls(value, &mut found);
    found.iter().any(|(entry, arguments)| match *entry {
        "Expr.struct.unnest" => true,
        "Expr.struct.field" => !names_one_field(arguments),
        "polars.field" => one_field_read(arguments).is_none(),
        _ => false,
    })
}

/// Whether `arguments` of `struct.field` name one field by its name.
fn names_one_field(arguments: &Value) -> bool {
    let Some(given) = arguments.as_object() else {
        return false;
    };
    let name = arguments
        .get("name")
        .and_then(|name| name.get("field"))
        .and_then(Value::as_str);
    given.len() == 1 && name.is_some_and(|name| !is_a_pattern(name))
}

/// The name of the one field that `arguments` of `field` name, where they name one.
pub(crate) fn one_field_read(arguments: &Value) -> Option<&str> {
    match arguments.get("name")?.get("list")?.as_array()?.as_slice() {
        [name] => name.get("field")?.as_str(),
        _ => None,
    }
}

/// Whether Polars takes `name` for more than a name: the wildcard or a regular expression.
pub(crate) fn is_a_pattern(name: &str) -> bool {
    name == "*" || (name.starts_with('^') && name.ends_with('$'))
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
        // A root that reads several columns gives each call that puts them in one list as many.
        "polars.col" if !reads_one_column(arguments) => tables.columns,
        "polars.all" | "polars.exclude" | "polars.nth" => tables.columns,
        "polars.first" | "polars.last" if names_several(arguments) => tables.columns,
        // The bins of a `hist` are what no table holds. Bins between edges that are an expression
        // are no more than the values.
        "Expr.hist" => shape_size::binned(arguments)?,
        // A `reshape` with a zero dimension is given no value and makes the rows that its
        // dimensions say. Any other takes the values of the lists and arrays at every depth, and
        // can give them arrays of a width that the guards do not read.
        "Expr.reshape" => shape_size::reshaped(arguments).filter(|made| *made > 0)?,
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
        beside_unread_fields: false,
        runs: Some(Runs {
            values: tables.elements,
            times: 1,
        }),
        element: None,
        fields: None,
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

#[cfg(test)]
#[path = "bodies/tests.rs"]
mod tests;
