//! The output names of an expression, and the checks for a repeated name in the keys of a join or
//! the items of a select.
//!
//! # What a call does to a name
//!
//! `alias` and the methods of `name` change the name of the column that a step writes. The call
//! that comes last decides, so `col("a").alias("b").name.prefix("p_")` is `p_b` and
//! `col("a").name.prefix("p_").alias("b")` is `b`. Each call keeps the dtype of its receiver.
//!
//! - `alias(name)` gives `name`.
//! - `name.prefix(p)` and `name.suffix(s)` give the name with `p` before it or `s` after it.
//! - `name.strip_prefix(p)` and `name.strip_suffix(s)` give the name without `p` at its start or
//!   `s` at its end. They remove it once.
//! - `name.to_lowercase()` and `name.to_uppercase()` give the name in the case that Rust gives its
//!   characters.
//! - `name.replace(pattern, value, literal)` gives the name with every match replaced.
//! - `name.keep()` gives the name of the first column that the expression reads.
//! - `name.prefix_fields(p)` and `name.suffix_fields(s)` leave the name of the column unchanged.
//!
//! The entries of `name` are the native methods of the same names, except `strip_prefix` and
//! `strip_suffix`. Python builds these two with `name.map` of a function that calls `removeprefix`
//! or `removesuffix`. A document holds no Python function, so the builder writes the same function
//! in Rust. `name.map` and `name.map_fields` are left out for this reason.
//!
//! In `name.replace`, a `$` in `value` is a group where `pattern` is a regular expression. It is a
//! literal string where `literal` is set. `prefix_fields` and `suffix_fields` change the names of
//! the fields of the struct that the column holds. A field that is read after them is looked up
//! under the new name. `col("s").name.prefix_fields("p_").struct.field("x")` is refused by
//! `field-is-of-the-struct`, and `field("p_x")` is the field.
//!
//! # Several columns
//!
//! The walk carries one name for each column that the expression writes, and one root, which is the
//! column that `name.keep` goes back to. A `col` of several names, or of `more_names`, and an
//! unnest of a struct of several fields give several columns. Each column keeps its own name, and a
//! method of `name` applies to each. `keep` gives the columns that the expression reads. `alias` of
//! several columns writes its name for each, which Polars refuses as an output name that is
//! repeated. Polars drops a name that it has met, so `col("a", "b", "a")` is the two columns `a`
//! and `b`.
//!
//! A call that is given the several columns of a `col` as an input writes one column for each
//! column that its inputs expand into. Some calls make one function of all these columns. They
//! write one column, named for the first of them, and the root is that column.
//! `flattens_its_inputs` lists these calls. Polars decides which a call is in
//! `function_input_wildcard_expansion` of its `polars-plan`. An operator, `corr`, `arctan2` and
//! `format` are made again for each column, so they write each column.
//!
//! # The root
//!
//! The root is the first column that Polars finds in the expression, in the order in which it reads
//! the expression. This order is the order of the arguments as the catalogue declares them, not as
//! a document gives them. A condition is read as its `then` values, its `otherwise` values and then
//! its predicates from the last to the first. The key of a constraint is read before its value. The
//! root is one of four things:
//!
//! - a column that is named
//! - several columns that are named, each kept under its own name
//! - columns whose first the walk leaves unnamed, such as a pattern, a connected list or a root
//!   that is yet to be chosen
//! - none, for an expression that reads zero columns
//!
//! # Where the walk gives no name
//!
//! The walk gives a name for each expression except three kinds. The first kind is a `col` that
//! picks columns by a pattern. The walk cannot match a pattern against the columns of a table. The
//! second kind is a `name.replace` with a pattern that the walk cannot read. Such a pattern holds a
//! character that a regular expression gives a meaning to, or its `value` holds a `$`. The third
//! kind is a `keep` after one of these.
//!
//! The grid counts these cells with a `Known` line. The grid `output_names` compares each name that
//! the walk gives with the name that Polars resolves, in the in-memory engine and in the streaming
//! engine.
//!
//! The walk uses the names in four tasks. It pairs the keys of a join. It names the fields of
//! `polars.struct`. It names the columns that a group by gives. It compares two items of a select
//! where one of them reads a field of a struct.
//!
//! # Rules
//!
//! - `alias-is-no-join-key`: the rule refuses `alias` in a join key, whatever the rows. It refuses
//!   `row_index`, `ones` and `zeros` too, which Python builds with an alias. The methods of `name`
//!   are no alias, so a key can hold them after a column that it reads.
//! - `name-keep-needs-a-column`: `name.keep` follows an expression that reads a column. Numeric
//!   literals, string literals, the count of rows and a range of numeric literals read no column.
//! - `pattern-is-valid`: the pattern of `name.replace` is a regular expression that Polars can
//!   read, as the patterns of the string methods are. `literal` makes it a literal string.
//! - `written-names-are-distinct`: the items of `select` and `with_columns` write distinct names,
//!   the fields that `struct.unnest` and `struct.field` write included. Polars refuses two items
//!   that write one name.
//!
//! The tables refuse `prefix_fields` and `suffix_fields` of an expression that is no struct, as
//! Polars does, and a list of structs as well.

use super::by_index::{Picked, is_by_index, picked};
use super::literals::is_an_integer_or_float_cast_literal;
use super::structs::struct_inputs;
use super::time::{DATETIME_PARTS, DURATION_PARTS, all_parts_fold};
use super::{WalkRefusal, WalkedCall, Walker};
use crate::allowed::{Ending, Fields};
use dageist_catalog::allowed::{
    Context, Outer, rule_forbids_a_name_written_twice, rule_forbids_a_repeated_pair_of_key_names,
    rule_refusal_because,
};
use dageist_engine_contract::polars::QuestionContext;
use dageist_engine_contract::{
    Call, EngineError, Expression, Location, Root, Schema, Segment, Value,
};

/// Whether the parameter `parameter` of `step` holds a list of keys, whose items
/// each hold a key.
fn left_is_many(step: &Call, parameter: &str) -> bool {
    matches!(step.argument(parameter), Some(Value::List(_)))
}

/// What the names of an expression are read against: the questions the engine answers, and the
/// table whose columns a function that selects them by index picks, where it is known.
#[derive(Clone, Copy)]
pub(super) struct Reading<'a> {
    pub(super) questions: QuestionContext<'a>,
    /// The expressions of the document that gave no expression, by address, as the walk found
    /// them.
    pub(super) gave_none: &'a std::collections::HashSet<usize>,
    pub(super) schema: Option<&'a Schema>,
    /// Whether the expression stands in the aggregate of a pivot, where Polars reads the rows of
    /// the group as the values `element()` stands for.
    pub(super) pivot: bool,
}

/// The output name Polars gives a join's key: the column the expression reads
/// first, whatever methods follow it, `literal` for a literal, and for a
/// condition the name of the first value it gives, then what the name methods
/// do to it. `None` where it is not known: a root that expands to several
/// columns or names them by a pattern, an input, a hole. A key is never given
/// a name by an alias, which Polars refuses in a join's key.
fn key_name(key: &Expression, reading: Reading<'_>) -> Result<Option<String>, EngineError> {
    // What a field read or an unnest of fields not known here names it by, as the walk does.
    let name = root_output_name(key.root(), key.methods(), reading)?;
    let root = root_of(key, reading);
    Ok(key
        .methods()
        .iter()
        .fold(name, |name, method| name_after(method, name, None, &root)))
}

/// The column whose name `name.keep` keeps: the first column node Polars finds in the expression,
/// going through it as its `ArenaExprIter` does, which is the order its calls and their arguments
/// are made in, not the order they are written in: a condition gives what it gives, then what it
/// gives otherwise, then its predicates, last to first, and the arguments of a call go in the order
/// of the function Python calls, which is the order of the entry's parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum RootName {
    /// The first column read is this one.
    Named(String),
    /// The first node is a `col` that names several columns, which Polars expands: each keeps its
    /// own.
    Several(Vec<String>),
    /// The expression reads columns the walk cannot name the first of: a pattern, a connected list
    /// or a root not chosen yet.
    Unknown,
    /// The expression reads no column at all, so that `name.keep` has no name to keep.
    Absent,
}

impl RootName {
    /// What the first of two leaves, the one before and the next, says.
    fn or(self, next: impl FnOnce() -> Self) -> Self {
        match self {
            Self::Absent => next(),
            decided => decided,
        }
    }
}

/// Whether a call makes one function of every column its expressions expand into, where a call
/// that is not one is made of each of them, as many outputs as there are columns. Polars decides it
/// where it expands an expression, in `function_input_wildcard_expansion` of
/// `polars-plan/src/plans/conversion/dsl_to_ir/expr_expansion.rs`: the horizontal functions,
/// `coalesce`, `concat_str`, `concat_list`, `concat_arr`, `struct`, the running sums across columns
/// and the concatenation of lists take the columns of all their inputs as their inputs, one output
/// named for the first of them. Every other call, `fill_null`, an operator, `sort_by`, `over`,
/// `corr`, `format` and `datetime` among them, is made again for each column an input expands into.
///
/// The list holds the calls the catalogue has. Polars' function also flattens `AsList`
/// (`polars.list`, which is not `concat_list`: `as_list` in
/// `polars-plan/src/dsl/functions/concat.rs` makes it), `ConcatExpr` (`concat` of expressions),
/// `RowEncode`, `fold`, `reduce` and their cumulative forms, which the catalogue leaves out; a
/// batch that catalogues one adds it here, with a root in the grid of the names that holds
/// it.
pub(super) fn flattens_its_inputs(entry: &str) -> bool {
    matches!(
        entry,
        "polars.all_horizontal"
            | "polars.any_horizontal"
            | "polars.min_horizontal"
            | "polars.max_horizontal"
            | "polars.sum_horizontal"
            | "polars.mean_horizontal"
            | "polars.coalesce"
            | "polars.concat_str"
            | "polars.concat_list"
            | "polars.concat_arr"
            | "polars.struct"
            | "polars.cum_sum_horizontal"
            | "Expr.list.concat"
    )
}

impl RootName {
    /// What the root is where the call that follows it makes one column of the several it names.
    fn flattened(self, entry: &str) -> Self {
        match self {
            Self::Several(mut names) if flattens_its_inputs(entry) => Self::Named(names.remove(0)),
            root => root,
        }
    }
}

/// The first column an expression reads.
pub(super) fn root_of(expression: &Expression, reading: Reading<'_>) -> RootName {
    root_through(expression, expression.methods().len(), reading)
}

/// Whether the call of `entry` makes a condition: what follows `polars.when`, up to its
/// `otherwise`.
fn makes_a_condition(entry: &str) -> bool {
    matches!(
        entry,
        "When.then"
            | "ChainedWhen.then"
            | "Then.when"
            | "ChainedThen.when"
            | "Then.otherwise"
            | "ChainedThen.otherwise"
    )
}

/// The columns a `col` names, in order, where the walk knows them all: none where one is a pattern.
/// Polars drops a name it has met, so `col("a", "b", "a")` is two columns, `a` and `b`.
pub(super) fn named_by_col(root: &Call) -> Option<Vec<String>> {
    if root.entry_id() != "polars.col" {
        return None;
    }
    let Some(Value::Columns(first)) = root.argument("name") else {
        return None;
    };
    let mut names = first.clone();
    match root.argument("more_names") {
        Some(Value::List(items)) => {
            for item in items {
                let Value::Columns(more) = item else {
                    return None;
                };
                names.extend(more.iter().cloned());
            }
        }
        Some(_) => return None,
        None => {}
    }
    let mut seen = std::collections::HashSet::new();
    names.retain(|name| seen.insert(name.clone()));
    (!names.is_empty()
        && !names
            .iter()
            .any(|name| dageist_catalog::allowed::is_a_pattern(name)))
    .then_some(names)
}

/// Whether a `col` names columns the walk cannot name, for a name of it is a pattern.
pub(super) fn picks_by_a_pattern(root: &Root) -> bool {
    matches!(root, Root::Call(call)
        if call.entry_id() == "polars.col" && named_by_col(call).is_none())
}

/// The first column the root of an expression reads and the first `methods` calls after it, the
/// expression as `name.keep` finds it where it stands after them: what a later call is given is no
/// part of it, for `lit(1).name.keep().add(col("a"))` keeps the name of no column.
pub(super) fn root_through(
    expression: &Expression,
    methods: usize,
    reading: Reading<'_>,
) -> RootName {
    let methods = &expression.methods()[..methods.min(expression.methods().len())];
    match expression.root() {
        Root::Call(call) if call.entry_id() == "polars.when" => {
            // A condition is a ternary, which Polars goes through as its `then`, its `otherwise`
            // and its predicate, so the values come in the order they are written, then
            // the predicates, the last one first.
            let made = methods
                .iter()
                .position(|method| !makes_a_condition(method.entry_id()))
                .unwrap_or(methods.len());
            let (made, rest) = methods.split_at(made);
            let values = made.iter().filter(|method| {
                matches!(
                    method.entry_id(),
                    "When.then" | "ChainedWhen.then" | "Then.otherwise" | "ChainedThen.otherwise"
                )
            });
            let predicates = std::iter::once(call)
                .chain(made.iter().filter(|method| {
                    matches!(method.entry_id(), "Then.when" | "ChainedThen.when")
                }));
            let condition = values
                .fold(RootName::Absent, |root, value| {
                    root.or(|| root_in_arguments(value, reading))
                })
                .or(|| {
                    predicates
                        .collect::<Vec<_>>()
                        .into_iter()
                        .rev()
                        .fold(RootName::Absent, |root, predicate| {
                            root.or(|| root_in_arguments(predicate, reading))
                        })
                });
            rest.iter().fold(condition, |root, method| {
                root.flattened(method.entry_id())
                    .or(|| root_in_arguments(method, reading))
            })
        }
        start => {
            let first = match start {
                Root::Call(call) if call.entry_id() == "polars.col" => match named_by_col(call) {
                    Some(mut names) if names.len() == 1 => RootName::Named(names.remove(0)),
                    Some(names) => RootName::Several(names),
                    None => RootName::Unknown,
                },
                // A pivot's aggregate counts the rows of a group, or stands for the values of it,
                // as a read of the values it aggregates, so what does either finds a name to keep:
                // Polars puts the values in place of `element()` before it reads the names. Inside
                // `Expr.list.eval` in that aggregation Polars refuses `name.keep` of an inner
                // `element()`, which this arm would allow once `list.eval` is catalogued.
                Root::Call(call)
                    if reading.pivot
                        && matches!(
                            call.entry_id(),
                            "polars.len" | "polars.row_index" | "polars.element"
                        ) =>
                {
                    RootName::Unknown
                }
                Root::Call(call) if is_by_index(call.entry_id()) => {
                    match picked(call, reading.schema, reading.pivot) {
                        Some(Picked::Columns(mut names)) if names.len() == 1 => {
                            RootName::Named(names.remove(0))
                        }
                        Some(Picked::Columns(names)) if names.len() > 1 => RootName::Several(names),
                        // An index the table does not hold is refused, and where no column is
                        // picked Polars makes no expression, so no `keep` is asked of any column.
                        _ => RootName::Unknown,
                    }
                }
                Root::Call(call) => root_in_arguments(call, reading),
                Root::Input(_) | Root::Hole => RootName::Unknown,
            };
            methods.iter().fold(first, |root, method| {
                root.flattened(method.entry_id())
                    .or(|| root_in_arguments(method, reading))
            })
        }
    }
}

/// The first column read among the arguments of a call, in the order of the parameters of its
/// entry, which is the order Python gives them to the function it calls: the expressions it is
/// given, and the names of columns.
fn root_in_arguments(call: &Call, reading: Reading<'_>) -> RootName {
    let Some(entry) = dageist_catalog::entry(call.entry_id()) else {
        return call
            .arguments()
            .iter()
            .fold(RootName::Absent, |root, given| {
                root.or(|| root_in_value(given.value(), given.parameter(), reading))
            });
    };
    entry
        .parameters()
        .iter()
        .fold(RootName::Absent, |root, parameter| {
            root.or(|| {
                call.argument(parameter.name())
                    .map_or(RootName::Absent, |value| {
                        root_in_value(value, parameter.name(), reading)
                    })
            })
        })
        .flattened(call.entry_id())
}

fn root_in_value(value: &Value, parameter: &str, reading: Reading<'_>) -> RootName {
    match value {
        Value::Expression(expression) => root_of(expression, reading),
        Value::Columns(names) => match names.first() {
            Some(name) if !dageist_catalog::allowed::is_a_pattern(name) && names.len() == 1 => {
                RootName::Named(name.clone())
            }
            Some(_) => RootName::Unknown,
            None => RootName::Absent,
        },
        Value::List(items) => items.iter().fold(RootName::Absent, |root, item| {
            root.or(|| root_in_value(item, parameter, reading))
        }),
        // A pair's key is the name given to its value, no column, except for `constraints`, whose
        // keys are the columns that must equal their value: `col(key) == value`.
        Value::Pairs(pairs) => pairs.iter().fold(RootName::Absent, |root, (key, item)| {
            root.or(|| {
                if parameter == "constraints" {
                    root_in_value(key, parameter, reading)
                } else {
                    RootName::Absent
                }
            })
            .or(|| root_in_value(item, parameter, reading))
        }),
        _ => RootName::Absent,
    }
}

/// The string a call is given for the parameter `parameter`.
fn string_argument<'a>(method: &'a Call, parameter: &str) -> Option<&'a str> {
    match method.argument(parameter) {
        Some(Value::String(string)) => Some(string),
        _ => None,
    }
}

/// Whether a pattern reads as the string it is, in a regular expression and a replacement as well:
/// it holds no character a regular expression gives a meaning to, and the value holds no `$`.
fn is_plain(pattern: &str, value: &str) -> bool {
    pattern
        .chars()
        .all(|character| character.is_alphanumeric() || matches!(character, '_' | ' ' | '-'))
        && !value.contains('$')
}

/// What `name.replace` makes of a name, where the walk can tell: every part of it that the pattern
/// finds is replaced, and the walk does not read a regular expression.
fn replaced(method: &Call, name: &str) -> Option<String> {
    let pattern = match method.argument("pattern") {
        Some(Value::Pattern(pattern) | Value::String(pattern)) => pattern.as_str(),
        _ => return None,
    };
    let value = string_argument(method, "value")?;
    let literal = matches!(method.argument("literal"), Some(Value::Boolean(Some(true))));
    (literal || is_plain(pattern, value)).then(|| name.replace(pattern, value))
}

/// The name an expression is written under after `method`, which `before` is the name it was
/// written under before it: reading a field names the value by the field, an unnest of a struct of
/// one field by that field and of several by none, for it writes a column for each, and any other
/// call keeps the name. `followed` is the fields of the struct the call follows, where they are
/// known.
pub(super) fn name_after(
    method: &Call,
    before: Option<String>,
    followed: Option<&Fields>,
    root: &RootName,
) -> Option<String> {
    match method.entry_id() {
        // The names that follow come from the column `alias` names, whatever came before.
        "Expr.alias" => string_argument(method, "name").map(str::to_owned),
        _ => {
            let before = before.map(|before| vec![before]);
            let mut names = names_after(method, before.as_deref(), followed, root)?;
            match (names.pop(), names.is_empty()) {
                (Some(only), true) => Some(only),
                _ => None,
            }
        }
    }
}

/// The names an expression writes after `method`, which `before` are the names it wrote before it,
/// one for each column it gives, none where the walk does not know them: `alias` names each the
/// same, a method of `name` changes each, `keep` gives each the name of the column it was read
/// from, a read of fields and an unnest name the columns by the fields. Any other call keeps them.
pub(super) fn names_after(
    method: &Call,
    before: Option<&[String]>,
    followed: Option<&Fields>,
    root: &RootName,
) -> Option<Vec<String>> {
    let each = |change: &dyn Fn(&str) -> Option<String>| -> Option<Vec<String>> {
        before?.iter().map(|name| change(name)).collect()
    };
    match method.entry_id() {
        "Expr.alias" => {
            let name = string_argument(method, "name")?;
            Some(vec![name.to_owned(); before.map_or(1, <[String]>::len)])
        }
        "Expr.name.keep" => match root {
            RootName::Named(name) => Some(vec![name.clone()]),
            RootName::Several(names) => Some(names.clone()),
            RootName::Unknown | RootName::Absent => None,
        },
        "Expr.name.prefix" => {
            let prefix = string_argument(method, "prefix")?;
            each(&|name| Some(format!("{prefix}{name}")))
        }
        "Expr.name.suffix" => {
            let suffix = string_argument(method, "suffix")?;
            each(&|name| Some(format!("{name}{suffix}")))
        }
        "Expr.name.strip_prefix" => {
            let prefix = string_argument(method, "prefix")?;
            each(&|name| Some(name.strip_prefix(prefix).unwrap_or(name).to_owned()))
        }
        "Expr.name.strip_suffix" => {
            let suffix = string_argument(method, "suffix")?;
            each(&|name| Some(name.strip_suffix(suffix).unwrap_or(name).to_owned()))
        }
        "Expr.name.to_lowercase" => each(&|name| Some(name.to_lowercase())),
        "Expr.name.to_uppercase" => each(&|name| Some(name.to_uppercase())),
        "Expr.name.replace" => each(&|name| replaced(method, name)),
        "Expr.struct.field" => {
            let Some(Value::Field(first)) = method.argument("name") else {
                return None;
            };
            let mut names = vec![first.clone()];
            match method.argument("more_names") {
                Some(Value::List(more)) => {
                    for item in more {
                        let Value::Field(field) = item else {
                            return None;
                        };
                        names.push(field.clone());
                    }
                }
                Some(_) => return None,
                None => {}
            }
            Some(names)
        }
        // Polars makes one column of the several the receiver is, named for the first.
        entry if flattens_its_inputs(entry) => {
            before.map(|names| names.iter().take(1).cloned().collect())
        }
        "Expr.struct.unnest" => {
            let names: Vec<String> = followed?.names().map(str::to_owned).collect();
            (!names.is_empty()).then_some(names)
        }
        _ => before.map(<[String]>::to_vec),
    }
}

/// The expressions a call is given as `exprs` and then `more_exprs`, a list of them or one each.
fn given_expressions(root: &Call) -> Vec<&Expression> {
    fn collect<'a>(value: &'a Value, found: &mut Vec<&'a Expression>) {
        match value {
            Value::Expression(expression) => found.push(expression),
            Value::List(items) => items.iter().for_each(|item| collect(item, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    for parameter in ["exprs", "more_exprs"] {
        if let Some(value) = root.argument(parameter) {
            collect(value, &mut found);
        }
    }
    found
}

/// The first expression a call is given that gives an expression, as `exprs` or as one of
/// `more_exprs`: what gives none is left out of what flattens its inputs, so it names nothing.
fn first_expression<'a>(root: &'a Call, reading: Reading<'_>) -> Option<&'a Expression> {
    given_expressions(root)
        .into_iter()
        .find(|expression| !gives_no_expression(expression, reading))
}

/// Whether the expression gives no expression: the walk found that it does, as the arguments it
/// leaves out are found, or its root is a call that picks no column of the table.
fn gives_no_expression(expression: &Expression, reading: Reading<'_>) -> bool {
    reading
        .gave_none
        .contains(&(std::ptr::from_ref(expression) as usize))
        || matches!(
            expression.root(),
            Root::Call(root)
                if matches!(
                    picked(root, reading.schema, reading.pivot),
                    Some(Picked::Columns(names)) if names.is_empty()
                )
        )
}

/// The name that the root of an expression gives it, which `methods` tell where a condition's
/// first value is one of them.
pub(super) fn root_output_name(
    root: &Root,
    methods: &[Call],
    reading: Reading<'_>,
) -> Result<Option<String>, EngineError> {
    let Root::Call(root) = root else {
        return Ok(None);
    };
    Ok(match root.entry_id() {
        "polars.col" => {
            if Walker::names_several(root) {
                return Ok(None);
            }
            let Some(Value::Columns(names)) = root.argument("name") else {
                return Ok(None);
            };
            let Some(name) = names.first() else {
                return Ok(None);
            };
            (!dageist_catalog::allowed::is_a_pattern(name)).then(|| name.clone())
        }
        "polars.lit" => Some("literal".to_owned()),
        // Python names the column of the one it makes an alias of: the name given for the index
        // of the rows, and `ones` and `zeros` for the ones and the zeros.
        "polars.row_index" => Some(match root.argument("name") {
            Some(Value::String(name)) => name.clone(),
            _ => "index".to_owned(),
        }),
        "polars.ones" => Some("ones".to_owned()),
        "polars.zeros" => Some("zeros".to_owned()),
        // The column an index picks is named as it is, where it is one and the table is known.
        "polars.first" | "polars.last" | "polars.nth" => {
            match picked(root, reading.schema, reading.pivot) {
                Some(Picked::Columns(mut names)) if names.len() == 1 => Some(names.remove(0)),
                _ => None,
            }
        }
        // Python names what these make by an alias.
        "polars.date" => Some("date".to_owned()),
        "polars.time" => Some("time".to_owned()),
        // A count since 1970 is named as the column it counts is.
        "polars.from_epoch" => match root.argument("column") {
            Some(Value::Expression(column)) => key_name(column, reading)?,
            _ => None,
        },
        // A `Datetime` and a `Duration` are named as the first of the parts they are made of,
        // which is `literal` for one that is a numeric literal, unless every part is one: Polars
        // then folds the call into a literal where it can, and names it `datetime` or `duration`,
        // or leaves it as a call where it cannot, which depends on the values.
        "polars.datetime" => {
            let zoned = matches!(root.argument("time_zone"), Some(Value::TimeZone(Some(_))));
            first_part_name(root, "year", &DATETIME_PARTS, !zoned, reading)?
        }
        "polars.duration" => first_part_name(root, "weeks", &DURATION_PARTS, true, reading)?,
        // A range is named as the first of the expressions it is given, which Python makes of
        // 0 where `int_range` is given one bound and where a bound is left to its default:
        // `literal`.
        "polars.int_range" | "polars.int_ranges" if root.argument("end").is_none() => {
            Some("literal".to_owned())
        }
        "polars.int_range"
        | "polars.date_range"
        | "polars.datetime_range"
        | "polars.time_range"
        | "polars.linear_space"
        | "polars.int_ranges"
        | "polars.date_ranges"
        | "polars.datetime_ranges"
        | "polars.time_ranges"
        | "polars.linear_spaces" => match root.argument("start") {
            Some(Value::Expression(first)) => key_name(first, reading)?,
            _ => Some("literal".to_owned()),
        },
        "polars.repeat" => match root.argument("value") {
            Some(Value::Expression(value)) => key_name(value, reading)?,
            _ => None,
        },
        // A struct is named as the first of the values it is made of, which a name given to a value
        // is where the value is one of the named ones.
        "polars.struct" => match struct_inputs(root)
            .into_iter()
            .find(|(_, value)| !gives_no_expression(value, reading))
        {
            Some((None, value)) => key_name(value, reading)?,
            Some((name, _)) => name,
            None => None,
        },
        // The running sums are one struct of the values, named so by Python.
        "polars.cum_sum_horizontal" => Some("cum_sum".to_owned()),
        // What combines several expressions is named as the first of them.
        "polars.all_horizontal"
        | "polars.any_horizontal"
        | "polars.min_horizontal"
        | "polars.max_horizontal"
        | "polars.sum_horizontal"
        | "polars.mean_horizontal"
        | "polars.coalesce"
        | "polars.concat_str"
        | "polars.concat_list"
        | "polars.concat_arr"
        | "polars.arg_sort_by" => match first_expression(root, reading) {
            Some(first) => key_name(first, reading)?,
            None => None,
        },
        // The count of the rows is named for what it is.
        "polars.len" => Some("len".to_owned()),
        // A string written from values is named as the first of them, `literal` where it is given
        // none.
        "polars.format" => match root.argument("args") {
            // The list holds expressions only, as the check of the call's arguments says, so what
            // is not the first of them is no item at all.
            Some(Value::List(items)) => match items.iter().find(
                |item| !matches!(item, Value::Expression(first) if gives_no_expression(first, reading)),
            ) {
                Some(Value::Expression(first)) => key_name(first, reading)?,
                _ => Some("literal".to_owned()),
            },
            _ => Some("literal".to_owned()),
        },
        // The indices where a condition holds are named as the condition is.
        "polars.arg_where" => match root.argument("condition") {
            Some(Value::Expression(condition)) => key_name(condition, reading)?,
            _ => None,
        },
        // What reads two expressions together is named as the first of them, which Python's
        // function takes as `a`, or as `y` for an angle.
        "polars.corr" | "polars.cov" | "polars.rolling_corr" | "polars.rolling_cov" => {
            match root.argument("a") {
                Some(Value::Expression(first)) => key_name(first, reading)?,
                _ => None,
            }
        }
        "polars.arctan2" => match root.argument("y") {
            Some(Value::Expression(first)) => key_name(first, reading)?,
            _ => None,
        },
        // What is counted between two values is named as the `start` argument is.
        "polars.business_day_count" | "polars.date_diff" => match root.argument("start") {
            Some(Value::Expression(first)) => key_name(first, reading)?,
            _ => None,
        },
        "polars.when" => match methods
            .iter()
            .find(|method| method.entry_id() == "When.then")
            .and_then(|method| method.argument("statement"))
        {
            Some(Value::Expression(value)) => key_name(value, reading)?,
            _ => None,
        },
        _ => None,
    })
}

/// The output name of a function that makes a `Datetime` or a `Duration` of `parts`, which is the
/// name of the first part it is given, `literal` for one that is a numeric literal or is not given.
/// Where `may_fold` and every part is a numeric literal alone, Polars makes a literal
/// of the call where the values fit, which it names otherwise, so the name is not known.
fn first_part_name(
    root: &Call,
    first: &str,
    parts: &[&str],
    may_fold: bool,
    reading: Reading<'_>,
) -> Result<Option<String>, EngineError> {
    // A Boolean is taken for foldable here and not by the join-key check. An unknown name only
    // leaves the duplicate-name check silent, where assuming a fold there can refuse a key.
    if may_fold
        && all_parts_fold(root, parts, |call| {
            Ok(matches!(
                call.argument("value"),
                Some(Value::Integer(_) | Value::Float(_) | Value::Boolean(Some(_)))
            ) || is_an_integer_or_float_cast_literal(call, reading.questions)?)
        })?
    {
        return Ok(None);
    }
    match root.argument(first) {
        Some(Value::Expression(part)) => key_name(part, reading),
        _ => Ok(Some("literal".to_owned())),
    }
}

impl Walker<'_> {
    /// The expressions that the items of the starred parameter `parameter` of the call at `path`
    /// hold, each with where it is and the name it is written under, where the walk knows it.
    pub(super) fn items_named(
        &self,
        call: &Call,
        path: &[Segment],
        parameter: &str,
    ) -> Vec<(Location, Option<String>)> {
        let Some(Value::List(items)) = call.argument(parameter) else {
            return Vec::new();
        };
        items
            .iter()
            .enumerate()
            .filter(|(_, item)| matches!(item, Value::Expression(_)))
            .map(|(at, _)| {
                let location = path
                    .iter()
                    .cloned()
                    .chain([Segment::Parameter(parameter.to_owned()), Segment::Item(at)])
                    .fold(self.base.clone(), Location::then);
                let name = self
                    .walked
                    .iter()
                    .find(|walked| walked.location == location)
                    .and_then(|walked| walked.output_name.clone());
                (location, name)
            })
            .collect()
    }

    /// The names the entries of the double-starred parameter `parameter` of the call at `path` are
    /// given, each with where its expression is.
    pub(super) fn pairs_named(
        &self,
        call: &Call,
        path: &[Segment],
        parameter: &str,
    ) -> Vec<(Location, Option<String>)> {
        let Some(Value::Pairs(pairs)) = call.argument(parameter) else {
            return Vec::new();
        };
        pairs
            .iter()
            .enumerate()
            .map(|(at, (key, _))| {
                let location = path
                    .iter()
                    .cloned()
                    .chain([Segment::Parameter(parameter.to_owned()), Segment::Value(at)])
                    .fold(self.base.clone(), Location::then);
                let name = match key {
                    Value::Columns(names) => match names.as_slice() {
                        [name] => Some(name.clone()),
                        _ => None,
                    },
                    _ => None,
                };
                (location, name)
            })
            .collect()
    }

    /// Whether the step groups by no key: the table is one group, and Polars evaluates what the
    /// calls after the group by are given as it evaluates the items of a select, which it does
    /// not for the groups of a key, as the grid of the kernels of a group shows.
    pub(super) fn has_no_key(&self) -> bool {
        !self.methods.is_empty()
            && !matches!(self.step.argument("by"), Some(Value::List(items)) if !items.is_empty())
            && !matches!(self.step.argument("named_by"), Some(Value::Pairs(pairs)) if !pairs.is_empty())
    }

    /// The output names of the keys the parameter `parameter` of the join holds, before the first
    /// whose name is not known, in order, as the walk found them: Polars expands each side's keys
    /// before it pairs them, so a key that may expand, or is not picked yet, shifts every pair
    /// after it.
    fn known_key_names(&self, parameter: &str, value: &Value, side: Outer) -> Vec<String> {
        let items = match value {
            Value::List(items) => items.len(),
            _ => 1,
        };
        (0..items)
            .map_while(|at| {
                let mut path = vec![Segment::Parameter(parameter.to_owned())];
                if matches!(value, Value::List(_)) {
                    path.push(Segment::Item(at));
                }
                let location = path.into_iter().fold(self.base.clone(), Location::then);
                self.walked
                    .iter()
                    .find(|walked| {
                        walked.location == location && walked.context == Some(Context::step(side))
                    })
                    .and_then(|walked| walked.output_name.clone())
            })
            .collect()
    }

    /// Asks whether a join's keys pair the same two output names twice, which
    /// Polars refuses, at the later key that makes the pair again. Only the pairs
    /// before the first key on either side whose name is not known are judged:
    /// Polars pairs the keys after expanding each side, and a key that may expand
    /// or is not picked yet shifts every pair after it.
    pub(super) fn key_names(&mut self) {
        if self.step.entry_id() != "LazyFrame.join" {
            return;
        }
        let on = self.step.argument("on");
        let left = self.step.argument("left_on").or(on);
        let right = self.step.argument("right_on").or(on);
        let (Some(left), Some(right)) = (left, right) else {
            return;
        };
        let left_parameter = if self.step.argument("left_on").is_some() {
            "left_on"
        } else {
            "on"
        };
        let right_parameter = if self.step.argument("right_on").is_some() {
            "right_on"
        } else {
            "on"
        };
        let (left, right) = (
            self.known_key_names(left_parameter, left, Outer::JoinLeft),
            self.known_key_names(right_parameter, right, Outer::JoinRight),
        );
        let mut paired: Vec<(&String, &String)> = Vec::new();
        for (at, pair) in left.iter().zip(&right).enumerate() {
            if !paired.contains(&pair) {
                paired.push(pair);
                continue;
            }
            let context = Context::step(Outer::JoinLeft);
            let Err(refusal) = rule_forbids_a_repeated_pair_of_key_names(context) else {
                return;
            };
            // The case is the left key; the pair it repeats names the right one too.
            let refusal = match refusal.source() {
                dageist_engine_contract::RefusalSource::Rule(rule) => {
                    rule_refusal_because(rule, &format!("`{}` and `{}`", pair.0, pair.1))
                }
                _ => refusal,
            };
            let mut path = vec![Segment::Parameter(left_parameter.to_owned())];
            if left_is_many(self.step, left_parameter) {
                path.push(Segment::Item(at));
            }
            let location = path.into_iter().fold(self.base.clone(), Location::then);
            // A key already refused keeps its refusal: this one is the later reason.
            if let Some(walked) = self
                .walked
                .iter_mut()
                .find(|walked| walked.location == location && walked.context == Some(context))
                && !matches!(walked.ending, Some(Ending::Refused(_)))
            {
                walked.ending = Some(Ending::Refused(refusal.clone()));
            }
            if self.refusal.is_none() {
                self.refusal = Some(WalkRefusal {
                    location,
                    refusal,
                    at_end: true,
                    argument_unknown: false,
                    column: None,
                });
            }
            return;
        }
    }

    /// The names the item `expression` of a select writes, where they are known: the name it is
    /// given by a pair, or the one its root and the fields it reads give it, or the names of
    /// the fields an unnest ends it with.
    pub(super) fn names_written(
        &self,
        expression: &Expression,
        calls: &[WalkedCall],
        name: Option<&String>,
    ) -> Option<Vec<String>> {
        let several = |method: &Call| match method.entry_id() {
            "Expr.struct.unnest" => true,
            "Expr.struct.field" => matches!(
                method.argument("more_names"),
                Some(Value::List(more)) if !more.is_empty()
            ),
            _ => false,
        };
        if expression.methods().iter().any(several) {
            // Only what ends in the several columns says their names.
            if !expression.methods().last().is_some_and(several) {
                return None;
            }
            let columns = calls.last()?.verdict()?.allowance()?.columns()?;
            return Some(columns.names().map(str::to_owned).collect());
        }
        let name = self.pair_key.clone().or_else(|| name.cloned())?;
        Some(vec![name])
    }

    /// Asks whether the items of a select, or of the columns a step adds, write the columns they do
    /// under names that differ, as Polars needs: it refuses two items that write one name. Two
    /// items are asked only where one of them reads a field of a struct.
    pub(super) fn written_names_are_distinct(&mut self) {
        let written = std::mem::take(&mut self.written);
        for (at, (location, names, by_a_field)) in written.iter().enumerate() {
            let Some(names) = names else { continue };
            for (_, before, before_by_a_field) in &written[..at] {
                let Some(before) = before else { continue };
                if !(*by_a_field || *before_by_a_field) {
                    continue;
                }
                let Some(clash) = names.iter().find(|name| before.contains(name)) else {
                    continue;
                };
                if let Err(refusal) = rule_forbids_a_name_written_twice(clash) {
                    self.refusal.get_or_insert(WalkRefusal {
                        location: location.clone(),
                        refusal,
                        at_end: true,
                        argument_unknown: false,
                        column: None,
                    });
                }
                return;
            }
        }
    }

    /// Whether a `col` names more than one column, which expands it to an
    /// expression for each, whatever the first one is.
    pub(super) fn names_several(call: &Call) -> bool {
        if call.entry_id() != "polars.col" {
            return false;
        }
        // Polars drops a name it has met, so a name written twice is one column.
        let mut distinct = std::collections::HashSet::new();
        if let Some(Value::Columns(names)) = call.argument("name") {
            distinct.extend(names.iter());
        }
        match call.argument("more_names") {
            Some(Value::List(items)) => {
                for item in items {
                    match item {
                        Value::Columns(names) => distinct.extend(names.iter()),
                        _ => return true,
                    }
                }
            }
            Some(_) => return true,
            None => {}
        }
        distinct.len() > 1
    }
}
