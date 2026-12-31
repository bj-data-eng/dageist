//! Catalogue validation and parameter facts for authored calls.

use dageist_engine_contract::limits::{Limit, LimitExceeded};
use dageist_engine_contract::polars::DurationUse;
use dageist_engine_contract::{
    Call, Dtype, Expression, NamedArgument, Root, Rule, Segment, TimeUnit, Value,
};

use crate::allowed::{ListElement, StringListLiteral, list_literal_dtype};
use crate::arguments::validate_argument_sequence;
use crate::datetime::{Part, Parts};
use crate::parsing::TemporalParse;
use crate::{
    ArgumentError, ArgumentValue, ArgumentView, DefaultValue, Entry, EntryKind, Kind, Parameter,
    Shape, ValueType, Variadic,
};

/// Where a call may stand in a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallPosition {
    /// The first call of a step.
    Step,
    /// The root function of an expression.
    Root,
    /// A method after the root function of an expression.
    Method,
    /// A call after a call that groups.
    Grouped,
    /// The reader of the start of a query.
    Reader,
    /// The writer of a query, which is its end.
    Writer,
}

impl CallPosition {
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
                | (Self::Root, EntryKind::Function | EntryKind::Condition)
                | (
                    Self::Method,
                    EntryKind::Expression | EntryKind::ConditionStep | EntryKind::ConditionEnd,
                )
                | (Self::Reader, EntryKind::Reader)
                | (Self::Writer, EntryKind::Writer)
        )
    }

    /// How admission diagnostics describe this position.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Step => "a step",
            Self::Root => "the root of an expression",
            Self::Method => "a method of an expression",
            Self::Grouped => "a method after the call that groups",
            Self::Reader => "the reader of a start",
            Self::Writer => "the writer of a query",
        }
    }
}

/// The stage of an expression or a `when-then-otherwise` expression after its most recent call.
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

/// What a condition call needs before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConditionNeed {
    /// The preceding expression must be in this stage.
    Stage(ConditionStage),
    /// A regular expression method must wait for `then`.
    Then,
    /// The condition call has no known transition.
    KnownConditionMethod,
}

impl ConditionNeed {
    /// How admission diagnostics describe what the call needs.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Stage(stage) => stage.name(),
            Self::Then => "`then`",
            Self::KnownConditionMethod => "`when` or `then`",
        }
    }
}

impl ConditionStage {
    /// The stage set by a function or condition call, a connected input, or a hole.
    #[must_use]
    pub fn from_root(entry: Option<&Entry>) -> Self {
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
            Self::When => "`when`",
            Self::Then => "`then`",
            Self::ChainedWhen => "a chained `when`",
            Self::ChainedThen => "a chained `then`",
        }
    }

    /// Whether the current condition is missing its result.
    #[must_use]
    pub const fn needs_then(self) -> bool {
        matches!(self, Self::When | Self::ChainedWhen)
    }

    /// Advances through a method accepted by [`CallPosition::Method`].
    ///
    /// # Errors
    ///
    /// Returns what the method needed before it when it cannot stand here.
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
            _ => return Err(ConditionNeed::KnownConditionMethod),
        };
        if needs == self {
            Ok(leaves)
        } else {
            Err(ConditionNeed::Stage(needs))
        }
    }
}

/// The stage of a step's grouped calls.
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
    /// The stage set by a call accepted by [`CallPosition::Step`].
    #[must_use]
    pub fn from_step_call(entry: &Entry) -> Self {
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
            Self::Grouped => "a call that groups",
            Self::Having => "`having`",
            Self::Finished => "a finished grouping",
        }
    }

    /// Whether a grouping still needs a call to finish it.
    #[must_use]
    pub const fn is_unfinished(self) -> bool {
        matches!(self, Self::Grouped | Self::Having)
    }

    /// Advances through a call accepted by [`CallPosition::Grouped`].
    ///
    /// # Errors
    ///
    /// Returns the required stage when the call cannot follow this one.
    pub fn after(self, entry: &Entry) -> Result<Self, Self> {
        match (self, entry.kind()) {
            (Self::Ungrouped, _) => Err(Self::Grouped),
            (Self::Grouped, EntryKind::GroupedStep) => Ok(Self::Having),
            (Self::Having | Self::Finished, EntryKind::GroupedStep) => Err(Self::Grouped),
            (Self::Grouped | Self::Having, _) => Ok(Self::Finished),
            // A finishing call follows the call that groups, with or without its `having`, and one
            // only.
            (Self::Finished, _) => Err(Self::Grouped),
        }
    }
}

/// Check the call's given arguments against the entry's parameter shapes.
///
/// # Errors
///
/// Returns the first structural fault and its argument path.
pub fn validate_named_arguments(
    entry: &Entry,
    named_arguments: &[NamedArgument],
) -> Result<(), ArgumentError> {
    validate_argument_sequence(
        entry,
        named_arguments
            .iter()
            .map(|named_argument| (named_argument.parameter(), named_argument.value())),
    )
}

/// Returns the path to the first non-finite float in the arguments of this
/// call. Nested expressions are checked as calls in their own turn.
#[must_use]
pub fn first_non_finite(named_arguments: &[NamedArgument]) -> Option<Vec<Segment>> {
    named_arguments.iter().find_map(|named_argument| {
        non_finite(named_argument.value()).map(|path| {
            prefixed(
                Segment::Parameter(named_argument.parameter().to_owned()),
                path,
            )
        })
    })
}

/// The way to the first float in `value` that is not finite.
fn non_finite(value: &Value) -> Option<Vec<Segment>> {
    match value {
        Value::Float(float) if !float.is_finite() => Some(Vec::new()),
        Value::List(items) => items.iter().enumerate().find_map(|(at, item)| {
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
            Self::Boolean(_) => ArgumentView::Boolean,
            Self::Choice(word) => ArgumentView::Choice(word),
            Self::Dtype(_) => ArgumentView::Dtype,
            Self::Duration(_) => ArgumentView::Duration,
            Self::Pattern(_) => ArgumentView::Pattern,
            Self::TimeZone(_) => ArgumentView::TimeZone,
            Self::Table(_) => ArgumentView::Table,
            Self::Path(_) => ArgumentView::Path,
            Self::Pairs(pairs) => ArgumentView::Pairs(pairs),
            Self::List(items) => ArgumentView::Many(items),
            Self::None => ArgumentView::PythonNone,
        }
    }

    fn is_null(&self) -> bool {
        matches!(self, Self::Boolean(None))
    }
}

/// The patterns the call was given that are regular expressions, each by its parameter's name and
/// as written: a value of the pattern kind, and the separator of a split, which is an expression,
/// where it is a string literal and nothing more. A string that the Boolean option of its parameter
/// makes a literal string, as `literal` does, is not one, and a separator that is a column is
/// Polars' to check at execution.
pub fn patterns<'a>(call: &'a Call, entry: &Entry) -> Vec<(&'static str, &'a str)> {
    entry
        .parameters()
        .iter()
        .filter_map(|parameter| {
            let pattern = match (call.argument(parameter.name())?, parameter.kind()) {
                (Value::Pattern(pattern), Kind::Pattern) => pattern,
                (Value::Expression(expression), Kind::Expression(_)) => string_literal(expression)?,
                _ => return None,
            };
            let plain = parameter
                .literal_parameter()
                .is_some_and(|literal_parameter| match call.argument(literal_parameter) {
                    Some(Value::Boolean(Some(set))) => *set,
                    _ => entry
                        .parameters()
                        .iter()
                        .find(|other| other.name() == literal_parameter)
                        .is_some_and(|other| {
                            other.default().value() == DefaultValue::Boolean(true)
                        }),
                });
            // An expression is a pattern only where a Boolean option says it may be one.
            let may_be_one =
                parameter.kind() == Kind::Pattern || parameter.literal_parameter().is_some();
            (may_be_one && !plain).then_some((parameter.name(), pattern.as_str()))
        })
        .collect()
}

/// The durations the call was given that are duration strings, each by its parameter's name
/// and as written: the parameters that hold a duration string where an expression is a string
/// literal and nothing more. A duration that is a column is Polars' to parse at execution.
pub fn durations<'a>(call: &'a Call, entry: &Entry) -> Vec<(&'static str, &'a str, DurationUse)> {
    entry
        .parameters()
        .iter()
        .filter_map(|parameter| {
            let using = parameter.duration_string()?;
            match call.argument(parameter.name())? {
                Value::Expression(expression) => Some((
                    parameter.name(),
                    string_literal(expression)?.as_str(),
                    using,
                )),
                Value::Duration(duration) => Some((parameter.name(), duration.as_str(), using)),
                _ => None,
            }
        })
        .collect()
}

/// Whether the call is given, to a parameter that holds a duration string a round reads, an
/// expression that is no string literal: a column, or a string made of another, which Polars
/// parses at execution and where a zero duration makes it divide by zero.
pub fn non_literal_every(call: &Call, entry: &Entry) -> bool {
    entry.parameters().iter().any(|parameter| {
        parameter.duration_string() == Some(DurationUse::Round)
            && matches!(
                call.argument(parameter.name()),
                Some(Value::Expression(expression)) if string_literal(expression).is_none()
            )
    })
}

/// The components of a `Datetime` that `polars.datetime` is given, each a numeric literal or what
/// the data decide. A component that is not given is 0, which the call does not take of a year, a
/// month or a day, so a missing one is left to the call's own refusal.
pub fn datetime_parts(call: &Call, entry: &Entry) -> Option<Parts> {
    if entry.id().as_str() != "polars.datetime" {
        return None;
    }
    let part = |name: &str| match call.argument(name) {
        None => Part::Integer(0),
        Some(Value::Expression(expression)) => numeric_literal(expression).unwrap_or(Part::Rows),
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

/// What a call of `str.zfill` asks for where it is given a literal `length` that Polars cannot
/// write, or `None` where it is not: the `length` is no literal, so that the data decide it and the
/// engine holds it where it builds the call, or it is no more than Polars writes.
#[must_use]
pub fn zfill_too_wide(call: &Call, entry: &Entry) -> Option<LimitExceeded> {
    if entry.id().as_str() != "Expr.str.zfill" {
        return None;
    }
    let width = match call.argument("length")? {
        Value::Integer(integer) => *integer,
        Value::Expression(expression) => integer_literal(expression)?,
        _ => return None,
    };
    Limit::ZfillCharacters
        .within(u64::try_from(width).ok()?)
        .err()
}

/// What the week mask of a call is refused for, where the call is given one as a list literal: a
/// list of Booleans that is not seven long or has one unset, or has no day `True`. `None` where the
/// entry has no week mask, the call is given none (its default is Monday to Friday) or the mask is
/// no list of Booleans.
#[must_use]
pub fn week_mask_refused(call: &Call, entry: &Entry) -> Option<(Rule, String)> {
    let parameter = entry
        .parameters()
        .iter()
        .find(|parameter| parameter.kind() == Kind::Boolean && parameter.shape() == Shape::Many)?;
    let Value::List(items) = call.argument(parameter.name())? else {
        return None;
    };
    let mask: Vec<Option<bool>> = items
        .iter()
        .map(|item| match item {
            Value::Boolean(boolean) => Some(*boolean),
            _ => None,
        })
        .collect::<Option<_>>()?;
    crate::allowed::forbids_week_mask(Some(&mask))
}

/// Whether `call` is built with an alias: an `alias`, a function that Polars or Python makes with
/// one, and `polars.struct` given a field by name. Polars refuses an alias anywhere in a join key.
#[must_use]
pub fn adds_an_alias(call: &Call) -> bool {
    crate::allowed::is_made_with_an_alias(call.entry_id())
        || (matches!(
            call.entry_id(),
            "polars.struct" | "Expr.struct.eval" | "Expr.struct.with_fields"
        ) && matches!(call.argument("named_exprs"), Some(Value::Pairs(pairs)) if !pairs.is_empty()))
}

/// The step whose predicates read the columns of two tables.
pub const JOIN_WHERE: &str = "LazyFrame.join_where";

/// What `join_where` puts after the name of a column of its second table where the first table has
/// that name: the `suffix` the call is given, or `_right`.
#[must_use]
pub fn join_where_suffix(call: &Call) -> &str {
    match call.argument("suffix") {
        Some(Value::String(suffix)) => suffix,
        _ => "_right",
    }
}

/// Whether `call` selects columns, as Polars writes a selection, which a predicate of `join_where`
/// may not hold: `col`, `all`, `first` and `last` of no name, of several names, of `*` or of a
/// pattern, `exclude`, `nth`, and the fields of a `Struct` that `struct.unnest`, `struct.field` of
/// several names, of `*` or of a pattern, and `struct[index]` give.
#[must_use]
pub fn selects_columns(call: &Call) -> bool {
    match call.entry_id() {
        "polars.col" => selects(&names_given(call, &["name", "more_names"])),
        "polars.all" => selects(&names_given(call, &["names"])),
        "polars.first" | "polars.last" => selects(&names_given(call, &["columns"])),
        "polars.exclude"
        | "polars.nth"
        | "Expr.exclude"
        | "Expr.struct.unnest"
        | "Expr.struct.__getitem__" => true,
        "Expr.struct.field" => {
            matches!(call.argument("name"), Some(Value::Field(name)) if names_several(name))
                || matches!(call.argument("more_names"), Some(Value::List(more)) if !more.is_empty())
        }
        _ => false,
    }
}

/// Whether the names that a call is given select columns: no name, several, `*` or a pattern.
fn selects(names: &[&str]) -> bool {
    names.len() != 1 || names.iter().any(|name| names_several(name))
}

/// Whether Polars reads `name` as a selection: `*`, or a pattern.
fn names_several(name: &str) -> bool {
    name == "*" || crate::allowed::is_a_pattern(name)
}

/// The column names that the parameters of `call` give, in order.
fn names_given<'a>(call: &'a Call, parameters: &[&str]) -> Vec<&'a str> {
    let mut found = Vec::new();
    for parameter in parameters {
        match call.argument(parameter) {
            Some(Value::Columns(names)) => found.extend(names.iter().map(String::as_str)),
            Some(Value::List(items)) => {
                for item in items {
                    if let Value::Columns(names) = item {
                        found.extend(names.iter().map(String::as_str));
                    }
                }
            }
            _ => {}
        }
    }
    found
}

/// The most values a column of Polars holds in the build of the engine, which is the limit of a
/// range too: no leading part of the dimensions of `reshape` may multiply past it.
const MOST_VALUES: u64 = u32::MAX as u64;

/// The dimensions `call` gives `reshape`, or `None` where the call is no `reshape` or is given
/// none that are integers.
#[must_use]
pub fn reshape_dimensions(call: &Call) -> Option<Vec<i64>> {
    if call.entry_id() != "Expr.reshape" {
        return None;
    }
    let Value::List(items) = call.argument("dimensions")? else {
        return None;
    };
    items
        .iter()
        .map(|item| match item {
            Value::Integer(dimension) => Some(*dimension),
            _ => None,
        })
        .collect()
}

/// Whether `reshape` given `dimensions` gives a column that is no `List` or `Array` as many values
/// as it has: `(-1,)`, and `(-1, 1)`, which gives an array of one value for each. A first dimension
/// below zero is inferred, `-2` as `-1`.
#[must_use]
pub fn reshape_keeps_the_count(dimensions: &[i64]) -> bool {
    matches!(dimensions, [first] | [first, 1] if *first < 0)
}

/// What the dimensions of `reshape` are refused for: the parameter, and the rule and words that
/// refuse them. `None` for any other entry, and where the dimensions are not given.
#[must_use]
pub fn reshape_dimensions_refused(call: &Call) -> Option<(&'static str, Rule, String)> {
    let dimensions = reshape_dimensions(call)?;
    let refused = |said: String| Some(("dimensions", Rule::ReshapeDimensionsAreValid, said));
    let Some((first, after)) = dimensions.split_first() else {
        return refused("`dimensions` holds no dimension".to_owned());
    };
    if let Some(negative) = after.iter().find(|dimension| **dimension < 0) {
        return refused(format!(
            "the dimension `{negative}` after the first is negative"
        ));
    }
    // The first dimension that is inferred is no part of the product.
    let mut product = u64::try_from(*first).unwrap_or(1);
    for dimension in std::iter::once(&1).chain(after) {
        product = product.saturating_mul(u64::try_from(*dimension).unwrap_or(1));
        if product > MOST_VALUES {
            return refused(format!(
                "a leading part of `dimensions` has a product `> {MOST_VALUES}`"
            ));
        }
    }
    None
}

/// The elements of the list literal that `call` gives `hist` as its `bins`, or `None` where the
/// call is no `hist` or is given no list.
fn hist_list(call: &Call) -> Option<&[Value]> {
    if call.entry_id() != "Expr.hist" {
        return None;
    }
    match call.argument("bins")? {
        Value::List(items) => Some(items),
        _ => None,
    }
}

/// The rule that refuses the `bin_count` of `hist`, where it is one that makes no histogram: a
/// negative integer, which Python refuses before it asks Polars, and one past what a column holds.
#[must_use]
pub fn hist_bin_count_refused(call: &Call) -> Option<(Rule, String)> {
    if call.entry_id() != "Expr.hist" {
        return None;
    }
    let Value::Integer(count) = call.argument("bin_count")? else {
        return None;
    };
    u64::try_from(*count)
        .ok()
        .filter(|count| *count <= MOST_VALUES)
        .is_none()
        .then(|| {
            (
                Rule::RangeIsValid,
                format!("`bin_count={count}` is not in `0 <= bin_count <= {MOST_VALUES}`"),
            )
        })
}

/// The elements of the list of edges that `call` gives `hist`, as Python's `Series` reads them, or
/// `None` where it is given no list of integers, floats and nulls.
fn hist_elements(call: &Call) -> Option<Vec<ListElement>> {
    hist_list(call)?
        .iter()
        .map(|item| match item {
            Value::Integer(_) => Some(ListElement::Integer),
            Value::Float(_) => Some(ListElement::Float),
            Value::Boolean(None) => Some(ListElement::Null),
            _ => None,
        })
        .collect()
}

/// The rule that refuses the list of edges of `hist` that Python's `Series` takes as no one dtype,
/// in Python's words.
#[must_use]
pub fn hist_list_type_refused(call: &Call) -> Option<(Rule, String)> {
    list_literal_dtype(&hist_elements(call)?, None)
        .err()
        .map(|(_, said)| (Rule::HistBinsIncrease, said))
}

/// The rule that refuses the list of edges of `hist` that holds a null, in Polars' words.
#[must_use]
pub fn hist_list_null_refused(call: &Call) -> Option<(Rule, String)> {
    hist_elements(call)?.contains(&ListElement::Null).then(|| {
        (
            Rule::HistBinsIncrease,
            "nulls not supported in 'bins' argument".to_owned(),
        )
    })
}

/// The rule that refuses `hist` what it is given beside its `bins`, in Polars' words: a
/// `bin_count` beside `bins`, and a list of edges that does not increase as `Float64`.
#[must_use]
pub fn hist_given_refused(call: &Call) -> Option<(Rule, String)> {
    if call.entry_id() != "Expr.hist" {
        return None;
    }
    if call.argument("bins").is_some() && call.argument("bin_count").is_some() {
        return Some((
            Rule::HistTakesBinsOrABinCount,
            "can only provide one of `bin_count` or `bins`".to_owned(),
        ));
    }
    let edges: Vec<f64> = hist_list(call)?
        .iter()
        .map(|item| match item {
            #[expect(
                clippy::cast_precision_loss,
                reason = "Polars compares the edges as `Float64` values"
            )]
            Value::Integer(edge) => Some(*edge as f64),
            Value::Float(edge) => Some(*edge),
            _ => None,
        })
        .collect::<Option<_>>()?;
    // Polars refuses an edge that is not above the one before it, which a NaN is not held to.
    edges
        .windows(2)
        .any(|pair| pair[1] - pair[0] <= 0.0)
        .then(|| {
            (
                Rule::HistBinsIncrease,
                "bins must increase monotonically".to_owned(),
            )
        })
}

/// What the keys of the step `unique` are refused for, where they are an empty list literal: the
/// parameter, and the rule and words that refuse it. `None` for any other entry, and for a call
/// given no list, which compares the rows by every column.
#[must_use]
pub fn unique_keys_refused(call: &Call, entry: &Entry) -> Option<(&'static str, Rule, String)> {
    if entry.id().as_str() != "LazyFrame.unique" {
        return None;
    }
    match call.argument("subset")? {
        Value::List(items) => {
            if let Some((rule, said)) = crate::allowed::forbids_unique_keys(items.len()) {
                return Some(("subset", rule, said));
            }
            items.iter().find_map(key_without_dtype)
        }
        key => key_without_dtype(key),
    }
}

/// The refusal of a key of `unique` that is a bare numeric or Boolean literal, which Python takes
/// as no column, selector or expression.
fn key_without_dtype(key: &Value) -> Option<(&'static str, Rule, String)> {
    let Value::Expression(expression) = key else {
        return None;
    };
    let scalar = crate::fill::scalar_without_dtype(expression)?;
    let (rule, said) = crate::allowed::forbids_unique_key_without_dtype(scalar.python_type());
    Some(("subset", rule, said))
}

/// What `fill_null` is refused for, as Python refuses it before it asks Polars: the parameter the
/// refusal is at, `None` where the call gives no argument to put it at, and the rule and words. A
/// call given a value and a strategy, neither, or a `limit` beside anything but the strategy
/// `forward` or `backward`, in the method of an expression and in the step alike. `None` for any
/// other entry.
#[must_use]
pub fn fill_given_refused(
    call: &Call,
    entry: &Entry,
) -> Option<(Option<&'static str>, Rule, String)> {
    if !matches!(
        entry.id().as_str(),
        "Expr.fill_null" | "LazyFrame.fill_null"
    ) {
        return None;
    }
    let strategy = match call.argument("strategy") {
        Some(Value::Choice(word)) => Some(word.as_str()),
        _ => None,
    };
    let given = crate::allowed::FillGiven {
        value: call.argument("value").is_some(),
        strategy,
        limit: call.argument("limit").is_some(),
    };
    let (rule, said) = crate::allowed::forbids_fill_given(given)?;
    let at = match rule {
        Rule::FillNullLimitNeedsADirection => Some("limit"),
        _ if given.value => Some("strategy"),
        _ if given.limit => Some("limit"),
        _ => None,
    };
    Some((at, rule, said))
}

/// What `reinterpret` is refused for, as Python refuses it before it asks Polars: the parameter the
/// refusal is at, `None` where the call gives no argument to put it at, and the rule and words. A
/// call given neither `signed` nor a `dtype` is refused at the call, and one given both at the
/// `dtype`. A `signed` written as `None` is not given, and a `dtype` is given whether the tables
/// have a class of it or not. `None` for any other entry.
#[must_use]
pub fn reinterpret_given_refused(
    call: &Call,
    entry: &Entry,
) -> Option<(Option<&'static str>, Rule, String)> {
    if entry.id().as_str() != "Expr.reinterpret" {
        return None;
    }
    let given = crate::allowed::ReinterpretGiven {
        signed: matches!(call.argument("signed"), Some(Value::Boolean(Some(_)))),
        dtype: call.argument("dtype").is_some(),
    };
    let (rule, said) = crate::allowed::forbids_reinterpret_given(given)?;
    Some((given.dtype.then_some("dtype"), rule, said))
}

/// What `sample` and `list.sample` are refused for, as Python refuses them before it asks Polars: a
/// call that gives both `n` and `fraction`, at the `fraction`, whatever the values; a null literal
/// is given. `None` for any other entry, and for a call that gives one of the two or neither.
#[must_use]
pub fn sample_given_refused(
    call: &Call,
    entry: &Entry,
) -> Option<(Option<&'static str>, Rule, String)> {
    if !matches!(entry.id().as_str(), "Expr.sample" | "Expr.list.sample") {
        return None;
    }
    let given = crate::allowed::SampleGiven {
        n: call.argument("n").is_some(),
        fraction: call.argument("fraction").is_some(),
    };
    let (rule, said) = crate::allowed::forbids_sample_given(given)?;
    Some((Some("fraction"), rule, said))
}

/// The largest `infer_schema_length` of `scan_csv` that a rule takes where Polars reads it:
/// Polars reserves memory for that many rows, of 24 bytes each, before it reads one.
pub const INFER_SCHEMA_LENGTH_BOUND: i64 = 1_000_000;

/// The rule that refuses `text` as the path of a reader or a writer, or `None` where it names one
/// file. A relative path that no rule refuses is inside the folder of a workspace.
#[must_use]
pub fn path_refused(text: &str) -> Option<Rule> {
    if text.is_empty() {
        return Some(Rule::PathIsNotEmpty);
    }
    if has_a_scheme(text) {
        return Some(Rule::PathIsNotAUrl);
    }
    if text.starts_with('~') {
        return Some(Rule::PathDoesNotBeginWithATilde);
    }
    if text.split('/').any(|part| part == "..") {
        return Some(Rule::PathHasNoParentPart);
    }
    (!std::path::Path::new(text).is_absolute()
        && text.split('/').any(|part| part.is_empty() || part == "."))
    .then_some(Rule::RelativePathHasPlainParts)
}

/// Whether `text` begins with what [`Rule::PathIsNotAUrl`] takes as a scheme, such as `s3:`: a
/// letter, then one or more letters, digits, `+`, `-` or `.`, then a colon. One letter before a
/// colon is no scheme, which a drive of Windows is.
///
/// Polars takes a scheme only from `file:` and from a name before `://`, so it reads a relative
/// name such as `sales:q1.parquet` as a local file, which this refuses too.
fn has_a_scheme(text: &str) -> bool {
    text.split_once(':').is_some_and(|(scheme, _)| {
        scheme.len() > 1
            && scheme.starts_with(|first: char| first.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || "+-.".contains(character))
    })
}

/// How many keys a call holds for the parameter `of`, which a parameter of Booleans is one for each
/// of: the items of the parameter and of the starred parameter that follows it in Python's
/// signature, where it has one. They are counted as [`items_of`] counts them.
#[must_use]
pub fn key_count(call: &Call, entry: &Entry, of: &str) -> usize {
    items_of(call, of) + starred_after(entry, of).map_or(0, |next| items_of(call, next))
}

/// How many items the parameter `name` of `call` holds: those of a list, one for any other
/// argument, and none when it is not given. Column names count one each, so that `column` of
/// `set_sorted` given a list of two names holds two.
#[must_use]
pub fn items_of(call: &Call, name: &str) -> usize {
    let names_in = |value: &Value| match value {
        Value::Columns(names) => names.len(),
        _ => 1,
    };
    match call.argument(name) {
        Some(Value::List(items)) => items.iter().map(names_in).sum(),
        Some(value) => names_in(value),
        None => 0,
    }
}

/// Whether the list of Booleans that `call` is given for `parameter` is one Boolean that applies to
/// every key: a list of one beside another count of keys, which `set_sorted` takes. `sort`, `top_k`
/// and the other calls with a Boolean for each key take one Boolean for every key only where it is
/// written alone.
#[must_use]
pub fn one_boolean_applies_to_every_key(call: &Call, entry: &Entry, parameter: &Parameter) -> bool {
    let Shape::PerItem(of) = parameter.shape() else {
        return false;
    };
    entry.id().as_str() == "LazyFrame.set_sorted"
        && matches!(call.argument(parameter.name()), Some(Value::List(items)) if items.len() == 1)
        && key_count(call, entry, of) != 1
}

/// The name of the starred parameter that follows `of` in Python's signature, if one does.
#[must_use]
pub fn starred_after(entry: &Entry, of: &str) -> Option<&'static str> {
    let parameters = entry.parameters();
    parameters
        .iter()
        .position(|parameter| parameter.name() == of)
        .and_then(|at| parameters.get(at + 1))
        .filter(|next| next.variadic() == Some(Variadic::Args))
        .map(Parameter::name)
}

/// What the Booleans a call is given for each key are refused for, where one is a list literal: the
/// parameter that holds them and the rule and words that refuse it, as Python words it. `None`
/// where the entry takes no Boolean for each key, or a parameter holds one Boolean or none.
/// `set_sorted` is refused as its binding refuses it, which takes a list of one Boolean for any
/// count of columns.
#[must_use]
pub fn per_key_booleans_refused(
    call: &Call,
    entry: &Entry,
) -> Option<(&'static str, Rule, String)> {
    if entry.id().as_str() == "LazyFrame.set_sorted" {
        let descending = listed_booleans(call, "descending");
        let nulls_last = listed_booleans(call, "nulls_last");
        return crate::allowed::forbids_sorted_booleans(
            descending.as_deref(),
            nulls_last.as_deref(),
            key_count(call, entry, "column"),
        );
    }
    entry.parameters().iter().find_map(|parameter| {
        let Shape::PerItem(of) = parameter.shape() else {
            return None;
        };
        let booleans = listed_booleans(call, parameter.name())?;
        crate::allowed::forbids_per_key_booleans(
            parameter.name(),
            of,
            &booleans,
            key_count(call, entry, of),
        )
        .map(|(rule, said)| (parameter.name(), rule, said))
    })
}

/// The Booleans that `call` is given for `parameter` as a list literal, each true, false or unset:
/// `None` where it is given one Boolean, a list that holds anything else, or nothing.
fn listed_booleans(call: &Call, parameter: &str) -> Option<Vec<Option<bool>>> {
    let Value::List(items) = call.argument(parameter)? else {
        return None;
    };
    items
        .iter()
        .map(|item| match item {
            Value::Boolean(boolean) => Some(*boolean),
            _ => None,
        })
        .collect()
}

/// What the two lists of strings `replace_many` is given are refused for, where both are list
/// literals: a list of replacements that is neither one string nor as long as the list of patterns
/// to replace, and a null among either, which a null list literal as either gives nulls before.
/// `None` where the entry is another, or either is no list literal: a column, an implode or another
/// expression gives a list that the rows decide, or that is the same on every table, which the walk
/// does not read (#258), and Polars is left to refuse it.
#[must_use]
pub fn replacement_lists_refused(call: &Call, entry: &Entry) -> Option<(Rule, String)> {
    if entry.id().as_str() != "Expr.str.replace_many" {
        return None;
    }
    let listed = |name: &str| -> Option<StringListLiteral> {
        let Value::Expression(expression) = call.argument(name)? else {
            return None;
        };
        if !expression.methods().is_empty() {
            return None;
        }
        let Root::Call(lit) = expression.root() else {
            return None;
        };
        let items = match lit.argument("value")? {
            Value::Boolean(None) => return Some(StringListLiteral::NullList),
            Value::List(items) => items,
            _ => return None,
        };
        let mut null = false;
        for item in items {
            match item {
                Value::String(_) => {}
                Value::Boolean(None) => null = true,
                _ => return None,
            }
        }
        Some(StringListLiteral::List {
            len: items.len(),
            null,
        })
    };
    crate::allowed::forbids_replacement_lists(listed("patterns")?, listed("replace_with")?)
}

/// What an expression is where Polars must read a constant integer from it, as `as_array` of
/// `arr.head`, `arr.tail` and `arr.slice` reads its offset and its length, and as a literal index
/// is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Constant {
    /// An integer literal without an explicit dtype and with no method after it.
    LiteralWithoutDtype(i64),
    /// Another form Polars reads as one integer: a literal with an integer dtype, a cast to one,
    /// or the difference of such integers.
    Integer(i64),
    /// No constant: a column, a float, a string, a null, a difference out of the integer range, or
    /// a method that gives none. Polars refuses it when it builds the slice, or panics.
    NotConstant,
    /// A calculation by an operator other than a difference: Polars reaches unreachable code on it
    /// and panics.
    Calculation,
}

impl Constant {
    /// The integer Polars reads, where it reads one.
    #[must_use]
    pub const fn integer(self) -> Option<i64> {
        match self {
            Self::LiteralWithoutDtype(integer) | Self::Integer(integer) => Some(integer),
            Self::NotConstant | Self::Calculation => None,
        }
    }

    /// The same read through a cast to an integer dtype, which keeps the value and leaves it no
    /// longer a bare literal.
    const fn cast(self) -> Self {
        match self {
            Self::LiteralWithoutDtype(integer) => Self::Integer(integer),
            other => other,
        }
    }
}

/// The operators that Polars builds a binary expression of, whose result it cannot take as a
/// constant: it panics on each but the difference.
const CALCULATIONS: [&str; 17] = [
    "Expr.add",
    "Expr.and_",
    "Expr.eq",
    "Expr.eq_missing",
    "Expr.floordiv",
    "Expr.ge",
    "Expr.gt",
    "Expr.le",
    "Expr.lt",
    "Expr.mod",
    "Expr.mul",
    "Expr.ne",
    "Expr.ne_missing",
    "Expr.or_",
    "Expr.truediv",
    "Expr.truncdiv",
    "Expr.xor",
];

/// The floats whose integer part fits an `i64`.
const I64_RANGE: std::ops::Range<f64> = -9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0;

fn is_unsigned_128_bits(value: &Value) -> bool {
    matches!(value, Value::Dtype(dtype) if *dtype.as_dtype() == Dtype::UInt128)
}

fn is_integer_dtype(value: &Value) -> bool {
    matches!(
        value,
        Value::Dtype(dtype) if matches!(
            dtype.as_dtype(),
            Dtype::Int8
                | Dtype::Int16
                | Dtype::Int32
                | Dtype::Int64
                | Dtype::Int128
                | Dtype::UInt8
                | Dtype::UInt16
                | Dtype::UInt32
                | Dtype::UInt64
                | Dtype::UInt128
        )
    )
}

/// What Polars reads of an expression it must take a constant integer from, which follows
/// `Expr::extract_i64`: a literal, a cast of a constant to an integer dtype, and the difference
/// of two constants; an operator it cannot subtract is unreachable code, and the rest is refused.
fn constant_of(expression: &Expression) -> Constant {
    read_constant(expression.root(), expression.methods())
}

fn read_constant(root: &Root, methods: &[Call]) -> Constant {
    let Some((last, before)) = methods.split_last() else {
        let Root::Call(call) = root else {
            return Constant::NotConstant;
        };
        if call.entry_id() != "polars.lit" {
            return Constant::NotConstant;
        }
        // Polars reads a literal with an integer dtype as the integer the dtype holds of it: a
        // float is truncated, a Boolean is 0 or 1 and a string of digits is that integer. It does
        // so for every such dtype but `UInt128`, which it leaves as a literal it cannot read an
        // integer from.
        let dtype = call.argument("dtype");
        let integer = match dtype {
            None => None,
            Some(dtype) if is_integer_dtype(dtype) && !is_unsigned_128_bits(dtype) => Some(()),
            Some(_) => return Constant::NotConstant,
        };
        return match (call.argument("value"), integer) {
            (Some(Value::Integer(value)), None) => Constant::LiteralWithoutDtype(*value),
            (Some(Value::Integer(value)), Some(())) => Constant::Integer(*value),
            (Some(Value::Float(float)), Some(())) if I64_RANGE.contains(float) => {
                Constant::Integer(float.trunc() as i64)
            }
            (Some(Value::String(string)), Some(())) => string
                .parse::<i64>()
                .map_or(Constant::NotConstant, Constant::Integer),
            (Some(Value::Boolean(Some(boolean))), Some(())) => {
                Constant::Integer(i64::from(*boolean))
            }
            _ => Constant::NotConstant,
        };
    };
    match last.entry_id() {
        "Expr.cast" if last.argument("dtype").is_some_and(is_integer_dtype) => {
            read_constant(root, before).cast()
        }
        "Expr.sub" => {
            let Some(left) = read_constant(root, before).integer() else {
                return read_constant(root, before);
            };
            match last.argument("other") {
                // A difference out of the integer range is no constant Polars reads: it subtracts
                // the integers unchecked and panics where a build checks for overflow.
                Some(Value::Expression(other)) => match constant_of(other) {
                    Constant::LiteralWithoutDtype(right) | Constant::Integer(right) => left
                        .checked_sub(right)
                        .map_or(Constant::NotConstant, Constant::Integer),
                    other => other,
                },
                Some(Value::Integer(right)) => left
                    .checked_sub(*right)
                    .map_or(Constant::NotConstant, Constant::Integer),
                _ => Constant::NotConstant,
            }
        }
        id if CALCULATIONS.contains(&id) => Constant::Calculation,
        _ => Constant::NotConstant,
    }
}

/// What Polars reads of each expression the call is given, by its parameter's name: the indices
/// and the counts of a call, where the walk needs to tell a constant from what is none.
#[must_use]
pub fn constants(call: &Call, entry: &Entry) -> Vec<(&'static str, Constant)> {
    entry
        .parameters()
        .iter()
        .filter(|parameter| matches!(parameter.kind(), Kind::Expression(_)))
        .filter_map(|parameter| match call.argument(parameter.name())? {
            Value::Expression(expression) => Some((parameter.name(), constant_of(expression))),
            Value::Integer(integer) => {
                Some((parameter.name(), Constant::LiteralWithoutDtype(*integer)))
            }
            _ => Some((parameter.name(), Constant::NotConstant)),
        })
        .collect()
}

/// The integer `expression` is when it is an integer literal and nothing more: a literal without
/// an explicit dtype, which would cast it, and no methods after it.
fn integer_literal(expression: &Expression) -> Option<i64> {
    if !expression.methods().is_empty() {
        return None;
    }
    let Root::Call(call) = expression.root() else {
        return None;
    };
    if call.arguments().len() != 1 {
        return None;
    }
    match (call.entry_id(), call.argument("value")?) {
        ("polars.lit", Value::Integer(integer)) => Some(*integer),
        _ => None,
    }
}

/// The integer or float `expression` is when it is a numeric literal and nothing more: a literal
/// without an explicit dtype and no methods after it.
fn numeric_literal(expression: &Expression) -> Option<Part> {
    if !expression.methods().is_empty() {
        return None;
    }
    let Root::Call(call) = expression.root() else {
        return None;
    };
    if call.entry_id() != "polars.lit" || call.arguments().len() != 1 {
        return None;
    }
    match call.argument("value")? {
        Value::Integer(integer) => Some(Part::Integer(*integer)),
        Value::Float(float) => Some(Part::Float(*float)),
        _ => None,
    }
}

/// The time zones the call was given, each by its parameter's name and as written. A call given
/// no time zone has none to be read, and one that is not given the parameter is not here.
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

/// The dtype a call that parses a string makes, as the call decides it where the tables, which
/// were measured with the format and the dtype of no call, cannot: a `Date`, a `Time`, or a
/// `Datetime` in the time unit and the time zone it is given or its format sets, or the dtype
/// `to_integer`, `json_decode`, `bin.reinterpret` or `cat.to` is given, which Polars gives at
/// schema resolution whether or not it takes the string, the bytes or the code as one. `strptime`
/// is that of the method its dtype chooses, which is `None` where the dtype is none of the three.
#[must_use]
pub fn parsed_dtype(call: &Call, entry: &Entry) -> Option<Dtype> {
    if matches!(
        entry.id().as_str(),
        "Expr.str.to_integer" | "Expr.str.json_decode" | "Expr.bin.reinterpret" | "Expr.cat.to"
    ) {
        return match call.argument("dtype")? {
            Value::Dtype(dtype) => Some(dtype.as_dtype().clone()),
            _ => None,
        };
    }
    let reading = match entry.id().as_str() {
        "Expr.str.to_date" => TemporalParse::Date,
        "Expr.str.to_time" => TemporalParse::Time,
        "Expr.str.to_datetime" => {
            let unit = match call.argument("time_unit") {
                Some(Value::Choice(word)) => TimeUnit::from_ascii(word),
                _ => None,
            };
            let zone = match call.argument("time_zone") {
                Some(Value::TimeZone(Some(zone))) => Some(zone.as_str()),
                _ => None,
            };
            TemporalParse::datetime(unit, zone)
        }
        "Expr.str.strptime" => match call.argument("dtype")? {
            Value::Dtype(dtype) => TemporalParse::of_dtype(dtype.as_dtype()).ok()?,
            _ => return None,
        },
        _ => return None,
    };
    let format = match call.argument("format") {
        Some(Value::String(format)) => Some(format.as_str()),
        _ => None,
    };
    Some(reading.dtype(format))
}

/// The names the call was given for the parameters that hold names: the field of a struct to
/// read or drop, the names to give the fields of a struct or the elements of an array, and the
/// name of a count, each by its parameter's name, in order.
pub fn names<'a>(call: &'a Call, entry: &Entry) -> Vec<(&'static str, &'a str)> {
    let mut names = Vec::new();
    for parameter in entry.parameters() {
        let Some(value) = call.argument(parameter.name()) else {
            continue;
        };
        let held = match (parameter.kind(), value) {
            (Kind::Field | Kind::Value(ValueType::String), Value::List(items)) => {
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

/// The JSON paths the call was given, each by its parameter's name and the string as written: the
/// parameters that [hold one](Parameter::is_json_path), which Polars compiles before it reads a
/// row.
pub fn json_paths<'a>(call: &'a Call, entry: &Entry) -> Vec<(&'static str, &'a str)> {
    entry
        .parameters()
        .iter()
        .filter(|parameter| parameter.is_json_path())
        .filter_map(|parameter| match call.argument(parameter.name())? {
            Value::String(path) => Some((parameter.name(), path.as_str())),
            _ => None,
        })
        .collect()
}

/// The integers the call was given, each by its parameter's name.
pub fn integers(call: &Call, entry: &Entry) -> Vec<(&'static str, i64)> {
    entry
        .parameters()
        .iter()
        .filter(|parameter| parameter.kind() == Kind::Value(ValueType::Integer))
        .filter_map(|parameter| match call.argument(parameter.name())? {
            Value::Integer(integer) => Some((parameter.name(), *integer)),
            _ => None,
        })
        .collect()
}

/// The floats the call was given, each by its parameter's name.
pub fn floats(call: &Call, entry: &Entry) -> Vec<(&'static str, f64)> {
    entry
        .parameters()
        .iter()
        .filter(|parameter| parameter.kind() == Kind::Value(ValueType::Float))
        .filter_map(|parameter| match call.argument(parameter.name())? {
            Value::Float(float) => Some((parameter.name(), *float)),
            _ => None,
        })
        .collect()
}

/// The string `expression` is when it is a string literal and nothing more: a literal without an
/// explicit dtype and no methods after it.
fn string_literal(expression: &Expression) -> Option<&String> {
    if !expression.methods().is_empty() {
        return None;
    }
    let Root::Call(call) = expression.root() else {
        return None;
    };
    if call.entry_id() != "polars.lit" || call.arguments().len() != 1 {
        return None;
    }
    match call.argument("value")? {
        Value::String(string) => Some(string),
        _ => None,
    }
}
