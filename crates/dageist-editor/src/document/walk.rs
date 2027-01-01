//! What the tables of allowed combinations say of a step, without running
//! Polars: where each expression in it stands, what each call of it follows,
//! whether each call may stand there and whether the expression may end.
//!
//! The walk follows the document as execution does: the arguments of a call first, each expression
//! from its root method by method, the way it is placed in the named positions that hold it.
//! Every call of an expression is asked of [`allowed::offer`](crate::allowed::offer), at the
//! `InsertionPoint` the expression has come to, with the dtypes of the arguments chosen for its
//! expression parameters, the options it is given, and, for the root, the dtype of the column
//! or literal it reads. Every expression that a position holds is asked whether it may end there,
//! and a join's key whether it holds an aggregate beside a column, or a column compared with a
//! null. A join's keys are also asked whether they pair the same two output names twice, which
//! Polars refuses, and `on` is walked against both tables, as Polars reads it. A predicate of
//! `join_where` is walked against the columns of both tables, as `join_where` in this module says.
//! The columns of the tables that `concat` and `union` put together are asked of
//! [`forbids_concat`](dageist_catalog::allowed::forbids_concat).
//! The options a step is given are asked of [`dageist_catalog::allowed::options`].
//!
//! The tables are measured, so what they cannot say is not guessed: an expression
//! whose dtype is not known where a method follows it is not asked from there
//! on, and the walk says it cannot tell.
//!
//! An expression whose root is a hole waits for a function, so the walk puts its questions off
//! until one is picked. An expression whose root is a connected input is walked as a literal of the
//! dtype of that input. The lines of the tables for a literal then judge it. A name without a
//! connected input leaves what follows it unknown.

mod arguments;
mod asof;
mod binning;
mod bodies;
mod categories;
mod conditions;
pub(super) mod counts;
mod exact;
mod expressions;
mod flat_numbers;
mod forms;
mod gathered;
mod holidays;
#[cfg(test)]
mod input_facts_tests;
mod integers;
mod join_where;
mod literals;
mod nulls;
mod output_names;
mod selection;
mod several_tables;
mod steps;
mod structs;
mod time;
mod windows;

use dageist_catalog::{Body, ValuesHeld};
use dageist_engine_contract::polars::QuestionContext;
use dageist_engine_contract::{Dtype, EngineError};

use crate::allowed::{After, ConditionState, Ending, Fields, InsertionPoint, Verdict};
use dageist_catalog::allowed::{
    Context, ContextPosition, Count, LiteralWithoutDtype, Representative, ResultLength,
};
use dageist_engine_contract::Refusal;

use super::model::Step;
use dageist_engine_contract::{Call, Value};
use dageist_engine_contract::{InputFacts, Location, Segment};
use dageist_engine_contract::{Schema, TimeUnit};
use structs::StructInput;

/// A call of an expression as the walk found it: what it follows, and whether it may be added
/// there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WalkedCall {
    follows: Option<After>,
    verdict: Option<Verdict>,
}

impl WalkedCall {
    const fn not_asked() -> Self {
        Self {
            follows: None,
            verdict: None,
        }
    }

    /// The same call after a value of the class `dtype`, which a numeric literal without an
    /// explicit dtype has by itself. The tables are asked of the dtype it takes beside the
    /// operand of the call, and of none where that is not known.
    fn after_a_literal_of(self, dtype: Representative, result_length: ResultLength) -> Self {
        Self {
            follows: Some(After::Value {
                dtype,
                result_length,
            }),
            verdict: self.verdict,
        }
    }

    /// What the call follows: no value for the root, otherwise the value or the
    /// condition before it. `None` where that is not known, because the dtype
    /// of what comes before it is not.
    #[must_use]
    pub const fn follows(&self) -> Option<After> {
        self.follows
    }

    /// Whether the call may stand there and what it gives, as
    /// [`allowed::offer`](crate::allowed::offer) answered. `None` where it was not asked. Where the
    /// dtype of an argument was not known it was asked with the arguments that were, so what it
    /// says the call gives is not what the expression has; the `InsertionPoint` values say that.
    #[must_use]
    pub const fn verdict(&self) -> Option<&Verdict> {
        self.verdict.as_ref()
    }
}

/// An expression of a step, as the walk found it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WalkedExpression {
    location: Location,
    context: Option<Context>,
    /// The aggregation context of an insertion point that is in the receiver of an `Expr.rolling`,
    /// and the index of the last insertion point that is: that of the last such call of the
    /// expression, or every one where an expression that holds this one is in a receiver.
    receiver: Option<(Context, usize)>,
    calls: Vec<WalkedCall>,
    next: Option<After>,
    /// Whether schema resolution takes the root of the expression for a scalar, and then each of
    /// its methods.
    scalars_at_schema_resolution: Vec<bool>,
    ending: Option<Ending>,
    count: Option<Count>,
    fields: Vec<Option<Fields>>,
    output_name: Option<String>,
    names: Vec<Option<Vec<String>>>,
    item_names: Option<Vec<String>>,
    gives_none: bool,
    /// Whether the expression stands in a body: see [`is_in_a_body`](Self::is_in_a_body).
    in_a_body: bool,
}

impl WalkedExpression {
    /// Whether the expression stands in a body, where what it gives is a value for each element of
    /// a sub-list or sub-array or for each value of a struct, as no group gathers it. In a body of
    /// elements its insertion points have the aggregation context.
    #[must_use]
    pub const fn is_in_a_body(&self) -> bool {
        self.in_a_body
    }

    /// Whether the walk gives the expression no expression. This is so where its root picks no
    /// column, or where it is an unnest of a struct of no field. It is so for a call that is given
    /// what gives none and does not leave it out. It is so where its root is a function that
    /// flattens its inputs and each input gives none. It is also so for what follows one of these.
    /// An expression at a position no context names is not told, and is false.
    #[must_use]
    pub const fn gives_no_expression(&self) -> bool {
        self.gives_none
    }

    /// Where the expression is: the step, then the way to the argument that
    /// holds it.
    #[must_use]
    pub const fn location(&self) -> &Location {
        &self.location
    }

    /// The context the expression stands in. `None` when no named position
    /// holds it. That of an expression in the receiver of an `Expr.rolling` is where it is
    /// written, and its insertion points have the aggregation context.
    #[must_use]
    pub const fn context(&self) -> Option<Context> {
        self.context
    }

    /// The root of the expression, then each of its methods.
    #[must_use]
    pub fn calls(&self) -> &[WalkedCall] {
        &self.calls
    }

    /// The `InsertionPoint` of each method, in order, and after them the one a method added at the
    /// end would stand in. `None` where the context or what comes before is not known. They are
    /// what [`allowed::offers`](crate::allowed::offers()) is asked at. A method added up to and
    /// including the point of the last `Expr.rolling` is in the receiver of that call, whose
    /// context is the aggregation context.
    #[must_use]
    pub fn insertion_points(&self) -> Vec<Option<InsertionPoint>> {
        let follows = self
            .calls
            .iter()
            .skip(1)
            .map(WalkedCall::follows)
            .chain(std::iter::once(self.next));
        follows
            .enumerate()
            .map(|(at, after)| {
                let context = match self.receiver {
                    Some((context, last)) if at <= last => Some(context),
                    _ => self.context,
                };
                let scalar_at_schema_resolution =
                    self.scalars_at_schema_resolution.get(at) == Some(&true);
                Some(
                    InsertionPoint::new(context?, after?)
                        .with_scalar_at_schema_resolution(scalar_at_schema_resolution),
                )
            })
            .collect()
    }

    /// The fields of the struct that each of [`insertion_points`](Self::insertion_points) follows,
    /// in the same order, and none where the value there is no struct or the walk does not know
    /// what it holds.
    #[must_use]
    pub fn fields(&self) -> &[Option<Fields>] {
        &self.fields
    }

    /// The names of the columns the expression gives at its root and after each of its
    /// methods, in the order of [`calls`](Self::calls), each as the walk found them, one for each
    /// column the expression gives, and none where it does not know them: a pattern, which picks
    /// columns the walk does not read, or a name that no call before decided.
    #[must_use]
    pub fn names(&self) -> &[Option<Vec<String>>] {
        &self.names
    }

    /// The names of the columns the expression writes where it is an item of a select or of the
    /// columns a step adds, which a name given to it replaces: none where it is no such item or
    /// the walk does not know them.
    #[must_use]
    pub fn written_names(&self) -> Option<&[String]> {
        self.item_names.as_deref()
    }

    /// Whether the expression may end where it does, when a position holds it
    /// and the walk could ask.
    #[must_use]
    pub const fn ending(&self) -> Option<&Ending> {
        self.ending.as_ref()
    }

    /// How many values the expression gives, where that is neither a scalar nor one value per row.
    /// It holds what the arguments fix of the count, such as at most two values for `head(2)` of a
    /// column. Where they fix no count, it says that the count is not known. `None` where the
    /// expression gives a scalar or one value per row, or where the walk could not say what it
    /// gives.
    #[must_use]
    pub const fn count(&self) -> Option<Count> {
        self.count
    }
}

/// A refusal the walk found, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WalkRefusal {
    location: Location,
    refusal: Refusal,
    at_end: bool,
    argument_unknown: bool,
    column: Option<String>,
}

impl WalkRefusal {
    /// Where, in the document.
    #[must_use]
    pub const fn location(&self) -> &Location {
        &self.location
    }

    /// Who refused it, and why.
    #[must_use]
    pub const fn refusal(&self) -> &Refusal {
        &self.refusal
    }

    /// Whether the expression there may not end where it does, and not that a
    /// call may not stand.
    #[must_use]
    pub const fn at_end(&self) -> bool {
        self.at_end
    }

    /// Whether the call was refused without the dtype of an argument being known:
    /// no dtype that argument might have lets the call stand, and the reason is
    /// the one Polars gave for one of them, not for the dtype the argument has.
    #[must_use]
    pub const fn argument_unknown(&self) -> bool {
        self.argument_unknown
    }

    /// The column the refused call is applied to, where the location does not name it: the column a
    /// Cast columns step casts, which a cast of one dtype for every column and a pair of several
    /// columns do not tell by where they are.
    #[must_use]
    pub fn column(&self) -> Option<&str> {
        self.column.as_deref()
    }
}

/// What the tables say of a step: its expressions, and what is refused.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Walk {
    expressions: Vec<WalkedExpression>,
    refusal: Option<WalkRefusal>,
    not_known: Option<String>,
}

impl Walk {
    /// The expressions of the step, those inside another expression's
    /// arguments first.
    #[must_use]
    pub fn expressions(&self) -> &[WalkedExpression] {
        &self.expressions
    }

    /// The first thing refused: a call that may not stand, an expression that
    /// may not end, or an option Polars refuses. A step that holds one is not
    /// run: it is refused at its `Location` and with its words.
    #[must_use]
    pub const fn refusal(&self) -> Option<&WalkRefusal> {
        self.refusal.as_ref()
    }

    /// Why the tables could not be asked past a point, where they could not.
    #[must_use]
    pub fn not_known(&self) -> Option<&str> {
        self.not_known.as_deref()
    }
}

impl Step {
    /// What the tables of allowed combinations say of the step as the `index`th of a document, when
    /// its input table has the schema `source`. `inputs` are what its `table` arguments name.
    ///
    /// # Errors
    ///
    /// When the engine cannot complete a question needed by the walk.
    pub fn walk(
        &self,
        index: usize,
        source: &Schema,
        inputs: &dyn InputFacts,
        questions: QuestionContext<'_>,
    ) -> Result<Walk, EngineError> {
        questions.request.check()?;
        let other = schema_of_the_table(self.call().argument("other"), inputs)?;
        let of_both = join_where::columns_of_the_predicates(self.call(), source, other.as_ref());
        let patterns = selection::Patterns::ask(
            std::iter::once(self.call()).chain(self.methods()),
            [Some(source), other.as_ref()],
            questions,
        )?;
        let mut walker = Walker {
            patterns,
            group_keys: Some(Vec::new()),
            zones: Vec::new(),
            categoricals: Vec::new(),
            strings: Vec::new(),
            condition_categories: None,
            fieldsets: Vec::new(),
            gave_no_expression: 0,
            expression_depth: 0,
            gave_none: std::collections::HashSet::new(),
            none_is_left_out: false,
            undecided_folds: 0,
            repeated_comparisons: 0,
            keyed_unnests: 0,
            on_of_other: None,
            ons_of_other: Vec::new(),
            names: Vec::new(),
            fulls: Vec::new(),
            written: Vec::new(),
            pair_key: None,
            selected: Vec::new(),
            key_lengths: Vec::new(),
            without_dtype: Vec::new(),
            untold_keys: Vec::new(),
            no_length_refuses: false,
            of_lists: Vec::new(),
            step: self.call(),
            methods: self.methods(),
            source,
            inputs,
            other,
            of_both,
            questions,
            base: Location::of_step(index, Some(self.id().clone())),
            path: Vec::new(),
            context_positions: Vec::new(),
            receiver_of_rolling: None,
            element: None,
            structs: StructScope::default(),
            in_a_window: false,
            walked: Vec::new(),
            refusal: None,
            not_known: None,
        };
        walker.join_where_takes_a_predicate();
        walker.window_index_and_durations()?;
        walker.find_untold_keys()?;
        let given = walker.arguments(self.call(), false, None)?;
        walker.window_keys();
        // `*` and a pattern leave the index column of a window grouping out, as they leave the
        // keys.
        let index = walker.index_name();
        walker.group_keys = walker.output_names_of_the_keys().map(|mut keys| {
            keys.extend(index);
            keys
        });
        // The calls on a group by follow the call that groups, each at the index of its call.
        for (at, method) in self.methods().iter().enumerate() {
            walker.path = vec![Segment::Method(at)];
            walker.arguments(method, false, None)?;
            walker.step_options(method);
            walker.path.clear();
        }
        walker.grouping(self)?;
        walker.selected_items_broadcast();
        walker.written_names_are_distinct();
        walker.step_options(self.call());
        walker.tables_put_together()?;
        walker.nan_test_columns()?;
        walker.quantile_share(&given)?;
        walker.asof_join(&given)?;
        walker.join_categories(&given);
        walker.run_over_columns()?;
        walker.reshape_columns()?;
        walker.gather_indices();
        walker.first_sorted_column();
        walker.sliced_by_an_integer();
        walker.unique_takes_a_column();
        walker.key_names();
        questions.request.check()?;
        Ok(Walk {
            expressions: walker.walked,
            refusal: walker.refusal,
            not_known: walker.not_known,
        })
    }
}

/// The schema of the connected table that `value` names, where it names one whose schema is
/// known.
fn schema_of_the_table(
    value: Option<&Value>,
    inputs: &dyn InputFacts,
) -> Result<Option<Schema>, EngineError> {
    match value {
        Some(Value::Table(name)) => inputs.table_schema(name),
        _ => Ok(None),
    }
}

/// What a taken value is to Polars: a scalar that a method took from a scalar. No row of a group
/// takes it as the value of the group, so a window refuses it. Polars cannot tell before execution
/// that it is a scalar, so the parameters that must be a scalar refuse it. The two refusals are
/// carried by what a call reads, and not by the same parameters of it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Taken {
    /// Whether a window refuses it.
    window: bool,
    /// Whether a parameter that must be a scalar refuses it.
    scalar: bool,
    /// Whether it ranks the rows of a group by a taken value, which is the value of no row of the
    /// group. A window refuses the call that ranks them, whatever it gives after.
    ranked: bool,
}

impl Taken {
    /// What a method that takes some of the values gives of a scalar.
    const ALL: Self = Self {
        window: true,
        scalar: true,
        ranked: false,
    };

    fn or(self, other: Self) -> Self {
        Self {
            window: self.window || other.window,
            scalar: self.scalar || other.scalar,
            ranked: self.ranked || other.ranked,
        }
    }

    /// Only where the value is a scalar. A count and one value per row are refused by their result
    /// length, and a ranking by a taken value keeps its mark.
    fn if_one(self, result_length: ResultLength) -> Self {
        if result_length == ResultLength::Scalar {
            self
        } else {
            Self {
                ranked: self.ranked,
                ..Self::default()
            }
        }
    }
}

/// What an expression held by an argument has: the class it gives, if known, and its result length.
#[derive(Clone, Copy)]
struct Operand {
    dtype: Option<Representative>,
    /// Whether it is a numeric literal without an explicit dtype and alone, which adapts to
    /// the operand it is used with.
    literal_without_dtype: Option<LiteralWithoutDtype>,
    /// The numeric literal without an explicit dtype that it adapts to the operand it is used with
    /// as: itself, where it is one and alone, the one that a call keeps of one or gives of two, or
    /// the one that a condition of such literals is.
    adapts_as: Option<LiteralWithoutDtype>,
    /// Whether it is a dynamic literal, `dyn int` or `dyn float`: a numeric
    /// literal without an explicit dtype, alone or through the calls that give back the dtype they
    /// follow, `repeat` of one, and a condition whose values are all open. Polars settles it where
    /// it ends a select, a filter or a sort, and does not match it with the typed dtype of the
    /// other table's key where it ends a join's key.
    dynamic: bool,
    /// Whether it is a dynamic literal as a function that finds the supertype of it
    /// and other expressions does, which a cumulative sum and a fill of nulls settle and an
    /// aggregate gives a dtype to, as [`ForLookup::Dynamic`](literals::ForLookup::Dynamic) says.
    dynamic_in_supertype: bool,
    /// Whether it is the values of such a literal gathered into one list, or such a list through
    /// the calls that keep a list. `is_in` looks a value up in such a list. Polars makes the set
    /// to look in as a series of the dynamic dtype and panics where the value is a literal.
    gathered_dynamic: bool,
    result_length: ResultLength,
    /// Whether schema resolution of Polars takes it for a scalar, which the result length does not
    /// say. It decides the dtype that `Expr.rolling` gives of what holds it.
    scalar_at_schema_resolution: bool,
    /// Whether it is made of literals alone: a value that no column and no aggregate of the table
    /// is part of.
    literal: bool,
    /// How many values it gives where its result length is [`ResultLength::Counted`], as far as
    /// the arguments fix it.
    count: Count,
    /// Whether it is a taken value, or one broadcast with a taken value. A window refuses it, and
    /// so does a parameter read as a scalar. A taken value is the first zero or one values of a
    /// scalar. No row of a group takes it as the value of the group.
    taken: Taken,
    /// Whether the expression was walked to its end: a refused or unwalked one has no result
    /// length either.
    known: bool,
    /// Whether how many values it gives can be relied on: not where a condition has one
    /// expression for all its values, whose predicate Polars drops where it optimizes the plan
    /// and not where a call that is no elementwise one follows it.
    reliable: bool,
    /// The time zone it is a `Datetime` in, where the expression knows it.
    zone: Option<Zone>,
    /// The unit it is counted in, where it is a `Datetime` or a `Duration` and the expression
    /// knows it.
    unit: Option<TimeUnit>,
    /// The width of the array it is, where the expression knows it.
    width: Option<usize>,
    /// The precision and the scale of the decimal it is, where it is one that a call gave as it
    /// is, which no call that follows it keeps.
    decimal: Option<(usize, usize)>,
    /// The fields of the struct it is, where the expression knows them.
    fields: Option<FieldsAt>,
    /// The dtype it is in full, where it is a column read, a typed value or a call that gathers
    /// expressions into a list or an array as it is, which no call that follows it keeps.
    full: Option<FullAt>,
    /// The categories of the `Categorical` or the `Enum` it is, or that the lists and arrays it
    /// is of hold, where the walk knows them.
    categories: Option<CategoriesAt>,
    /// The string literal it is, where it is one to Polars.
    string: Option<StringAt>,
    /// The dtype in full of a value of no class of the tables, where the walk carries it: a
    /// column, what `exclude` leaves or a field read of a `Struct`, and what `implode` and the
    /// calls that give the dtype they follow make of one of these.
    carried: Option<FullAt>,
    /// The dtype it is in full where the walk follows it exactly: what [`full`](Self::full) is,
    /// through the calls that give the dtype they follow. A dtype that a call of the tables gives
    /// is the one they measured, and is none of these.
    exact: Option<FullAt>,
    /// The name it is written under, where the expression knows it.
    name: Option<NameAt>,
    /// Whether it is what gives no expression: what picks no column, an unnest of a struct of no
    /// field, a call given what gives none that is not left out, a root function
    /// that flattens its inputs and is given only what gives none, and what follows any of them.
    /// What stands at a position no context names is not told, and is false.
    gives_none: bool,
}

/// The dtype in full that the walk holds once, by its index in the list, as it holds a name: what
/// an operand carries is this handle, which can be copied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FullAt(usize);

/// The categories of a `Categorical` or an `Enum` that the walk holds once, by their index in the
/// list, as it holds a time zone by its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CategoriesAt(usize);

/// A string literal that the walk holds, by its index in the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StringAt(usize);

/// The name an expression is written under that the walk holds, by its index in the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct NameAt(usize);

/// The fields of a struct that the walk holds once, by their index in the list, as it holds a time
/// zone by its name: what an operand and a method carry is this handle, which can be copied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FieldsAt(usize);

/// The time zone of a `Datetime`: none, or a name that the walk holds once, by its index in the
/// list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Zone {
    /// A `Datetime` that has none.
    Naive,
    /// A `Datetime` in the zone the walker named at that index.
    Named(usize),
}

/// The class of one value of a condition, and whether it is a numeric literal without an explicit
/// dtype. Such a literal adapts to the numeric values beside it.
type Valued = (Option<Representative>, Option<LiteralWithoutDtype>);

/// What surrounds a method of an expression besides the expression before it.
#[derive(Clone, Copy)]
struct Around<'a> {
    /// Whether the values of the condition the method is part of are one expression.
    branches_are_one: bool,
    /// The numeric literal without an explicit dtype that the method follows: the root of the
    /// expression, the one that a call keeps of one or gives of two, or the one that a condition
    /// of such literals is.
    receiver_literal_without_dtype: Option<LiteralWithoutDtype>,
    /// Whether the value the method follows is a dynamic literal, as the numeric
    /// literal without an explicit dtype at the root of the expression is, or what the calls
    /// before the method keep of it.
    follows_dynamic: bool,
    /// Whether the value the method follows is a dynamic literal as a function that
    /// finds the supertype of it does, which a cumulative sum settles and a function that finds
    /// the supertype of numeric literals without an explicit dtype keeps dynamic, as
    /// [`ForLookup::Dynamic`](literals::ForLookup::Dynamic) says.
    follows_dynamic_in_supertype: bool,
    /// Whether the value the method follows is a numeric literal that Polars keeps without an
    /// explicit dtype at the schema resolution of the call: the literal at the root of the
    /// expression or the values of a condition that are such literals, through the calls that
    /// keep it open, until a cumulative sum or a call that settles it.
    follows_a_dynamic_value: bool,
    /// The unit the `Datetime` or the `Duration` the method follows is counted in, where it is
    /// known.
    unit: Option<TimeUnit>,
    /// The width of the array the method follows, where it is known.
    width: Option<usize>,
    /// The precision and the scale of the decimal the method follows, where it is known: the dtype
    /// of the column or the call at the root of the expression, for the method that follows it
    /// directly, and none after a call, which no call that follows keeps.
    decimal: Option<(usize, usize)>,
    /// Whether the value the method follows is one that a part widened: a value of one row that a
    /// method broadcast to the many values of a part, which a window refuses.
    widened: bool,
    /// The zone of the `Datetime` the method follows, where it is known.
    zone: Option<Zone>,
    /// The fields of the struct the method follows, where they are known.
    fields: Option<FieldsAt>,
    /// What the items of a struct body that the method is given write, one for each.
    struct_items: &'a [StructInput],
    /// The categories of the value the method follows, where the walk knows them.
    categories: Option<CategoriesAt>,
    /// The string literal the method follows, where it follows one that is a literal to Polars.
    string: Option<StringAt>,
    /// The dtype in full of the value the method follows, where it is the root of the expression
    /// and its arguments decide it: a column or a typed literal.
    received: Option<&'a Dtype>,
    /// The dtype in full of the value the method follows, where the walk carries it, as
    /// [`Operand::carried`] says.
    carried: Option<&'a Dtype>,
    /// The dtype in full of the value the method follows, where the walk follows it exactly, as
    /// [`Operand::exact`] says.
    exact: Option<&'a Dtype>,
    /// Whether the root of the expression the method is part of is a connected list.
    from_a_list: bool,
    /// The name the value the method follows is written under, where the expression knows it.
    output_name: Option<&'a str>,
    /// The value the method gives is a null. The root of the expression is a null literal, and the
    /// method and each before it keep a null.
    null_kept: bool,
    /// Whether the value the method follows holds only nulls of a null literal, as
    /// [`holds_a_null_literal`](dageist_catalog::allowed::holds_a_null_literal) says.
    follows_a_null_literal: bool,
    /// Whether the value the method follows is made of literals alone.
    literal: bool,
    /// Whether the expression the method is part of stands alone where it is held, as what `agg`
    /// or `having` is given, and is no operand of another call.
    alone: bool,
    /// Whether the method after it is an aggregate, which takes a scalar of what it gives.
    followed_by_an_aggregation: bool,
    /// Whether the expression the method is part of reads no column, which `name.keep` needs.
    reads_no_column: bool,
    /// What the value the method follows is to `Expr.rolling`, which the method is.
    rolled: windows::Rolled,
    /// The body over the elements that the method is given, where it is given one.
    body: Option<bodies::BodyGiven>,
}

/// What an expression has so far.
#[derive(Clone)]
enum Cur {
    Value {
        dtype: Option<Representative>,
        result_length: ResultLength,
        count: Count,
        /// Where it is a taken value, or one broadcast with a taken value. A window refuses it,
        /// and so does a parameter read as a scalar.
        taken: Taken,
    },
    Condition {
        state: ConditionState,
        values: Vec<Valued>,
        /// What the predicates and values seen so far give together. A scalar is broadcast to each
        /// of them, and the others are as many as one another.
        broadcast_length: (ResultLength, Count),
        /// Where a predicate or a value so far is a taken value: a window refuses it, and so does
        /// a parameter read as a scalar.
        taken: Taken,
        /// The zone of each value, where it is a `Datetime` whose zone is known, in the order of
        /// `values`.
        zones: Vec<Option<Zone>>,
        /// The width of each value, where it is an array whose width is known, in the order of
        /// `values`.
        widths: Vec<Option<usize>>,
        /// The fields of each value, where it is a struct whose fields are known, in the order of
        /// `values`.
        structs: Vec<Option<Fields>>,
        /// The categories and the string literal of each value, in the order of `values`.
        read: Vec<(Option<CategoriesAt>, Option<StringAt>)>,
        /// Whether every predicate and value so far gives a scalar, which a condition of them
        /// gives too.
        scalar: bool,
        /// Whether every value so far gives a scalar: what the condition is where its values are
        /// one expression, and the predicates are dropped.
        values_scalar: bool,
        /// Whether every predicate and value so far was walked to its end: a refused one has no
        /// result length, so the condition has none.
        known: bool,
    },
    /// Refused: no more is asked of it.
    Dead,
}

/// The scope that a call gives the bodies it holds. A body stands in a scope of elements or in a
/// scope of the fields of a struct, and the scopes form one chain, which the walk holds as it goes
/// down and up: [`Walker::enter`].
#[derive(Debug, Clone)]
enum BodyScope {
    Elements(ElementScope),
    Fields(FieldScope),
}

/// The scope of the items of a struct body: the fields that `field()` reads there.
#[derive(Debug, Clone, Default)]
struct FieldScope {
    /// The fields of the `Struct` that the call follows, where the walk knows them.
    fields: Option<Fields>,
    /// Whether the `Struct` may be one value, or one for each group. A field of such a struct may
    /// be one value too, though Polars plans it as no scalar.
    may_be_one: bool,
    /// What Polars holds a field of the `Struct` as, where its source shows it.
    held: ValuesHeld,
}

/// The struct bodies that a position stands in.
#[derive(Debug, Clone, Default)]
enum StructScope {
    /// In none.
    #[default]
    None,
    /// The innermost body is one of fields, whose `field()` reads them.
    Innermost(FieldScope),
    /// A body of elements stands inside a body of fields: `field()` reads no field there.
    OutsideElements,
}

/// The scope of a body that a call evaluates over the parts of a value: what `element()` is in it.
#[derive(Debug, Clone)]
struct ElementScope {
    /// What the body is evaluated over.
    body: Body,
    /// The depth of `context_positions` at the body of a list or an array, which is evaluated in
    /// the aggregation context, and `None` for a body that stands in a context of its own.
    depth: Option<usize>,
    /// The width of the `Array` whose elements the body is evaluated over, where the walk knows
    /// it.
    width: Option<usize>,
    /// The dtype in full of an element, where the walk knows it. The fields of an element are
    /// those of this dtype.
    dtype: Option<Dtype>,
    /// The class of an element, where the walk knows it.
    class: Option<Representative>,
    /// The dtype in full of an element where the walk follows it exactly, not one it puts
    /// together of the parts it follows.
    exact: Option<Dtype>,
}

#[derive(Clone)]
struct Walker<'a> {
    step: &'a Call,
    /// The calls after `step`, where it is a call that groups.
    methods: &'a [Call],
    source: &'a Schema,
    inputs: &'a dyn InputFacts,
    other: Option<Schema>,
    /// The columns of both tables, which the predicates of a `join_where` read, where they are
    /// known.
    of_both: Option<Schema>,
    questions: QuestionContext<'a>,
    base: Location,
    path: Vec<Segment>,
    context_positions: Vec<ContextPosition>,
    /// The depth of `context_positions` at the expression whose receiver of an `Expr.rolling` is
    /// being walked, and `None` outside one. [`Walker::context_here`] reads it.
    receiver_of_rolling: Option<usize>,
    /// The scope of `element()`, that of the nearest body of elements or of the values of groups,
    /// through the struct bodies inside it, and `None` outside one.
    element: Option<ElementScope>,
    /// The struct bodies around what is being walked.
    structs: StructScope,
    /// Whether an `over` follows what is being walked, which evaluates it for each window.
    in_a_window: bool,
    walked: Vec<WalkedExpression>,
    refusal: Option<WalkRefusal>,
    not_known: Option<String>,
    /// The names of the zones the walk has met, which a [`Zone::Named`] points into.
    zones: Vec<String>,
    /// The categories the walk has met, which a [`CategoriesAt`] points into.
    categoricals: Vec<Dtype>,
    /// The string literals the walk has met, which a [`StringAt`] points into.
    strings: Vec<categories::Written>,
    /// The categories that the condition whose last call was just walked gives.
    condition_categories: Option<CategoriesAt>,
    /// The fields of the structs the walk has met, which a [`FieldsAt`] points into.
    fieldsets: Vec<Fields>,
    /// How many expressions gave no expression: an unnest of a struct that has no field.
    gave_no_expression: usize,
    /// How many expressions the walk is inside of, the one it walks and the ones that hold it.
    expression_depth: usize,
    /// The addresses of the expressions of the document that gave no expression, which the names
    /// of what flattens its inputs follow, as the arguments it leaves out do.
    gave_none: std::collections::HashSet<usize>,
    /// Whether the call whose arguments are walked leaves out what gives no expression: a
    /// condition, a filter or a step that joins its predicates and constraints and is given
    /// more than one.
    none_is_left_out: bool,
    /// How many comparisons of missing values with a numeric value that some dtype cannot hold had
    /// a compared dtype that the walk could not use. That dtype is not known, or the compared
    /// value is a scalar. The dtype of a scalar decides what Polars does, and a limit of the
    /// fuzz tests covers that case.
    undecided_folds: usize,
    /// How many expressions the walk met that end with one value per row and hold a comparison of
    /// missing values that Polars decides. Polars does so because no value of the compared column
    /// of integers can be the numeric literal. Such a comparison leaves a constant repeated to the
    /// length of the column, wherever it stands in a key.
    repeated_comparisons: usize,
    /// How many unnests stood in a join's key, whose columns are written by how many keys the
    /// other table expands to.
    keyed_unnests: usize,
    /// What the `on` of a join gives where it is walked against the other table, which the
    /// arguments the step is given do not say.
    on_of_other: Option<Operand>,
    /// Every expression of a join's `on` as the other table reads it, whose categories are held to
    /// those of the expressions as the step's own table reads them.
    ons_of_other: Vec<Operand>,
    /// The names the walk has met expressions written under, which a [`NameAt`] points into.
    names: Vec<String>,
    /// The dtypes in full the walk has met, which a [`FullAt`] points into.
    fulls: Vec<Dtype>,
    /// What each item of a select or of the columns a step adds writes: where the item is, the
    /// names it writes where they are known, and whether it is named by a field of a struct.
    written: Vec<(Location, Option<Vec<String>>, bool)>,
    /// The name a pair gives the expression it holds, while that is walked.
    pair_key: Option<String>,
    /// The items of a select, where each is, and what it gives: the items are broadcast with one
    /// another in the table the select gives.
    selected: Vec<(Location, ResultLength, Count)>,
    /// The keys of a grouping, where each is, and the result length of each.
    key_lengths: Vec<(Location, ResultLength)>,
    /// Where the walk met a call on, or with, a value of no known dtype, whose length it cannot
    /// tell: a method after such a value, a method or a function that is given one, a call with a
    /// constraint on a column of no known dtype, and an `otherwise` of a condition where the dtype
    /// of a predicate or a value is not known, or where its values are structs of other fields. A
    /// column is no such call, nor is a function that reads a column by its name.
    without_dtype: Vec<Location>,
    /// The keys of a window grouping that hold such a call. No length or count in one refuses it.
    untold_keys: Vec<Location>,
    /// Whether no length or count refuses anything, as in the walk that finds those keys.
    no_length_refuses: bool,
    /// Where an expression whose root is a connected list still gives a count of its values.
    of_lists: Vec<Location>,
    /// The names that each pattern of the step matches.
    patterns: selection::Patterns,
    /// The output names of the keys of a group by, and the index column of a window grouping,
    /// which `*` and a pattern leave out in `agg` and `having`, and `None` where they are not
    /// known.
    group_keys: Option<Vec<String>>,
}

impl Walker<'_> {
    /// Enters `scope`, the next of the chain, and gives the scopes around it to leave it with.
    fn enter(&mut self, scope: Option<BodyScope>) -> (Option<ElementScope>, StructScope) {
        let around = (self.element.clone(), self.structs.clone());
        match scope {
            Some(BodyScope::Fields(fields)) => self.structs = StructScope::Innermost(fields),
            Some(BodyScope::Elements(elements)) => {
                self.element = Some(elements);
                if !matches!(self.structs, StructScope::None) {
                    self.structs = StructScope::OutsideElements;
                }
            }
            // A body whose scope the walk does not tell holds no element and no field.
            None => (self.element, self.structs) = (None, StructScope::None),
        }
        around
    }

    fn leave(&mut self, (element, structs): (Option<ElementScope>, StructScope)) {
        (self.element, self.structs) = (element, structs);
    }

    fn here(&self) -> Location {
        self.path
            .iter()
            .cloned()
            .fold(self.base.clone(), Location::then)
    }

    fn refuse(&mut self, refusal: &Refusal, at_end: bool) {
        self.refuse_given(refusal, at_end, false);
    }

    /// Refuses a call that was asked without the dtype of one of its arguments.
    fn refuse_blind(&mut self, refusal: &Refusal) {
        self.refuse_given(refusal, false, true);
    }

    fn refuse_given(&mut self, refusal: &Refusal, at_end: bool, argument_unknown: bool) {
        let found = WalkRefusal {
            location: self.here(),
            refusal: refusal.clone(),
            at_end,
            argument_unknown,
            column: None,
        };
        if self.refusal.is_none() {
            self.refusal = Some(found);
        }
    }

    fn blind(&mut self, reason: impl Into<String>) {
        if self.not_known.is_none() {
            self.not_known = Some(format!("{}: {}", self.here(), reason.into()));
        }
    }
}

// ---------------------------------------------------------------------------
// Keys
