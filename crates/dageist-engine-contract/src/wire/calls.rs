//! Raw authored calls in typed postorder, before catalogue admission.

use serde::{Deserialize, Serialize};

use crate::{Call, Expression, NamedArgument, Root, TimeZonePolicy, Value};

use super::WireDocumentDtype;
use super::model::{ModelError, Postorder, check_depth};
use super::numbers::{decode_decimal, decode_hex, encode_hex};

const MODEL: &str = "call";

/// One authored call with its arguments and nested expressions in postorder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireCall {
    nodes: Vec<CallNode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum CallNode {
    Call {
        entry_id: String,
        arguments: u64,
    },
    NamedArgument {
        parameter: String,
    },
    Expression {
        methods: u64,
    },
    RootCall {},
    RootInput {
        name: String,
    },
    RootHole {},
    Columns {
        names: Vec<String>,
    },
    Field {
        name: String,
    },
    Integer {
        value: String,
    },
    Float {
        bits: String,
    },
    String {
        value: String,
    },
    Boolean {
        #[serde(deserialize_with = "super::model::required_option")]
        value: Option<bool>,
    },
    Choice {
        value: String,
    },
    Dtype {
        value: WireDocumentDtype,
    },
    Duration {
        value: String,
    },
    Pattern {
        value: String,
    },
    TimeZone {
        #[serde(deserialize_with = "super::model::required_option")]
        value: Option<String>,
    },
    Table {
        name: String,
    },
    Path {
        value: String,
    },
    Pairs {
        entries: u64,
    },
    List {
        items: u64,
    },
    None {},
}

impl WireCall {
    /// Encodes the raw call without interpreting its entry or arguments.
    ///
    /// # Errors
    ///
    /// Returns an error when the call exceeds the wire model depth or a field
    /// cannot be represented on the wire.
    pub fn from_model(call: &Call) -> Result<Self, ModelError> {
        let mut nodes = Vec::new();
        encode_call(call, 1, &mut nodes)?;
        Ok(Self { nodes })
    }

    /// Reconstructs one raw call, leaving catalogue admission to the caller.
    /// The timezone policy applies to authored dtype leaves.
    ///
    /// # Errors
    ///
    /// Returns an error for invalid fields, dtype leaves, child shapes, or
    /// model depth.
    pub fn into_model(self, policy: TimeZonePolicy) -> Result<Call, ModelError> {
        let mut stack = Postorder::new(MODEL);
        for node in self.nodes {
            node.decode(&mut stack, policy)?;
        }
        stack.finish()?.into_call()
    }
}

fn encode_call(call: &Call, depth: usize, nodes: &mut Vec<CallNode>) -> Result<(), ModelError> {
    check_depth(depth)?;
    for named_argument in call.arguments() {
        check_depth(depth + 1)?;
        encode_value(named_argument.value(), depth + 2, nodes)?;
        nodes.push(CallNode::NamedArgument {
            parameter: named_argument.parameter().to_owned(),
        });
    }
    nodes.push(CallNode::Call {
        entry_id: call.entry_id().to_owned(),
        arguments: encode_count("call arguments", call.arguments().len())?,
    });
    Ok(())
}

fn encode_root(root: &Root, depth: usize, nodes: &mut Vec<CallNode>) -> Result<(), ModelError> {
    check_depth(depth)?;
    let node = match root {
        Root::Call(call) => {
            encode_call(call, depth + 1, nodes)?;
            CallNode::RootCall {}
        }
        Root::Input(name) => CallNode::RootInput { name: name.clone() },
        Root::Hole => CallNode::RootHole {},
    };
    nodes.push(node);
    Ok(())
}

fn encode_value(value: &Value, depth: usize, nodes: &mut Vec<CallNode>) -> Result<(), ModelError> {
    check_depth(depth)?;
    let node = match value {
        Value::Expression(expression) => {
            encode_root(expression.root(), depth + 1, nodes)?;
            for method in expression.methods() {
                encode_call(method, depth + 1, nodes)?;
            }
            CallNode::Expression {
                methods: encode_count("expression methods", expression.methods().len())?,
            }
        }
        Value::Columns(names) => CallNode::Columns {
            names: names.clone(),
        },
        Value::Field(name) => CallNode::Field { name: name.clone() },
        Value::Integer(value) => CallNode::Integer {
            value: value.to_string(),
        },
        Value::Float(value) => CallNode::Float {
            bits: encode_hex(&value.to_bits().to_be_bytes()),
        },
        Value::String(value) => CallNode::String {
            value: value.clone(),
        },
        Value::Boolean(value) => CallNode::Boolean { value: *value },
        Value::Choice(value) => CallNode::Choice {
            value: value.clone(),
        },
        Value::Dtype(value) => CallNode::Dtype {
            value: WireDocumentDtype::from_model(value)?,
        },
        Value::Duration(value) => CallNode::Duration {
            value: value.clone(),
        },
        Value::Pattern(value) => CallNode::Pattern {
            value: value.clone(),
        },
        Value::None => CallNode::None {},
        Value::TimeZone(value) => CallNode::TimeZone {
            value: value.clone(),
        },
        Value::Table(name) => CallNode::Table { name: name.clone() },
        Value::Path(value) => CallNode::Path {
            value: value.clone(),
        },
        Value::Pairs(entries) => {
            for (key, value) in entries {
                encode_value(key, depth + 1, nodes)?;
                encode_value(value, depth + 1, nodes)?;
            }
            CallNode::Pairs {
                entries: encode_count("pairs entries", entries.len())?,
            }
        }
        Value::List(items) => {
            for item in items {
                encode_value(item, depth + 1, nodes)?;
            }
            CallNode::List {
                items: encode_count("many items", items.len())?,
            }
        }
    };
    nodes.push(node);
    Ok(())
}

fn encode_count(field: &'static str, count: usize) -> Result<u64, ModelError> {
    u64::try_from(count).map_err(|_| ModelError::invalid(field, "count does not fit in u64"))
}

fn decode_count(field: &'static str, count: u64) -> Result<usize, ModelError> {
    usize::try_from(count).map_err(|_| ModelError::invalid(field, "count does not fit in usize"))
}

enum Branch {
    Call(Call),
    NamedArgument(NamedArgument),
    Root(Root),
    Value(Value),
}

impl Branch {
    fn into_call(self) -> Result<Call, ModelError> {
        match self {
            Self::Call(call) => Ok(call),
            _ => Err(ModelError::shape(MODEL, "a call")),
        }
    }

    fn into_named_argument(self) -> Result<NamedArgument, ModelError> {
        match self {
            Self::NamedArgument(named_argument) => Ok(named_argument),
            _ => Err(ModelError::shape(MODEL, "a given argument")),
        }
    }

    fn into_root(self) -> Result<Root, ModelError> {
        match self {
            Self::Root(root) => Ok(root),
            _ => Err(ModelError::shape(MODEL, "an expression root")),
        }
    }

    fn into_value(self) -> Result<Value, ModelError> {
        match self {
            Self::Value(value) => Ok(value),
            _ => Err(ModelError::shape(MODEL, "an argument value")),
        }
    }
}

impl CallNode {
    fn decode(
        self,
        stack: &mut Postorder<Branch>,
        policy: TimeZonePolicy,
    ) -> Result<(), ModelError> {
        let value = match self {
            Self::Call {
                entry_id,
                arguments,
            } => return decode_call(stack, entry_id, arguments),
            Self::NamedArgument { parameter } => {
                let expected = "one value for a given argument";
                check_children(stack, 1, expected, |child| {
                    matches!(child, Branch::Value(_))
                })?;
                return stack.node(1, |mut children| {
                    let value = children
                        .pop()
                        .ok_or_else(|| ModelError::shape(MODEL, expected))?
                        .into_value()?;
                    Ok(Branch::NamedArgument(NamedArgument::new(parameter, value)))
                });
            }
            Self::Expression { methods } => return decode_expression(stack, methods),
            Self::RootCall {} => {
                let expected = "one call for an expression root";
                check_children(stack, 1, expected, |child| matches!(child, Branch::Call(_)))?;
                return stack.node(1, |mut children| {
                    let call = children
                        .pop()
                        .ok_or_else(|| ModelError::shape(MODEL, expected))?
                        .into_call()?;
                    Ok(Branch::Root(Root::Call(call)))
                });
            }
            Self::RootInput { name } => {
                return stack.node(0, |_| Ok(Branch::Root(Root::Input(name))));
            }
            Self::RootHole {} => return stack.node(0, |_| Ok(Branch::Root(Root::Hole))),
            Self::Columns { names } => Value::Columns(names),
            Self::Field { name } => Value::Field(name),
            Self::Integer { value } => Value::Integer(decode_decimal("integer value", &value)?),
            Self::Float { bits } => {
                let bytes = decode_hex::<8>("float bits", &bits)?;
                Value::Float(f64::from_bits(u64::from_be_bytes(bytes)))
            }
            Self::String { value } => Value::String(value),
            Self::Boolean { value } => Value::Boolean(value),
            Self::Choice { value } => Value::Choice(value),
            Self::Dtype { value } => Value::Dtype(value.into_model(policy)?),
            Self::Duration { value } => Value::Duration(value),
            Self::Pattern { value } => Value::Pattern(value),
            Self::None {} => Value::None,
            Self::TimeZone { value } => Value::TimeZone(value),
            Self::Table { name } => Value::Table(name),
            Self::Path { value } => Value::Path(value),
            Self::Pairs { entries } => return decode_pairs(stack, entries),
            Self::List { items } => {
                let count = decode_count("many items", items)?;
                check_children(stack, count, "a list of argument values", |child| {
                    matches!(child, Branch::Value(_))
                })?;
                return stack.node(count, |children| {
                    let items = children
                        .into_iter()
                        .map(Branch::into_value)
                        .collect::<Result<Vec<_>, _>>()?;
                    Ok(Branch::Value(Value::List(items)))
                });
            }
        };
        stack.node(0, |_| Ok(Branch::Value(value)))
    }
}

fn check_children(
    stack: &Postorder<Branch>,
    count: usize,
    expected: &'static str,
    accepts: impl FnMut(&Branch) -> bool,
) -> Result<(), ModelError> {
    if !stack.children(count)?.all(accepts) {
        return Err(ModelError::shape(MODEL, expected));
    }
    Ok(())
}

fn decode_call(
    stack: &mut Postorder<Branch>,
    entry_id: String,
    arguments: u64,
) -> Result<(), ModelError> {
    let count = decode_count("call arguments", arguments)?;
    check_children(stack, count, "the given arguments of a call", |child| {
        matches!(child, Branch::NamedArgument(_))
    })?;
    stack.node(count, |children| {
        let arguments = children
            .into_iter()
            .map(Branch::into_named_argument)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Branch::Call(Call::from_parts(entry_id, arguments)))
    })
}

fn decode_expression(stack: &mut Postorder<Branch>, methods: u64) -> Result<(), ModelError> {
    let expected = "an expression root followed by its calls";
    let count = decode_count("expression methods", methods)?
        .checked_add(1)
        .ok_or_else(|| ModelError::shape(MODEL, expected))?;
    let has_shape = {
        let mut children = stack.children(count)?;
        matches!(children.next(), Some(Branch::Root(_)))
            && children.all(|child| matches!(child, Branch::Call(_)))
    };
    if !has_shape {
        return Err(ModelError::shape(MODEL, expected));
    }
    stack.node(count, |children| {
        let mut children = children.into_iter();
        let root = children
            .next()
            .ok_or_else(|| ModelError::shape(MODEL, expected))?
            .into_root()?;
        let methods = children
            .map(Branch::into_call)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Branch::Value(Value::Expression(Expression::from_parts(
            root, methods,
        ))))
    })
}

fn decode_pairs(stack: &mut Postorder<Branch>, entries: u64) -> Result<(), ModelError> {
    let expected = "ordered pairs of argument values";
    let pairs = decode_count("pairs entries", entries)?;
    let count = pairs
        .checked_mul(2)
        .ok_or_else(|| ModelError::shape(MODEL, expected))?;
    check_children(stack, count, expected, |child| {
        matches!(child, Branch::Value(_))
    })?;
    stack.node(count, |children| {
        let mut values = children.into_iter().map(Branch::into_value);
        let mut entries = Vec::with_capacity(pairs);
        for _ in 0..pairs {
            let key = values
                .next()
                .ok_or_else(|| ModelError::shape(MODEL, expected))??;
            let value = values
                .next()
                .ok_or_else(|| ModelError::shape(MODEL, expected))??;
            entries.push((key, value));
        }
        Ok(Branch::Value(Value::Pairs(entries)))
    })
}
