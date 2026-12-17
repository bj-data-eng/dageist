//! Named input bindings, their facts for the editor, and their descriptions for the view.

use std::collections::BTreeMap;
use std::fmt;

use crate::polars::QueryError;
use crate::{
    ColumnDescription, ConnectedColumn, Dtype, EngineError, FirstValues, Frame, FrameSchemas,
    RequestContext, Scalar, Schema,
};

/// The dtypes a graph parameter can have, by their authored names.
pub const PARAMETER_DTYPES: [&str; 5] = ["Int64", "Float64", "Boolean", "String", "Date"];

/// An input name given twice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateInput(pub String);

impl fmt::Display for DuplicateInput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "there is already an input named {:?}", self.0)
    }
}

impl std::error::Error for DuplicateInput {}

/// Why an input could not be connected.
#[derive(Debug)]
pub enum InputError {
    /// Another input already has the name.
    Duplicate(DuplicateInput),
    /// The value or values could not be read.
    Unreadable(EngineError),
}

impl fmt::Display for InputError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Duplicate(duplicate) => duplicate.fmt(formatter),
            Self::Unreadable(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for InputError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Duplicate(duplicate) => Some(duplicate),
            Self::Unreadable(error) => Some(error),
        }
    }
}

impl From<DuplicateInput> for InputError {
    fn from(duplicate: DuplicateInput) -> Self {
        Self::Duplicate(duplicate)
    }
}

/// Where an input comes from in the graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// The table a node gives, by the node's name.
    Node(String),
    /// One column of a node's table.
    Column {
        /// The node that gives the table.
        node: String,
        /// The column of its table.
        column: String,
    },
    /// A value or list set on the graph itself.
    Parameter,
}

/// Where a connected list comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListOrigin {
    /// One column of a node's table.
    Column {
        /// The node that gives the table.
        node: String,
        /// The column of its table.
        column: String,
    },
    /// A list set on the graph itself.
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
    /// A table, with its columns in order.
    Table(Vec<ColumnDescription>),
    /// A single value.
    Value {
        /// The short name of its dtype.
        dtype: String,
        /// The rendered value, or `None` where it is null.
        value: Option<String>,
    },
    /// A list of values.
    List {
        /// The short name of their dtype.
        dtype: String,
        /// The first of the rendered values and the remaining count.
        values: FirstValues,
    },
}

/// An input's name, origin and description.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputDescription {
    name: String,
    origin: Origin,
    kind: InputKind,
}

impl InputDescription {
    /// Names one described input.
    #[must_use]
    pub fn new(name: impl Into<String>, origin: Origin, kind: InputKind) -> Self {
        Self {
            name: name.into(),
            origin,
            kind,
        }
    }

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

/// The data bound to an input name.
#[derive(Debug, Clone)]
pub enum InputBinding {
    /// A lazy frame, whose schema can be resolved by the engine.
    Table(Frame),
    /// A single typed value.
    Value(Scalar),
    /// A materialized column or parameter list.
    List(ConnectedColumn),
}

impl InputBinding {
    const fn kind_name(&self) -> &'static str {
        match self {
            Self::Table(_) => "table",
            Self::Value(_) => "value",
            Self::List(_) => "list",
        }
    }
}

#[derive(Clone)]
struct Connected {
    origin: Origin,
    binding: InputBinding,
}

/// The dtype and shape of a connected value or list, as seen by the editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputLiteral<'a> {
    /// A single value.
    Value(&'a Dtype),
    /// The elements of a connected column or parameter list.
    List(&'a Dtype),
}

/// Input facts for a step walk. The schema of a named table is resolved on request.
pub trait InputFacts {
    /// The dtype and shape of a named value or list, when connected.
    fn literal(&self, name: &str) -> Option<InputLiteral<'_>>;

    /// The named table's schema, if connected and its schema can be resolved.
    ///
    /// # Errors
    ///
    /// When the engine cannot complete the schema request.
    fn table_schema(&self, name: &str) -> Result<Option<Schema>, EngineError>;
}

struct BindingFacts<'a> {
    inputs: &'a Inputs,
    engine: &'a dyn FrameSchemas,
    request: &'a RequestContext,
}

impl InputFacts for BindingFacts<'_> {
    fn literal(&self, name: &str) -> Option<InputLiteral<'_>> {
        self.inputs.literal_fact(name)
    }

    fn table_schema(&self, name: &str) -> Result<Option<Schema>, EngineError> {
        let Some(InputBinding::Table(frame)) = self.inputs.get(name) else {
            return Ok(None);
        };
        match self.engine.schema(self.request, frame) {
            Ok(schema) => Ok(Some(schema)),
            Err(QueryError::Rejected(_)) => Ok(None),
            Err(QueryError::Engine(error)) => Err(error),
        }
    }
}

/// The named table, value and list bindings of a node.
#[derive(Clone, Default)]
pub struct Inputs {
    inputs: BTreeMap<String, Connected>,
}

impl fmt::Debug for Inputs {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = formatter.debug_map();
        for (name, connected) in &self.inputs {
            shown.entry(name, &connected.binding.kind_name());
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

    fn add(
        &mut self,
        name: String,
        origin: Origin,
        binding: InputBinding,
    ) -> Result<(), DuplicateInput> {
        if self.inputs.contains_key(&name) {
            return Err(DuplicateInput(name));
        }
        self.inputs.insert(name, Connected { origin, binding });
        Ok(())
    }

    /// Binds a frame to a name without asking for its schema or rows.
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
            InputBinding::Table(frame.clone()),
        )
    }

    /// Binds the materialized values of a column of the named node.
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
        self.add_list(
            name,
            ListOrigin::Column {
                node: node.into(),
                column: column.to_owned(),
            },
            values,
        )
    }

    /// Binds a single value set on the graph.
    ///
    /// # Errors
    ///
    /// When `name` is already an input.
    pub fn add_parameter(
        &mut self,
        name: impl Into<String>,
        value: Scalar,
    ) -> Result<(), DuplicateInput> {
        self.add(name.into(), Origin::Parameter, InputBinding::Value(value))
    }

    /// Binds a list from a column or graph parameter.
    ///
    /// # Errors
    ///
    /// When `name` is already an input.
    pub fn add_list(
        &mut self,
        name: impl Into<String>,
        origin: ListOrigin,
        values: ConnectedColumn,
    ) -> Result<(), DuplicateInput> {
        self.add(name.into(), origin.into(), InputBinding::List(values))
    }

    /// The facts for a walk, using this engine and request for any named table schema it needs.
    #[must_use]
    pub fn facts<'a>(
        &'a self,
        engine: &'a dyn FrameSchemas,
        request: &'a RequestContext,
    ) -> impl InputFacts + 'a {
        BindingFacts {
            inputs: self,
            engine,
            request,
        }
    }

    /// The data bound to the given name.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&InputBinding> {
        self.inputs.get(name).map(|input| &input.binding)
    }

    /// The bindings and their origins in name order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Origin, &InputBinding)> {
        self.inputs
            .iter()
            .map(|(name, input)| (name.as_str(), &input.origin, &input.binding))
    }

    /// The dtype and shape of a named value or list.
    #[must_use]
    pub fn literal_fact(&self, name: &str) -> Option<InputLiteral<'_>> {
        match self.get(name)? {
            InputBinding::Value(value) => Some(InputLiteral::Value(value.dtype())),
            InputBinding::List(values) => Some(InputLiteral::List(values.dtype())),
            InputBinding::Table(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{HandleOwner, ScalarValue, TimeUnit};

    use super::*;

    #[test]
    fn bindings_keep_name_order_origin_and_literal_facts() {
        let owner = HandleOwner::new();
        let mut inputs = Inputs::new();
        let frame = Frame::with_payload(&owner, ());
        inputs
            .add_frame("table", "Orders", &frame)
            .expect("a table");

        let null = Scalar::new(Dtype::Int64, ScalarValue::Null).expect("a null of an `Int64`");
        assert_eq!(
            inputs.add_parameter("table", null.clone()),
            Err(DuplicateInput("table".to_owned()))
        );
        inputs.add_parameter("null", null).expect("a value");
        let time = Dtype::Datetime(TimeUnit::Microseconds, None);
        let value = Scalar::new(time.clone(), ScalarValue::Datetime(0)).expect("a datetime");
        inputs.add_parameter("at", value).expect("a value");

        let column = ConnectedColumn::with_payload(&owner, (), Dtype::Date);
        inputs
            .add_column("dates", "Calendar", "due", column)
            .expect("a list");

        let names: Vec<_> = inputs.iter().map(|(name, _, _)| name).collect();
        assert_eq!(names, ["at", "dates", "null", "table"]);
        assert!(matches!(inputs.get("table"), Some(InputBinding::Table(_))));
        assert!(matches!(
            inputs.get("null"),
            Some(InputBinding::Value(value)) if value.is_null()
        ));
        assert_eq!(
            inputs.literal_fact("null"),
            Some(InputLiteral::Value(&Dtype::Int64))
        );
        assert_eq!(inputs.literal_fact("at"), Some(InputLiteral::Value(&time)));
        assert_eq!(
            inputs.literal_fact("dates"),
            Some(InputLiteral::List(&Dtype::Date))
        );
        assert_eq!(inputs.literal_fact("table"), None);
        assert_eq!(
            inputs
                .iter()
                .find(|(name, _, _)| *name == "dates")
                .map(|(_, origin, _)| origin),
            Some(&Origin::Column {
                node: "Calendar".to_owned(),
                column: "due".to_owned()
            })
        );
    }
}
