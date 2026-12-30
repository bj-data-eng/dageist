//! Building calls through the catalogue, as a document's steps are built.

use polars::prelude::{DataType, Expr, LazyFrame};

use dageist_catalog::{EXPR_ROLLING, Entry, Kind};
use dageist_engine_contract::BuildError;
use dageist_polars::catalog::{self, Argument, Arguments, Build, Conditional};

/// The pattern the harness gives a method that must be given one: a regular expression with a named
/// group, which every method that takes a pattern accepts and which gives a struct of one `String`
/// field where it names the fields of what it gives.
pub(super) const PATTERN: &str = "(?<g>a)";

/// The arguments of `entry` that are patterns, each the pattern of the harness, for the
/// parameters that must be given one.
pub(super) fn patterns(entry: &Entry) -> Vec<(&'static str, Argument)> {
    entry
        .parameters()
        .iter()
        .filter(|parameter| parameter.kind() == Kind::Pattern && parameter.is_needed())
        .map(|parameter| (parameter.name(), Argument::Pattern(PATTERN.to_owned())))
        .collect()
}

/// The arguments of `entry` that are no operands, choices or patterns and must be given, each of
/// a value any call accepts: the body `element()`, the predicate `element().is_not_null()`, a
/// number of splits, the name of a field of the struct the tables measure, which has the fields `x`
/// and `y`, two names for the two fields of that struct or the first two values of a list, and the
/// string of a name.
pub(super) fn required_values(entry: &Entry) -> Vec<(&'static str, Argument)> {
    entry
        .parameters()
        .iter()
        .filter(|parameter| parameter.is_needed())
        .filter_map(|parameter| {
            let one = match parameter.kind() {
                // `Expr.rolling` makes a window of two integers of `u`, the sorted column with no
                // null of the measuring frame, whatever it follows.
                Kind::Column if entry.id().as_str() == EXPR_ROLLING => {
                    Argument::Columns(vec!["u".to_owned()])
                }
                Kind::Duration if entry.id().as_str() == EXPR_ROLLING => {
                    Argument::Duration("2i".to_owned())
                }
                // The one dimension that every column has: each of its values, inferred.
                Kind::Value(dageist_catalog::ValueType::Integer)
                    if parameter.name() == "dimensions" =>
                {
                    Argument::Integer(-1)
                }
                Kind::Value(dageist_catalog::ValueType::Integer) => Argument::Integer(2),
                // The share of a rolling quantile: the middle.
                Kind::Value(dageist_catalog::ValueType::Float) => Argument::Float(0.5),
                // The window of a rolling method given a duration: two days, which the key of a
                // `Date` or a `Datetime` counts in.
                Kind::Duration => Argument::Duration("2d".to_owned()),
                Kind::Field => Argument::Field("x".to_owned()),
                // A body that every list takes: its elements as they are, for the predicate of
                // `list.filter`, which is a `Boolean`, a test that each dtype takes, and for the
                // body of `cumulative_eval`, which is a scalar, the last value of the prefix.
                Kind::Expression(_) if parameter.body().is_some() => {
                    Argument::Expression(match parameter.body_gives() {
                        dageist_catalog::BodyGives::Filtered => element().is_not_null(),
                        dageist_catalog::BodyGives::ValuePerPrefix => element().last(),
                        _ => element(),
                    })
                }
                Kind::Value(dageist_catalog::ValueType::String) => match parameter.shape() {
                    dageist_catalog::Shape::Many => {
                        return Some((
                            parameter.name(),
                            Argument::Many(vec![
                                Argument::String("a".to_owned()),
                                Argument::String("b".to_owned()),
                            ]),
                        ));
                    }
                    // The path of a JSON match, which any string reads as one: the value at the key
                    // `a`.
                    _ if parameter.name() == "json_path" => Argument::String("$.a".to_owned()),
                    // The name `alias` gives, and the string `name.prefix`, `name.suffix` and the
                    // others add, strip or put in place of a match: a letter that no table has a
                    // column or a field named.
                    _ => Argument::String("z".to_owned()),
                },
                // The bins of a binning method: no breakpoint, which every orderable dtype takes,
                // or two bins, of whose labels none is given.
                Kind::Value(dageist_catalog::ValueType::AnyOrList) => match parameter.name() {
                    "intervals" => Argument::Many(Vec::new()),
                    "quantiles" | "ranks" => Argument::Integer(2),
                    "labels" => Argument::Boolean(Some(false)),
                    _ => return None,
                },
                _ => return None,
            };
            Some((
                parameter.name(),
                match parameter.shape() {
                    dageist_catalog::Shape::Many => Argument::Many(vec![one]),
                    _ => one,
                },
            ))
        })
        .collect()
}

/// The arguments of `entry` that are choices that must be given, each the first word of the
/// choice: any word makes the call run, and the option table says what each does.
pub(super) fn required_choices(entry: &Entry) -> Vec<(&'static str, Argument)> {
    entry
        .parameters()
        .iter()
        .filter(|parameter| parameter.is_needed())
        .filter_map(|parameter| match parameter.kind() {
            Kind::Choice(words) => Some((parameter.name(), Argument::Choice(words[0].to_owned()))),
            _ => None,
        })
        .collect()
}

/// The entry named `id`.
pub(super) fn entry(id: &str) -> &'static Entry {
    dageist_catalog::entry(id).unwrap_or_else(|| panic!("the catalogue has no entry {id}"))
}

pub(super) fn builder_for(entry: &Entry) -> Build {
    catalog::builder(&entry.id())
        .unwrap_or_else(|| panic!("the catalogue has no builder for {}", entry.id().as_str()))
}

fn arguments(entry: &Entry, given: Vec<(&'static str, Argument)>) -> Result<Arguments, BuildError> {
    Arguments::for_entry(entry, given)
}

/// `entry` applied to `receiver`.
pub(super) fn method(
    entry: &Entry,
    receiver: Expr,
    given: Vec<(&'static str, Argument)>,
) -> Result<Expr, BuildError> {
    let Build::Expression(build) = builder_for(entry) else {
        panic!("{} is not a method", entry.id().as_str());
    };
    let receiver = if entry.id().as_str() == "Expr.list.to_array" {
        lists_of_the_width(receiver)?
    } else {
        receiver
    };
    build(receiver, &arguments(entry, given)?)
}

/// The width the tables measure `list.to_array` at, the one they measure arrays at, and the lists
/// that have it: Polars refuses a list of another width at execution, which the data decide, so the
/// lists the sample holds, of one or two values, are sliced to the first value and written twice,
/// as `to_array` is asked of lists of two values, a null staying a null.
fn lists_of_the_width(lists: Expr) -> Result<Expr, BuildError> {
    let first = || lists.clone().list().head(polars::prelude::lit(1));
    polars::prelude::concat_list([first(), first()]).map_err(|error| BuildError::WrongKind {
        parameter: "width".into(),
        expected: "lists the tables can measure".into(),
        found: error.to_string().into(),
    })
}

/// The function `id` called with `given`.
pub(super) fn function(id: &str, given: Vec<(&'static str, Argument)>) -> Result<Expr, BuildError> {
    let entry = entry(id);
    let Build::Function(build) = builder_for(entry) else {
        panic!("{id} is not a function");
    };
    build(&arguments(entry, given)?)
}

/// The step `id` applied to `frame`.
pub(super) fn step(
    id: &str,
    frame: LazyFrame,
    given: Vec<(&'static str, Argument)>,
) -> Result<LazyFrame, BuildError> {
    let entry = entry(id);
    let Build::Frame(build) = builder_for(entry) else {
        panic!("{id} is not a step");
    };
    build(frame, &arguments(entry, given)?)
}

/// The group by of `frame`, where `group_by` is given `given`, continued with the calls of
/// `methods` and finished by `finish`, each given its arguments.
pub(super) fn grouped(
    frame: LazyFrame,
    given: Vec<(&'static str, Argument)>,
    methods: Vec<(&str, Vec<(&'static str, Argument)>)>,
    finish: (&str, Vec<(&'static str, Argument)>),
) -> Result<LazyFrame, BuildError> {
    grouped_by("LazyFrame.group_by", frame, given, methods, finish)
}

/// The group by of `frame` that the call `id` begins, given `given`, continued with the calls of
/// `methods` and finished by `finish`, each given its arguments.
pub(super) fn grouped_by(
    id: &str,
    frame: LazyFrame,
    given: Vec<(&'static str, Argument)>,
    methods: Vec<(&str, Vec<(&'static str, Argument)>)>,
    finish: (&str, Vec<(&'static str, Argument)>),
) -> Result<LazyFrame, BuildError> {
    let root = entry(id);
    let Build::Grouping(start_build) = builder_for(root) else {
        panic!("{id} does not group");
    };
    let mut group = start_build(frame, &arguments(root, given)?)?;
    for (id, given) in methods {
        let method = entry(id);
        let Build::GroupedMethod(build) = builder_for(method) else {
            panic!("{id} is not a method of a group by");
        };
        group = build(group, &arguments(method, given)?)?;
    }
    let (id, given) = finish;
    let end = entry(id);
    let Build::GroupedEnd(build) = builder_for(end) else {
        panic!("{id} does not end a group by");
    };
    build(group, &arguments(end, given)?)
}

/// `col(name)`.
pub(super) fn column(name: &str) -> Expr {
    function(
        "polars.col",
        vec![("name", Argument::Columns(vec![name.to_owned()]))],
    )
    .expect("a column name builds")
}

/// `element()`.
pub(super) fn element() -> Expr {
    function("polars.element", Vec::new()).expect("element builds")
}

/// An integer.
pub(super) fn integer(value: i64) -> Expr {
    function("polars.lit", vec![("value", Argument::Integer(value))]).expect("an integer builds")
}

/// A Boolean.
pub(super) fn boolean(value: bool) -> Expr {
    function(
        "polars.lit",
        vec![("value", Argument::Boolean(Some(value)))],
    )
    .expect("a Boolean builds")
}

/// A null of `dtype`.
pub(super) fn null_of(dtype: &DataType) -> Result<Expr, BuildError> {
    function(
        "polars.lit",
        vec![
            ("value", Argument::Boolean(None)),
            ("dtype", Argument::Dtype(dtype.clone())),
        ],
    )
}

/// A list literal of strings, `polars.lit` of it, which is a scalar of the dtype `List(String)`.
pub(super) fn string_list(strings: &[&str]) -> Result<Expr, BuildError> {
    function(
        "polars.lit",
        vec![(
            "value",
            Argument::Many(
                strings
                    .iter()
                    .map(|string| Argument::String((*string).to_owned()))
                    .collect(),
            ),
        )],
    )
}

/// The integer 1 as a literal of `dtype`, which Polars refuses to make of a dtype it cannot cast an
/// integer to, or the string `1d` as a literal of a `Categorical` or an `Enum`, which holds its
/// values as strings.
pub(super) fn one_of(dtype: &DataType) -> Result<Expr, BuildError> {
    if matches!(dtype, DataType::Categorical(..) | DataType::Enum(..)) {
        return function(
            "polars.lit",
            vec![
                ("value", Argument::String("1d".to_owned())),
                ("dtype", Argument::Dtype(dtype.clone())),
            ],
        );
    }
    integer_of(1, dtype)
}

/// The integer `number` as a literal of `dtype`, which Polars refuses to make of a dtype it cannot
/// cast an integer to.
pub(super) fn integer_of(number: i64, dtype: &DataType) -> Result<Expr, BuildError> {
    function(
        "polars.lit",
        vec![
            ("value", Argument::Integer(number)),
            ("dtype", Argument::Dtype(dtype.clone())),
        ],
    )
}

/// One expression as an argument.
pub(super) fn expression(expr: Expr) -> Argument {
    Argument::Expression(expr)
}

/// A list of expressions as an argument.
pub(super) fn expressions(exprs: Vec<Expr>) -> Argument {
    Argument::Many(exprs.into_iter().map(Argument::Expression).collect())
}

/// The calls that make a condition, from `when` to `otherwise`, such that every method of the
/// catalogue stands in one of them.
const CONDITIONS: [&[&str]; 3] = [
    &["polars.when", "When.then", "Then.otherwise"],
    &[
        "polars.when",
        "When.then",
        "Then.when",
        "ChainedWhen.then",
        "ChainedThen.otherwise",
    ],
    &[
        "polars.when",
        "When.then",
        "Then.when",
        "ChainedWhen.then",
        "ChainedThen.when",
        "ChainedWhen.then",
        "ChainedThen.otherwise",
    ],
];

/// The shortest complete condition that has the method `id` in it, every predicate and value
/// `true`.
pub(super) fn condition_with(id: &str) -> Result<Expr, BuildError> {
    let methods = CONDITIONS
        .iter()
        .find(|methods| methods.contains(&id))
        .unwrap_or_else(|| panic!("no condition holds {id}"));
    let mut state: Option<Conditional> = None;
    for method in *methods {
        let entry = entry(method);
        let given = if entry.parameters().iter().any(|p| p.name() == "statement") {
            vec![("statement", expression(boolean(true)))]
        } else {
            vec![("predicates", expressions(vec![boolean(true)]))]
        };
        let arguments = arguments(entry, given)?;
        match (builder_for(entry), state.take()) {
            (Build::Condition(build), None) => state = Some(build(&arguments)?),
            (Build::ConditionMethod(build), Some(after)) => state = Some(build(after, &arguments)?),
            (Build::ConditionEnd(build), Some(after)) => return build(after, &arguments),
            _ => panic!("{method} cannot follow the methods before it"),
        }
    }
    panic!("a condition has an end")
}
