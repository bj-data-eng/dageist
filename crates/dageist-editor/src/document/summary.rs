//! A step said in a few words: what it works on, without the expressions under it.
//! A list of steps shows this where there is no room for the steps
//! themselves.
//!
//! The words come from a language file, as [`SummaryPhrase`] lists them; what
//! decides which are used and what they are filled with is here. A summary
//! names columns, tables and values as the document holds them and says `…`
//! for anything that is worked out, so it never takes the place of the step.

use crate::catalog::{SummaryPhrase, Words};
use dageist_catalog::Comparison;

use super::model::Step;
use super::wording::{column_alone, value_python};
use dageist_engine_contract::{Expression, NamedArgument, Root, Value};

/// How many names a list names before it says how many there are instead.
const NAMED: usize = 3;

/// How many renames are named before the names renamed are listed.
const RENAMES_NAMED: usize = 2;

impl Step {
    /// What the step works on, in the words of `words`, such as `by document_id,
    /// timestamp` for a sort or `Complete` for a column that is added: the
    /// words that follow the step's head. A step the catalogue gives no
    /// summary of its own is said by the first thing it is given that is not
    /// a Boolean, and a step given no argument is the empty string.
    #[must_use]
    pub fn summary(&self, words: &Words) -> String {
        let say = Say { words };
        let call = self.call();
        let keys = |names: &[&str]| -> Vec<&Value> {
            names
                .iter()
                .filter_map(|name| call.argument(name))
                .flat_map(items)
                .collect()
        };
        match call.entry_id() {
            "LazyFrame.with_columns"
            | "LazyFrame.with_columns_seq"
            | "LazyFrame.select"
            | "LazyFrame.select_seq" => {
                let named =
                    call.argument("named_exprs")
                        .map_or_else(Vec::new, |pairs| match pairs {
                            Value::Pairs(pairs) => {
                                pairs.iter().map(|(name, _)| say.key(name)).collect()
                            }
                            _ => Vec::new(),
                        });
                let listed = keys(&["exprs"]).into_iter().map(|key| say.key(key));
                say.columns(&listed.chain(named).collect::<Vec<_>>())
            }
            "LazyFrame.filter" | "LazyFrame.remove" => {
                say.conditions(call.argument("predicates"), call.argument("constraints"))
            }
            "LazyFrame.sort" => say.phrase(SummaryPhrase::SortedBy {
                columns: &say.columns(
                    &keys(&["by", "more_by"])
                        .into_iter()
                        .map(|key| say.key(key))
                        .collect::<Vec<_>>(),
                ),
            }),
            "LazyFrame.group_by" => {
                let named = match call.argument("named_by") {
                    Some(Value::Pairs(pairs)) => {
                        pairs.iter().map(|(name, _)| say.key(name)).collect()
                    }
                    _ => Vec::new(),
                };
                let listed = keys(&["by"]).into_iter().map(|key| say.key(key));
                say.phrase(SummaryPhrase::GroupedBy {
                    columns: &say.columns(&listed.chain(named).collect::<Vec<_>>()),
                })
            }
            "LazyFrame.rename" => say.renames(call.argument("mapping")),
            // One dtype for every column is said as it reads in the editor; pairs are said by
            // the columns they name, as any other step given pairs is.
            "LazyFrame.cast" => match call.argument("dtypes") {
                Some(Value::Dtype(dtype)) => say.phrase(SummaryPhrase::EveryColumn {
                    dtype: &dtype.to_string(),
                }),
                Some(other) => say.given(other),
                None => String::new(),
            },
            "LazyFrame.join" | "LazyFrame.join_asof" => {
                let table = match call.argument("other") {
                    Some(Value::Table(name)) => name.clone(),
                    _ => String::new(),
                };
                let matched = if call.argument("left_on").is_some() {
                    keys(&["left_on"])
                } else {
                    keys(&["on"])
                };
                if matched.is_empty() {
                    return table;
                }
                let columns: Vec<String> = matched.into_iter().map(|key| say.key(key)).collect();
                say.phrase(SummaryPhrase::JoinedOn {
                    table: &table,
                    columns: &say.listed(&columns),
                })
            }
            "LazyFrame.update" => {
                let table = match call.argument("other") {
                    Some(Value::Table(name)) => name.clone(),
                    _ => String::new(),
                };
                let matched = if call.argument("left_on").is_some() {
                    keys(&["left_on"])
                } else {
                    keys(&["on"])
                };
                if matched.is_empty() {
                    return table;
                }
                let columns: Vec<String> = matched.into_iter().map(|key| say.key(key)).collect();
                say.phrase(SummaryPhrase::JoinedOn {
                    table: &table,
                    columns: &say.listed(&columns),
                })
            }
            "LazyFrame.merge_sorted" => {
                let table = match call.argument("other") {
                    Some(Value::Table(name)) => name.clone(),
                    _ => String::new(),
                };
                let key: Vec<String> = keys(&["key"]).into_iter().map(|key| say.key(key)).collect();
                if key.is_empty() {
                    return table;
                }
                say.phrase(SummaryPhrase::MergedBy {
                    table: &table,
                    columns: &say.listed(&key),
                })
            }
            "LazyFrame.pivot" => {
                let column = match call.argument("on") {
                    Some(Value::Columns(names)) => say.listed(names),
                    _ => String::new(),
                };
                say.phrase(SummaryPhrase::PivotedOn { column: &column })
            }
            "polars.concat" | "polars.union" => say.tables(&keys(&["items"])),
            // Any other step is said by the first thing it is given that is not a Boolean.
            _ => call
                .arguments()
                .iter()
                .map(NamedArgument::value)
                .find(|value| !matches!(value, Value::Boolean(_)))
                .map_or_else(String::new, |value| say.given(value)),
        }
    }
}

/// The items of a list argument, or the argument itself when it is not one.
fn items(argument: &Value) -> Vec<&Value> {
    match argument {
        Value::List(items) => items.iter().collect(),
        other => vec![other],
    }
}

struct Say<'a> {
    words: &'a Words,
}

impl Say<'_> {
    fn phrase(&self, phrase: SummaryPhrase<'_>) -> String {
        self.words.say(phrase)
    }

    /// `names` one after another, as the language file separates them.
    fn listed(&self, names: &[String]) -> String {
        names.join(&self.phrase(SummaryPhrase::Separator))
    }

    /// `names` as a short list, or how many there are when they are too many
    /// to list.
    fn columns(&self, names: &[String]) -> String {
        match names.len() {
            0 => self.phrase(SummaryPhrase::NoColumns),
            count if count <= NAMED => self.listed(names),
            count => self.phrase(SummaryPhrase::Columns { count }),
        }
    }

    /// The tables a step puts after its own, as a short list or how many there
    /// are, and nothing where it has none.
    fn tables(&self, tables: &[&Value]) -> String {
        match tables.len() {
            count if count <= NAMED => {
                let names: Vec<String> = tables.iter().map(|table| self.key(table)).collect();
                self.listed(&names)
            }
            count => self.phrase(SummaryPhrase::Tables { count }),
        }
    }

    /// What a step with no words of its own is given: the columns of a list
    /// or the names of its pairs, as a short list or how many there are, a
    /// choice by its word, and any other value as a key is said.
    fn given(&self, value: &Value) -> String {
        let names: Vec<String> = match value {
            Value::Columns(names) => names.clone(),
            Value::List(items) => items.iter().map(|item| self.key(item)).collect(),
            Value::Pairs(pairs) => pairs.iter().map(|(name, _)| self.key(name)).collect(),
            // A choice is said by its catalogue word, without the quotes of a string.
            Value::Choice(word) => return word.clone(),
            other => return self.key(other),
        };
        self.columns(&names)
    }

    /// A value that is a key or an argument: a column by its name, a literal
    /// as Python writes it, an input by its name, anything worked out
    /// as `…`, and what is still to be picked as `value`.
    fn key(&self, value: &Value) -> String {
        match value {
            Value::Expression(expression) => self.expression(expression),
            // A column's name, or a string that stands for one.
            Value::Columns(names) => self.listed(names),
            other => value_python(other).unwrap_or_else(|| self.phrase(SummaryPhrase::Worked)),
        }
    }

    fn expression(&self, expression: &Expression) -> String {
        if !expression.methods().is_empty() {
            return self.phrase(SummaryPhrase::Worked);
        }
        match expression.root() {
            Root::Hole => self.phrase(SummaryPhrase::Value),
            Root::Input(name) => name.clone(),
            Root::Call(root) => match root.entry_id() {
                "polars.col" => column_alone(expression)
                    .map_or_else(|| self.phrase(SummaryPhrase::Worked), str::to_owned),
                "polars.lit" => root
                    .argument("value")
                    .and_then(value_python)
                    .unwrap_or_else(|| self.phrase(SummaryPhrase::Worked)),
                _ => self.phrase(SummaryPhrase::Worked),
            },
        }
    }

    /// The conditions a filter keeps rows by: the one condition, or how many
    /// must all hold.
    fn conditions(&self, predicates: Option<&Value>, constraints: Option<&Value>) -> String {
        let predicates: Vec<&Value> = predicates.map_or_else(Vec::new, items);
        let constraints: &[(Value, Value)] = match constraints {
            Some(Value::Pairs(pairs)) => pairs,
            _ => &[],
        };
        match (predicates.as_slice(), constraints) {
            ([], []) => self.phrase(SummaryPhrase::Condition),
            ([only], []) => self.condition(only),
            ([], [(name, value)]) => self.compared(&self.key(name), Comparison::Equal, value),
            _ => self.phrase(SummaryPhrase::AllOf {
                count: predicates.len() + constraints.len(),
            }),
        }
    }

    /// A condition: a column compared with a value, or `…` for anything else.
    fn condition(&self, condition: &Value) -> String {
        let Value::Expression(expression) = condition else {
            return self.phrase(SummaryPhrase::Worked);
        };
        let (Some(method), 1) = (expression.methods().first(), expression.methods().len()) else {
            return self.phrase(SummaryPhrase::Worked);
        };
        let Some(sign) = Comparison::of_entry(method.entry_id()) else {
            return self.phrase(SummaryPhrase::Worked);
        };
        let column = match expression.root() {
            Root::Hole => self.phrase(SummaryPhrase::Column),
            Root::Call(root) if root.entry_id() == "polars.col" => match root.argument("name") {
                Some(Value::Columns(names)) if names.len() == 1 => self.listed(names),
                _ => return self.phrase(SummaryPhrase::Worked),
            },
            _ => return self.phrase(SummaryPhrase::Worked),
        };
        match method.argument("other") {
            Some(other) => self.compared(&column, sign, other),
            None => self.phrase(SummaryPhrase::Worked),
        }
    }

    fn compared(&self, column: &str, sign: Comparison, value: &Value) -> String {
        self.phrase(SummaryPhrase::Compared {
            column,
            sign: &self.phrase(crate::catalog::comparison_phrase(sign)),
            value: &self.key(value),
        })
    }

    /// The renames of a mapping: each as `from → to` when there are few, and
    /// otherwise the names that are renamed.
    fn renames(&self, mapping: Option<&Value>) -> String {
        let pairs: &[(Value, Value)] = match mapping {
            Some(Value::Pairs(pairs)) => pairs,
            _ => &[],
        };
        let name_of = |value: &Value, missing: SummaryPhrase<'_>| match value {
            Value::Columns(names) if names.len() == 1 => self.listed(names),
            Value::String(string) => string.clone(),
            _ => self.phrase(missing),
        };
        let from: Vec<String> = pairs
            .iter()
            .map(|(name, _)| name_of(name, SummaryPhrase::Column))
            .collect();
        if pairs.is_empty() || pairs.len() > RENAMES_NAMED {
            return self.columns(&from);
        }
        let renamed: Vec<String> = pairs
            .iter()
            .zip(&from)
            .map(|((_, to), from)| {
                self.phrase(SummaryPhrase::Renamed {
                    from,
                    to: &name_of(to, SummaryPhrase::Name),
                })
            })
            .collect();
        self.listed(&renamed)
    }
}
