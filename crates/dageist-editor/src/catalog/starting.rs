//! The initial settings of the step editor: what a parameter holds when it is not
//! given, what it is set to when it is first given, and what a new step is
//! given.
//!
//! These are Polars' defaults and the editor's choices of a first value, and
//! both are the engine's to say, so that no view reads them off a parameter
//! itself. A [`Setting`] is the one shape they are all given in, whatever the
//! `Kind` of the parameter that holds it.

use dageist_catalog::{Applies, Comparison, DefaultValue, Entry, Kind, Parameter, Shape};
use dageist_engine_contract::{DocumentDtype, Schema, TimeZonePolicy};

/// What a parameter holds, in the one shape a parameter of every `Kind` is
/// drawn from.
#[derive(Debug, Clone, PartialEq)]
pub enum Setting {
    /// Still to be given: it has no value until it is.
    ToGive,
    /// A Boolean.
    Boolean(bool),
    /// An integer.
    Integer(i64),
    /// A float, which stays a float though its value is integral.
    Float(f64),
    /// A string entered as written: a string value, a duration or a path.
    String(String),
    /// A name picked from a list: the word of a choice, a column, a table or a dtype.
    Word(String),
    /// An expression that reads the column of this name.
    Column(String),
    /// An expression whose root is `polars.element`, with one call of the method
    /// of this name, as the catalogue names it without its owner.
    Element(&'static str),
    /// A comparison of a column with something else, which `entry` names as the
    /// catalogue does, such as `Expr.eq`: the column it reads, and what it is
    /// compared with. A part still to be given is [`Setting::ToGive`].
    Comparison {
        /// The entry that compares.
        entry: &'static str,
        /// What is compared: a column, as a [`Setting::Column`].
        column: Box<Setting>,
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
/// not a value the engine reads: a numeric or string default is that, a
/// Boolean is a Boolean, a tuple of Booleans is a list of them, and the string
/// of a choice is its word.
#[must_use]
pub fn default_setting(parameter: &Parameter) -> Option<Setting> {
    match parameter.default().value() {
        DefaultValue::Boolean(value) => Some(Setting::Boolean(value)),
        DefaultValue::Integer(value) => Some(Setting::Integer(value)),
        DefaultValue::Float(value) => Some(Setting::Float(value)),
        DefaultValue::String(value) => Some(if matches!(parameter.kind(), Kind::Choice(_)) {
            Setting::Word(value)
        } else {
            Setting::String(value)
        }),
        DefaultValue::Booleans(values) => Some(Setting::List(
            values.into_iter().map(Setting::Boolean).collect(),
        )),
        DefaultValue::Required
        | DefaultValue::Unset
        | DefaultValue::Empty
        | DefaultValue::Other => None,
    }
}

/// Whether a method that takes the parameter first is added without it: it is one expression
/// that a step need not give and that Polars leaves to its default when it is not given, `None`,
/// as the `characters` of `str.strip_chars` are, which then default to whitespace. The method is
/// complete as it is added, and the document does not mention the parameter; giving it a value is
/// the person's choice. A parameter that must be given, or that has a value of its own by default,
/// is not left out: it is still to be given or is added with its default. Nor is a list, the keys
/// of `over`, which has no window without a key or an order.
#[must_use]
pub(crate) fn starts_left_out(parameter: &Parameter) -> bool {
    parameter.shape() == Shape::One
        && matches!(parameter.kind(), Kind::Expression(_))
        && !parameter.is_needed()
        && matches!(parameter.default().value(), DefaultValue::Unset)
}

/// What the parameter is set to when it is first added, which is something
/// that differs from its default: a list begins with one item still to be
/// given and pairs with no entry; a Boolean parameter is set to the opposite
/// of its default, or `true` where Polars decides; a choice is set to its
/// first word that is not the default; anything else is still to be given.
/// A list whose default is Booleans, as `week_mask` is, is the exception: it is
/// set to that default, written in full, and each item is then the person's to
/// change.
///
/// Where a Boolean or a choice stands beside other options, which words Polars
/// allows is for the option table to say: see `allowed::option_offers`.
#[must_use]
pub(crate) fn start_setting(parameter: &Parameter) -> Setting {
    if parameter.shape() == Shape::Many {
        return default_setting(parameter)
            .filter(|setting| matches!(setting, Setting::List(_)))
            .unwrap_or_else(|| Setting::List(vec![Setting::ToGive]));
    }
    match parameter.kind() {
        Kind::Pairs(..) | Kind::ColumnDtypes => Setting::Pairs(Vec::new()),
        Kind::Boolean => Setting::Boolean(!matches!(
            parameter.default().value(),
            DefaultValue::Boolean(true)
        )),
        Kind::Choice(words) => {
            let default = match parameter.default().value() {
                DefaultValue::String(word) => Some(word),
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
    /// The columns of the table with their dtypes, where the caller has them: a step that
    /// [`starts_from_the_schema`] is added with them.
    pub schema: Option<&'a Schema>,
    /// The names of the connected tables, in the order the first is taken from.
    pub tables: &'a [String],
}

/// What a new call of a group by is given, as a method after the call that groups or as the call
/// that finishes it: the entry and the arguments it is added with.
#[derive(Debug, Clone, PartialEq)]
pub struct MethodStart {
    entry: &'static str,
    arguments: Vec<(&'static str, Setting)>,
}

impl MethodStart {
    /// The entry the call is of, such as `LazyGroupBy.agg`.
    #[must_use]
    pub const fn entry(&self) -> &'static str {
        self.entry
    }

    /// The parameters the call is added with, by Python's name, each with what it is set to. A
    /// parameter that is not among them is not given: it holds its default.
    #[must_use]
    pub fn arguments(&self) -> &[(&'static str, Setting)] {
        &self.arguments
    }
}

/// What a new step of an entry is given: the arguments it is added with, and, for a step that
/// groups, the calls after the call that groups that it cannot be built without.
#[derive(Debug, Clone, PartialEq)]
pub struct StepEntry {
    arguments: Vec<(&'static str, Setting)>,
    methods: Vec<MethodStart>,
}

impl StepEntry {
    /// The parameters the step is added with, by Python's name, each with what it
    /// is set to. A parameter that is not among them is not given: it holds its
    /// default.
    #[must_use]
    pub fn arguments(&self) -> &[(&'static str, Setting)] {
        &self.arguments
    }

    /// The calls after the call of the step that it is added with: for a step that groups, the call
    /// that finishes the grouping. Empty for any other step.
    #[must_use]
    pub fn methods(&self) -> &[MethodStart] {
        &self.methods
    }

    /// What the parameter `name` is set to, if the step is added with it.
    #[must_use]
    pub fn argument(&self, name: &str) -> Option<&Setting> {
        self.arguments
            .iter()
            .find(|(parameter, _)| *parameter == name)
            .map(|(_, setting)| setting)
    }
}

/// Whether a new step of `entry` is added with the columns and the dtypes of its table, which the
/// caller then gives as [`StepFrame::schema`].
#[must_use]
pub fn starts_from_the_schema(entry: &str) -> bool {
    entry == "LazyFrame.match_to_schema"
}

/// The pairs a new `match_to_schema` is added with: each column of the table and its dtype, in the
/// order of the table, which gives the table as it is. A column of a dtype that a step document has
/// no word for, such as `Struct` or `Decimal`, is left out, which the step refuses until
/// `extra_columns` is `ignore`.
fn matched_columns(schema: Option<&Schema>) -> Setting {
    Setting::Pairs(
        schema
            .into_iter()
            .flat_map(Schema::iter)
            .filter_map(|field| {
                // A zone that the engine reports for a column is one that Polars holds, which is
                // read as it is.
                let word =
                    DocumentDtype::new(field.dtype().clone(), TimeZonePolicy::Bypass).ok()?;
                Some((
                    Setting::Word(field.name().to_owned()),
                    Setting::Word(word.to_string()),
                ))
            })
            .collect(),
    )
}

/// The method an aggregate of a pivot is added with: each cell of a pivot holds
/// the values of one group, and `first` takes the first of them, which is the
/// only one where a group has one row.
const PIVOT_AGGREGATE: &str = "first";

/// The word a new join is added with for `how`. Polars joins `inner` unless it is
/// asked, which drops the rows of the left table that have no match; `left`
/// keeps them.
const JOIN_HOW: &str = "left";

/// The word a new `concat` or `union` is added with for `how`. Polars takes `vertical` unless it is
/// asked, which refuses tables of other column names; `diagonal_relaxed` matches the columns by
/// name and casts them to a supertype.
const CONCAT_STARTS_HOW: &str = "diagonal_relaxed";

/// What a new `fill_null` step fills nulls with: the value before each, which every dtype has.
const FILL_BY: &str = "forward";

/// The comparison a new filter, and a new line of a condition, is added with: its column and what
/// it is compared with are still to be given.
const FILTER_COMPARISON: Comparison = Comparison::Equal;

impl Setting {
    /// A test as a new filter is added with, and a new line of a condition: an equality of a
    /// column and a value, each still to be given.
    #[must_use]
    pub(crate) fn started_predicate() -> Self {
        Self::Comparison {
            entry: FILTER_COMPARISON.entry(),
            column: Box::new(Self::ToGive),
            other: Box::new(Self::ToGive),
        }
    }
}

/// What the step the entry `entry` stands for is added with, on `frame`, or
/// `None` where the entry is not a step of the list.
///
/// A step is added with what it cannot be built without, each still to be given
/// where the engine cannot pick it: the keys of a sort or a join, the columns of
/// a pivot and what a new column holds. What can be picked is picked: a select
/// keeps every column, a filter is added with an equality of a column and a value
/// still to be given, a join and a pivot take the first connected table, a `concat` takes it
/// where there is one, as a `union` does, matching the columns by name, a join
/// keeps the rows of the left table that have no match, which Polars does not
/// unless it is asked, and a pivot's cells hold their first value.
#[must_use]
pub fn step_entry(entry: &Entry, frame: &StepFrame<'_>) -> Option<StepEntry> {
    if entry.applies() != Applies::Frame {
        return None;
    }
    let setting_of = |name: &'static str| {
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
                Setting::String("new_column".to_owned()),
                Setting::ToGive,
            )]),
        )],
        "LazyFrame.filter" | "LazyFrame.remove" => {
            vec![(
                "predicates",
                Setting::List(vec![Setting::started_predicate()]),
            )]
        }
        "LazyFrame.sort" => vec![setting_of("by")?],
        "LazyFrame.top_k" | "LazyFrame.bottom_k" => vec![setting_of("k")?, setting_of("by")?],
        "LazyFrame.select" | "LazyFrame.select_seq" => vec![(
            "exprs",
            Setting::List(frame.columns.iter().cloned().map(Setting::Column).collect()),
        )],
        "LazyFrame.rename" => vec![setting_of("mapping")?],
        "LazyFrame.join" => vec![
            ("other", first_table()),
            setting_of("left_on")?,
            setting_of("right_on")?,
            ("how", Setting::Word(JOIN_HOW.to_owned())),
        ],
        "LazyFrame.join_where" => vec![
            ("other", first_table()),
            (
                "predicates",
                Setting::List(vec![Setting::started_predicate()]),
            ),
        ],
        "LazyFrame.join_asof" => vec![
            ("other", first_table()),
            setting_of("left_on")?,
            setting_of("right_on")?,
        ],
        "LazyFrame.merge_sorted" => vec![("other", first_table()), setting_of("key")?],
        // `update` with no key matches the rows by row index.
        "LazyFrame.update" => vec![("other", first_table())],
        "polars.concat" | "polars.union" => vec![
            (
                "items",
                Setting::List(
                    frame
                        .tables
                        .first()
                        .map(|name| Setting::Word(name.clone()))
                        .into_iter()
                        .collect(),
                ),
            ),
            ("how", Setting::Word(CONCAT_STARTS_HOW.to_owned())),
        ],
        "LazyFrame.pivot" => vec![
            ("on", Setting::ToGive),
            ("on_columns", first_table()),
            ("index", Setting::ToGive),
            ("values", Setting::ToGive),
            ("aggregate_function", Setting::Element(PIVOT_AGGREGATE)),
        ],
        "LazyFrame.group_by" => {
            return Some(StepEntry {
                arguments: vec![setting_of("by")?],
                methods: vec![start_method(catalog_entry(GROUP_FINISH)?)?],
            });
        }
        // No default duration suits both an index of dates and one of integers.
        "LazyFrame.group_by_dynamic" => {
            return Some(StepEntry {
                arguments: vec![setting_of("index_column")?, setting_of("every")?],
                methods: vec![start_method(catalog_entry(GROUP_FINISH)?)?],
            });
        }
        "LazyFrame.rolling" => {
            return Some(StepEntry {
                arguments: vec![setting_of("index_column")?, setting_of("period")?],
                methods: vec![start_method(catalog_entry(GROUP_FINISH)?)?],
            });
        }
        "LazyFrame.drop" | "LazyFrame.explode" => vec![setting_of("columns")?],
        "LazyFrame.set_sorted" => vec![setting_of("column")?],
        "LazyFrame.cast" => vec![setting_of("dtypes")?],
        "LazyFrame.match_to_schema" => vec![("schema", matched_columns(frame.schema))],
        "LazyFrame.fill_nan" => vec![setting_of("value")?],
        "LazyFrame.quantile" => vec![setting_of("quantile")?],
        "LazyFrame.fill_null" => vec![("strategy", Setting::Word(FILL_BY.to_owned()))],
        "LazyFrame.slice" => vec![setting_of("offset")?],
        "LazyFrame.gather_every" => vec![setting_of("n")?],
        "LazyFrame.gather" => vec![setting_of("indices")?],
        // What Polars does with each of these as it is: five rows, every column, the rows as
        // they are, a count from zero, and one value of every column, with a `ddof` of one for the
        // spread; a shift of one row, a table with no row, and each row that differs once.
        "LazyFrame.drop_nans"
        | "LazyFrame.drop_nulls"
        | "LazyFrame.interpolate"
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
    Some(StepEntry {
        arguments,
        methods: Vec::new(),
    })
}

/// The call that finishes a new step that groups: `agg` of one new column, whose aggregation is
/// still to be given, as a new column of `with_columns` is.
const GROUP_FINISH: &str = "LazyGroupBy.agg";

fn catalog_entry(id: &str) -> Option<&'static Entry> {
    dageist_catalog::entry(id)
}

/// What a new call of a group by, the entry `entry`, is added with, or `None` where the entry is
/// no call of a group by.
///
/// `having` is added with a test, an equality of a column and a value still to be given, as a new
/// filter is; `agg` with one new column whose aggregation is still to be given, as `with_columns`
/// is; and `quantile` with the median, the `quantile` it must be given and the editor can pick.
/// The shortcuts need nothing but what Polars does without it: `head` and `tail` five rows,
/// `first` and `last` the first and last value even where it is null.
#[must_use]
pub fn start_method(entry: &Entry) -> Option<MethodStart> {
    if entry.applies() != Applies::Grouped {
        return None;
    }
    let arguments = match entry.id().as_str() {
        "LazyGroupBy.having" => vec![(
            "predicates",
            Setting::List(vec![Setting::started_predicate()]),
        )],
        "LazyGroupBy.agg" => vec![(
            "named_aggs",
            Setting::Pairs(vec![(
                Setting::String("new_column".to_owned()),
                Setting::ToGive,
            )]),
        )],
        "LazyGroupBy.quantile" => vec![("quantile", Setting::Float(0.5))],
        _ => Vec::new(),
    };
    Some(MethodStart {
        entry: entry.id().as_str(),
        arguments,
    })
}
