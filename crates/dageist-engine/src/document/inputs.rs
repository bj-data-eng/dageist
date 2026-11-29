//! What a document's steps can use besides the table they start from: the
//! values the graph connects to the node.

use std::collections::BTreeMap;
use std::fmt;

use polars::prelude::{Expr, LazyFrame, PolarsError, Scalar, Series, col, lit};

use crate::engine::Engine;
use crate::frame::{Frame, InputError, parameter_value};
use crate::text::text_of;
use dageist_catalog::allowed::dtype_name;
use dageist_engine_contract::EngineError;
use dageist_engine_contract::RequestContext;
use dageist_engine_contract::polars::QueryError;

use super::columns::ColumnDescription;
use super::model::{Start, Value};
use super::polars_types::{from_polars_dtype, from_polars_schema};
use dageist_engine_contract::FirstValues;
use dageist_engine_contract::{Dtype, Schema};

/// An input name given twice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateInput(pub String);

impl fmt::Display for DuplicateInput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "there is already an input named {:?}", self.0)
    }
}

impl std::error::Error for DuplicateInput {}

/// Where an input comes from in the graph: what supplies it to the node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// The table a node gives, by the node's name.
    Node(String),
    /// One column of the table a node gives, by the node's name and the
    /// column's.
    Column {
        /// The node that gives the table.
        node: String,
        /// The column of its table.
        column: String,
    },
    /// A value set on the graph itself, which no node gives.
    Parameter,
}

/// What supplies a list to the node: a column of the table a node gives, or
/// the graph itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListOrigin {
    /// One column of the table a node gives, by the node's name and the
    /// column's.
    Column {
        /// The node that gives the table.
        node: String,
        /// The column of its table.
        column: String,
    },
    /// A list set on the graph itself, which no node gives.
    Parameter,
}

impl From<ListOrigin> for Origin {
    fn from(origin: ListOrigin) -> Self {
        match origin {
            ListOrigin::Column { node, column } => Self::Column { node, column },
            ListOrigin::Parameter => Self::Parameter,
        }
    }
}

/// What an input holds, as the view is told of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputKind {
    /// A table, with the columns it has.
    Table(Vec<ColumnDescription>),
    /// A single value.
    Value {
        /// The short name of its dtype.
        dtype: String,
        /// The value as Polars writes it, or `None` where it is null.
        value: Option<String>,
    },
    /// A list of values.
    List {
        /// The short name of their dtype.
        dtype: String,
        /// The first of the values as Polars writes them.
        values: FirstValues,
    },
}

/// An input of a node: its name, where it comes from and what it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputDescription {
    name: String,
    origin: Origin,
    kind: InputKind,
}

impl InputDescription {
    /// The name a document refers to the input by.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// What supplies the input to the node.
    #[must_use]
    pub const fn origin(&self) -> &Origin {
        &self.origin
    }

    /// What the input holds.
    #[must_use]
    pub const fn kind(&self) -> &InputKind {
        &self.kind
    }
}

/// A materialized connected column, retaining its exact values for execution.
#[derive(Clone)]
pub struct ConnectedColumn {
    series: Series,
    dtype: Dtype,
}

impl ConnectedColumn {
    fn new(series: Series) -> Self {
        Self {
            dtype: from_polars_dtype(series.dtype()),
            series,
        }
    }

    pub(crate) fn read(frame: &Frame, column: &str) -> Result<Self, InputError> {
        crate::startup::ensure();
        let unreadable = |error: PolarsError| {
            InputError::Unreadable(EngineError::with_backend("reading the column", error))
        };
        let collected = frame
            .lazy()
            .select([col(column)])
            .collect()
            .map_err(unreadable)?;
        let values = collected
            .column(column)
            .map_err(unreadable)?
            .as_materialized_series()
            .clone();
        Ok(Self::new(values))
    }
}

/// A graph parameter read as a value of its declared dtype.
#[derive(Clone)]
pub struct ParameterValue {
    scalar: Scalar,
    dtype: Dtype,
}

impl ParameterValue {
    fn new(scalar: Scalar) -> Self {
        Self {
            dtype: from_polars_dtype(scalar.dtype()),
            scalar,
        }
    }

    pub(crate) fn read(dtype: &str, text: &str) -> Result<Self, InputError> {
        parameter_value(dtype, text)
            .map(Self::new)
            .map_err(|reason| InputError::Unreadable(EngineError::request("", reason)))
    }
}

#[derive(Clone)]
enum Input {
    Table(Box<Frame>),
    Value(ParameterValue),
    List(ConnectedColumn),
}

/// An input and what supplies it.
#[derive(Clone)]
struct Connected {
    origin: Origin,
    input: Input,
}

/// The dtype and shape of a connected literal or list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputLiteral<'a> {
    /// One graph value.
    Value(&'a Dtype),
    /// The values of a connected column or parameter list.
    List(&'a Dtype),
}

/// Input facts for a step walk. A named table's schema is resolved on demand.
pub trait InputFacts {
    /// The dtype and shape of a connected value or list.
    fn literal(&self, name: &str) -> Option<InputLiteral<'_>>;

    /// The named table's schema, if it is connected and its schema can be resolved.
    ///
    /// # Errors
    ///
    /// When the engine cannot complete the schema request.
    fn table_schema(&self, name: &str) -> Result<Option<Schema>, EngineError>;
}

struct BindingsFacts<'a> {
    inputs: &'a Inputs,
    engine: &'a dyn Engine,
    request: &'a RequestContext,
}

impl InputFacts for BindingsFacts<'_> {
    fn literal(&self, name: &str) -> Option<InputLiteral<'_>> {
        self.inputs.literal_fact(name)
    }

    fn table_schema(&self, name: &str) -> Result<Option<Schema>, EngineError> {
        let Some(frame) = self.inputs.frame(name) else {
            return Ok(None);
        };
        match self.engine.schema(self.request, frame) {
            Ok(schema) => Ok(Some(schema)),
            Err(QueryError::Rejected(_)) => Ok(None),
            Err(QueryError::Engine(error)) => Err(error),
        }
    }
}

/// The inputs of a node by name: tables, single values and lists. A name
/// belongs to one input.
///
/// A table is what a `{ "table": name }` argument names, as the other table
/// of a join does. A single value or a list is what an expression that starts
/// from `{ "input": name }` starts with, as a literal of its dtype.
#[derive(Clone, Default)]
pub struct Inputs {
    inputs: BTreeMap<String, Connected>,
}

impl fmt::Debug for Inputs {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = formatter.debug_map();
        for (name, connected) in &self.inputs {
            shown.entry(
                name,
                &match connected.input {
                    Input::Table(_) => "table",
                    Input::Value(_) => "value",
                    Input::List(_) => "list",
                },
            );
        }
        shown.finish()
    }
}

impl Inputs {
    /// No inputs.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn add(&mut self, name: String, origin: Origin, input: Input) -> Result<(), DuplicateInput> {
        if self.inputs.contains_key(&name) {
            return Err(DuplicateInput(name));
        }
        self.inputs.insert(name, Connected { origin, input });
        Ok(())
    }

    /// Connects a frame without resolving its schema or collecting its rows.
    ///
    /// # Errors
    ///
    /// When `name` is already an input.
    pub fn add_frame(
        &mut self,
        name: impl Into<String>,
        node: impl Into<String>,
        frame: &Frame,
    ) -> Result<(), DuplicateInput> {
        self.add(
            name.into(),
            Origin::Node(node.into()),
            Input::Table(Box::new(frame.clone())),
        )
    }

    /// Connects the materialized values of a column of the named node.
    ///
    /// # Errors
    ///
    /// When `name` is already an input.
    pub fn add_column(
        &mut self,
        name: impl Into<String>,
        node: impl Into<String>,
        column: &str,
        values: ConnectedColumn,
    ) -> Result<(), DuplicateInput> {
        self.add(
            name.into(),
            Origin::Column {
                node: node.into(),
                column: column.to_owned(),
            },
            Input::List(values),
        )
    }

    /// Connects a graph parameter that the engine has read.
    ///
    /// # Errors
    ///
    /// When `name` is already an input.
    pub fn add_parameter(
        &mut self,
        name: impl Into<String>,
        value: ParameterValue,
    ) -> Result<(), DuplicateInput> {
        self.add(name.into(), Origin::Parameter, Input::Value(value))
    }

    /// The input facts for a walk under the given engine request.
    #[must_use]
    pub fn facts<'a>(
        &'a self,
        engine: &'a dyn Engine,
        request: &'a RequestContext,
    ) -> impl InputFacts + 'a {
        BindingsFacts {
            inputs: self,
            engine,
            request,
        }
    }

    /// Connects the table that the node called `node` gives.
    ///
    /// # Errors
    ///
    /// When `name` is already an input.
    pub fn add_table(
        &mut self,
        name: impl Into<String>,
        node: impl Into<String>,
        table: LazyFrame,
    ) -> Result<(), DuplicateInput> {
        self.add(
            name.into(),
            Origin::Node(node.into()),
            Input::Table(Box::new(Frame::of_lazy(table))),
        )
    }

    /// Connects a single value, which has its own dtype. A value is set on
    /// the graph itself, so its origin is [`Origin::Parameter`].
    ///
    /// # Errors
    ///
    /// When `name` is already an input.
    pub fn add_value(
        &mut self,
        name: impl Into<String>,
        value: Scalar,
    ) -> Result<(), DuplicateInput> {
        self.add_parameter(name, ParameterValue::new(value))
    }

    /// Connects a list of values of one dtype that `origin` supplies.
    ///
    /// # Errors
    ///
    /// When `name` is already an input.
    pub fn add_list(
        &mut self,
        name: impl Into<String>,
        origin: ListOrigin,
        values: Series,
    ) -> Result<(), DuplicateInput> {
        self.add(
            name.into(),
            origin.into(),
            Input::List(ConnectedColumn::new(values)),
        )
    }

    /// What each input holds and what supplies it, in the order of their
    /// names: a table's columns with their dtypes, a value or the first values
    /// of a list with their dtype. Dtypes are given by their
    /// [short names](dageist_catalog::allowed::dtype_name), such as `Datetime(us)`, and
    /// values as Polars writes them. No table is collected.
    ///
    /// # Errors
    ///
    /// When Polars cannot work out the schema of a connected table, or cannot
    /// read a value.
    pub fn describe(&self) -> Result<Vec<InputDescription>, EngineError> {
        crate::startup::ensure();
        self.inputs
            .iter()
            .map(|(name, connected)| {
                let kind = match &connected.input {
                    Input::Table(table) => {
                        let schema = table.lazy().collect_schema()?;
                        InputKind::Table(ColumnDescription::of_schema(&from_polars_schema(&schema)))
                    }
                    Input::Value(value) => InputKind::Value {
                        dtype: dtype_name(&value.dtype),
                        value: text_of(value.scalar.value()),
                    },
                    Input::List(values) => InputKind::List {
                        dtype: dtype_name(&values.dtype),
                        values: super::values::first_values_of_series(&values.series)?,
                    },
                };
                Ok(InputDescription {
                    name: name.clone(),
                    origin: connected.origin.clone(),
                    kind,
                })
            })
            .collect::<Result<_, PolarsError>>()
            .map_err(EngineError::backend)
    }

    fn frame(&self, name: &str) -> Option<&Frame> {
        match &self.inputs.get(name)?.input {
            Input::Table(frame) => Some(frame),
            _ => None,
        }
    }

    /// The table called `name`, if there is one, as a plan for the backend.
    pub(super) fn table(&self, name: &str) -> Option<LazyFrame> {
        self.frame(name).map(Frame::lazy)
    }

    fn literal_fact(&self, name: &str) -> Option<InputLiteral<'_>> {
        match &self.inputs.get(name)?.input {
            Input::Value(value) => Some(InputLiteral::Value(&value.dtype)),
            Input::List(values) => Some(InputLiteral::List(&values.dtype)),
            Input::Table(_) => None,
        }
    }

    /// Whether `value` is an expression that is a connected list and nothing more.
    pub(super) fn is_a_list_alone(&self, value: &Value) -> bool {
        is_a_list_alone(value, |name| {
            matches!(self.literal_fact(name), Some(InputLiteral::List(_)))
        })
    }

    /// The single value or list called `name` as an expression for the backend.
    pub(super) fn literal(&self, name: &str) -> Option<Expr> {
        match &self.inputs.get(name)?.input {
            Input::Value(value) => Some(lit(value.scalar.clone())),
            Input::List(values) => Some(lit(values.series.clone())),
            Input::Table(_) => None,
        }
    }
}

/// Whether `value` is an expression consisting of one connected list.
pub(super) fn is_a_list_alone(value: &Value, is_list: impl FnOnce(&str) -> bool) -> bool {
    matches!(
        value,
        Value::Expression(expression)
            if expression.links().is_empty()
                && matches!(expression.start(), Start::Input(name) if is_list(name))
    )
}

#[cfg(test)]
mod tests {
    use polars::prelude::{IntoLazy, df};

    use crate::questions::InProcessEngine;

    use super::*;

    #[test]
    fn binding_facts_separate_a_schema_rejection_from_request_cancellation() {
        let broken = Frame::of_lazy(
            df!("present" => [1_i64])
                .expect("a table")
                .lazy()
                .select([col("absent")]),
        );
        let mut inputs = Inputs::new();
        inputs
            .add_frame("other", "Other", &broken)
            .expect("binding a frame does not ask for its schema");
        let request = RequestContext::local();
        let facts = inputs.facts(&InProcessEngine, &request);

        assert!(
            facts
                .table_schema("other")
                .expect("a native schema rejection leaves the schema unknown")
                .is_none()
        );
        request.cancel();
        assert!(
            facts
                .table_schema("other")
                .expect_err("cancellation is distinct from unknown schema")
                .is_cancelled()
        );
    }
}
