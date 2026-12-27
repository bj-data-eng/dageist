//! Validates the editor's admitted calls before the native planner builds them.

use std::fmt;

use dageist_catalog::call::{
    CallPosition, ConditionNeed, ConditionStage, GroupStage, first_non_finite,
    validate_named_arguments,
};
use dageist_catalog::{ArgumentPart, Entry};
use dageist_engine_contract::{
    AllowedStep, BuildError, Call, Expression, Location, Root, Segment, Value,
};

#[derive(Debug)]
pub(crate) struct AdmissionError {
    location: Location,
    fault: Fault,
}

#[derive(Debug)]
enum Fault {
    UnknownEntry(String),
    WrongPosition {
        entry: &'static str,
        expected: CallPosition,
    },
    Arguments(Box<BuildError>),
    ConditionOrder {
        entry: &'static str,
        need: ConditionNeed,
        found: ConditionStage,
    },
    GroupOrder {
        entry: &'static str,
        need: GroupStage,
        found: GroupStage,
    },
    UnfinishedCondition,
    UnfinishedGrouping(GroupStage),
    Hole,
    NonFinite,
}

impl AdmissionError {
    fn new(fault: Fault) -> Self {
        Self {
            location: Location::default(),
            fault,
        }
    }

    fn under(mut self, segment: Segment) -> Self {
        self.location = self.location.under(segment);
        self
    }
}

impl fmt::Display for AdmissionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: ", self.location)?;
        match &self.fault {
            Fault::UnknownEntry(entry) => write!(formatter, "there is no entry {entry:?}"),
            Fault::WrongPosition { entry, expected } => {
                write!(formatter, "{entry} cannot stand as {}", expected.name())
            }
            Fault::Arguments(error) => error.fmt(formatter),
            Fault::ConditionOrder { entry, need, found } => write!(
                formatter,
                "{entry} needs {} before it but follows {}",
                need.name(),
                found.name(),
            ),
            Fault::GroupOrder { entry, need, found } => write!(
                formatter,
                "{entry} needs {} before it but follows {}",
                need.name(),
                found.name(),
            ),
            Fault::UnfinishedCondition => formatter.write_str("the condition still needs then"),
            Fault::UnfinishedGrouping(stage) => {
                write!(
                    formatter,
                    "{} still needs a call that finishes it",
                    stage.name()
                )
            }
            Fault::Hole => formatter.write_str("an admitted step contains a hole"),
            Fault::NonFinite => formatter.write_str("a float must be finite"),
        }
    }
}

impl std::error::Error for AdmissionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match &self.fault {
            Fault::Arguments(error) => Some(error.as_ref()),
            _ => None,
        }
    }
}

/// The entry of `call`, the call of the reader of a start, admitted as a step's calls are: the
/// position, the arguments and each nested value. A refusal names its location in the start.
pub(crate) fn reader(call: &Call) -> Result<&'static Entry, AdmissionError> {
    checked(call, CallPosition::Reader).map_err(|error| error.under(Segment::Start))
}

/// The entry of `call`, the call of the writer of a query, admitted as a step's calls are. A
/// refusal names its location in the writer.
#[cfg(feature = "test-util")]
pub(crate) fn writer(call: &Call) -> Result<&'static Entry, AdmissionError> {
    checked(call, CallPosition::Writer).map_err(|error| error.under(Segment::Writer))
}

pub(super) fn validate(step: &AllowedStep<'_>) -> Result<(), AdmissionError> {
    group(step.call, step.methods).map_err(|mut error| {
        error.location = error.location.in_step(step.index, Some(step.id.clone()));
        error
    })
}

fn group(call: &Call, methods: &[Call]) -> Result<(), AdmissionError> {
    let entry = checked(call, CallPosition::Step)?;
    let mut stage = GroupStage::from_step_call(entry);
    for (index, call) in methods.iter().enumerate() {
        let method = |error: AdmissionError| error.under(Segment::Method(index));
        let entry = checked(call, CallPosition::Grouped).map_err(method)?;
        stage = stage.after(entry).map_err(|need| {
            method(AdmissionError::new(Fault::GroupOrder {
                entry: entry.id().as_str(),
                need,
                found: stage,
            }))
        })?;
    }
    if stage.is_unfinished() {
        let error = AdmissionError::new(Fault::UnfinishedGrouping(stage));
        return Err(match methods.len().checked_sub(1) {
            Some(index) => error.under(Segment::Method(index)),
            None => error,
        });
    }
    Ok(())
}

fn checked(call: &Call, position: CallPosition) -> Result<&'static Entry, AdmissionError> {
    let entry = dageist_catalog::entry(call.entry_id())
        .ok_or_else(|| AdmissionError::new(Fault::UnknownEntry(call.entry_id().to_owned())))?;
    validate_named_arguments(entry, call.arguments()).map_err(|error| {
        let mut path = vec![Segment::Parameter(error.parameter().to_owned())];
        path.extend(error.parts().map(|part| match *part {
            ArgumentPart::Item(index) => Segment::Item(index),
            ArgumentPart::Key(index) => Segment::Key(index),
            ArgumentPart::Value(index) => Segment::Value(index),
        }));
        let mut admitted = AdmissionError::new(Fault::Arguments(Box::new(error.into())));
        admitted.location = admitted.location.under_all(path);
        admitted
    })?;
    if let Some(path) = first_non_finite(call.arguments()) {
        let mut error = AdmissionError::new(Fault::NonFinite);
        error.location = error.location.under_all(path);
        return Err(error);
    }
    for given in call.arguments() {
        checked_value(given.value())
            .map_err(|error| error.under(Segment::Parameter(given.parameter().to_owned())))?;
    }
    if !position.accepts(entry) {
        return Err(AdmissionError::new(Fault::WrongPosition {
            entry: entry.id().as_str(),
            expected: position,
        }));
    }
    Ok(entry)
}

fn checked_value(value: &Value) -> Result<(), AdmissionError> {
    match value {
        Value::Expression(expression) => checked_expression(expression)?,
        Value::List(items) => {
            for (index, value) in items.iter().enumerate() {
                checked_value(value).map_err(|error| error.under(Segment::Item(index)))?;
            }
        }
        Value::Pairs(pairs) => {
            for (index, (key, value)) in pairs.iter().enumerate() {
                checked_value(key).map_err(|error| error.under(Segment::Key(index)))?;
                checked_value(value).map_err(|error| error.under(Segment::Value(index)))?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn checked_expression(expression: &Expression) -> Result<(), AdmissionError> {
    let root = match expression.root() {
        Root::Input(_) => None,
        Root::Hole => return Err(AdmissionError::new(Fault::Hole).under(Segment::Root)),
        Root::Call(call) => {
            Some(checked(call, CallPosition::Root).map_err(|error| error.under(Segment::Root))?)
        }
    };
    let mut stage = ConditionStage::from_root(root);
    for (index, call) in expression.methods().iter().enumerate() {
        let method = |error: AdmissionError| error.under(Segment::Method(index));
        let entry = checked(call, CallPosition::Method).map_err(method)?;
        stage = stage.after(entry).map_err(|need| {
            method(AdmissionError::new(Fault::ConditionOrder {
                entry: entry.id().as_str(),
                need,
                found: stage,
            }))
        })?;
    }
    if stage.needs_then() {
        let last = expression
            .methods()
            .len()
            .checked_sub(1)
            .map_or(Segment::Root, Segment::Method);
        return Err(AdmissionError::new(Fault::UnfinishedCondition).under(last));
    }
    Ok(())
}
