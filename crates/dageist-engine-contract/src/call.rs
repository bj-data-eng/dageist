//! The ordered call data shared by document authoring and execution.

use std::borrow::Cow;

use crate::{DocumentDtype, LiteralValue};

/// One use of a catalogue entry with its supplied arguments.
#[derive(Debug, Clone, PartialEq)]
pub struct Call {
    entry_id: Cow<'static, str>,
    arguments: Vec<NamedArgument>,
}

impl Call {
    /// Holds the entry's textual identifier and the arguments in their supplied order.
    ///
    /// Omitted arguments stay omitted. Catalogue admission checks the entry, arguments
    /// and position before the call is executed.
    #[must_use]
    pub fn from_parts(
        entry_id: impl Into<Cow<'static, str>>,
        arguments: Vec<NamedArgument>,
    ) -> Self {
        Self {
            entry_id: entry_id.into(),
            arguments,
        }
    }

    /// The entry's textual identifier.
    #[must_use]
    pub fn entry_id(&self) -> &str {
        &self.entry_id
    }

    /// The arguments in their supplied order.
    #[must_use]
    pub fn arguments(&self) -> &[NamedArgument] {
        &self.arguments
    }

    /// The first supplied value of a named parameter.
    #[must_use]
    pub fn argument(&self, parameter: &str) -> Option<&Value> {
        self.arguments
            .iter()
            .find(|named_argument| named_argument.parameter == parameter)
            .map(NamedArgument::value)
    }
}

/// A supplied argument of a call.
#[derive(Debug, Clone, PartialEq)]
pub struct NamedArgument {
    parameter: String,
    value: Value,
}

impl NamedArgument {
    /// Holds an argument with its exact parameter name.
    #[must_use]
    pub fn new(parameter: impl Into<String>, value: Value) -> Self {
        Self {
            parameter: parameter.into(),
            value,
        }
    }

    /// The parameter's textual name.
    #[must_use]
    pub fn parameter(&self) -> &str {
        &self.parameter
    }

    /// The supplied value.
    #[must_use]
    pub const fn value(&self) -> &Value {
        &self.value
    }
}

/// The authored data of an argument.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// An expression: its root and its methods.
    Expression(Expression),
    /// Names of input columns.
    Columns(Vec<String>),
    /// The name of a field of a struct.
    Field(String),
    /// An integer.
    Integer(i64),
    /// A float, whose finiteness is checked at admission.
    Float(f64),
    /// A string.
    String(String),
    /// A Boolean, or unset, which leaves the choice to the backend.
    Boolean(Option<bool>),
    /// One string of a closed set of options.
    Choice(String),
    /// A dtype the document can write.
    Dtype(DocumentDtype),
    /// An authored duration string, such as `1mo`.
    Duration(String),
    /// A regular expression, as written.
    Pattern(String),
    /// A time zone, as written, or unset.
    TimeZone(Option<String>),
    /// The name of a connected table.
    Table(String),
    /// A file, folder or cloud location.
    Path(String),
    /// Ordered key and value entries.
    Pairs(Vec<(Value, Value)>),
    /// An ordered list.
    List(Vec<Value>),
    /// Python's `None`, for a parameter that takes it as a value of its own, which differs from the
    /// parameter left out: the `infer_schema_length` of `scan_csv` reads every row with `None`.
    /// A Boolean and a time zone hold their `None` in their own forms.
    None,
}

impl Value {
    /// The authored value of a scalar literal, including an explicit null.
    #[must_use]
    pub fn literal_value(&self) -> Option<LiteralValue> {
        match self {
            Self::Integer(value) => Some(LiteralValue::Integer(*value)),
            Self::Float(value) => LiteralValue::float(*value).ok(),
            Self::String(value) => Some(LiteralValue::String(value.clone())),
            Self::Boolean(Some(value)) => Some(LiteralValue::Boolean(*value)),
            Self::Boolean(None) => Some(LiteralValue::Null),
            _ => None,
        }
    }
}

/// The root of an expression or condition.
#[derive(Debug, Clone, PartialEq)]
pub enum Root {
    /// The call of an entry, as the root of the expression or condition.
    Call(Call),
    /// A connected value or list, by name.
    Input(String),
    /// The editor has yet to choose the root of the expression.
    Hole,
}

/// The root of an expression, and its methods in order.
#[derive(Debug, Clone, PartialEq)]
pub struct Expression {
    root: Root,
    methods: Vec<Call>,
}

impl Expression {
    /// Holds the root and the methods of an expression, for the caller's stage validation.
    #[must_use]
    pub const fn from_parts(root: Root, methods: Vec<Call>) -> Self {
        Self { root, methods }
    }

    /// An expression whose root is a hole, with no methods.
    #[must_use]
    pub const fn hole() -> Self {
        Self::from_parts(Root::Hole, Vec::new())
    }

    /// An expression starting from one named input, with no methods.
    #[must_use]
    pub fn input(name: impl Into<String>) -> Self {
        Self::from_parts(Root::Input(name.into()), Vec::new())
    }

    /// The root of the expression.
    #[must_use]
    pub const fn root(&self) -> &Root {
        &self.root
    }

    /// The methods that follow it, in order.
    #[must_use]
    pub fn methods(&self) -> &[Call] {
        &self.methods
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_keeps_givens_in_order_and_distinguishes_omission_from_null() {
        let arguments = vec![
            NamedArgument::new("allow_object", Value::Boolean(Some(false))),
            NamedArgument::new("value", Value::Boolean(None)),
        ];
        let call = Call::from_parts("polars.lit", arguments.clone());
        assert_eq!(call.entry_id(), "polars.lit");
        assert_eq!(call.arguments(), arguments);
        assert_eq!(call.argument("dtype"), None);
        assert_eq!(
            call.argument("value").and_then(Value::literal_value),
            Some(LiteralValue::Null)
        );
        assert_eq!(
            call,
            Call::from_parts(String::from("polars.lit"), arguments)
        );
    }

    #[test]
    fn nested_arguments_keep_holes_inputs_and_method_order() {
        let methods = vec![
            Call::from_parts("When.then", Vec::new()),
            Call::from_parts("Then.otherwise", Vec::new()),
        ];
        let expression = Expression::from_parts(
            Root::Call(Call::from_parts("polars.when", Vec::new())),
            methods.clone(),
        );
        let values = Value::Pairs(vec![
            (Value::Field("a".to_owned()), Value::Expression(expression)),
            (
                Value::Field("b".to_owned()),
                Value::List(vec![
                    Value::Expression(Expression::hole()),
                    Value::Expression(Expression::input("other")),
                ]),
            ),
        ]);
        let call = Call::from_parts(
            "polars.struct",
            vec![NamedArgument::new("named_exprs", values)],
        );
        let Some(Value::Pairs(pairs)) = call.argument("named_exprs") else {
            panic!("a list of pairs");
        };
        let Value::Expression(expression) = &pairs[0].1 else {
            panic!("a condition");
        };
        assert_eq!(expression.methods(), methods);
        assert!(matches!(expression.root(), Root::Call(call) if call.entry_id() == "polars.when"));
        let Value::List(items) = &pairs[1].1 else {
            panic!("a list of expressions");
        };
        assert!(matches!(&items[0], Value::Expression(hole) if matches!(hole.root(), Root::Hole)));
        assert!(matches!(&items[1], Value::Expression(input)
            if matches!(input.root(), Root::Input(name) if name == "other")));
    }
}
