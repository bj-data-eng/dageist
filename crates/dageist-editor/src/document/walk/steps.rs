//! The checks of a step as a whole: its grouping, its shortcuts and its NaN tests.

use super::arguments::option_words;
use super::counts::given_other_than_a_scalar;
use super::selection::{Picked, leading_excludes, selected};
use super::{Operand, Walk, WalkRefusal, Walker};
use crate::allowed;
use crate::allowed::{After, Allowance, Chosen, InsertionPoint, Verdict};
use crate::document::model::{Step, admitted_entry};
use dageist_catalog::allowed::{
    Context, Count, Outer, Representative, ResultLength, rule_forbids_a_grouped_name_given_twice,
    rule_forbids_a_parameter_given_more_than_one_value, rule_refusal, rule_refusal_because,
};
use dageist_catalog::allowed::{
    ResultDtype, clash_of, forbids_explode_of, forbids_explode_without_columns,
    forbids_extra_columns, forbids_first_sorted_column, forbids_gather_indices_of,
    forbids_matched_dtype, forbids_missing_columns, forbids_unique_keys, forbids_unnest_name,
    forbids_unnest_of, forbids_unpivot_name, forbids_update_fields, forbids_update_keys,
    holds_categories, is_a_pattern, unpivot_string_supertype, update_string_supertype,
};
use dageist_catalog::{Finish, Variadic, fill};
use dageist_engine_contract::{
    Call, Dtype, EngineError, Expression, Field, Location, NamedArgument, Root, Rule, Schema,
    Segment, StepId, Value,
};

/// The column names a step's parameters pick together: each name once, with the parameter it is
/// first written in.
#[derive(Debug, Default)]
struct Selected {
    names: Vec<(&'static str, String)>,
}

impl Selected {
    /// Whether a name is a pattern, which picks the columns it matches.
    fn has_a_pattern(&self) -> bool {
        self.names.iter().any(|(_, name)| is_a_pattern(name))
    }
}

/// Whether the call that finishes a grouping aggregates every column that is no key, each result
/// named for its column.
fn aggregates_every_column(finish: &Call) -> bool {
    dageist_catalog::entry(finish.entry_id())
        .is_some_and(|entry| Finish::of(entry) == Some(Finish::EveryColumn))
}

impl Walker<'_> {
    /// The checks of a step that groups: the columns it gives are named differently, and a
    /// shortcut that finishes it is asked of the tables for each column it aggregates.
    pub(super) fn grouping(&mut self, step: &Step) -> Result<(), EngineError> {
        let Some(finish) = step.methods().last() else {
            return Ok(());
        };
        let finish_at = step.methods().len() - 1;
        let mut keys = Vec::new();
        let mut given = Vec::new();
        for parameter in admitted_entry(step.call()).key_parameters() {
            let named = parameter.variadic() == Some(Variadic::Kwargs);
            let items = if named {
                self.pairs_named(step.call(), &[], parameter.name())
            } else {
                self.items_named(step.call(), &[], parameter.name())
            };
            keys.extend(items.clone());
            given.extend(self.columns_written(items, named));
        }
        // After the keys, a grouping by windows gives the bounds of each window where it is asked
        // for them, and then the index column.
        if let Some(index) = self.index_name() {
            let at = |parameter: &str| {
                self.base
                    .clone()
                    .then(Segment::Parameter(parameter.to_owned()))
            };
            if step.call().argument("include_boundaries") == Some(&Value::Boolean(Some(true))) {
                let location = at("include_boundaries");
                for bound in ["_lower_boundary", "_upper_boundary"] {
                    given.push((location.clone(), Some(bound.to_owned())));
                }
            }
            given.push((at("index_column"), Some(index.clone())));
            keys.push((at("index_column"), Some(index)));
        }
        for (at, method) in step.methods().iter().enumerate() {
            if method.entry_id() == "LazyGroupBy.agg" {
                let path = [Segment::Method(at)];
                given.extend(self.columns_written(self.items_named(method, &path, "aggs"), false));
                given.extend(
                    self.columns_written(self.pairs_named(method, &path, "named_aggs"), true),
                );
            }
        }
        // `len` gives its count the name it is given, or `len`.
        if finish.entry_id() == "LazyGroupBy.len" {
            let name = match finish.argument("name") {
                Some(Value::String(name)) => name.clone(),
                _ => "len".to_owned(),
            };
            let location = self
                .base
                .clone()
                .then(Segment::Method(finish_at))
                .then(Segment::Parameter("name".to_owned()));
            given.push((location, Some(name)));
        }
        // Where the order of the groups is kept a key is one value or as many as the rows, and a
        // key that takes some of the values is not either, but by chance of the data.
        if matches!(
            step.call().argument("maintain_order"),
            Some(Value::Boolean(Some(true)))
        ) {
            let some = self
                .selected
                .iter()
                .find(|(_, result_length, count)| {
                    *result_length == ResultLength::Counted
                        && !matches!(count, Count::Exactly(1) | Count::AtMost(1))
                })
                .map(|(location, _, _)| location.clone());
            if let Some(location) = some {
                let refusal = rule_refusal(Rule::KeptOrderNeedsKeysOfTheRows);
                self.refusal.get_or_insert(WalkRefusal {
                    location,
                    refusal,
                    at_end: true,
                    argument_unknown: false,
                    column: None,
                });
            }
        }
        // A call that aggregates every column that is no key names each result for its column,
        // which a column of the bounds may be named as. A key can name several columns. Where the
        // names of the keys are not known, neither are the columns that are no key.
        if admitted_entry(step.call()).groups_by_windows()
            && aggregates_every_column(finish)
            && let Some(mut held) = self.output_names_of_the_keys()
        {
            held.extend(self.index_name());
            let location = self.base.clone().then(Segment::Method(finish_at));
            given.extend(
                self.source
                    .iter()
                    .filter(|field| !held.iter().any(|name| name == field.name()))
                    .map(|field| (location.clone(), Some(field.name().to_owned()))),
            );
        }
        let mut seen: Vec<&String> = Vec::new();
        for (location, name) in &given {
            let Some(name) = name else { continue };
            if seen.contains(&name) {
                if let Err(refusal) = rule_forbids_a_grouped_name_given_twice(name) {
                    self.refusal.get_or_insert(WalkRefusal {
                        location: location.clone(),
                        refusal,
                        at_end: true,
                        argument_unknown: false,
                        column: None,
                    });
                }
                break;
            }
            seen.push(name);
        }
        self.shortcut_columns(finish, finish_at, &keys)?;
        Ok(())
    }

    /// The names of the columns that `items` write, each with where its item is: the names of its
    /// columns, or, where the item is `named` by a pair, the name of the pair for each column.
    /// An item whose columns the walk does not know writes the name it has.
    fn columns_written(
        &self,
        items: Vec<(Location, Option<String>)>,
        named: bool,
    ) -> Vec<(Location, Option<String>)> {
        items
            .into_iter()
            .flat_map(|(location, name)| {
                let listed = self.listed_names_at(&location);
                let names = match listed {
                    Some(listed) if named => vec![name; listed.len()],
                    Some(listed) => listed.into_iter().map(Some).collect(),
                    None => vec![name],
                };
                names.into_iter().map(move |name| (location.clone(), name))
            })
            .collect()
    }

    /// The names of the columns that the expression at `location` gives after its last call, where
    /// the walk knows them.
    fn listed_names_at(&self, location: &Location) -> Option<Vec<String>> {
        self.walked
            .iter()
            .find(|walked| walked.location == *location)
            .and_then(|walked| walked.names.last().cloned().flatten())
    }

    /// The output names of the keys of a group by, as the walk found them: `None` where it does
    /// not know them all, and no name for a step that does not group.
    pub(super) fn output_names_of_the_keys(&self) -> Option<Vec<String>> {
        if self.methods.is_empty() {
            return Some(Vec::new());
        }
        let mut keys = Vec::new();
        for parameter in admitted_entry(self.step).key_parameters() {
            let at = self
                .base
                .clone()
                .then(Segment::Parameter(parameter.name().to_owned()));
            match self.step.argument(parameter.name()) {
                Some(Value::List(items)) => {
                    for index in 0..items.len() {
                        keys.extend(self.listed_names_at(&at.clone().then(Segment::Item(index)))?);
                    }
                }
                Some(Value::Pairs(pairs)) => {
                    for (index, (name, _)) in pairs.iter().enumerate() {
                        let location = at.clone().then(Segment::Value(index));
                        // A key that gives no expression gives no column, whatever name it is
                        // given.
                        if self.listed_names_at(&location)?.is_empty() {
                            continue;
                        }
                        match name {
                            Value::Columns(names) => keys.extend(names.iter().cloned()),
                            _ => return None,
                        }
                    }
                }
                Some(_) => keys.extend(self.listed_names_at(&at)?),
                None => {}
            }
        }
        Some(keys)
    }

    /// Refuses a `unique` whose keys are all selections that take no column, as an empty list is
    /// refused: Polars is given no key.
    pub(super) fn unique_takes_a_column(&mut self) {
        if self.step.entry_id() != "LazyFrame.unique" {
            return;
        }
        let keys: Vec<&Value> = match self.step.argument("subset") {
            Some(Value::List(items)) => items.iter().collect(),
            Some(key) => vec![key],
            None => return,
        };
        // An empty list is refused as the arguments are walked.
        let takes_none = |key: &&Value| matches!(key, Value::Expression(expression) if self.takes_no_column(expression));
        if !keys.is_empty()
            && keys.iter().all(takes_none)
            && let Some(refused) = forbids_unique_keys(0)
        {
            self.refuse_rule(vec![Segment::Parameter("subset".to_owned())], refused);
        }
    }

    /// Whether the expression is a selection that takes no column, and what follows it gives no
    /// expression.
    fn takes_no_column(&self, expression: &Expression) -> bool {
        self.gave_none
            .contains(&(std::ptr::from_ref(expression) as usize))
            && matches!(
                expression.root(),
                Root::Call(root)
                    if matches!(
                        selected(root, leading_excludes(expression.methods()), self.against()),
                        Some(Picked::Columns(names)) if names.is_empty()
                    )
            )
    }

    /// Asks the tables whether the method a shortcut aggregates every column with may stand in an
    /// aggregate of each column that is not a key, as Polars expands it: it refuses the shortcut
    /// where it refuses the method for one of them, with the method's words.
    fn shortcut_columns(
        &mut self,
        finish: &Call,
        finish_at: usize,
        keys: &[(Location, Option<String>)],
    ) -> Result<(), EngineError> {
        let method = match finish.entry_id() {
            "LazyGroupBy.sum" => "Expr.sum",
            "LazyGroupBy.mean" => "Expr.mean",
            "LazyGroupBy.median" => "Expr.median",
            "LazyGroupBy.min" => "Expr.min",
            "LazyGroupBy.max" => "Expr.max",
            "LazyGroupBy.n_unique" => "Expr.n_unique",
            "LazyGroupBy.first" => "Expr.first",
            "LazyGroupBy.last" => "Expr.last",
            "LazyGroupBy.quantile" => "Expr.quantile",
            "LazyGroupBy.head" => "Expr.head",
            "LazyGroupBy.tail" => "Expr.tail",
            // The values of each group in a list, and a count, are what any dtype has.
            _ => return Ok(()),
        };
        let Some(entry) = dageist_catalog::entry(method) else {
            return Ok(());
        };
        let names: Option<Vec<&str>> = keys.iter().map(|(_, name)| name.as_deref()).collect();
        let Some(names) = names else {
            self.path = vec![Segment::Method(finish_at)];
            self.blind(
                "the names of the keys of the grouping are not known, so the columns `agg` aggregates are not",
            );
            self.path.clear();
            return Ok(());
        };
        let (words, _) = option_words(finish, admitted_entry(finish));
        let options: Vec<(&str, &str)> = words
            .iter()
            .map(|(name, word)| (name.as_str(), word.as_str()))
            .collect();
        let shares = [("quantile", Representative::Float64)];
        let chosen = Chosen::default().with_options(&options);
        let chosen = if method == "Expr.quantile" {
            chosen.with_arguments(&shares)
        } else {
            chosen
        };
        for field in self.source.iter() {
            let name = field.name();
            if names.contains(&name) {
                continue;
            }
            let Some(class) = Representative::of(field.dtype()) else {
                self.path = vec![Segment::Method(finish_at)];
                self.blind(format!("the dtype of the column {name:?} is not supported"));
                self.path.clear();
                continue;
            };
            let insertion_point = InsertionPoint::new(
                Context::step(Outer::Aggregate),
                After::Value {
                    dtype: class,
                    result_length: ResultLength::FrameLength,
                },
            );
            if let Verdict::Refused(refusal) =
                allowed::offer(entry, &insertion_point, &chosen, self.questions)?
            {
                self.path = vec![Segment::Method(finish_at)];
                self.refuse(&refusal, false);
                self.path.clear();
                return Ok(());
            }
        }
        Ok(())
    }

    /// Asks whether the share a frame's `quantile` is given may stand: a scalar of a numeric dtype,
    /// as the table of `Expr.quantile` says for each column Polars computes a quantile of.
    /// Polars reads the share once for each such column and refuses it with that method's
    /// words, and reads it for none where every column is a string, a Boolean or of a dtype it
    /// resolves to `Null` at schema resolution.
    pub(super) fn quantile_share(
        &mut self,
        found: &[(String, Operand)],
    ) -> Result<(), EngineError> {
        if self.step.entry_id() != "LazyFrame.quantile" {
            return Ok(());
        }
        let Some(method) = dageist_catalog::entry("Expr.quantile") else {
            return Ok(());
        };
        let Some(share) = found
            .iter()
            .find(|(name, _)| name == "quantile")
            .and_then(|(_, operand)| operand.dtype)
        else {
            return Ok(());
        };
        let (words, _) = option_words(self.step, admitted_entry(self.step));
        let options: Vec<(&str, &str)> = words
            .iter()
            .map(|(name, word)| (name.as_str(), word.as_str()))
            .collect();
        let shares = [("quantile", share)];
        let float = [("quantile", Representative::Float64)];
        // The columns Polars computes a quantile of: those the method of an expression takes,
        // but a Boolean, which the step leaves a null, and a column of the dtype Null, which it
        // resolves to one at schema resolution.
        let mut insertion_points = Vec::new();
        for field in self.source.iter() {
            let Some(class) = Representative::of(field.dtype()) else {
                continue;
            };
            if matches!(class, Representative::Boolean | Representative::Null) {
                continue;
            }
            let insertion_point = InsertionPoint::new(
                Context::step(Outer::Select),
                After::Value {
                    dtype: class,
                    result_length: ResultLength::FrameLength,
                },
            );
            let computes = matches!(
                allowed::offer(
                    method,
                    &insertion_point,
                    &Chosen::default().with_arguments(&float),
                    self.questions,
                )?,
                Verdict::Allowed(_)
            );
            if computes {
                insertion_points.push(insertion_point);
            }
        }
        if insertion_points.is_empty() {
            return Ok(());
        }
        // The share is a scalar, which Polars checks as it reads it for the first of them.
        if let Some((parameter, given)) =
            given_other_than_a_scalar(admitted_entry(self.step), found)
            && let Err(refusal) =
                rule_forbids_a_parameter_given_more_than_one_value(parameter, given)
        {
            self.path = vec![Segment::Parameter(parameter.to_owned())];
            self.refuse(&refusal, false);
            self.path.clear();
            return Ok(());
        }
        let chosen = Chosen::default()
            .with_options(&options)
            .with_arguments(&shares);
        for insertion_point in &insertion_points {
            if let Verdict::Refused(refusal) =
                allowed::offer(method, insertion_point, &chosen, self.questions)?
            {
                self.path = vec![Segment::Parameter("quantile".to_owned())];
                self.refuse(&refusal, false);
                self.path.clear();
                return Ok(());
            }
        }
        Ok(())
    }

    /// Walks the method of an expression that Python runs over the columns of the table for
    /// `shift`, `fill_null` and `interpolate`: a select of `col(name).method(...)` of each column
    /// it picks, with the arguments the step is given. Python's `shift` takes every column, and
    /// its `interpolate` runs the linear method over every column, with no argument. Its
    /// `fill_null` takes the columns of the dtypes that the Python type of its value lists where
    /// that is a numeric or Boolean literal written alone, and every column where it is any other
    /// expression or a strategy. What the tables say of the method for the dtype of each column,
    /// and what the walk of an expression says of the arguments it meets there, is said of the
    /// step, at the argument that is refused.
    pub(super) fn run_over_columns(&mut self) -> Result<(), EngineError> {
        let (method, parameters): (&str, &[&str]) = match self.step.entry_id() {
            "LazyFrame.shift" => ("Expr.shift", &["n", "fill_value"]),
            "LazyFrame.fill_null" => ("Expr.fill_null", &["value", "strategy", "limit"]),
            "LazyFrame.interpolate" => ("Expr.interpolate", &[]),
            _ => return Ok(()),
        };
        let scalar = (self.step.entry_id() == "LazyFrame.fill_null")
            .then(|| fill::scalar_of(self.step))
            .flatten();
        let supertype = !matches!(
            self.step.argument("matches_supertype"),
            Some(Value::Boolean(Some(false)))
        );
        let mut names = Vec::new();
        for field in self.source.iter() {
            // A dtype that has no class is none of the numeric dtypes, `Boolean` and `Null` that
            // Python lists, so a numeric or Boolean literal written bare does not fill it.
            let picked = match (scalar, Representative::of(field.dtype())) {
                (None, _) => true,
                (Some(scalar), Some(class)) => fill::fills(class, Some(scalar), supertype),
                (Some(_), None) => false,
            };
            if picked {
                names.push(field.name().to_owned());
            }
        }
        if names.is_empty() {
            return Ok(());
        }
        let named_arguments: Vec<NamedArgument> = self
            .step
            .arguments()
            .iter()
            .filter(|named_argument| parameters.contains(&named_argument.parameter()))
            .cloned()
            .collect();
        let items = names
            .into_iter()
            .map(|name| {
                let column = Call::from_parts(
                    "polars.col",
                    vec![NamedArgument::new("name", Value::Columns(vec![name]))],
                );
                Value::Expression(Expression::from_parts(
                    Root::Call(column),
                    vec![Call::from_parts(method, named_arguments.clone())],
                ))
            })
            .collect();
        let select = Call::from_parts(
            "LazyFrame.select",
            vec![NamedArgument::new("exprs", Value::List(items))],
        );
        let id = self
            .base
            .step_id()
            .cloned()
            .unwrap_or_else(|| StepId::new("step").expect("nonempty step ID"));
        // `Step::new` refuses a call that cannot begin a step and a group by that is not
        // finished. A select is neither, so the select of the columns picked is always a step.
        let step = Step::new(id, select).expect("a select of columns is a step");
        let index = self.base.step_index().unwrap_or(0);
        let walk = step.walk(index, self.source, self.inputs, self.questions)?;
        if let Some(found) = walk.refusal() {
            // The way to the argument of the method, which is the argument of the step.
            let way = found.location().path();
            let at = way
                .iter()
                .position(|segment| matches!(segment, Segment::Method(_)))
                .map_or(way.len(), |at| at + 1);
            let location = way[at..]
                .iter()
                .cloned()
                .fold(self.base.clone(), Location::then);
            self.refusal.get_or_insert(WalkRefusal {
                location,
                refusal: found.refusal().clone(),
                at_end: found.at_end(),
                argument_unknown: found.argument_unknown(),
                column: None,
            });
        }
        if let Some(words) = walk.not_known()
            && self.not_known.is_none()
        {
            self.not_known = Some(words.to_owned());
        }
        Ok(())
    }

    /// Refuses at `location`, with the words of a rule, the walk of a step as `refuse` does.
    pub(super) fn refuse_rule(&mut self, location: Vec<Segment>, refused: (Rule, String)) {
        self.path = location;
        self.refuse(&rule_refusal_because(refused.0, &refused.1), false);
        self.path.clear();
    }

    /// The column read by name, as the expression the walk of a select begins with.
    fn column_expression(name: &str) -> Expression {
        Expression::from_parts(
            Root::Call(Call::from_parts(
                "polars.col",
                vec![NamedArgument::new(
                    "name",
                    Value::Columns(vec![name.to_owned()]),
                )],
            )),
            Vec::new(),
        )
    }

    /// Walks a select of `items` against the table `source`, as Python builds a step as one. The
    /// select is no step of the document.
    fn walk_select(&self, source: &Schema, items: Vec<Value>) -> Result<Walk, EngineError> {
        let select = Call::from_parts(
            "LazyFrame.select",
            vec![NamedArgument::new("exprs", Value::List(items))],
        );
        let id = self
            .base
            .step_id()
            .cloned()
            .unwrap_or_else(|| StepId::new("step").expect("nonempty step ID"));
        // `Step::new` refuses a call that cannot begin a step and a group by that is not
        // finished. A select is neither, so a select of columns is always a step.
        let step = Step::new(id, select).expect("a select of columns is a step");
        let index = self.base.step_index().unwrap_or(0);
        step.walk(index, source, self.inputs, self.questions)
    }

    /// Refuses the step at `location` with what the walk of a select refuses, where it refuses one,
    /// and keeps the first reason the walk could not tell, where it could not. The select is no
    /// step of the document, so a refusal of it is the step's own; `column` is the column it is
    /// applied to, where the select is of one the document does not write.
    fn take_what_a_select_refuses(
        &mut self,
        walk: &Walk,
        location: Vec<Segment>,
        column: Option<&str>,
    ) -> bool {
        if let Some(found) = walk.refusal() {
            let location = location.into_iter().fold(self.base.clone(), Location::then);
            self.refusal.get_or_insert(WalkRefusal {
                location,
                refusal: found.refusal().clone(),
                at_end: found.at_end(),
                argument_unknown: found.argument_unknown(),
                column: column.map(str::to_owned),
            });
            return true;
        }
        if let Some(words) = walk.not_known()
            && self.not_known.is_none()
        {
            self.not_known = Some(words.to_owned());
        }
        false
    }

    /// Walks a select of `items` as Python builds a step as one, and refuses the step at `location`
    /// with what the walk of the select refuses, as applied to `column`.
    fn refuse_what_a_select_refuses(
        &mut self,
        items: Vec<Value>,
        location: Vec<Segment>,
        column: &str,
    ) -> Result<bool, EngineError> {
        let walk = self.walk_select(self.source, items)?;
        Ok(self.take_what_a_select_refuses(&walk, location, Some(column)))
    }

    /// The names the parameters `parameters` name together, as Python reads them: each parameter is
    /// a selector of the names it holds, and the parameters are the union of their selectors,
    /// so that a name written twice is one. Each name is kept once, at the parameter it is
    /// first written in.
    fn selected_names(&self, parameters: &[&'static str]) -> Selected {
        let mut names: Vec<(&'static str, String)> = Vec::new();
        for parameter in parameters {
            let mut held: Vec<String> = Vec::new();
            match self.step.argument(parameter) {
                Some(Value::Columns(listed)) => held.extend(listed.iter().cloned()),
                Some(Value::List(items)) => {
                    for item in items {
                        if let Value::Columns(listed) = item {
                            held.extend(listed.iter().cloned());
                        }
                    }
                }
                _ => {}
            }
            for name in held {
                if !names.iter().any(|(_, seen)| *seen == name) {
                    names.push((*parameter, name));
                }
            }
        }
        Selected { names }
    }

    /// The checks of the steps that reshape a table: what Python and Polars refuse of a column
    /// whatever the rows, as the step is built.
    pub(super) fn reshape_columns(&mut self) -> Result<(), EngineError> {
        match self.step.entry_id() {
            "LazyFrame.cast" => self.cast_columns(),
            "LazyFrame.match_to_schema" => {
                self.match_columns();
                Ok(())
            }
            "LazyFrame.explode" => {
                self.explode_columns();
                Ok(())
            }
            "LazyFrame.unnest" => {
                self.unnest_columns();
                Ok(())
            }
            "LazyFrame.unpivot" => self.unpivot_columns(),
            "LazyFrame.update" => self.update_columns(),
            "LazyFrame.pivot" => self.pivot_on_columns(),
            _ => Ok(()),
        }
    }

    /// `set_sorted` claims the columns it names are sorted, and Polars looks up the first of them
    /// alone: the table must have it, and a later name that the table lacks is accepted. A name is
    /// read as it is written, so that one of the form `^...$` is a column of that name.
    pub(super) fn first_sorted_column(&mut self) {
        if self.step.entry_id() != "LazyFrame.set_sorted" {
            return;
        }
        let first = self
            .selected_names(&["column", "more_columns"])
            .names
            .into_iter()
            .next();
        if let Some((parameter, name)) = first
            && self.source.get(&name).is_none()
        {
            self.refuse_rule(
                vec![Segment::Parameter(parameter.to_owned())],
                forbids_first_sorted_column(&name),
            );
        }
    }

    /// The indices of a gather are integers, which Polars checks of the dtype the indices give when
    /// it resolves the schema of the step: an integer list literal is a series of 64-bit integers,
    /// and an expression is judged by the class its expression ends in, where the walk knows it.
    pub(super) fn gather_indices(&mut self) {
        if self.step.entry_id() != "LazyFrame.gather" {
            return;
        }
        let refused = self.walked.iter().find_map(|walked| {
            let [Segment::Parameter(name)] = walked.location().path() else {
                return None;
            };
            if name != "indices" {
                return None;
            }
            match walked.next {
                Some(After::Value { dtype, .. }) => forbids_gather_indices_of(dtype),
                _ => None,
            }
        });
        if let Some(refused) = refused {
            self.refuse_rule(vec![Segment::Parameter("indices".to_owned())], refused);
        }
    }

    /// An explode takes at least one column, each a list or an array. A name that is a pattern
    /// picks the columns it matches, which the walk does not read, and is left to Polars.
    fn explode_columns(&mut self) {
        let selected = self.selected_names(&["columns", "more_columns"]);
        let given = self.step.argument("columns").is_some();
        if let Some(refused) = given
            .then(|| forbids_explode_without_columns(selected.names.len()))
            .flatten()
        {
            self.refuse_rule(vec![Segment::Parameter("columns".to_owned())], refused);
            return;
        }
        for (parameter, name) in &selected.names {
            let Some(dtype) = self.source.get(name).cloned() else {
                continue;
            };
            if let Some(refused) = forbids_explode_of(&dtype) {
                self.refuse_rule(vec![Segment::Parameter((*parameter).to_owned())], refused);
                return;
            }
        }
    }

    /// A cast is judged for each pair by what the tables say of `Expr.cast` of the column to the
    /// dtype, as Python builds it: the native `cast` of each pair, and `cast_all` of one dtype
    /// for every column. Python collects the pairs in one mapping, so that a column given more
    /// than one pair is cast by the last of them.
    fn cast_columns(&mut self) -> Result<(), EngineError> {
        let dtypes = self.step.argument("dtypes");
        let strict = self.step.argument("strict").cloned();
        let mut casts: Vec<(Vec<Segment>, String, Value)> = Vec::new();
        if let Some(Value::Pairs(pairs)) = dtypes {
            for (at, (key, value)) in pairs.iter().enumerate() {
                let Value::Columns(names) = key else { continue };
                for name in names {
                    let cast = (
                        vec![Segment::Parameter("dtypes".to_owned()), Segment::Value(at)],
                        name.clone(),
                        value.clone(),
                    );
                    match casts.iter().position(|(_, held, _)| held == name) {
                        Some(earlier) => casts[earlier] = cast,
                        None => casts.push(cast),
                    }
                }
            }
        } else if let Some(value @ Value::Dtype(_)) = dtypes {
            for field in self.source.iter() {
                casts.push((
                    vec![Segment::Parameter("dtypes".to_owned())],
                    field.name().to_owned(),
                    value.clone(),
                ));
            }
        }
        for (location, name, dtype) in casts {
            if self.source.get(&name).is_none() {
                continue;
            }
            let mut given = vec![NamedArgument::new("dtype", dtype)];
            if let Some(strict) = &strict {
                given.push(NamedArgument::new("strict", strict.clone()));
            }
            let cast = Value::Expression(Expression::from_parts(
                Root::Call(Call::from_parts(
                    "polars.col",
                    vec![NamedArgument::new(
                        "name",
                        Value::Columns(vec![name.clone()]),
                    )],
                )),
                vec![Call::from_parts("Expr.cast", given)],
            ));
            if self.refuse_what_a_select_refuses(vec![cast], location, &name)? {
                return Ok(());
            }
        }
        Ok(())
    }

    /// Polars takes the columns of the `schema` of `match_to_schema` in its order: it refuses at
    /// once one whose dtype it does not cast to, and after them the columns the table lacks, where
    /// `missing_columns` raises them, and then the columns of the table that `schema` lacks, where
    /// `extra_columns` raises them. Python reads the pairs as one mapping, so that a name given
    /// twice stands where it is first given and has the last dtype.
    fn match_columns(&mut self) {
        let Some(Value::Pairs(pairs)) = self.step.argument("schema") else {
            return;
        };
        // Each column of `schema` once, with its dtype and the pair that gives the dtype.
        let mut columns: Vec<(&str, &Dtype, usize)> = Vec::new();
        for (at, (key, value)) in pairs.iter().enumerate() {
            let (Value::Columns(names), Value::Dtype(dtype)) = (key, value) else {
                continue;
            };
            for name in names {
                match columns.iter_mut().find(|(held, ..)| *held == name) {
                    Some(column) => (column.1, column.2) = (dtype.as_dtype(), at),
                    None => columns.push((name, dtype.as_dtype(), at)),
                }
            }
        }
        let word = |parameter: &str| match self.step.argument(parameter) {
            Some(Value::Choice(word)) => Some(word.as_str()),
            _ => None,
        };
        let integer_upcast = word("integer_cast") == Some("upcast");
        let float_upcast = word("float_cast") == Some("upcast");
        let inserts_missing = word("missing_columns") == Some("insert");
        let ignores_extra = word("extra_columns") == Some("ignore");
        let schema_at = |segment| vec![Segment::Parameter("schema".to_owned()), segment];
        let mut missing: Vec<(&str, usize)> = Vec::new();
        for &(name, dtype, at) in &columns {
            let Some(incoming) = self.source.get(name) else {
                missing.push((name, at));
                continue;
            };
            if let Some(refused) =
                forbids_matched_dtype(name, incoming, dtype, integer_upcast, float_upcast)
            {
                self.refuse_rule(schema_at(Segment::Value(at)), refused);
                return;
            }
        }
        if let Some(&(_, at)) = missing.first()
            && !inserts_missing
        {
            let names: Vec<&str> = missing.iter().map(|(name, _)| *name).collect();
            let refused = forbids_missing_columns(&names);
            self.refuse_rule(schema_at(Segment::Key(at)), refused);
            return;
        }
        let extra: Vec<&str> = self
            .source
            .iter()
            .map(Field::name)
            .filter(|name| !columns.iter().any(|(held, ..)| held == name))
            .collect();
        if let Some(first) = extra.first()
            && !ignores_extra
        {
            let refused = forbids_extra_columns(&extra);
            let location = vec![Segment::Parameter("schema".to_owned())];
            self.refuse_rule_of_a_column(location, refused, first);
        }
    }

    /// An unnest takes struct columns, and gives each field a column named by it, or by the name of
    /// the struct and the separator and the name of the field, which no other column the step
    /// keeps and no other field has. A list of no column unnests none. Where a name is a
    /// pattern the columns the step keeps and gives are not known, and the names are left to
    /// Polars.
    fn unnest_columns(&mut self) {
        let selected = self.selected_names(&["columns", "more_columns"]);
        let given = !selected.names.is_empty() || self.step.argument("columns").is_some();
        let mut unnested: Vec<String> = Vec::new();
        if given {
            for (parameter, name) in &selected.names {
                let Some(dtype) = self.source.get(name) else {
                    continue;
                };
                if let Some(refused) = forbids_unnest_of(dtype) {
                    self.refuse_rule(vec![Segment::Parameter((*parameter).to_owned())], refused);
                    return;
                }
                unnested.push(name.clone());
            }
            if selected.has_a_pattern() {
                return;
            }
        } else {
            for field in self.source.iter() {
                if matches!(field.dtype(), Dtype::Struct(_)) {
                    unnested.push(field.name().to_owned());
                }
            }
        }
        let separator = match self.step.argument("separator") {
            Some(Value::String(separator)) => Some(separator.clone()),
            _ => None,
        };
        let mut made: Vec<String> = self
            .source
            .iter()
            .map(|field| field.name().to_owned())
            .filter(|name| !unnested.contains(name))
            .collect();
        for name in &unnested {
            let Some(Dtype::Struct(fields)) = self.source.get(name) else {
                continue;
            };
            for field in fields {
                let written = match &separator {
                    Some(separator) => format!("{name}{separator}{}", field.name()),
                    None => field.name().to_owned(),
                };
                if made.contains(&written) {
                    let location = if given {
                        vec![Segment::Parameter("columns".to_owned())]
                    } else {
                        Vec::new()
                    };
                    self.refuse_rule(location, forbids_unnest_name(&written));
                    return;
                }
                made.push(written);
            }
        }
    }

    /// A `pivot` compares the values of each column of `on` with those of the column of
    /// `on_columns` at its position, which Polars does of no two categorical values of other
    /// categories. A name of `on` that is a pattern picks columns the walk does not read.
    fn pivot_on_columns(&mut self) -> Result<(), EngineError> {
        let on = self.selected_names(&["on"]);
        let Some(Value::Table(table)) = self.step.argument("on_columns") else {
            return Ok(());
        };
        let holds_any = on
            .names
            .iter()
            .any(|(_, name)| self.source.get(name).is_some_and(holds_categories));
        if on.has_a_pattern() || !holds_any {
            return Ok(());
        }
        let Some(on_columns) = self.inputs.table_schema(table)? else {
            return Ok(());
        };
        let clash = on
            .names
            .iter()
            .zip(on_columns.iter())
            .find_map(|((_, name), values)| clash_of(self.source.get(name)?, values.dtype()));
        if let Some(clash) = clash {
            let location = vec![Segment::Parameter("on_columns".to_owned())];
            self.refuse_rule(location, clash);
        }
        Ok(())
    }

    /// An unpivot names the two columns it adds, which no column of the table has, and gives the
    /// values the dtype Polars finds for the columns it turns into rows together. Polars takes the
    /// dtype of each column, in the order the step names them, with the dtype it found for the
    /// columns before it, from the dtype Null, whatever their number, and the walk does the same:
    /// the rule of their dtypes gives the supertype of a categorical or an enum, which the tables
    /// have no class of, and of the dtype Null, and the tables give the supertype of two others, as
    /// `polars.coalesce` of two columns of them. A name that is a pattern in `on`, or in
    /// `index` where `on` is left to every column but it, picks columns the walk does not read,
    /// which leaves the columns turned into rows unknown.
    fn unpivot_columns(&mut self) -> Result<(), EngineError> {
        let string_argument = |step: &Call, parameter: &str| match step.argument(parameter) {
            Some(Value::String(string)) => Some(string.clone()),
            _ => None,
        };
        let variable = string_argument(self.step, "variable_name");
        let value = string_argument(self.step, "value_name");
        let (variable_name, value_name) = (
            variable.clone().unwrap_or_else(|| "variable".to_owned()),
            value.clone().unwrap_or_else(|| "value".to_owned()),
        );
        let location_of = |given: &Option<String>, parameter: &str| {
            if given.is_some() {
                vec![Segment::Parameter(parameter.to_owned())]
            } else {
                Vec::new()
            }
        };
        if self.source.get(&variable_name).is_some() {
            self.refuse_rule(
                location_of(&variable, "variable_name"),
                forbids_unpivot_name(&variable_name),
            );
            return Ok(());
        }
        if self.source.get(&value_name).is_some() || variable_name == value_name {
            self.refuse_rule(
                location_of(&value, "value_name"),
                forbids_unpivot_name(&value_name),
            );
            return Ok(());
        }
        let index = self.selected_names(&["index"]);
        let on_given = self.step.argument("on").is_some();
        let on = if on_given {
            self.selected_names(&["on"])
        } else {
            Selected::default()
        };
        if if on_given {
            on.has_a_pattern()
        } else {
            index.has_a_pattern()
        } {
            return Ok(());
        }
        let on: Vec<String> = if on_given {
            on.names
                .into_iter()
                .map(|(_, name)| name)
                .filter(|name| self.source.get(name).is_some())
                .collect()
        } else {
            self.source
                .iter()
                .map(|field| field.name().to_owned())
                .filter(|name| !index.names.iter().any(|(_, held)| held == name))
                .collect()
        };
        let location = if on_given {
            vec![Segment::Parameter("on".to_owned())]
        } else {
            Vec::new()
        };
        // Polars finds the dtype of the one column of values by taking the dtype of each column in
        // the order the step names them with the dtype it found for the columns before it,
        // from the dtype Null, so that any number of columns is judged one at a time,
        // whatever they are.
        let mut held = Dtype::Null;
        for name in &on {
            let Some(next) = self.source.get(name) else {
                continue;
            };
            match unpivot_string_supertype(&held, next) {
                Some(Ok(supertype)) => held = supertype,
                Some(Err(refused)) => {
                    self.refuse_rule(location, refused);
                    return Ok(());
                }
                None if held == *next => {}
                None => {
                    let Some(supertype) = self.supertype_as_coalesce(
                        &held,
                        next,
                        &location,
                        None,
                        "the supertype of the two columns `unpivot` combines is not known",
                    )?
                    else {
                        return Ok(());
                    };
                    held = supertype;
                }
            }
        }
        Ok(())
    }

    /// The names the parameter `parameter` of the step writes, each as often as it writes it, or
    /// `None` where the step does not give it.
    pub(super) fn written_names(&self, parameter: &str) -> Option<Vec<String>> {
        match self.step.argument(parameter)? {
            Value::Columns(names) => Some(names.clone()),
            Value::List(items) => Some(
                items
                    .iter()
                    .flat_map(|item| match item {
                        Value::Columns(names) => names.clone(),
                        _ => Vec::new(),
                    })
                    .collect(),
            ),
            _ => None,
        }
    }

    /// An `update` takes its keys in `on`, or in `left_on` and `right_on` of one length, each name
    /// once, or none, to match the rows by row index. Each column of the second table that the
    /// first table has and no right key names takes the supertype of its two dtypes, which Python
    /// finds by `coalesce` of the column of the second table and that of the first: the walk asks
    /// what `polars.coalesce` of the two may take, whatever `include_nulls` says.
    fn update_columns(&mut self) -> Result<(), EngineError> {
        let on = self.written_names("on");
        let left_on = self.written_names("left_on");
        let right_on = self.written_names("right_on");
        if let Some((parameter, rule, said)) =
            forbids_update_keys(on.as_deref(), left_on.as_deref(), right_on.as_deref())
        {
            self.refuse_rule(vec![Segment::Parameter(parameter.to_owned())], (rule, said));
            return Ok(());
        }
        let Some(other) = self.other.clone() else {
            self.blind("the schema of the other table is not known");
            return Ok(());
        };
        let keys = on.or(right_on).unwrap_or_default();
        let shared: Vec<(String, Dtype, Dtype)> = self
            .source
            .iter()
            .filter(|field| !keys.iter().any(|key| key == field.name()))
            .filter_map(|field| {
                let right = other.get(field.name())?;
                Some((
                    field.name().to_owned(),
                    right.clone(),
                    field.dtype().clone(),
                ))
            })
            .collect();
        let location = vec![Segment::Parameter("other".to_owned())];
        for (name, right, left) in shared {
            match update_string_supertype(&right, &left) {
                Some(Ok(_)) => {}
                Some(Err(refused)) => {
                    self.refuse_rule_of_a_column(location.clone(), refused, &name);
                    return Ok(());
                }
                None if right == left => {}
                None => {
                    if let Some(refused) = forbids_update_fields(&right, &left) {
                        self.refuse_rule_of_a_column(location.clone(), refused, &name);
                        return Ok(());
                    }
                    self.supertype_as_coalesce(
                        &right,
                        &left,
                        &location,
                        Some(&name),
                        "the supertype of a column of both tables of `update` is not known",
                    )?;
                    if self.refusal.is_some() {
                        return Ok(());
                    }
                }
            }
        }
        Ok(())
    }

    /// Refuses the step at `location` with the words of a rule, as applied to `column`.
    pub(super) fn refuse_rule_of_a_column(
        &mut self,
        location: Vec<Segment>,
        refused: (Rule, String),
        column: &str,
    ) {
        let location = location.into_iter().fold(self.base.clone(), Location::then);
        self.refusal.get_or_insert(WalkRefusal {
            location,
            refusal: rule_refusal_because(refused.0, &refused.1),
            at_end: false,
            argument_unknown: false,
            column: Some(column.to_owned()),
        });
    }

    /// The supertype of `held` and `next` as the tables say of `polars.coalesce` of two columns of
    /// them, as exact as the tables follow it. `None` where the walk refuses them, which it does at
    /// `location` as applied to `column`, or cannot say their supertype, which marks the step not
    /// known in the words the tables give, or in `unknown`: what is not known is not guessed.
    fn supertype_as_coalesce(
        &mut self,
        held: &Dtype,
        next: &Dtype,
        location: &[Segment],
        column: Option<&str>,
        unknown: &str,
    ) -> Result<Option<Dtype>, EngineError> {
        let two = Schema::try_from_columns(vec![
            Field::new("held", held.clone()),
            Field::new("next", next.clone()),
        ])
        .expect("two names that differ");
        let given = vec![
            NamedArgument::new("exprs", Value::Expression(Self::column_expression("held"))),
            NamedArgument::new(
                "more_exprs",
                Value::List(vec![Value::Expression(Self::column_expression("next"))]),
            ),
        ];
        let coalesce = Value::Expression(Expression::from_parts(
            Root::Call(Call::from_parts("polars.coalesce", given)),
            Vec::new(),
        ));
        let walk = self.walk_select(&two, vec![coalesce])?;
        if self.take_what_a_select_refuses(&walk, location.to_vec(), column) {
            return Ok(None);
        }
        // The expressions of the select are those inside another's arguments first, and the
        // select's own is the last.
        let supertype = walk
            .expressions()
            .last()
            .and_then(|expression| expression.calls().first())
            .and_then(|call| call.verdict())
            .and_then(Verdict::allowance)
            .and_then(Allowance::result)
            .and_then(ResultDtype::dtype)
            .cloned();
        // Where the tables cannot tell the supertype of the two, the step is not known, in the
        // words the coalesce of the two gives, and the columns after them are not judged against a
        // dtype the walk does not have.
        let words = match (walk.not_known(), &supertype) {
            (Some(words), _) => Some(words.to_owned()),
            (None, None) => Some(unknown.to_owned()),
            (None, Some(_)) => None,
        };
        if let Some(words) = words {
            self.not_known.get_or_insert(words);
            return Ok(None);
        }
        Ok(supertype)
    }

    /// Asks whether the columns that `drop_nans` is told to look at may each be tested for a NaN,
    /// which is what Polars makes of them: it refuses a column that `is_nan` refuses, such as a
    /// string, at execution, with that method's words. The tables say which dtypes those are. The
    /// columns it looks at when it is told none are the floating-point ones, which it accepts.
    pub(super) fn nan_test_columns(&mut self) -> Result<(), EngineError> {
        if self.step.entry_id() != "LazyFrame.drop_nans" {
            return Ok(());
        }
        let Some(Value::Columns(names)) = self.step.argument("subset") else {
            return Ok(());
        };
        let Some(test) = dageist_catalog::entry("Expr.is_nan") else {
            return Ok(());
        };
        for name in names {
            let Some(class) = self.source.get(name).and_then(Representative::of) else {
                continue;
            };
            let insertion_point = InsertionPoint::new(
                Context::step(Outer::Select),
                After::Value {
                    dtype: class,
                    result_length: ResultLength::FrameLength,
                },
            );
            if let Verdict::Refused(refusal) =
                allowed::offer(test, &insertion_point, &Chosen::default(), self.questions)?
            {
                self.path = vec![Segment::Parameter("subset".to_owned())];
                self.refuse(&refusal, false);
                self.path.clear();
                return Ok(());
            }
        }
        Ok(())
    }
}
