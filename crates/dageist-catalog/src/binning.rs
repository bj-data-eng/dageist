//! What a document alone says of `bin_intervals`, `bin_quantiles` and `bin_ranks`, and of the
//! arguments of the `cat` namespace that Python refuses.
//!
//! What these calls take of the column they follow, such as the dtype that breakpoints are cast
//! to, is judged by the walk.

use dageist_engine_contract::limits::MAX_BIN_COUNT;
use dageist_engine_contract::{Call, Dtype, EnumCategories, Rule, Value};

use crate::allowed::{ListElement, Representative, list_literal_dtype};

/// Where the bins of a binning method are: a count of them, or what bounds them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BinSpec<'a> {
    /// A count of bins.
    Count(u64),
    /// The breakpoints of `bin_intervals`.
    Breaks(&'a [Value]),
    /// The quantiles of `bin_quantiles` or the fractions of `bin_ranks`, by how many there are.
    Fractions(usize),
}

impl BinSpec<'_> {
    /// How many bins there are.
    #[must_use]
    pub const fn bins(&self) -> u64 {
        match *self {
            Self::Count(count) => count,
            Self::Breaks(breaks) => breaks.len() as u64 + 1,
            Self::Fractions(fractions) => fractions as u64 + 1,
        }
    }
}

/// The parameter of a binning method that says where its bins are, or `None` where `entry` is no
/// binning method.
#[must_use]
pub fn bin_parameter(entry: &str) -> Option<&'static str> {
    match entry {
        "Expr.bin_intervals" => Some("intervals"),
        "Expr.bin_quantiles" => Some("quantiles"),
        "Expr.bin_ranks" => Some("ranks"),
        _ => None,
    }
}

/// Whether the data decide where the bins of `call` are: `bin_quantiles`, `bin_ranks` and a count
/// given to `bin_intervals`. Polars takes no such call as an elementwise one.
#[must_use]
pub fn bins_by_the_data(call: &Call) -> bool {
    match call.entry_id() {
        "Expr.bin_quantiles" | "Expr.bin_ranks" => true,
        "Expr.bin_intervals" => matches!(call.argument("intervals"), Some(Value::Integer(_))),
        _ => false,
    }
}

/// What `call` gives as where its bins are, where it is a binning method that is given a form that
/// it takes.
#[must_use]
pub fn bin_spec(call: &Call) -> Option<BinSpec<'_>> {
    read_spec(call)?.ok()
}

/// The kinds of the values of a list of breakpoints, or `None` where an item is no literal.
fn breakpoint_elements(breaks: &[Value]) -> Option<Vec<ListElement>> {
    breaks
        .iter()
        .map(|item| match item {
            Value::Integer(_) => Some(ListElement::Integer),
            Value::Float(_) => Some(ListElement::Float),
            Value::String(_) => Some(ListElement::String),
            Value::Boolean(Some(_)) => Some(ListElement::Boolean),
            Value::Boolean(None) => Some(ListElement::Null),
            _ => None,
        })
        .collect()
}

/// The rule that refuses the labels, or where the bins are, before the column says anything, in
/// the order Python and Polars refuse them: the form of `labels`, the form of the other
/// argument, a count out of its bounds, the fractions, and a list of breakpoints that Python makes
/// no `Series` of.
#[must_use]
pub fn bin_arguments_refused(call: &Call) -> Option<(Rule, String)> {
    let parameter = bin_parameter(call.entry_id())?;
    if call.argument("labels").is_some() && read_labels(call).is_none() {
        return Some((
            Rule::BinLabelsAreOneForEachBin,
            "`labels` is no list of strings and not `False`".to_owned(),
        ));
    }
    match read_spec(call)? {
        Err(refused) => Some(refused),
        Ok(BinSpec::Breaks(breaks)) => {
            let Some(elements) = breakpoint_elements(breaks) else {
                return Some((
                    Rule::BinArgumentIsValid,
                    format!("`{parameter}` holds a value that is no literal"),
                ));
            };
            list_literal_dtype(&elements, None)
                .err()
                .map(|(_, said)| (Rule::BinBreaksAreValid, said))
        }
        Ok(_) => None,
    }
}

/// The dtype of a bin of `call`: an `Enum` of its labels, or `UInt32` where `labels` is `False`.
/// `None` where `labels` is not given in either form.
#[must_use]
pub fn bin_dtype(call: &Call) -> Option<Dtype> {
    Some(match read_labels(call)? {
        None => Dtype::UInt32,
        Some(labels) => Dtype::Enum(EnumCategories::listed_of(
            labels.into_iter().map(str::to_owned).collect(),
        )),
    })
}

/// The rule that refuses the list of labels of `call` for how many it holds or for a label that it
/// holds twice.
#[must_use]
pub fn bin_labels_refused(call: &Call) -> Option<(Rule, String)> {
    let bins = bin_spec(call)?.bins();
    let labels = read_labels(call)??;
    if labels.len() as u64 != bins {
        return Some((
            Rule::BinLabelsAreOneForEachBin,
            format!("{} labels for {bins} bins", labels.len()),
        ));
    }
    let twice = labels
        .iter()
        .enumerate()
        .find(|(at, label)| labels[..*at].contains(label))?
        .1;
    Some((
        Rule::BinLabelsAreOneForEachBin,
        format!("the label `{twice:?}` stands twice"),
    ))
}

/// Why the `length` of `cat.slice` cannot be, which Python cannot pass to Polars as the unsigned
/// integer it takes.
#[must_use]
pub fn category_slice_length_refused(call: &Call) -> Option<String> {
    if call.entry_id() != "Expr.cat.slice" {
        return None;
    }
    let Value::Integer(length) = call.argument("length")? else {
        return None;
    };
    (*length < 0).then(|| format!("`length={length}` is negative"))
}

/// The rule that refuses the `dtype` of `cat.to` where it is no `Categorical` and no `Enum`.
#[must_use]
pub fn category_target_refused(call: &Call) -> Option<(Rule, String)> {
    if call.entry_id() != "Expr.cat.to" {
        return None;
    }
    let Value::Dtype(dtype) = call.argument("dtype")? else {
        return None;
    };
    (!matches!(
        Representative::of(dtype.as_dtype()),
        Some(Representative::Categorical | Representative::Enum)
    ))
    .then(|| {
        (
            Rule::CatToTakesCategories,
            format!("`dtype` is `{}`", dtype.as_dtype()),
        )
    })
}

/// The labels of `call`: `Some(None)` for `False`, and `None` where `labels` is not given or is in
/// neither form.
fn read_labels(call: &Call) -> Option<Option<Vec<&str>>> {
    match call.argument("labels")? {
        Value::Boolean(Some(false)) => Some(None),
        Value::List(items) => items
            .iter()
            .map(|item| match item {
                Value::String(label) => Some(label.as_str()),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()
            .map(Some),
        _ => None,
    }
}

/// Where the bins of `call` are, or the rule that refuses what says so, where it is a binning
/// method that is given it.
fn read_spec(call: &Call) -> Option<Result<BinSpec<'_>, (Rule, String)>> {
    let entry = call.entry_id();
    let parameter = bin_parameter(entry)?;
    let given = call.argument(parameter)?;
    let form = || {
        (
            Rule::BinArgumentIsValid,
            format!("`{parameter}` is in no form that it takes"),
        )
    };
    let fractions = |values: &[f64]| {
        if let Some(outside) = values.iter().find(|value| !(0.0..=1.0).contains(*value)) {
            return Err((
                Rule::BinArgumentIsValid,
                format!("`{outside}` is not in `0 <= q <= 1`"),
            ));
        }
        if values.windows(2).any(|pair| pair[1] < pair[0]) {
            return Err((
                Rule::BinArgumentIsValid,
                format!("the fractions of `{parameter}` decrease"),
            ));
        }
        Ok(BinSpec::Fractions(values.len()))
    };
    Some(match given {
        Value::Integer(count) => match u64::try_from(*count) {
            Ok(count) if (1..=MAX_BIN_COUNT).contains(&count) => Ok(BinSpec::Count(count)),
            _ => Err((
                Rule::BinCountIsWithinBounds,
                format!("`{parameter}={count}`"),
            )),
        },
        Value::Float(value) if entry == "Expr.bin_quantiles" => fractions(&[*value]),
        Value::List(items) if entry == "Expr.bin_intervals" => Ok(BinSpec::Breaks(items)),
        Value::List(items) => match items
            .iter()
            .map(|item| match item {
                Value::Float(value) => Some(*value),
                #[allow(clippy::cast_precision_loss)]
                Value::Integer(value) => Some(*value as f64),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()
        {
            Some(values) => fractions(&values),
            None => Err(form()),
        },
        _ => Err(form()),
    })
}
