//! Catalogue validation and parameter facts for authored calls.

use dageist_engine_contract::limits::{LimitExceeded, Made};
use dageist_engine_contract::polars::DurationUse;
use dageist_engine_contract::{Call, Expression, Given, Segment, Start, Value};

use crate::arguments::validate_argument_sequence;
use crate::moment::{Part, Parts};
use crate::{
    ArgumentError, ArgumentValue, ArgumentView, DefaultValue, Entry, EntryKind, Kind, ValueType,
};

/// Where a call may stand in a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    /// The first call of a step.
    Step,
    /// The start of an expression.
    Start,
    /// A link after the start of an expression.
    Link,
    /// A link after a step starts with a grouping.
    Grouped,
}

impl Position {
    /// Whether the entry can appear at this position.
    #[must_use]
    pub fn accepts(self, entry: &Entry) -> bool {
        matches!(
            (self, entry.kind()),
            (Self::Step, EntryKind::Frame | EntryKind::Grouping)
                | (
                    Self::Grouped,
                    EntryKind::GroupedStep | EntryKind::GroupedEnd
                )
                | (Self::Start, EntryKind::Function | EntryKind::Condition)
                | (
                    Self::Link,
                    EntryKind::Expression | EntryKind::ConditionStep | EntryKind::ConditionEnd,
                )
        )
    }

    /// How admission diagnostics describe this position.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Step => "a step",
            Self::Start => "the start of an expression",
            Self::Link => "a link after the start of an expression",
            Self::Grouped => "a call after group_by in a step that groups",
        }
    }
}

/// The stage of a value or condition chain after its most recent call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConditionStage {
    /// A value, including a condition whose required `then` is present and was closed.
    Value,
    /// The first predicate is waiting for its value.
    When,
    /// The first predicate has its value.
    Then,
    /// A subsequent predicate is waiting for its value.
    ChainedWhen,
    /// A subsequent predicate has its value.
    ChainedThen,
}

/// What a condition link needs before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConditionNeed {
    /// The preceding chain must be in this stage.
    Stage(ConditionStage),
    /// A regular expression method must wait for `then`.
    Then,
    /// The condition link has no known transition.
    KnownLink,
}

impl ConditionNeed {
    /// How admission diagnostics describe what the link needs.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Stage(stage) => stage.name(),
            Self::Then => "then",
            Self::KnownLink => "known link of a condition",
        }
    }
}

impl ConditionStage {
    /// The stage set by a function or condition call, a connected input, or a hole.
    #[must_use]
    pub fn from_start(entry: Option<&Entry>) -> Self {
        if entry.is_some_and(|entry| entry.kind() == EntryKind::Condition) {
            Self::When
        } else {
            Self::Value
        }
    }

    /// How admission diagnostics describe this stage.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Value => "an expression",
            Self::When => "when",
            Self::Then => "then",
            Self::ChainedWhen => "chained when",
            Self::ChainedThen => "chained then",
        }
    }

    /// Whether the current condition is missing its result.
    #[must_use]
    pub const fn needs_then(self) -> bool {
        matches!(self, Self::When | Self::ChainedWhen)
    }

    /// Advances through a link accepted by [`Position::Link`].
    ///
    /// # Errors
    ///
    /// Returns what the link needed before it when it cannot stand here.
    pub fn after(self, entry: &Entry) -> Result<Self, ConditionNeed> {
        if entry.kind() == EntryKind::Expression {
            return if self.needs_then() {
                Err(ConditionNeed::Then)
            } else {
                Ok(Self::Value)
            };
        }
        let (needs, leaves) = match entry.id().as_str() {
            "When.then" => (Self::When, Self::Then),
            "Then.when" => (Self::Then, Self::ChainedWhen),
            "Then.otherwise" => (Self::Then, Self::Value),
            "ChainedWhen.then" => (Self::ChainedWhen, Self::ChainedThen),
            "ChainedThen.when" => (Self::ChainedThen, Self::ChainedWhen),
            "ChainedThen.otherwise" => (Self::ChainedThen, Self::Value),
            _ => return Err(ConditionNeed::KnownLink),
        };
        if needs == self {
            Ok(leaves)
        } else {
            Err(ConditionNeed::Stage(needs))
        }
    }
}

/// The stage of a step's grouping chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupStage {
    /// The step does not group.
    Ungrouped,
    /// A grouping with optional `having` and a required finishing call ahead.
    Grouped,
    /// A grouping with its `having` and a required finishing call ahead.
    Having,
    /// The grouping finished in a table.
    Finished,
}

impl GroupStage {
    /// The stage set by a call accepted by [`Position::Step`].
    #[must_use]
    pub fn from_start(entry: &Entry) -> Self {
        if entry.kind() == EntryKind::Grouping {
            Self::Grouped
        } else {
            Self::Ungrouped
        }
    }

    /// How admission diagnostics describe this stage.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Ungrouped => "a step that does not group",
            Self::Grouped => "a group by",
            Self::Having => "a group by with its having",
            Self::Finished => "a finished grouping",
        }
    }

    /// Whether a grouping still needs a call to finish it.
    #[must_use]
    pub const fn is_unfinished(self) -> bool {
        matches!(self, Self::Grouped | Self::Having)
    }

    /// Advances through a link accepted by [`Position::Grouped`].
    ///
    /// # Errors
    ///
    /// Returns the required stage when the link cannot follow this one.
    pub fn after(self, entry: &Entry) -> Result<Self, Self> {
        match (self, entry.kind()) {
            (Self::Ungrouped, _) => Err(Self::Grouped),
            (Self::Grouped, EntryKind::GroupedStep) => Ok(Self::Having),
            (Self::Having | Self::Finished, EntryKind::GroupedStep) => Err(Self::Grouped),
            (Self::Grouped | Self::Having, _) => Ok(Self::Finished),
            (Self::Finished, _) => Err(Self::Having),
        }
    }
}

/// Check the call's given arguments against the entry's parameter shapes.
///
/// # Errors
///
/// Returns the first structural fault and its argument place.
pub fn validate_givens(entry: &Entry, given: &[Given]) -> Result<(), ArgumentError> {
    validate_argument_sequence(
        entry,
        given.iter().map(|given| (given.parameter(), given.value())),
    )
}

/// Returns the place of the first nonfinite number in the arguments of this
/// call. Nested expressions are checked as calls in their own turn.
#[must_use]
pub fn first_non_finite(given: &[Given]) -> Option<Vec<Segment>> {
    given.iter().find_map(|given| {
        non_finite(given.value())
            .map(|path| prefixed(Segment::Parameter(given.parameter().to_owned()), path))
    })
}

/// The way to the first number in `value` that is not finite.
fn non_finite(value: &Value) -> Option<Vec<Segment>> {
    match value {
        Value::Float(number) if !number.is_finite() => Some(Vec::new()),
        Value::Many(items) => items.iter().enumerate().find_map(|(at, item)| {
            non_finite(item).map(|inside| prefixed(Segment::Item(at), inside))
        }),
        Value::Pairs(pairs) => pairs.iter().enumerate().find_map(|(at, (key, entry))| {
            non_finite(key)
                .map(|inside| prefixed(Segment::Key(at), inside))
                .or_else(|| non_finite(entry).map(|inside| prefixed(Segment::Value(at), inside)))
        }),
        _ => None,
    }
}

fn prefixed(segment: Segment, mut inside: Vec<Segment>) -> Vec<Segment> {
    inside.insert(0, segment);
    inside
}

impl ArgumentValue for Value {
    fn view(&self) -> ArgumentView<'_, Self> {
        match self {
            Self::Expression(_) => ArgumentView::Expression,
            Self::Columns(_) => ArgumentView::Columns,
            Self::Field(_) => ArgumentView::Field,
            Self::Integer(_) => ArgumentView::Integer,
            Self::Float(_) => ArgumentView::Float,
            Self::String(_) => ArgumentView::String,
            Self::Flag(_) => ArgumentView::Flag,
            Self::Choice(word) => ArgumentView::Choice(word),
            Self::Dtype(_) => ArgumentView::Dtype,
            Self::Duration(_) => ArgumentView::Duration,
            Self::Pattern(_) => ArgumentView::Pattern,
            Self::TimeZone(_) => ArgumentView::TimeZone,
            Self::Table(_) => ArgumentView::Table,
            Self::Path(_) => ArgumentView::Path,
            Self::Pairs(pairs) => ArgumentView::Pairs(pairs),
            Self::Many(items) => ArgumentView::Many(items),
        }
    }
}

/// The patterns the call was given that are regular expressions, each by its parameter's name and
/// as typed: a value of the pattern kind, and the separator of a split, which is an expression,
/// where it is text typed in and nothing more. Text that the flag of its parameter makes plain
/// text, as `literal` does, is none, and a separator that is a column is Polars' to check when it
/// runs the rows.
pub fn patterns<'a>(call: &'a Call, entry: &Entry) -> Vec<(&'static str, &'a str)> {
    entry
        .parameters()
        .iter()
        .filter_map(|parameter| {
            let text = match (call.argument(parameter.name())?, parameter.kind()) {
                (Value::Pattern(text), Kind::Pattern) => text,
                (Value::Expression(expression), Kind::Expression(_)) => typed_text(expression)?,
                _ => return None,
            };
            let plain = parameter
                .plain_text_flag()
                .is_some_and(|flag| match call.argument(flag) {
                    Some(Value::Flag(Some(set))) => *set,
                    _ => entry
                        .parameters()
                        .iter()
                        .find(|other| other.name() == flag)
                        .is_some_and(|other| other.default().value() == DefaultValue::Flag(true)),
                });
            // An expression is a pattern only where a flag says it may be one.
            let may_be_one =
                parameter.kind() == Kind::Pattern || parameter.plain_text_flag().is_some();
            (may_be_one && !plain).then_some((parameter.name(), text.as_str()))
        })
        .collect()
}

/// The durations the call was given that are duration strings, each by its parameter's name
/// and as typed: the parameters that hold a duration string where an expression is text typed
/// in and nothing more. A duration that is a column is Polars' to read when it runs the rows.
pub fn durations<'a>(call: &'a Call, entry: &Entry) -> Vec<(&'static str, &'a str, DurationUse)> {
    entry
        .parameters()
        .iter()
        .filter_map(|parameter| {
            let using = parameter.duration_string()?;
            match call.argument(parameter.name())? {
                Value::Expression(expression) => {
                    Some((parameter.name(), typed_text(expression)?.as_str(), using))
                }
                _ => None,
            }
        })
        .collect()
}

/// Whether the call is given, to a parameter that holds a duration string a round reads, an
/// expression that is no text typed in: a column, or a text made of another, which Polars reads
/// when it runs the rows and where a length of nothing makes it divide by zero.
pub fn unread_rounds(call: &Call, entry: &Entry) -> bool {
    entry.parameters().iter().any(|parameter| {
        parameter.duration_string() == Some(DurationUse::Round)
            && matches!(
                call.argument(parameter.name()),
                Some(Value::Expression(expression)) if typed_text(expression).is_none()
            )
    })
}

/// The parts of a moment that `polars.datetime` is given, each a number typed in or what the rows
/// decide. A part that is not given is the number 0, which the call does not take of a year, a
/// month or a day, so a missing one is left to the call's own refusal.
pub fn moment_parts(call: &Call, entry: &Entry) -> Option<Parts> {
    if entry.id().as_str() != "polars.datetime" {
        return None;
    }
    let part = |name: &str| match call.argument(name) {
        None => Part::Whole(0),
        Some(Value::Expression(expression)) => typed_number(expression).unwrap_or(Part::Rows),
        Some(_) => Part::Rows,
    };
    Some(Parts {
        year: part("year"),
        month: part("month"),
        day: part("day"),
        hour: part("hour"),
        minute: part("minute"),
        second: part("second"),
        microsecond: part("microsecond"),
    })
}

/// The refusal of a call that makes more than the budget of one call from a count or a length typed
/// in: a text padded to a length, or split into a number of fields. A count that the rows decide
/// is the engine's to refuse where it builds the call, and a range or a repeat is counted by the
/// engine, which is asked.
///
/// `str.zfill` is held to what Polars writes zeros for, which is less than the budget.
#[must_use]
pub fn made_over_budget(call: &Call, entry: &Entry) -> Option<LimitExceeded> {
    let (parameter, made) = match entry.id().as_str() {
        "Expr.str.pad_start" | "Expr.str.pad_end" => ("length", Made::Characters),
        "Expr.str.zfill" => ("length", Made::Zeros),
        "Expr.str.splitn" | "Expr.str.split_exact" => ("n", Made::Fields),
        _ => return None,
    };
    let typed = match call.argument(parameter)? {
        Value::Integer(number) => *number,
        Value::Expression(expression) => typed_count(expression)?,
        _ => return None,
    };
    let count = u64::try_from(typed).ok()?;
    // A split into `n` pieces after `n` splits has one more field than it was told.
    let fields = if entry.id().as_str() == "Expr.str.split_exact" {
        count.saturating_add(1)
    } else {
        count
    };
    made.check(fields).err()
}

/// The whole number `expression` is when it is a literal of one, of whatever dtype it is given, as
/// a number with no fraction or as a text of one, which Polars casts to a count, and no methods
/// follow it.
fn typed_count(expression: &Expression) -> Option<i64> {
    if !expression.links().is_empty() {
        return None;
    }
    let Start::Call(call) = expression.start() else {
        return None;
    };
    match (call.entry_id(), call.argument("value")?) {
        ("polars.lit", Value::Integer(number)) => Some(*number),
        // A count that no whole number holds is past the budget as much as any other.
        ("polars.lit", Value::Float(number)) if number.is_finite() && number.fract() == 0.0 => {
            Some(*number as i64)
        }
        ("polars.lit", Value::String(text)) => text.trim().parse().ok(),
        _ => None,
    }
}

/// The number `expression` is when it is a number typed in and nothing more: a literal with no dtype
/// and no methods after it.
fn typed_number(expression: &Expression) -> Option<Part> {
    if !expression.links().is_empty() {
        return None;
    }
    let Start::Call(call) = expression.start() else {
        return None;
    };
    if call.entry_id() != "polars.lit" || call.arguments().len() != 1 {
        return None;
    }
    match call.argument("value")? {
        Value::Integer(number) => Some(Part::Whole(*number)),
        Value::Float(number) => Some(Part::Fraction(*number)),
        _ => None,
    }
}

/// The time zones the call was given, each by its parameter's name and as typed. A call given
/// no zone has none to be read, and one that is not given the parameter is not here.
pub fn time_zones<'a>(call: &'a Call, entry: &Entry) -> Vec<(&'static str, Option<&'a str>)> {
    entry
        .parameters()
        .iter()
        .filter(|parameter| parameter.kind() == Kind::TimeZone)
        .filter_map(|parameter| match call.argument(parameter.name())? {
            Value::TimeZone(zone) => Some((parameter.name(), zone.as_deref())),
            _ => None,
        })
        .collect()
}

/// The names the call was given for the parameters that hold names: the field of a struct to
/// read or drop, the names to give the fields of a struct or the places of an array, and the
/// name of a count, each by its parameter's name, in order.
pub fn names<'a>(call: &'a Call, entry: &Entry) -> Vec<(&'static str, &'a str)> {
    let mut names = Vec::new();
    for parameter in entry.parameters() {
        let Some(value) = call.argument(parameter.name()) else {
            continue;
        };
        let held = match (parameter.kind(), value) {
            (Kind::Field | Kind::Value(ValueType::String), Value::Many(items)) => {
                items.iter().collect::<Vec<_>>()
            }
            (Kind::Field | Kind::Value(ValueType::String), one) => vec![one],
            _ => continue,
        };
        for item in held {
            if let (Kind::Field, Value::Field(name))
            | (Kind::Value(ValueType::String), Value::String(name)) = (parameter.kind(), item)
            {
                names.push((parameter.name(), name.as_str()));
            }
        }
    }
    names
}

/// The whole numbers the call was given, each by its parameter's name.
pub fn numbers(call: &Call, entry: &Entry) -> Vec<(&'static str, i64)> {
    entry
        .parameters()
        .iter()
        .filter(|parameter| parameter.kind() == Kind::Value(ValueType::Integer))
        .filter_map(|parameter| match call.argument(parameter.name())? {
            Value::Integer(number) => Some((parameter.name(), *number)),
            _ => None,
        })
        .collect()
}

/// The text `expression` is when it is a text typed in and nothing more: a literal with no dtype and
/// no methods after it.
fn typed_text(expression: &Expression) -> Option<&String> {
    if !expression.links().is_empty() {
        return None;
    }
    let Start::Call(call) = expression.start() else {
        return None;
    };
    if call.entry_id() != "polars.lit" || call.arguments().len() != 1 {
        return None;
    }
    match call.argument("value")? {
        Value::String(text) => Some(text),
        _ => None,
    }
}
