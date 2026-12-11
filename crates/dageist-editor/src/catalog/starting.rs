//! What the step editor starts from: what a parameter holds when it is not
//! given, what it is set to when it is first given, and what a new step is
//! given.
//!
//! These are Polars' defaults and the editor's choices of a first value, and
//! both are the engine's to say, so that no view reads them off a parameter
//! itself. A [`Setting`] is the one shape they are all given in, whatever kind
//! of parameter holds it.

use dageist_catalog::{Applies, Comparison, DefaultValue, Entry, Kind, Parameter, Shape};

/// What a parameter holds, in the one shape every kind of parameter is drawn
/// from.
#[derive(Debug, Clone, PartialEq)]
pub enum Setting {
    /// Still to be given: it stands for nothing until it is.
    ToGive,
    /// True or false.
    Flag(bool),
    /// A whole number.
    Integer(i64),
    /// A number with a fraction, which stays one though it is whole.
    Float(f64),
    /// Text that is typed: a string, a duration or a path.
    Text(String),
    /// A name picked from a list: the word of a choice, a column or a table.
    Word(String),
    /// An expression that reads the column of this name.
    Field(String),
    /// An expression that starts from `polars.element` and calls the one method
    /// of this name, as the catalogue names it without its owner.
    Element(&'static str),
    /// A comparison of a field with something else, which `entry` names as the
    /// catalogue does, such as `Expr.eq`: the field it reads, and what it is
    /// compared with. A part still to be given is [`Setting::ToGive`].
    Comparison {
        /// The entry that compares.
        entry: &'static str,
        /// What is compared: a field.
        field: Box<Setting>,
        /// What it is compared with.
        other: Box<Setting>,
    },
    /// An ordered list of settings.
    List(Vec<Setting>),
    /// Key and value entries.
    Pairs(Vec<(Setting, Setting)>),
}

/// What the parameter holds when it is not given, as a setting, or `None`
/// where it must be given, where Polars decides, or where the default is
/// not a value the engine reads: a number or text is that, a flag is a
/// flag, and the text of a choice is its word.
#[must_use]
pub fn default_setting(parameter: &Parameter) -> Option<Setting> {
    match parameter.default().value() {
        DefaultValue::Flag(value) => Some(Setting::Flag(value)),
        DefaultValue::Integer(value) => Some(Setting::Integer(value)),
        DefaultValue::Float(value) => Some(Setting::Float(value)),
        DefaultValue::Text(value) => Some(if matches!(parameter.kind(), Kind::Choice(_)) {
            Setting::Word(value)
        } else {
            Setting::Text(value)
        }),
        DefaultValue::Required
        | DefaultValue::Unset
        | DefaultValue::Empty
        | DefaultValue::Other => None,
    }
}

/// Whether a method that takes the parameter first starts without giving it: it is an
/// expression, or a list of them, that a step need not give and that Polars leaves to its default
/// when it is not given, `None`, as the characters a trim takes off are, which are then
/// whitespace. The method is complete as it starts, and the document does not mention the
/// parameter; giving it a value is the person's choice. A parameter that must be given, or
/// that has a value of its own by default, is not left out: it is still to be given or starts
/// with its default.
#[must_use]
pub(crate) fn starts_left_out(parameter: &Parameter) -> bool {
    matches!(parameter.shape(), Shape::One | Shape::Many)
        && matches!(parameter.kind(), Kind::Expression(_))
        && !parameter.is_needed()
        && matches!(parameter.default().value(), DefaultValue::Unset)
}

/// What the parameter is set to when it is first added, which is something
/// that differs from its default: a list starts with one item still to be
/// given and pairs with none; a flag starts as the opposite of its default,
/// or true where Polars decides; a choice starts with its first word that is
/// not the default; anything else is still to be given.
///
/// Where a flag or a choice stands beside other options, which words Polars
/// allows is for the option table to say: see `allowed::option_offers`.
#[must_use]
pub(crate) fn start_setting(parameter: &Parameter) -> Setting {
    if parameter.shape() == Shape::Many {
        return Setting::List(vec![Setting::ToGive]);
    }
    match parameter.kind() {
        Kind::Pairs(..) | Kind::ColumnDtypes => Setting::Pairs(Vec::new()),
        Kind::Flag => Setting::Flag(!matches!(
            parameter.default().value(),
            DefaultValue::Flag(true)
        )),
        Kind::Choice(words) => {
            let default = match parameter.default().value() {
                DefaultValue::Text(word) => Some(word),
                _ => None,
            };
            words
                .iter()
                .find(|word| default.as_deref() != Some(**word))
                .map_or(Setting::ToGive, |word| Setting::Word((*word).to_owned()))
        }
        _ => Setting::ToGive,
    }
}

/// The table a new step works on and the tables it can bring in.
#[derive(Debug, Clone, Copy)]
pub struct StepFrame<'a> {
    /// The names of the columns of the table, in its order.
    pub columns: &'a [String],
    /// The names of the connected tables, in the order the first is taken from.
    pub tables: &'a [String],
}

/// What a new call of a group by is given, as a link after `group_by` or as the call that
/// finishes it: the entry and the arguments it starts with.
#[derive(Debug, Clone, PartialEq)]
pub struct LinkStart {
    entry: &'static str,
    arguments: Vec<(&'static str, Setting)>,
}

impl LinkStart {
    /// The entry the call is of, such as `LazyGroupBy.agg`.
    #[must_use]
    pub const fn entry(&self) -> &'static str {
        self.entry
    }

    /// The parameters the call starts with, by Python's name, each with what it is set to. A
    /// parameter that is not among them is not given: it holds its default.
    #[must_use]
    pub fn arguments(&self) -> &[(&'static str, Setting)] {
        &self.arguments
    }
}

/// What a new step of an entry is given: the arguments it starts with, and, for a step that groups,
/// the calls after `group_by` that it cannot be built without.
#[derive(Debug, Clone, PartialEq)]
pub struct StepStart {
    arguments: Vec<(&'static str, Setting)>,
    links: Vec<LinkStart>,
}

impl StepStart {
    /// The parameters the step starts with, by Python's name, each with what it
    /// is set to. A parameter that is not among them is not given: it holds its
    /// default.
    #[must_use]
    pub fn arguments(&self) -> &[(&'static str, Setting)] {
        &self.arguments
    }

    /// The calls after the call of the step that it starts with: for `group_by`, the call that
    /// finishes the grouping. None for any other step.
    #[must_use]
    pub fn links(&self) -> &[LinkStart] {
        &self.links
    }

    /// What the parameter `name` is set to, if the step starts with it.
    #[must_use]
    pub fn argument(&self, name: &str) -> Option<&Setting> {
        self.arguments
            .iter()
            .find(|(parameter, _)| *parameter == name)
            .map(|(_, setting)| setting)
    }
}

/// The method an aggregate of a pivot starts with: each cell of a pivot holds
/// the values of one group, and `first` takes the first of them, which is the
/// only one where a group has one row.
const PIVOT_AGGREGATE: &str = "first";

/// The word a new join starts with for `how`. Polars joins `inner` unless it is
/// asked, which drops the rows of the left table that have no match; `left`
/// keeps them.
const JOIN_HOW: &str = "left";

/// What a new fill of empty values fills them with: the value before each, which every dtype has.
const FILL_BY: &str = "forward";

/// The comparison a new filter, and a new line of a condition, starts with: its field and what
/// it is compared with are still to be given.
const FILTER_COMPARISON: Comparison = Comparison::Equal;

impl Setting {
    /// A test that starts as a new filter's does, and a new line of a condition: an equality
    /// of a field and a value, each still to be given.
    #[must_use]
    pub(crate) fn started_test() -> Self {
        Self::Comparison {
            entry: FILTER_COMPARISON.entry(),
            field: Box::new(Self::ToGive),
            other: Box::new(Self::ToGive),
        }
    }
}

/// What the step the entry `entry` stands for starts with, on `frame`, or
/// `None` where the entry is not a step of the list.
///
/// A step starts with what it cannot be built without, each still to be given
/// where the engine cannot pick it: the keys of a sort or a join, the fields of
/// a pivot and what a new column holds. What can be picked is picked: a select
/// keeps every column, a filter starts with an equality of a field and a value
/// still to be given, a join and a pivot take the first connected table, a join
/// keeps the rows of the left table that have no match, which Polars does not
/// unless it is asked, and a pivot's cells hold their first value.
#[must_use]
pub fn start_step(entry: &Entry, frame: &StepFrame<'_>) -> Option<StepStart> {
    if entry.applies() != Applies::Frame {
        return None;
    }
    let start_of = |name: &'static str| {
        entry
            .parameters()
            .iter()
            .find(|parameter| parameter.name() == name)
            .map(|parameter| (name, start_setting(parameter)))
    };
    let first_table = || {
        frame
            .tables
            .first()
            .map_or(Setting::ToGive, |name| Setting::Word(name.clone()))
    };
    let arguments: Vec<(&'static str, Setting)> = match entry.id().as_str() {
        "LazyFrame.with_columns" | "LazyFrame.with_columns_seq" => vec![(
            "named_exprs",
            Setting::Pairs(vec![(
                Setting::Text("new_column".to_owned()),
                Setting::ToGive,
            )]),
        )],
        "LazyFrame.filter" | "LazyFrame.remove" => {
            vec![("predicates", Setting::List(vec![Setting::started_test()]))]
        }
        "LazyFrame.sort" => vec![start_of("by")?],
        "LazyFrame.top_k" | "LazyFrame.bottom_k" => vec![start_of("k")?, start_of("by")?],
        "LazyFrame.select" | "LazyFrame.select_seq" => vec![(
            "exprs",
            Setting::List(frame.columns.iter().cloned().map(Setting::Field).collect()),
        )],
        "LazyFrame.rename" => vec![start_of("mapping")?],
        "LazyFrame.join" => vec![
            ("other", first_table()),
            start_of("left_on")?,
            start_of("right_on")?,
            ("how", Setting::Word(JOIN_HOW.to_owned())),
        ],
        "LazyFrame.pivot" => vec![
            ("on", Setting::ToGive),
            ("on_columns", first_table()),
            ("index", Setting::ToGive),
            ("values", Setting::ToGive),
            ("aggregate_function", Setting::Element(PIVOT_AGGREGATE)),
        ],
        "LazyFrame.group_by" => {
            return Some(StepStart {
                arguments: vec![start_of("by")?],
                links: vec![start_link(catalog_entry(GROUP_FINISH)?)?],
            });
        }
        "LazyFrame.drop" | "LazyFrame.explode" => vec![start_of("columns")?],
        "LazyFrame.cast" => vec![start_of("dtypes")?],
        "LazyFrame.fill_nan" => vec![start_of("value")?],
        "LazyFrame.quantile" => vec![start_of("quantile")?],
        "LazyFrame.fill_null" => vec![("strategy", Setting::Word(FILL_BY.to_owned()))],
        "LazyFrame.slice" => vec![start_of("offset")?],
        "LazyFrame.gather_every" => vec![start_of("n")?],
        "LazyFrame.gather" => vec![start_of("indices")?],
        // What Polars does with each of these as it is: five rows, every column, the rows as
        // they are, a count from zero, and one value of every column, with a `ddof` of one for the
        // spread; a shift of one row, a table with no row, and each row that differs once.
        "LazyFrame.drop_nans"
        | "LazyFrame.drop_nulls"
        | "LazyFrame.first"
        | "LazyFrame.head"
        | "LazyFrame.last"
        | "LazyFrame.limit"
        | "LazyFrame.reverse"
        | "LazyFrame.tail"
        | "LazyFrame.count"
        | "LazyFrame.max"
        | "LazyFrame.mean"
        | "LazyFrame.median"
        | "LazyFrame.min"
        | "LazyFrame.null_count"
        | "LazyFrame.std"
        | "LazyFrame.sum"
        | "LazyFrame.var"
        | "LazyFrame.clear"
        | "LazyFrame.shift"
        | "LazyFrame.unique"
        | "LazyFrame.unnest"
        | "LazyFrame.unpivot"
        | "LazyFrame.with_row_index" => Vec::new(),
        _ => return None,
    };
    Some(StepStart {
        arguments,
        links: Vec::new(),
    })
}

/// The call that finishes a new step that groups: `agg` of one new column, whose aggregate is
/// still to be given, as a new column of `with_columns` is.
const GROUP_FINISH: &str = "LazyGroupBy.agg";

fn catalog_entry(id: &str) -> Option<&'static Entry> {
    dageist_catalog::entry(id)
}

/// What a new call of a group by, the entry `entry`, starts with, or `None` where the entry is no
/// call of a group by.
///
/// `having` starts with a test, an equality of a field and a value still to be given, as a new
/// filter does; `agg` with one new column whose aggregate is still to be given, as `with_columns`
/// does; and `quantile` with the median, the share it must be given and the editor can pick. The
/// shortcuts need nothing but what Polars does without it: `head` and `tail` five rows, `first` and
/// `last` the first and last value even where it is empty.
#[must_use]
pub fn start_link(entry: &Entry) -> Option<LinkStart> {
    if entry.applies() != Applies::Grouped {
        return None;
    }
    let arguments = match entry.id().as_str() {
        "LazyGroupBy.having" => vec![("predicates", Setting::List(vec![Setting::started_test()]))],
        "LazyGroupBy.agg" => vec![(
            "named_aggs",
            Setting::Pairs(vec![(
                Setting::Text("new_column".to_owned()),
                Setting::ToGive,
            )]),
        )],
        "LazyGroupBy.quantile" => vec![("quantile", Setting::Float(0.5))],
        _ => Vec::new(),
    };
    Some(LinkStart {
        entry: entry.id().as_str(),
        arguments,
    })
}
